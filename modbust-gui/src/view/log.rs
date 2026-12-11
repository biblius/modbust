use iced::widget::{Column, button, center, column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill, Font};

use super::collapsible;
use super::style::{self, Tone};
use crate::app::{App, Message};
use crate::log::{LogEntry, LogKind};

/// Share of the free height the open log gets, against [`RESULTS_SHARE`] for
/// the output display: the entries are what one watches during a session.
pub const LOG_SHARE: u16 = 2;
pub const RESULTS_SHARE: u16 = 3;

pub fn view(app: &App) -> container::Container<'_, Message> {
    let log = &app.log;

    let counters = row![
        text(format!("{} ok", log.successes()))
            .size(12)
            .style(iced::widget::text::success),
        text(format!("{} failed", log.failures()))
            .size(12)
            .style(if log.failures() > 0 {
                iced::widget::text::danger
            } else {
                style::muted
            }),
    ]
    .spacing(12)
    .align_y(Center);
    let clear = button(text("Clear").size(12))
        .padding([4, 10])
        .style(button::secondary)
        .on_press_maybe((!log.is_empty()).then_some(Message::ClearLog));
    let mut trailing = row![counters].spacing(16).align_y(Center);
    if app.log_open {
        trailing = trailing.push(clear);
    }

    let body: Element<'_, Message> = if log.is_empty() {
        center(
            text("Requests, responses and connection events appear here.")
                .size(13)
                .style(style::muted),
        )
        .into()
    } else {
        scrollable(Column::with_children(log.entries().map(entry)).spacing(6))
            .width(Fill)
            .height(Fill)
            .into()
    };

    let open = app.log_open;
    collapsible(
        "Transaction log",
        Some(space::horizontal().into()),
        Some(trailing.into()),
        open,
        Message::ToggleLog,
        Some(LOG_SHARE),
        || container(body).height(Fill).into(),
    )
}

fn entry(entry: &LogEntry) -> Element<'_, Message> {
    let tone = match entry.kind {
        LogKind::Event => Tone::Primary,
        LogKind::Success => Tone::Success,
        LogKind::Failure => Tone::Danger,
    };
    let dot = container(text(""))
        .width(8)
        .height(8)
        .style(move |theme| style::log_dot(theme, tone));

    let mut lines = column![text(&entry.summary).size(13)].spacing(2);
    if let Some(detail) = &entry.detail {
        lines = lines.push(
            text(detail)
                .size(11)
                .font(Font::MONOSPACE)
                .style(style::muted),
        );
    }

    row![
        text(entry.at.format("%H:%M:%S%.3f").to_string())
            .size(12)
            .font(Font::MONOSPACE)
            .style(style::muted),
        container(dot).padding([5, 0]),
        lines.width(Fill),
    ]
    .spacing(10)
    .into()
}
