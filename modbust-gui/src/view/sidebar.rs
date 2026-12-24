use iced::widget::{
    Column, button, column, container, pick_list, row, rule, scrollable, space, text,
};
use iced::{Center, Element, Fill, Theme};
use modbust_core::device::Device;

use super::{style, templates};
use crate::app::{App, Message, Storage};

pub fn view(app: &App) -> Element<'_, Message> {
    let can_add = matches!(app.storage, Storage::Ready(_));
    let heading = row![
        text("DEVICES")
            .size(11)
            .font(style::BOLD)
            .style(style::muted),
        space::horizontal(),
        button(text("+ New").size(12))
            .padding([4, 10])
            .style(button::secondary)
            .on_press_maybe(can_add.then_some(Message::NewDevice)),
    ]
    .align_y(Center);

    let list: Element<'_, Message> = match &app.storage {
        Storage::Loading => text("Loading…").size(13).style(style::muted).into(),
        Storage::Unavailable(reason) => text(format!("Storage unavailable: {reason}"))
            .size(12)
            .style(iced::widget::text::danger)
            .into(),
        Storage::Ready(_) => {
            let mut items = Column::new().spacing(4);
            if app.selected.is_none() {
                items = items.push(unsaved_item(app));
            }
            for device in &app.devices {
                items = items.push(device_item(device, app.selected == Some(device.id)));
            }
            if app.devices.is_empty() {
                items = items.push(
                    text("No saved devices yet. Fill in the connection form and press Save.")
                        .size(12)
                        .style(style::muted),
                );
            }
            scrollable(items).height(Fill).into()
        }
    };

    // Devices on top, the templates of the selected one below, half the height each,
    // and the theme at the very bottom.
    let devices = column![heading, list].spacing(18).height(Fill);
    container(
        column![
            devices,
            rule::horizontal(1),
            templates::view(app),
            rule::horizontal(1),
            theme_picker(app),
        ]
        .spacing(18),
    )
    .padding(18)
    .width(style::SIDEBAR_WIDTH)
    .height(Fill)
    .style(style::sidebar)
    .into()
}

fn theme_picker(app: &App) -> Element<'_, Message> {
    row![
        text("Theme").size(12).style(style::muted),
        pick_list(Theme::ALL, Some(&app.theme), Message::ThemeSelected)
            .text_size(13)
            .padding([6, 10])
            .width(Fill),
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

fn device_item(device: &Device, selected: bool) -> Element<'_, Message> {
    let subtitle = format!("{} · unit {}", device.connection.endpoint(), device.unit_id);
    button(
        column![
            text(&device.name).size(14).font(style::BOLD),
            text(subtitle).size(11),
        ]
        .spacing(2),
    )
    .width(Fill)
    .padding([8, 12])
    .style(move |theme, status| style::device_item(theme, status, selected))
    .on_press(Message::SelectDevice(device.id))
    .into()
}

fn unsaved_item(app: &App) -> Element<'_, Message> {
    let name = app.form.name.trim();
    let title = if name.is_empty() { "New device" } else { name };
    button(
        column![
            text(title.to_owned()).size(14).font(style::BOLD),
            text("not saved").size(11),
        ]
        .spacing(2),
    )
    .width(Fill)
    .padding([8, 12])
    .style(|theme, status| style::device_item(theme, status, true))
    .into()
}
