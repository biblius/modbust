use std::fmt;

use iced::widget::{button, column, container, pick_list, responsive, row, space, text, toggler};
use iced::{Bottom, Center, Element, Fill, FillPortion, Shrink};
use modbust_core::function::{FunctionCode, Request};

use super::icons::{Icon, icon_button};
use super::{beside_title, field, input, style};
use crate::app::{App, Link, Message, TEMPLATE_NAME_INPUT};

/// Wide enough for the longest label ("Reading…") so the row never reflows.
const SEND_BUTTON_WIDTH: f32 = 100.0;

/// The least width at which the function fits with its address range.
const ADDRESS_RANGE_WIDTH: f32 = 970.0;

/// A function in the menu, which leaves the address range out when space is short.
#[derive(Clone, PartialEq)]
struct FunctionChoice {
    function: FunctionCode,
    range: bool,
}

impl fmt::Display for FunctionChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let function = self.function;
        if self.range {
            write!(f, "{function}")
        } else {
            write!(f, "0x{:02X} {}", function.code(), function.name())
        }
    }
}

pub fn view(app: &App) -> container::Container<'_, Message> {
    let request = app.request();
    let summary = match &request {
        Ok(Request::WriteSingleCoil(write)) => text(format!(
            "Set coil {} to {} · PDU {}",
            write.address(),
            if write.value() { "ON" } else { "OFF" },
            modbust_core::function::format_pdu(&write.pdu())
        ))
        .size(12)
        .style(style::muted),
        Ok(Request::WriteSingleRegister(write)) => text(format!(
            "Set register {} to {} · PDU {}",
            write.address(),
            write.value(),
            modbust_core::function::format_pdu(&write.pdu())
        ))
        .size(12)
        .style(style::muted),
        Ok(Request::WriteMultipleCoils(write)) => text(format!(
            "Set coils {}–{} · {} ON · PDU {}",
            write.start(),
            write.end(),
            write.count_on(),
            super::format::pdu_preview(&write.pdu())
        ))
        .size(12)
        .style(style::muted),
        Ok(Request::ReadWriteMultipleRegisters(request)) => text(format!(
            "Set registers {}–{}, then read {}–{} · PDU {}",
            request.write_start(),
            request.write_end(),
            request.read_start(),
            request.read_end(),
            super::format::pdu_preview(&request.pdu())
        ))
        .size(12)
        .style(style::muted),
        Ok(Request::WriteMultipleRegisters(write)) => text(format!(
            "Set registers {}–{} · PDU {}",
            write.start(),
            write.end(),
            super::format::pdu_preview(&write.pdu())
        ))
        .size(12)
        .style(style::muted),
        Ok(request) => text(format!(
            "{} {}–{} · PDU {}",
            request.function().table(),
            request.start(),
            request.end(),
            modbust_core::function::format_pdu(&request.pdu())
        ))
        .size(12)
        .style(style::muted),
        Err(error) => text(error.to_string())
            .size(12)
            .style(iced::widget::text::danger),
    };

    container(
        column![
            heading(app),
            responsive(move |size| controls(app, size.width)).height(Shrink),
            summary,
        ]
        .spacing(12),
    )
    .padding([8, 16])
    .width(Fill)
    .style(style::card)
}

/// The function, its parameters and the button to send it. The function is
/// listed without its address range when `width` is too small for it.
fn controls(app: &App, width: f32) -> Element<'_, Message> {
    let form = &app.request;
    let request = app.request();
    let writes = form.function.is_write();
    // A single write has one value and a fixed size; a block write sizes the
    // block like a read does and takes its values in the output display.
    let block = matches!(
        form.function,
        FunctionCode::WriteMultipleCoils | FunctionCode::WriteMultipleRegisters
    );
    // Function 0x17 does both: it reads like a read and writes like a block write.
    let read_write = form.function == FunctionCode::ReadWriteMultipleRegisters;

    // Sending connects first when needed, so a usable endpoint is enough.
    let reachable = match app.link {
        Link::Disconnected => app.form.connection().is_ok(),
        Link::Connecting { .. } | Link::Connected { .. } => true,
    };

    let choice = |function| FunctionChoice {
        function,
        range: width >= ADDRESS_RANGE_WIDTH,
    };
    let function = field(
        "Function",
        pick_list(
            FunctionCode::ALL
                .iter()
                .copied()
                .map(choice)
                .collect::<Vec<_>>(),
            Some(choice(form.function)),
            |choice| Message::FunctionSelected(choice.function),
        )
        .width(Fill)
        .padding([7, 10])
        .text_size(14),
    );

    let polling = app.polling.is_some();
    // While polling, reads are driven by the timer only.
    let submit = (reachable && request.is_ok() && !polling).then_some(Message::Send);

    // Enter in a field reads, but never writes: that needs the button.
    let on_submit = submit.clone().filter(|_| !writes);
    let address = field(
        if read_write {
            "Read address"
        } else if writes && !block {
            "Address"
        } else {
            "Start address"
        },
        input(
            "0",
            &form.address,
            Some(Message::AddressChanged),
            form.address().is_ok(),
        )
        .on_submit_maybe(on_submit.clone()),
    );

    // Poll reads would flicker the label, and a changing label moves the
    // controls next to the button, so only manual requests show progress and
    // the button has a fixed width either way.
    let label = match (app.in_flight && !polling, writes) {
        (true, true) if read_write => "Sending…",
        (false, true) if read_write => "Write/Read",
        (true, true) => "Writing…",
        (true, false) => "Reading…",
        (false, true) => "Write",
        (false, false) => "Read",
    };
    let send = button(text(label).size(14).width(Fill).align_x(Center))
        .width(SEND_BUTTON_WIDTH)
        .padding([7, 0])
        .style(button::primary)
        .on_press_maybe(submit.filter(|_| !app.in_flight));

    let quantity = || {
        field(
            if read_write {
                "Read quantity"
            } else {
                "Quantity"
            },
            input(
                "16",
                &form.quantity,
                Some(Message::QuantityChanged),
                form.quantity().is_ok(),
            )
            .on_submit_maybe(on_submit.clone()),
        )
    };

    let (function_share, mut fields) = if read_write {
        let write_address = field(
            "Write address",
            input(
                "0",
                &form.write_address,
                Some(Message::WriteAddressChanged),
                form.write_address().is_ok(),
            ),
        );
        let write_quantity = field(
            "Write quantity",
            input(
                "1",
                &form.write_quantity,
                Some(Message::WriteQuantityChanged),
                form.write_quantity().is_ok(),
            ),
        );
        (
            7,
            vec![
                container(address).width(FillPortion(2)).into(),
                container(quantity()).width(FillPortion(2)).into(),
                container(write_address).width(FillPortion(2)).into(),
                container(write_quantity).width(FillPortion(2)).into(),
                send.into(),
            ],
        )
    } else if block {
        (
            6,
            vec![
                container(address).width(FillPortion(2)).into(),
                container(quantity()).width(FillPortion(2)).into(),
                send.into(),
            ],
        )
    } else if writes {
        (
            6,
            vec![
                container(address).width(FillPortion(2)).into(),
                container(write_value(app)).width(FillPortion(2)).into(),
                send.into(),
            ],
        )
    } else {
        let poll_interval = field(
            "Poll interval (ms)",
            input(
                "1000",
                &form.poll_interval_ms,
                Some(Message::PollIntervalChanged),
                form.poll_interval().is_ok(),
            )
            .on_submit(Message::PollIntervalSubmitted),
        );
        let poll_toggle = toggler(polling)
            .label("Poll")
            .text_size(14)
            .on_toggle_maybe(
                (reachable && request.is_ok() && form.poll_interval().is_ok())
                    .then_some(Message::TogglePolling),
            );
        (
            6,
            vec![
                container(address).width(FillPortion(2)).into(),
                container(quantity()).width(FillPortion(2)).into(),
                send.into(),
                container(poll_toggle).padding([7, 8]).into(),
                container(poll_interval).width(FillPortion(3)).into(),
            ],
        )
    };

    fields.insert(
        0,
        container(function)
            .width(FillPortion(function_share))
            .into(),
    );
    row(fields).spacing(12).align_y(Bottom).into()
}

/// Title, the template the request came from, and the controls to save it.
fn heading(app: &App) -> Element<'_, Message> {
    let selected = app.selected_template();
    let modified = app.is_modified();

    let mut heading = row![
        text("Request").size(15).font(style::BOLD),
        beside_title(15.0, app.request_name(), 14.0).style(style::muted),
    ]
    .spacing(12)
    .align_y(Center)
    .height(34);
    if modified {
        heading =
            heading.push(beside_title(15.0, "Modified", 12.0).style(iced::widget::text::warning));
    }
    heading = heading.push(space::horizontal());

    // Templates belong to a saved device and hold only valid parameters.
    let can_save = app.selected.is_some() && app.template_draft("").is_ok();
    match &app.template_name {
        Some(typed) => {
            let submit =
                (can_save && !typed.trim().is_empty()).then_some(Message::TemplateNameSubmitted);
            heading
                .push(
                    input(
                        "Request name",
                        typed,
                        Some(Message::TemplateNameChanged),
                        true,
                    )
                    .id(TEMPLATE_NAME_INPUT)
                    .on_submit_maybe(submit.clone())
                    .padding([5, 10])
                    .width(220),
                )
                .push(icon_button("save-template", Icon::Save, "Save", submit))
                .push(
                    button(text("Cancel").size(14))
                        .padding([5, 14])
                        .style(button::text)
                        .on_press(Message::TemplateNameDismissed),
                )
        }
        None => heading
            .push(icon_button(
                "new-request",
                Icon::New,
                "New request",
                Some(Message::NewRequest),
            ))
            .push(icon_button(
                "revert-request",
                Icon::Revert,
                "Revert changes",
                app.can_revert().then_some(Message::RevertRequest),
            ))
            .push(icon_button(
                "save-template",
                Icon::Save,
                "Save",
                (can_save && (selected.is_none() || modified)).then_some(Message::SaveTemplate),
            ))
            .push(icon_button(
                "save-template-as",
                Icon::SaveAs,
                "Save as",
                can_save.then_some(Message::SaveTemplateAs),
            )),
    }
    .into()
}

/// What a write sets: ON or OFF for a coil, a number for a register.
fn write_value(app: &App) -> Element<'_, Message> {
    let form = &app.request;
    match form.function {
        FunctionCode::WriteSingleRegister => field(
            "Value",
            input(
                "0",
                &form.register_value,
                Some(Message::RegisterValueChanged),
                form.register_value().is_ok(),
            ),
        ),
        _ => field("Value", coil_state(form.coil_value)),
    }
}

/// Two side by side buttons. The chosen state is filled (green for ON, like the
/// ON cells of the grid); the other one stays flat.
fn coil_state(on: bool) -> Element<'static, Message> {
    let choice = |label: &'static str, state: bool| {
        let chosen = on == state;
        button(text(label).size(14).width(Fill).align_x(Center))
            .width(Fill)
            .padding([7, 0])
            .style(match (chosen, state) {
                (true, true) => button::success,
                (true, false) => button::secondary,
                (false, _) => button::text,
            })
            .on_press(Message::CoilValueSelected(state))
    };
    row![choice("OFF", false), choice("ON", true)]
        .spacing(4)
        .into()
}
