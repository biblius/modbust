use iced::widget::{button, container, pick_list, row, text, toggler};
use iced::{Bottom, Center, Element, Fill, FillPortion};
use modbust_core::function::{FunctionCode, Request};

use super::{card, field, input, style};
use crate::app::{App, Link, Message};

/// Wide enough for the longest label ("Reading…") so the row never reflows.
const SEND_BUTTON_WIDTH: f32 = 100.0;

pub fn view(app: &App) -> container::Container<'_, Message> {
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

    let function = field(
        "Function",
        pick_list(
            FunctionCode::ALL,
            Some(form.function),
            Message::FunctionSelected,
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

    let controls = if read_write {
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
        row![
            container(function).width(FillPortion(7)),
            container(address).width(FillPortion(2)),
            container(quantity()).width(FillPortion(2)),
            container(write_address).width(FillPortion(2)),
            container(write_quantity).width(FillPortion(2)),
            send,
        ]
    } else if block {
        row![
            container(function).width(FillPortion(6)),
            container(address).width(FillPortion(2)),
            container(quantity()).width(FillPortion(2)),
            send,
        ]
    } else if writes {
        row![
            container(function).width(FillPortion(6)),
            container(address).width(FillPortion(2)),
            container(write_value(app)).width(FillPortion(2)),
            send,
        ]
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
        row![
            container(function).width(FillPortion(6)),
            container(address).width(FillPortion(2)),
            container(quantity()).width(FillPortion(2)),
            send,
            container(poll_toggle).padding([7, 8]),
            container(poll_interval).width(FillPortion(2)),
        ]
    }
    .spacing(12)
    .align_y(Bottom);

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

    card("Request", Some(summary.into()), controls)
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
