//! Desktop frontend of modbust.
//!
//! - `app`: state and message handling (controller)
//! - `view`: rendering (display layer)
//! - `forms`, `log`: UI models that are independent of iced
//! - `preferences`: choices remembered between launches

mod app;
#[cfg(target_os = "linux")]
mod desktop;
mod formats;
mod forms;
mod log;
mod preferences;
mod view;

#[cfg(test)]
mod tests;

use iced::{Size, window};
use tracing_subscriber::EnvFilter;

/// The window and taskbar icon, a 512 px square PNG made from `assets/icon.svg`.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// Decodes the bundled icon into the RGBA pixels iced expects.
fn app_icon() -> Option<window::Icon> {
    let image = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (width, height) = image.dimensions();
    window::icon::from_rgba(image.into_raw(), width, height).ok()
}

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    #[cfg(target_os = "linux")]
    if let Err(error) = desktop::install(ICON_PNG) {
        tracing::warn!(%error, "could not install the desktop entry");
    }

    iced::application(app::App::boot, app::App::update, view::view)
        .title(app::App::title)
        .theme(app::App::theme)
        .subscription(app::App::subscription)
        .window(window::Settings {
            size: Size::new(1360.0, 860.0),
            min_size: Some(Size::new(1080.0, 680.0)),
            icon: app_icon(),
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: desktop::APP_ID.into(),
                ..Default::default()
            },
            ..window::Settings::default()
        })
        .antialiasing(true)
        .run()
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    #[test]
    fn the_bundled_icon_decodes() {
        assert!(app_icon().is_some());
    }
}
