use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, row, space, text};
use iced::{Center, Element, Fill, FillPortion};

use super::{beside_title, collapsible, field, input, link_pill, pill, style};
use crate::app::{App, Link, Message, Storage};
use style::Tone;

pub fn view(app: &App) -> container::Container<'_, Message> {
    let form = &app.form;

    // What stays visible when the panel is folded: which slave, and the link.
    let name = match app.selected_device() {
        Some(device) => device.name.as_str(),
        None if form.name.trim().is_empty() => "Unsaved connection",
        None => form.name.trim(),
    };
    let mut summary = row![
        container(
            beside_title(
                15.0,
                format!(
                    "{name} · {}:{} · unit {}",
                    form.host.trim(),
                    form.port.trim(),
                    form.unit_id.trim()
                ),
                13.0,
            )
            .wrapping(Wrapping::None)
            .style(style::muted),
        )
        .width(Fill)
        .clip(true),
    ]
    .spacing(12)
    .align_y(Center);
    if let Some(interval) = app.polling {
        summary = summary.push(pill(
            format!("Polling every {} ms", interval.as_millis()),
            Tone::Primary,
        ));
    }
    summary = summary.push(link_pill(&app.link)).push(link_button(app));

    collapsible(
        "Connection",
        Some(summary.width(Fill).into()),
        None,
        app.connection_open,
        Message::ToggleConnection,
        None,
        || body(app),
    )
}

fn link_button(app: &App) -> Element<'_, Message> {
    let button = match &app.link {
        Link::Disconnected => button(text("Connect").size(14))
            .style(button::primary)
            .on_press_maybe(app.form.connection().is_ok().then_some(Message::Connect)),
        Link::Connecting { .. } => button(text("Cancel").size(14))
            .style(button::secondary)
            .on_press(Message::Disconnect),
        Link::Connected { .. } => button(text("Disconnect").size(14))
            .style(button::secondary)
            .on_press(Message::Disconnect),
    };
    button.padding([6, 16]).into()
}

fn body(app: &App) -> Element<'_, Message> {
    let form = &app.form;
    // Endpoint and timeout are fixed for the lifetime of a connection; the unit
    // id is sent with every request and stays editable.
    let editable = matches!(app.link, Link::Disconnected);
    let when_editable = |message: fn(String) -> Message| editable.then_some(message);

    let fields = row![
        container(field(
            "Device name",
            input(
                "e.g. Boiler PLC",
                &form.name,
                Some(Message::NameChanged),
                true,
            ),
        ))
        .width(FillPortion(5)),
        container(field(
            "Host",
            input(
                "192.168.0.10",
                &form.host,
                when_editable(Message::HostChanged),
                form.host().is_ok(),
            ),
        ))
        .width(FillPortion(4)),
        container(field(
            "Port",
            input(
                "502",
                &form.port,
                when_editable(Message::PortChanged),
                form.port().is_ok(),
            ),
        ))
        .width(FillPortion(2)),
        container(field(
            "Unit id",
            input(
                "1",
                &form.unit_id,
                Some(Message::UnitIdChanged),
                form.unit_id().is_ok(),
            ),
        ))
        .width(FillPortion(2)),
        container(field(
            "Timeout (ms)",
            input(
                "1000",
                &form.timeout_ms,
                when_editable(Message::TimeoutChanged),
                form.timeout().is_ok(),
            ),
        ))
        .width(FillPortion(3)),
    ]
    .spacing(12);

    let storage_ready = matches!(app.storage, Storage::Ready(_));
    let dirty = app.has_unsaved_changes();
    let delete_enabled = storage_ready && app.selected.is_some();

    let save = button(text("Save").size(14))
        .padding([6, 16])
        .style(button::secondary)
        .on_press_maybe(
            (storage_ready && dirty && form.draft().is_ok()).then_some(Message::SaveDevice),
        );

    let mut actions = row![save].spacing(8).align_y(Center);
    if app.confirm_delete {
        actions = actions
            .push(
                button(text("Cancel").size(14))
                    .padding([6, 14])
                    .style(button::text)
                    .on_press(Message::CancelDelete),
            )
            .push(
                button(text("Confirm delete").size(14))
                    .padding([6, 14])
                    .style(button::danger)
                    .on_press_maybe(delete_enabled.then_some(Message::DeleteDevice)),
            );
    } else {
        actions = actions.push(
            button(text("Delete").size(14))
                .padding([6, 14])
                .style(button::text)
                .on_press_maybe(delete_enabled.then_some(Message::DeleteDevice)),
        );
    }
    actions = actions.push(space::horizontal());
    if dirty {
        actions = actions.push(
            text("Unsaved changes")
                .size(12)
                .style(iced::widget::text::warning),
        );
    }

    column![fields, actions].spacing(12).padding([0, 0]).into()
}
