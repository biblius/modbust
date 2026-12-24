//! Buttons that show an icon instead of a label. A tooltip says what they do.

use iced::widget::{button, container, svg, text, tooltip};
use iced::{Element, Theme};

use super::style;
use crate::app::Message;

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    /// A plus.
    New,
    /// A counter clockwise arrow.
    Revert,
    /// A memory card.
    Save,
    /// A memory card and a plus.
    SaveAs,
}

const HEIGHT: f32 = 18.0;

impl Icon {
    /// The drawing and its width at [`HEIGHT`].
    fn svg(self) -> (&'static [u8], f32) {
        match self {
            Self::New => (
                br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14"/><path d="M5 12h14"/></svg>"##,
                HEIGHT,
            ),
            Self::Revert => (
                br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.7 2.7L3 8"/><path d="M3 3v5h5"/></svg>"##,
                HEIGHT,
            ),
            Self::Save => (
                br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3h11l5 5v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M7 3v5h8V3"/><path d="M7 21v-7h10v7"/></svg>"##,
                HEIGHT,
            ),
            Self::SaveAs => (
                br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3h11l5 5v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M7 3v5h8V3"/><path d="M7 21v-7h10v7"/><path d="M29 7v10"/><path d="M24 12h10"/></svg>"##,
                HEIGHT * 1.5,
            ),
        }
    }
}

/// An icon button, disabled without a `message`. `id` identifies it, as there is
/// no label to do so.
pub fn icon_button<'a>(
    id: &'static str,
    icon: Icon,
    hint: &'a str,
    message: Option<Message>,
) -> Element<'a, Message> {
    let (drawing, width) = icon.svg();
    // The drawing does not inherit the text colour of the button, nor does it
    // fade with a disabled one by itself. Alpha in the colour would be ignored.
    let opacity: f32 = if message.is_some() { 1.0 } else { 0.4 };
    let image = svg(svg::Handle::from_memory(drawing))
        .width(width)
        .height(HEIGHT)
        .opacity(opacity)
        .style(|theme: &Theme, _| svg::Style {
            color: Some(theme.extended_palette().secondary.base.text),
        });
    let button = button(image)
        .padding([6, 10])
        .style(button::secondary)
        .on_press_maybe(message);

    tooltip(
        container(button).id(id),
        container(text(hint).size(12))
            .padding([4, 8])
            .style(style::menu),
        tooltip::Position::Bottom,
    )
    .gap(4)
    .into()
}
