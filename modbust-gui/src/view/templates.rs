use iced::widget::{Column, button, column, scrollable, text};
use iced::{Element, Fill};
use modbust_core::template::RequestTemplate;

use super::{input, style};
use crate::app::{App, Message, REQUEST_FILTER_INPUT};
use crate::forms::RegisterFormat;

/// The request templates of the selected device, the lower half of the sidebar.
pub fn view(app: &App) -> Element<'_, Message> {
    let heading = text("REQUESTS")
        .size(11)
        .font(style::BOLD)
        .style(style::muted);
    let filter = input(
        "Filter by name",
        &app.request_filter,
        Some(Message::RequestFilterChanged),
        true,
    )
    .id(REQUEST_FILTER_INPUT)
    .size(13)
    .padding([5, 10]);
    column![heading, filter, list(app)]
        .spacing(10)
        .height(Fill)
        .into()
}

/// The templates of the selected device, below an entry for a new request.
fn list(app: &App) -> Element<'_, Message> {
    let mut items = Column::new().spacing(4).push(template_item(
        "New request",
        column![text("not saved").size(11)],
        app.template.is_none(),
        Message::NewRequest,
    ));
    let mut matches = app.filtered_templates().peekable();
    let none_match = !app.templates.is_empty() && matches.peek().is_none();
    for template in matches {
        items = items.push(template_item(
            &template.name,
            column![
                text(template.function.name()).size(11),
                text(describe(template)).size(11),
            ],
            app.template == Some(template.id),
            Message::SelectTemplate(template.id),
        ));
    }
    if app.templates.is_empty() {
        let hint = if app.selected.is_some() {
            "No saved requests for this device yet."
        } else {
            "Saved requests belong to a device. Save the device first to add some."
        };
        items = items.push(text(hint).size(12).style(style::muted));
    }
    if none_match {
        items = items.push(
            text("No saved request has a name like that.")
                .size(12)
                .style(style::muted),
        );
    }
    scrollable(items).height(Fill).into()
}

fn template_item<'a>(
    name: &'a str,
    details: Column<'a, Message>,
    selected: bool,
    message: Message,
) -> Element<'a, Message> {
    button(column![text(name).size(14).font(style::BOLD), details].spacing(2))
        .width(Fill)
        .padding([8, 12])
        .style(move |theme, status| style::device_item(theme, status, selected))
        .on_press(message)
        .into()
}

/// The addresses, and the format of registers: `0–9 · Hexadecimal`
fn describe(template: &RequestTemplate) -> String {
    let start = template.address;
    let mut details = match template.quantity {
        0 | 1 => start.to_string(),
        quantity => format!("{start}–{}", u32::from(start) + u32::from(quantity) - 1),
    };
    // Coils and discrete inputs are ON or OFF whatever the format.
    if template.function.table().ends_with("registers") {
        let format = RegisterFormat::from_id(&template.format).unwrap_or_default();
        details.push_str(&format!(" · {format}"));
    }
    details
}
