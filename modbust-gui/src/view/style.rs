//! Theme-derived styles shared by the view modules.

use crate::forms::RegisterFormat;
use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector, border, font};

pub const RADIUS: f32 = 10.0;
pub const SIDEBAR_WIDTH: f32 = 250.0;
pub const CELL_WIDTH: f32 = 54.0;
const REGISTER_CELL_WIDTH: f32 = 72.0;
const BINARY_CELL_WIDTH: f32 = 150.0;
pub const CELL_HEIGHT: f32 = 34.0;

/// Cell width for a register value, wide enough for the longest text of `format`.
pub fn register_cell_width(format: RegisterFormat) -> f32 {
    match format {
        RegisterFormat::Binary => BINARY_CELL_WIDTH,
        // A float spans two cells of this width, so this is what one register gets.
        RegisterFormat::Unsigned
        | RegisterFormat::Signed
        | RegisterFormat::Hex
        | RegisterFormat::Float(_) => REGISTER_CELL_WIDTH,
    }
}

pub const BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..Font::DEFAULT
};

pub fn sidebar(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(palette.background.weakest.color.into()),
        text_color: Some(palette.background.weakest.text),
        border: Border {
            color: palette.background.weak.color,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

/// A floating menu: lifted off the page, with a firmer edge than a card.
pub fn menu(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(palette.background.base.color.into()),
        text_color: Some(palette.background.base.text),
        border: Border {
            color: palette.background.strong.color,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow {
            color: Color::BLACK.scale_alpha(0.3),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        },
        ..container::Style::default()
    }
}

pub fn card(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(palette.background.weakest.color.into()),
        text_color: Some(palette.background.weakest.text),
        border: Border {
            color: palette.background.weak.color,
            width: 1.0,
            radius: RADIUS.into(),
        },
        shadow: Shadow {
            color: Color::BLACK.scale_alpha(0.12),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        },
        ..container::Style::default()
    }
}

pub fn muted(theme: &Theme) -> iced::widget::text::Style {
    let palette = theme.extended_palette();
    iced::widget::text::Style {
        color: Some(palette.background.base.text.scale_alpha(0.6)),
    }
}

pub fn device_item(theme: &Theme, status: button::Status, selected: bool) -> button::Style {
    let palette = theme.extended_palette();
    let (background, text_color) = if selected {
        (
            Some(Background::Color(palette.primary.weak.color)),
            palette.primary.weak.text,
        )
    } else {
        match status {
            button::Status::Hovered | button::Status::Pressed => (
                Some(Background::Color(palette.background.weak.color)),
                palette.background.weak.text,
            ),
            _ => (None, palette.background.weakest.text),
        }
    };
    button::Style {
        background,
        text_color,
        border: border::rounded(8),
        ..button::Style::default()
    }
}

/// A text input that turns red when its content does not parse.
pub fn input(theme: &Theme, status: text_input::Status, valid: bool) -> text_input::Style {
    let mut style = text_input::default(theme, status);
    style.border.radius = 6.0.into();
    if !valid {
        style.border.color = theme.extended_palette().danger.base.color;
        style.border.width = 1.5;
    }
    style
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Primary,
    Success,
    Warning,
    Danger,
}

pub fn pill(theme: &Theme, tone: Tone) -> container::Style {
    let palette = theme.extended_palette();
    let pair = match tone {
        Tone::Neutral => palette.background.weak,
        Tone::Primary => palette.primary.weak,
        Tone::Success => palette.success.weak,
        Tone::Warning => palette.warning.weak,
        Tone::Danger => palette.danger.weak,
    };
    container::Style {
        background: Some(pair.color.into()),
        text_color: Some(pair.text),
        border: border::rounded(999),
        ..container::Style::default()
    }
}

pub fn banner(theme: &Theme, error: bool) -> container::Style {
    let palette = theme.extended_palette();
    let pair = if error {
        palette.danger.weak
    } else {
        palette.primary.weak
    };
    container::Style {
        background: Some(pair.color.into()),
        text_color: Some(pair.text),
        border: border::rounded(8),
        ..container::Style::default()
    }
}

pub fn coil(theme: &Theme, on: bool, changed: bool) -> container::Style {
    let palette = theme.extended_palette();
    let pair = if on {
        palette.success.base
    } else {
        palette.background.weak
    };
    cell(pair, changed, theme)
}

/// A register value cell; registers have no on/off state to colour.
pub fn register(theme: &Theme, changed: bool) -> container::Style {
    cell(theme.extended_palette().background.weak, changed, theme)
}

fn cell(pair: iced::theme::palette::Pair, changed: bool, theme: &Theme) -> container::Style {
    let border = if changed {
        Border {
            color: theme.extended_palette().warning.base.color,
            width: 2.0,
            radius: 8.0.into(),
        }
    } else {
        border::rounded(8)
    };
    container::Style {
        background: Some(pair.color.into()),
        text_color: Some(pair.text),
        border,
        ..container::Style::default()
    }
}

pub fn log_dot(theme: &Theme, tone: Tone) -> container::Style {
    let palette = theme.extended_palette();
    let color = match tone {
        Tone::Success => palette.success.base.color,
        Tone::Danger => palette.danger.base.color,
        Tone::Warning => palette.warning.base.color,
        Tone::Primary => palette.primary.base.color,
        Tone::Neutral => palette.background.strong.color,
    };
    container::Style {
        background: Some(color.into()),
        border: border::rounded(999),
        ..container::Style::default()
    }
}
