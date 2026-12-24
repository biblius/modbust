//! Display layer. Pure functions from [`App`] state to widgets.

mod connection;
pub mod format;
mod icons;
mod log;
mod popup;
mod request;
mod results;
mod sidebar;
mod style;
mod templates;

use std::convert::Infallible;

use iced::widget::{button, column, container, rich_text, row, space, span, text, text_input};
use iced::{Center, Element, Fill, Font, Padding};

use crate::app::{App, Link, Message};
use style::Tone;

pub fn view(app: &App) -> Element<'_, Message> {
    // Top to bottom in the order of the workflow: where, what, result, history.
    let mut main = column![].spacing(12).padding([16, 20]);
    if let Some(banner) = &app.banner {
        main = main.push(banner_view(banner));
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

fn banner_view(message: &str) -> Element<'_, Message> {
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
    .style(style::banner)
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
    let mut heading = row![fold_handle(title, open, toggle)]
        .spacing(12)
        .align_y(Center)
        .height(34);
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

/// The chevron and title that fold a part of a panel away and bring it back.
fn fold_handle<'a>(title: &'a str, open: bool, toggle: Message) -> Element<'a, Message> {
    button(
        row![chevron(open), text(title).size(15).font(style::BOLD)]
            .spacing(8)
            .align_y(Center),
    )
    .padding([4, 0])
    .style(button::text)
    .on_press(toggle)
    .into()
}

/// Smaller text that stands beside a bold title of `title_size`, on the same
/// baseline in whatever font the system has. It is laid out in a line as tall as
/// the title's, held open by a zero width space in the title's size and weight,
/// so centring the two puts both baselines at the same height.
fn beside_title<'a>(
    title_size: f32,
    label: impl text::IntoFragment<'a>,
    size: f32,
) -> text::Rich<'a, Infallible, Message> {
    rich_text([
        span("\u{200b}").size(title_size).font(style::BOLD),
        span(label).size(size),
    ])
    .on_link_click(iced::never)
}

/// Points right at a folded section and down at an open one. The glyphs are
/// the scrollbar arrows of the icon font that iced ships with.
fn chevron<'a>(open: bool) -> Element<'a, Message> {
    // The right arrow sits higher in the font than the down arrow, so it is moved
    // down further to end up in the middle of the title as well.
    let (glyph, nudge) = if open {
        ('\u{e803}', Padding::ZERO.bottom(1))
    } else {
        ('\u{e805}', Padding::ZERO.top(2).left(0.4))
    };
    container(
        text(glyph)
            .font(Font::with_name("Iced-Icons"))
            .size(12)
            .style(style::muted),
    )
    .padding(nudge)
    .center_x(14)
    .into()
}

/// Label above a control.
fn field<'a>(label: &'a str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![
        text(label)
            .size(12)
            .wrapping(text::Wrapping::None)
            .style(style::muted),
        control.into()
    ]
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
