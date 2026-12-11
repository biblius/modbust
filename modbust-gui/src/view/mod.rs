//! Display layer. Pure functions from [`App`] state to widgets.

mod connection;
pub mod format;
mod log;
mod popup;
mod request;
mod results;
mod sidebar;
mod style;

use iced::widget::{button, column, container, pick_list, row, space, text, text_input};
use iced::{Center, Element, Fill, Theme};

use crate::app::{App, BannerKind, Link, Message};
use style::Tone;

pub fn view(app: &App) -> Element<'_, Message> {
    // Top to bottom in the order of the workflow: where, what, result, history.
    let mut main = column![header(app)].spacing(12).padding([16, 20]);
    if let Some(banner) = &app.banner {
        main = main.push(banner_view(banner.kind, &banner.text));
    }
    main = main
        .push(connection::view(app))
        .push(request::view(app))
        .push(results::view(app).height(if app.log_open {
            iced::Length::FillPortion(log::RESULTS_SHARE)
        } else {
            Fill
        }))
        .push(log::view(app));

    row![sidebar::view(app), main].into()
}

fn header(app: &App) -> Element<'_, Message> {
    let title = match app.selected_device() {
        Some(device) => device.name.as_str(),
        None if app.form.name.trim().is_empty() => "Unsaved connection",
        None => app.form.name.trim(),
    };

    let mut status = row![].spacing(8);
    if let Some(interval) = app.polling {
        status = status.push(pill(
            format!("Polling every {} ms", interval.as_millis()),
            Tone::Primary,
        ));
    }

    row![
        text(title).size(22).font(style::BOLD),
        status,
        space::horizontal(),
        text("Theme").size(12).style(style::muted),
        pick_list(Theme::ALL, Some(&app.theme), Message::ThemeSelected)
            .text_size(13)
            .padding([6, 10]),
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

fn link_pill(link: &Link) -> Element<'_, Message> {
    match link {
        Link::Disconnected => pill("Disconnected".to_owned(), Tone::Neutral),
        Link::Connecting { .. } => pill("Connecting…".to_owned(), Tone::Warning),
        Link::Connected { .. } => pill("Connected".to_owned(), Tone::Success),
    }
}

fn pill<'a>(label: String, tone: Tone) -> Element<'a, Message> {
    container(text(label).size(12).font(style::BOLD))
        .padding([4, 12])
        .style(move |theme| style::pill(theme, tone))
        .into()
}

fn banner_view(kind: BannerKind, message: &str) -> Element<'_, Message> {
    let error = kind == BannerKind::Error;
    container(
        row![
            text(message).size(14).width(Fill),
            button(text("Dismiss").size(12))
                .style(button::text)
                .on_press(Message::DismissBanner),
        ]
        .align_y(Center)
        .spacing(12),
    )
    .padding([8, 14])
    .width(Fill)
    .style(move |theme| style::banner(theme, error))
    .into()
}

/// Rounded panel with a title row and optional trailing controls.
fn card<'a>(
    title: &'a str,
    trailing: Option<Element<'a, Message>>,
    body: impl Into<Element<'a, Message>>,
) -> container::Container<'a, Message> {
    let mut heading = row![text(title).size(15).font(style::BOLD)]
        .align_y(Center)
        .spacing(8)
        .height(30);
    if let Some(trailing) = trailing {
        heading = heading.push(space::horizontal()).push(trailing);
    }
    container(column![heading, body.into()].spacing(12))
        .padding(16)
        .width(Fill)
        .style(style::card)
}

/// Panel whose body can be folded away. The heading row stays visible and
/// carries a one-line summary and the controls that matter while folded.
///
/// With `share` the open panel stretches over its portion of the free space of
/// the column it is in, and its body gets all of it. Otherwise it is as tall as
/// the body.
fn collapsible<'a>(
    title: &'a str,
    summary: Option<Element<'a, Message>>,
    trailing: Option<Element<'a, Message>>,
    open: bool,
    toggle: Message,
    share: Option<u16>,
    body: impl FnOnce() -> Element<'a, Message>,
) -> container::Container<'a, Message> {
    let handle = button(
        row![
            text(title).size(15).font(style::BOLD),
            // Centering boxes puts the smaller text's baseline above the
            // title's, so nudge it down to sit on the same line.
            container(
                text(if open { "Hide" } else { "Show" })
                    .size(11)
                    .style(style::muted)
            )
            .padding(iced::Padding::ZERO.top(2)),
        ]
        .spacing(10)
        .align_y(Center),
    )
    .padding([4, 0])
    .style(button::text)
    .on_press(toggle);

    let mut heading = row![handle].spacing(12).align_y(Center).height(34);
    heading = heading.push(match summary {
        Some(summary) => summary,
        None => space::horizontal().into(),
    });
    if let Some(trailing) = trailing {
        heading = heading.push(trailing);
    }

    let mut content = column![heading].spacing(12);
    let mut height = iced::Length::Shrink;
    if open {
        content = content.push(body());
        if let Some(portion) = share {
            content = content.height(Fill);
            height = iced::Length::FillPortion(portion);
        }
    }
    container(content)
        .padding([8, 16])
        .width(Fill)
        .height(height)
        .style(style::card)
}

/// Label above a control.
fn field<'a>(label: &'a str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![text(label).size(12).style(style::muted), control.into()]
        .spacing(4)
        .width(Fill)
        .into()
}

/// Text input that is highlighted when invalid; `on_input: None` renders it read-only.
fn input<'a>(
    placeholder: &'a str,
    value: &'a str,
    on_input: Option<fn(String) -> Message>,
    valid: bool,
) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, value)
        .on_input_maybe(on_input)
        .padding([7, 10])
        .size(14)
        .style(move |theme, status| style::input(theme, status, valid))
}
