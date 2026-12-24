use iced::widget::{
    Column, Row, Space, button, center, checkbox, column, container, mouse_area, pick_list,
    responsive, row, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, Font, Right};

use super::popup::popup;
use super::{card, format, input, style};
use crate::app::{App, Message, REGISTER_MENU_INPUT, Readout, block_cell_id};
use crate::forms::{GridLayout, RegisterFormat, RequestForm};
use modbust_core::function::{FunctionCode, Values};

const GRID_SPACING: f32 = 6.0;

/// Height of the row above each grid of function 0x17.
const TOOLBAR_HEIGHT: f32 = 28.0;

/// The least width of the panels of function 0x17 together at which the hint
/// fits beside the title.
const HINT_WIDTH: f32 = 960.0;

pub fn view(app: &App) -> container::Container<'_, Message> {
    if app.request.function == FunctionCode::ReadWriteMultipleRegisters {
        return container(responsive(move |size| read_write(app, size.width)));
    }
    // A block write takes its values here, in place of showing a read.
    let (title, trailing, content) = match &app.readout {
        _ if app.request.function == FunctionCode::WriteMultipleRegisters => editor(app),
        _ if app.request.function == FunctionCode::WriteMultipleCoils => coil_editor(app),
        Some(readout) => (
            readout.function.table(),
            Some(summary(readout)),
            values_grid(app, readout),
        ),
        None => {
            let table = app.request.function.table();
            let hint = if app.request.function.is_write() {
                "Writes are confirmed in the transaction log. Pick a read function to see values."
                    .to_owned()
            } else if app.is_connected() {
                format!(
                    "Press Read or enable polling to query {}.",
                    table.to_lowercase()
                )
            } else {
                format!("Press Read to connect and query {}.", table.to_lowercase())
            };
            (
                table,
                None,
                center(text(hint).size(14).style(style::muted))
                    .height(Fill)
                    .into(),
            )
        }
    };

    card(
        title,
        trailing,
        column![display_bar(app, false), content]
            .spacing(10)
            .height(Fill),
    )
    .height(Fill)
}

/// Function 0x17: the values to write on the left, the registers read back on
/// the right. Both are laid out with the column count and register format of the
/// display, which is only offered once, on the left.
fn read_write(app: &App, width: f32) -> Element<'_, Message> {
    let (_, hint, editor) = editor(app);
    let hint = hint.filter(|_| width >= HINT_WIDTH);
    // Rows of one height above both grids keep the two level.
    let toolbar = |content| container(content).height(TOOLBAR_HEIGHT).align_y(Center);
    let write = card(
        "Holding registers to write",
        hint,
        column![toolbar(display_bar(app, true)), editor]
            .spacing(10)
            .height(Fill),
    )
    .height(Fill);

    let (details, content) = match &app.readout {
        Some(readout) if readout.function == FunctionCode::ReadHoldingRegisters => {
            (summary(readout), values_grid(app, readout))
        }
        _ => (
            space::horizontal().into(),
            center(
                text(if app.is_connected() {
                    "Write/Read sends the values and reads the registers back."
                } else {
                    "Write/Read connects, sends the values and reads the registers back."
                })
                .size(14)
                .align_x(Center)
                .style(style::muted),
            )
            .height(Fill)
            .into(),
        ),
    };
    let read = card(
        "Holding registers read",
        None,
        column![toolbar(details), content].spacing(10).height(Fill),
    )
    .height(Fill);

    row![write, read].spacing(12).into()
}

/// Column count, fit switch and register format. Always in the card header, so
/// they apply to whatever the grid below is showing, be it a read or the cells
/// of a block write. `compact` is for half the width, next to another panel.
fn display_bar(app: &App, compact: bool) -> Element<'_, Message> {
    let form = &app.display;
    let columns = count_control(
        ("Columns", if compact { "Fit" } else { "Fit to window" }),
        "10",
        &form.columns,
        form.fit_columns,
        form.columns().is_err(),
        Message::ColumnsChanged,
        Message::FitColumnsToggled,
    );
    let format = app.grid_shows_registers().then(|| {
        pick_list(
            RegisterFormat::ALL,
            Some(form.register_format),
            Message::RegisterFormatSelected,
        )
        .width(160)
        .padding([4, 8])
        .text_size(13)
        .into()
    });
    Row::with_children(std::iter::once(columns).chain(format))
        .spacing(if compact { 8 } else { 14 })
        .align_y(Center)
        .into()
}

/// A column count with the switch that ignores it and fills the window instead.
fn count_control<'a>(
    (label, fit_label): (&'a str, &'a str),
    placeholder: &'a str,
    value: &'a str,
    fit: bool,
    invalid: bool,
    on_input: fn(String) -> Message,
    on_fit: fn(bool) -> Message,
) -> Element<'a, Message> {
    // The count is ignored while fitting, so the field is read-only and not flagged.
    let count = input(
        placeholder,
        value,
        (!fit).then_some(on_input),
        fit || !invalid,
    )
    .width(58)
    .padding([4, 8]);

    row![
        text(label).size(12).style(style::muted),
        count,
        checkbox(fit)
            .label(fit_label)
            .size(16)
            .text_size(12)
            .on_toggle(on_fit),
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

/// The values of a block write: one input per register from the start address
/// on, laid out like the registers of a read so the addresses line up.
fn editor(
    app: &App,
) -> (
    &'static str,
    Option<Element<'_, Message>>,
    Element<'_, Message>,
) {
    let form = &app.request;
    let title = form.function.table();
    let (Ok(start), Ok(quantity)) = (form.block_start(), form.block_quantity()) else {
        let hint = center(
            text(
                if form.function == FunctionCode::ReadWriteMultipleRegisters {
                    "Set a valid write address and quantity to edit the values to write."
                } else {
                    "Set a valid start address and quantity to edit the values to write."
                },
            )
            .size(14)
            .style(style::muted),
        )
        .height(Fill)
        .into();
        return (title, None, hint);
    };

    let trailing = text(format!("{quantity} to write · Tab next · Ctrl+Tab back"))
        .size(12)
        .style(style::muted)
        .into();

    // A value is one cell, however many registers it takes: a float spans two
    // columns and the registers after the last whole value have no input.
    let format = app.display.register_format;
    let unit = format.words();
    let width = slot_width(style::register_cell_width(format), unit);
    let span = Span {
        start,
        len: usize::from(quantity),
        unit,
    };
    let content = grid(
        span,
        app.display.layout(),
        style::register_cell_width(format),
        move |address| {
            let offset = usize::from(address.checked_sub(start)?);
            if offset + unit <= span.len {
                Some(block_cell(form, offset / unit, format, width))
            } else if offset < span.len {
                Some(unpaired_cell(width))
            } else {
                None
            }
        },
    );
    (title, Some(trailing), content)
}

/// The states of a coil block write: one cell per coil from the start address,
/// laid out like the coils of a read so the addresses line up. Clicking a coil
/// flips it.
fn coil_editor(
    app: &App,
) -> (
    &'static str,
    Option<Element<'_, Message>>,
    Element<'_, Message>,
) {
    let form = &app.request;
    let title = form.function.table();
    let (Ok(start), Ok(quantity)) = (form.address(), form.quantity()) else {
        let hint = center(
            text("Set a valid start address and quantity to edit the states to write.")
                .size(14)
                .style(style::muted),
        )
        .height(Fill)
        .into();
        return (title, None, hint);
    };

    let small = |label: &'static str, on: bool| {
        button(text(label).size(12))
            .padding([2, 8])
            .style(button::secondary)
            .on_press(Message::BlockCoilsFilled(on))
    };
    let trailing = row![
        text(format!("{quantity} to write · click a coil to flip it"))
            .size(12)
            .style(style::muted),
        small("All ON", true),
        small("All OFF", false),
    ]
    .spacing(10)
    .align_y(Center)
    .into();

    let span = Span {
        start,
        len: usize::from(quantity),
        unit: 1,
    };
    let content = grid(
        span,
        app.display.layout(),
        style::CELL_WIDTH,
        move |address| {
            let offset = usize::from(address.checked_sub(start)?);
            (offset < span.len).then(|| {
                mouse_area(bit_cell(form.coil_block_value(offset), false))
                    .on_press(Message::BlockCoilToggled(offset))
                    .interaction(iced::mouse::Interaction::Pointer)
                    .into()
            })
        },
    );
    (title, Some(trailing), content)
}

/// The input of the value at `cell` of a block write, holding a number in
/// `format`.
fn block_cell(
    form: &RequestForm,
    cell: usize,
    format: RegisterFormat,
    width: f32,
) -> Element<'_, Message> {
    let offset = cell;
    let value = form.block_value(offset, format);
    let valid = format.parse(&value).is_ok();
    container(
        text_input(&format.zero(), &value)
            .id(block_cell_id(offset))
            .on_input(move |value| Message::BlockValueChanged(offset, value))
            .on_submit(Message::BlockValueSubmitted(offset))
            .padding([6, 4])
            .size(13)
            .font(Font::MONOSPACE)
            .align_x(Center)
            .style(move |theme, status| style::input(theme, status, valid)),
    )
    .width(width)
    .height(style::CELL_HEIGHT)
    .align_y(Center)
    .into()
}

/// The grid for whatever kind of data the last read returned.
fn values_grid<'a>(app: &'a App, readout: &'a Readout) -> Element<'a, Message> {
    let layout = app.display.layout();
    match &readout.values {
        Values::Bits(bits) => grid(
            Span::of(readout, 1),
            layout,
            style::CELL_WIDTH,
            move |address| {
                let on = bits.get(address)?;
                let cell = bit_cell(on, readout.changed(address));
                // Only coils can be written; discrete inputs are read-only.
                if readout.function == FunctionCode::ReadCoils {
                    Some(writable_coil(app, readout, address, cell))
                } else {
                    Some(cell)
                }
            },
        ),
        Values::Registers(registers) => {
            let format = app.display.register_format;
            let unit = format.words();
            let column_width = style::register_cell_width(format);
            let width = slot_width(column_width, unit);
            grid(
                Span::of(readout, unit),
                layout,
                column_width,
                move |address| {
                    // The registers of the value starting here, which are all there
                    // is unless the read ends in the middle of one.
                    let words: Vec<u16> = (0..unit as u16)
                        .map_while(|offset| registers.get(address.checked_add(offset)?))
                        .collect();
                    if words.is_empty() {
                        return None;
                    }
                    if words.len() < unit {
                        return Some(unpaired_cell(width));
                    }
                    let changed = (0..unit as u16).any(|offset| readout.changed(address + offset));
                    let cell = register_cell(format.format(&words), width, changed);
                    // Input registers are read-only; holding registers can be written.
                    if readout.function == FunctionCode::ReadHoldingRegisters {
                        Some(writable_register(app, address, cell))
                    } else {
                        Some(cell)
                    }
                },
            )
        }
    }
}

fn summary(readout: &Readout) -> Element<'_, Message> {
    let mut summary = row![
        text(format!("unit {}", readout.unit_id))
            .size(12)
            .style(style::muted)
    ]
    .spacing(14)
    .align_y(Center);

    match &readout.values {
        Values::Bits(bits) => {
            let on = bits.count_on();
            summary = summary
                .push(
                    text(format!("{on} on"))
                        .size(12)
                        .style(iced::widget::text::success),
                )
                .push(
                    text(format!("{} off", bits.len() - on))
                        .size(12)
                        .style(style::muted),
                );
        }
        Values::Registers(registers) => {
            summary = summary.push(
                text(format!("{} registers", registers.len()))
                    .size(12)
                    .style(style::muted),
            );
        }
    }

    summary
        .push(
            text(format::round_trip(readout.round_trip))
                .size(12)
                .style(style::muted),
        )
        .push(
            text(readout.at.format("%H:%M:%S%.3f").to_string())
                .size(12)
                .font(Font::MONOSPACE)
                .style(style::muted),
        )
        .into()
}

/// Row labels (the address of column 0) needed to show `len` addresses from
/// `start`. The first row begins at `start` and every row after it `columns`
/// further on, so the grid always opens on the first address read and the
/// address of a cell is its row label plus its column number.
///
/// Values of `unit` registers are grouped from `start` on and `columns` is a
/// multiple of `unit`, so no value is ever split across two rows.
fn row_labels(start: u16, len: usize, columns: u16) -> impl Iterator<Item = u32> {
    let columns = usize::from(columns.max(1));
    let end = u32::from(start) + len as u32;
    (u32::from(start)..end).step_by(columns)
}

/// The width of a cell that takes `unit` columns of `column_width`.
fn slot_width(column_width: f32, unit: usize) -> f32 {
    let unit = unit.max(1);
    column_width * unit as f32 + GRID_SPACING * (unit - 1) as f32
}

/// The most columns up to `columns` that hold whole values of `unit` columns.
fn whole_columns(columns: u16, unit: usize) -> u16 {
    let unit = unit.clamp(1, usize::from(u16::MAX)) as u16;
    (columns / unit * unit).max(unit)
}

/// Width of the scrollbar that appears beside the rows, plus some air.
const SCROLLBAR_ALLOWANCE: f32 = 16.0;

/// Width of the row label column, wide enough for the longest address in monospace.
fn label_width(last_address: u32) -> f32 {
    last_address.to_string().len() as f32 * 8.0 + 8.0
}

/// How many columns of `cell_width` fit in `available` pixels next to a row
/// label of `label_width`. At least one, so a tiny window still shows data.
fn fit_columns(available: f32, label_width: f32, cell_width: f32) -> u16 {
    let usable = available - label_width - SCROLLBAR_ALLOWANCE;
    let columns = (usable / (cell_width + GRID_SPACING)).floor();
    if columns.is_nan() {
        return 1;
    }
    (columns as i64).clamp(1, i64::from(u16::MAX)) as u16
}

/// Lays out `cell_at` over the addresses of `span`. `cell_at` returns
/// `None` for addresses outside the read, which stay empty.
///
/// With a fixed column count the grid scrolls sideways when it is wider than
/// the card; when fitting, the column count follows the card's width instead.
fn grid<'a>(
    span: Span,
    layout: GridLayout,
    cell_width: f32,
    cell_at: impl Fn(u16) -> Option<Element<'a, Message>> + 'a,
) -> Element<'a, Message> {
    if !layout.fit {
        let body = grid_body(span, layout.columns, cell_width, &cell_at);
        // The header scrolls with the cells, rows scroll underneath it.
        return scrollable(body)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default(),
            ))
            .width(Fill)
            .height(Fill)
            .into();
    }

    let last_address = span.last_address();
    responsive(move |size| {
        let columns = fit_columns(size.width, label_width(last_address), cell_width);
        grid_body(span, columns, cell_width, &cell_at)
    })
    .into()
}

/// The addresses a grid covers: `len` of them from `start`.
#[derive(Debug, Clone, Copy)]
struct Span {
    start: u16,
    len: usize,
    /// Addresses each cell covers, grouped from `start`: 2 for a float.
    unit: usize,
}

impl Span {
    fn of(readout: &Readout, unit: usize) -> Self {
        Self {
            start: readout.values.start(),
            len: readout.values.len(),
            unit,
        }
    }

    /// Highest address the grid may need a label for.
    fn last_address(self) -> u32 {
        u32::from(self.start) + self.len.saturating_sub(1) as u32
    }
}

/// Column header plus the scrolling rows, for a given column count.
fn grid_body<'a>(
    span: Span,
    columns: u16,
    cell_width: f32,
    cell_at: &impl Fn(u16) -> Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let Span { start, len, unit } = span;
    let columns = whole_columns(columns, unit);
    let label_width = label_width(span.last_address());

    let header = Row::with_children(
        std::iter::once(Space::new().width(label_width).into()).chain((0..u32::from(columns)).map(
            |column| {
                container(
                    text(column.to_string())
                        .size(12)
                        .font(Font::MONOSPACE)
                        .style(style::muted),
                )
                .width(cell_width)
                .align_x(Center)
                .into()
            },
        )),
    )
    .spacing(GRID_SPACING);

    let rows = row_labels(start, len, columns).map(|label| {
        // Each cell takes `unit` columns.
        let cells = (0..u32::from(columns)).step_by(unit).map(move |column| {
            // Cells outside the read range (and past the address space) stay empty.
            u16::try_from(label + column)
                .ok()
                .and_then(cell_at)
                .unwrap_or_else(|| {
                    Space::new()
                        .width(slot_width(cell_width, unit))
                        .height(style::CELL_HEIGHT)
                        .into()
                })
        });
        Row::with_children(
            std::iter::once(
                container(
                    text(label.to_string())
                        .size(12)
                        .font(Font::MONOSPACE)
                        .style(style::muted),
                )
                .width(label_width)
                .height(style::CELL_HEIGHT)
                .align_x(Right)
                .align_y(Center)
                .into(),
            )
            .chain(cells),
        )
        .spacing(GRID_SPACING)
        .into()
    });

    column![
        header,
        // Fills the card and only scrolls once the rows no longer fit. The
        // scrollbar is embedded so it sits beside the last column, not on it.
        scrollable(Column::with_children(rows).spacing(GRID_SPACING))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().spacing(GRID_SPACING),
            ))
            .height(Fill),
    ]
    .spacing(GRID_SPACING)
    .into()
}

/// Right click opens a menu under the coil with the two states it can be set to.
fn writable_coil<'a>(
    app: &'a App,
    readout: &Readout,
    address: u16,
    cell: Element<'a, Message>,
) -> Element<'a, Message> {
    let cell = mouse_area(cell)
        .on_right_press(Message::CoilMenuOpened(address))
        .into();
    if app.coil_menu != Some(address) {
        return cell;
    }

    let unit_id = readout.unit_id;
    let entry = |label: &'static str, value: bool| {
        button(text(label).size(13))
            .width(Fill)
            .padding([6, 12])
            .style(button::text)
            .on_press(Message::WriteCoil {
                unit_id,
                address,
                value,
            })
    };
    let menu = container(column![
        container(text(format!("Coil {address}")).size(11).style(style::muted)).padding([6, 12]),
        entry("Write 0", false),
        entry("Write 1", true),
    ])
    .width(MENU_WIDTH)
    .padding(4)
    .style(style::menu);

    popup(cell, menu, Message::CoilMenuDismissed).into()
}

/// Wide enough for the longest entry with room to spare.
const MENU_WIDTH: f32 = 130.0;

/// Right click opens a menu under the register with a field for the new value
/// (decimal or `0x` hexadecimal) and the button that writes it.
fn writable_register<'a>(
    app: &'a App,
    address: u16,
    cell: Element<'a, Message>,
) -> Element<'a, Message> {
    let cell = mouse_area(cell)
        .on_right_press(Message::RegisterMenuOpened(address))
        .into();
    let Some(menu) = app
        .register_menu
        .as_ref()
        .filter(|menu| menu.address == address)
    else {
        return cell;
    };

    // Writing is only offered for a value the registers can hold.
    let format = app.display.register_format;
    let valid = format.parse(&menu.value).is_ok();
    let submit = valid.then_some(Message::RegisterMenuSubmitted);
    let placeholder = if format.words() == 1 { "0" } else { "0.0" };
    let value = input(
        placeholder,
        &menu.value,
        Some(Message::RegisterMenuValueChanged),
        valid,
    )
    .id(REGISTER_MENU_INPUT)
    .on_submit_maybe(submit.clone());
    let write = button(text("Write").size(13).width(Fill).align_x(Center))
        .width(Fill)
        .padding([6, 0])
        .style(button::primary)
        .on_press_maybe(submit);

    let menu = container(
        column![
            text(if format.words() == 1 {
                format!("Register {address}")
            } else {
                format!(
                    "Registers {address}–{}",
                    address + format.words() as u16 - 1
                )
            })
            .size(11)
            .style(style::muted),
            value,
            write,
        ]
        .spacing(8),
    )
    .width(REGISTER_MENU_WIDTH)
    .padding(10)
    .style(style::menu);

    popup(cell, menu, Message::RegisterMenuDismissed).into()
}

/// Room for a 16-bit value in hexadecimal and the label of the button.
const REGISTER_MENU_WIDTH: f32 = 170.0;

fn bit_cell<'a>(on: bool, changed: bool) -> Element<'a, Message> {
    container(
        text(if on { "ON" } else { "OFF" })
            .size(13)
            .font(style::BOLD),
    )
    .width(style::CELL_WIDTH)
    .height(style::CELL_HEIGHT)
    .align_x(Center)
    .align_y(Center)
    .style(move |theme| style::coil(theme, on, changed))
    .into()
}

/// Stands where a value would be when the registers it needs are not all there.
fn unpaired_cell<'a>(width: f32) -> Element<'a, Message> {
    container(text("—").size(13).style(style::muted))
        .width(width)
        .height(style::CELL_HEIGHT)
        .align_x(Center)
        .align_y(Center)
        .into()
}

fn register_cell<'a>(value: String, width: f32, changed: bool) -> Element<'a, Message> {
    container(text(value).size(13).font(Font::MONOSPACE))
        .width(width)
        .height(style::CELL_HEIGHT)
        .align_x(Center)
        .align_y(Center)
        .style(move |theme| style::register(theme, changed))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(start: u16, len: usize, columns: u16) -> Vec<u32> {
        row_labels(start, len, columns).collect()
    }

    #[test]
    fn the_first_row_starts_at_the_start_address() {
        assert_eq!(labels(0, 10, 10), [0]);
        assert_eq!(labels(0, 11, 10), [0, 10]);
        assert_eq!(labels(8, 24, 10), [8, 18, 28]);
        assert_eq!(labels(10, 1, 10), [10]);
        assert_eq!(labels(19, 2, 10), [19]);
        assert_eq!(labels(5, 16, 8), [5, 13]);
    }

    #[test]
    fn rows_follow_the_configured_column_count() {
        assert_eq!(labels(0, 16, 8), [0, 8]);
        assert_eq!(labels(3, 17, 8), [3, 11, 19]);
        assert_eq!(labels(0, 5, 1), [0, 1, 2, 3, 4]);
        assert_eq!(labels(0, 5, 64), [0]);
    }

    #[test]
    fn fitting_counts_whole_columns_beside_the_label() {
        let label = label_width(99);
        let per_column = style::CELL_WIDTH + GRID_SPACING;
        let width_for = |columns: f32| label + SCROLLBAR_ALLOWANCE + columns * per_column;

        assert_eq!(fit_columns(width_for(10.0), label, style::CELL_WIDTH), 10);
        // Just short of another column is not enough for it.
        assert_eq!(
            fit_columns(width_for(10.0) + per_column - 1.0, label, style::CELL_WIDTH),
            10
        );
        assert_eq!(fit_columns(width_for(1.0), label, style::CELL_WIDTH), 1);
    }

    #[test]
    fn fitting_always_shows_at_least_one_column() {
        let label = label_width(9);
        assert_eq!(fit_columns(0.0, label, style::CELL_WIDTH), 1);
        assert_eq!(fit_columns(-50.0, label, style::CELL_WIDTH), 1);
        assert_eq!(fit_columns(f32::NAN, label, style::CELL_WIDTH), 1);
    }

    #[test]
    fn wider_cells_fit_fewer_columns() {
        let label = label_width(99);
        let narrow = fit_columns(800.0, label, style::CELL_WIDTH);
        let wide = fit_columns(
            800.0,
            label,
            style::register_cell_width(RegisterFormat::Binary),
        );
        assert!(wide < narrow, "{wide} vs {narrow}");
    }

    #[test]
    fn label_width_follows_the_digit_count() {
        assert!(label_width(10) > label_width(9));
        assert_eq!(label_width(10), label_width(99));
        assert!(label_width(65535) > label_width(999));
    }

    #[test]
    fn values_of_two_registers_never_split_across_rows() {
        // `whole_columns` keeps rows an even width, so each row after the first
        // begins where a pair does, wherever the read starts.
        for start in 0..20u16 {
            for columns in [1, 2, 3, 9, 10] {
                let columns = whole_columns(columns, 2);
                for label in row_labels(start, 40, columns) {
                    assert_eq!((label - u32::from(start)) % 2, 0, "{start}: {label}");
                }
            }
        }
    }

    #[test]
    fn columns_hold_whole_values() {
        assert_eq!(whole_columns(10, 1), 10);
        assert_eq!(whole_columns(10, 2), 10);
        assert_eq!(whole_columns(9, 2), 8);
        assert_eq!(whole_columns(1, 2), 2);
        assert_eq!(whole_columns(0, 2), 2);
    }

    #[test]
    fn a_wide_cell_covers_the_columns_and_gaps_it_replaces() {
        assert_eq!(slot_width(72.0, 1), 72.0);
        assert_eq!(slot_width(72.0, 2), 72.0 * 2.0 + GRID_SPACING);
    }

    #[test]
    fn rows_do_not_overflow_at_the_end_of_the_address_space() {
        assert_eq!(labels(u16::MAX, 1, 10), [65535]);
        assert_eq!(labels(65530, 6, 4), [65530, 65534]);
    }
}
