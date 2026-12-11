//! Choices the app remembers between launches: the last selected function and
//! the register display format. They live in the settings table of the device
//! database, as short text values.
//!
//! Remembering is best effort. A value that is missing, unreadable or no longer
//! supported falls back to the default, and a failed save is only logged: losing
//! a preference must never get in the way of using the app.

use iced::Theme;
use modbust_core::device::DeviceId;
use modbust_core::function::FunctionCode;
use modbust_core::storage::DeviceStore;

use crate::forms::RegisterFormat;

const FUNCTION_KEY: &str = "request.function";
const REGISTER_FORMAT_KEY: &str = "display.register_format";
const THEME_KEY: &str = "appearance.theme";
const DEVICE_KEY: &str = "device.selected";

/// What was remembered. `None` means nothing usable is stored.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Preferences {
    pub function: Option<FunctionCode>,
    pub register_format: Option<RegisterFormat>,
    pub theme: Option<Theme>,
    /// The device that was open last. It may have been deleted since.
    pub device: Option<DeviceId>,
}

impl Preferences {
    pub async fn load(store: &DeviceStore) -> Self {
        Self {
            function: read(store, FUNCTION_KEY)
                .await
                .and_then(|raw| decode_function(&raw)),
            register_format: read(store, REGISTER_FORMAT_KEY)
                .await
                .and_then(|raw| RegisterFormat::from_id(&raw)),
            theme: read(store, THEME_KEY)
                .await
                .and_then(|raw| decode_theme(&raw)),
            device: read(store, DEVICE_KEY)
                .await
                .and_then(|raw| raw.trim().parse().ok().map(DeviceId)),
        }
    }
}

pub async fn save_function(store: DeviceStore, function: FunctionCode) {
    write(&store, FUNCTION_KEY, &encode_function(function)).await;
}

pub async fn save_register_format(store: DeviceStore, format: RegisterFormat) {
    write(&store, REGISTER_FORMAT_KEY, format.id()).await;
}

pub async fn save_device(store: DeviceStore, id: DeviceId) {
    write(&store, DEVICE_KEY, &id.0.to_string()).await;
}

pub async fn save_theme(store: DeviceStore, theme: Theme) {
    write(&store, THEME_KEY, &encode_theme(&theme)).await;
}

/// The theme's display name, as shown in the theme picker.
fn encode_theme(theme: &Theme) -> String {
    theme.to_string()
}

/// Looks the name up among the built-in themes. A custom theme is not stored,
/// because nothing could bring it back.
fn decode_theme(raw: &str) -> Option<Theme> {
    let name = raw.trim();
    Theme::ALL
        .iter()
        .find(|theme| theme.to_string() == name)
        .cloned()
}

/// The function code, which is also what is on the wire.
fn encode_function(function: FunctionCode) -> String {
    function.code().to_string()
}

fn decode_function(raw: &str) -> Option<FunctionCode> {
    raw.trim()
        .parse::<u8>()
        .ok()
        .and_then(FunctionCode::from_code)
}

async fn read(store: &DeviceStore, key: &str) -> Option<String> {
    match store.setting(key).await {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(%error, key, "could not read a saved preference");
            None
        }
    }
}

async fn write(store: &DeviceStore, key: &str, value: &str) {
    if let Err(error) = store.set_setting(key, value).await {
        tracing::warn!(%error, key, "could not save a preference");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_round_trip_through_their_text_form() {
        for &function in FunctionCode::ALL {
            assert_eq!(decode_function(&encode_function(function)), Some(function));
        }
    }

    #[test]
    fn every_built_in_theme_round_trips_through_its_name() {
        for theme in Theme::ALL {
            assert_eq!(decode_theme(&encode_theme(theme)).as_ref(), Some(theme));
        }
        assert_eq!(decode_theme("Nonexistent"), None);
        assert_eq!(decode_theme(""), None);
    }

    #[test]
    fn unusable_function_values_are_ignored() {
        for raw in ["", " ", "x", "-1", "256", "7", "0", "3.0", "Read Coils"] {
            assert_eq!(decode_function(raw), None, "{raw:?}");
        }
        assert_eq!(
            decode_function(" 3 "),
            Some(FunctionCode::ReadHoldingRegisters)
        );
        assert_eq!(decode_function("5"), Some(FunctionCode::WriteSingleCoil));
        assert_eq!(
            decode_function("6"),
            Some(FunctionCode::WriteSingleRegister)
        );
    }

    #[tokio::test]
    async fn nothing_stored_means_no_preferences() {
        let store = DeviceStore::in_memory().await.unwrap();
        assert_eq!(Preferences::load(&store).await, Preferences::default());
    }

    #[tokio::test]
    async fn saved_choices_are_loaded_back() {
        let store = DeviceStore::in_memory().await.unwrap();
        save_function(store.clone(), FunctionCode::ReadInputRegisters).await;
        save_register_format(store.clone(), RegisterFormat::Binary).await;
        save_theme(store.clone(), Theme::Dracula).await;
        save_device(store.clone(), DeviceId(7)).await;
        assert_eq!(
            Preferences::load(&store).await,
            Preferences {
                function: Some(FunctionCode::ReadInputRegisters),
                register_format: Some(RegisterFormat::Binary),
                theme: Some(Theme::Dracula),
                device: Some(DeviceId(7)),
            }
        );

        // The latest choice wins.
        save_function(store.clone(), FunctionCode::ReadCoils).await;
        assert_eq!(
            Preferences::load(&store).await.function,
            Some(FunctionCode::ReadCoils)
        );
    }

    #[tokio::test]
    async fn garbage_in_the_database_falls_back_per_preference() {
        let store = DeviceStore::in_memory().await.unwrap();
        store.set_setting(FUNCTION_KEY, "0x03").await.unwrap();
        store.set_setting(THEME_KEY, "Neon").await.unwrap();
        store.set_setting(DEVICE_KEY, "plc-1").await.unwrap();
        store
            .set_setting(REGISTER_FORMAT_KEY, "octal")
            .await
            .unwrap();
        assert_eq!(Preferences::load(&store).await, Preferences::default());

        // One bad value does not discard the good one.
        save_register_format(store.clone(), RegisterFormat::Hex).await;
        assert_eq!(
            Preferences::load(&store).await,
            Preferences {
                function: None,
                register_format: Some(RegisterFormat::Hex),
                theme: None,
                device: None,
            }
        );
    }
}
