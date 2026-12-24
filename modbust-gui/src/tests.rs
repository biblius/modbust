//! Headless end-to-end tests of the GUI.
//!
//! The real view is rendered by `iced_test`, clicks are simulated on it, and
//! the resulting messages go through the real controller. Tasks returned by
//! `update` are executed, so connections and reads hit the simulator through
//! libmodbus just like in the running application.
//!
//! Set `MODBUST_SNAPSHOT_DIR` to also write PNG snapshots of key screens.

use std::time::Duration;

use iced::Theme;
use iced::futures::StreamExt;
use iced_test::runtime::{Action, task};
use iced_test::{Simulator, core::Size};
use modbust_core::function::FunctionCode;

use crate::formats::FloatOrder;
use crate::forms::{RegisterFormat, parse_register_value};
use modbust_core::storage::DeviceStore;
use modbust_sim::{SimConfig, Simulator as Slave};

use crate::app::{App, Link, Message, Storage};
use crate::log::LogKind;
use crate::view;

const WINDOW: Size = Size::new(1360.0, 860.0);

struct Harness {
    app: App,
}

impl Harness {
    /// Boots the app against a private in-memory database.
    async fn new() -> Self {
        Self::with_store(DeviceStore::in_memory().await.unwrap()).await
    }

    /// Boots the app against `store`, the way it starts with an existing database.
    async fn with_store(store: DeviceStore) -> Self {
        let (app, _open_default_store) = App::boot();
        let mut harness = Self { app };
        let opened = crate::app::load(store).await.unwrap();
        harness.send(Message::StoreOpened(Ok(opened))).await;
        harness
    }

    fn store(&self) -> DeviceStore {
        match &self.app.storage {
            Storage::Ready(store) => store.clone(),
            _ => panic!("store should be open"),
        }
    }

    /// Feeds `message` to the controller and runs every task it spawns.
    async fn send(&mut self, message: Message) {
        let mut pending = vec![message];
        while let Some(message) = pending.pop() {
            let task = self.app.update(message);
            if let Some(mut stream) = task::into_stream(task) {
                while let Some(action) = stream.next().await {
                    if let Action::Output(message) = action {
                        pending.push(message);
                    }
                }
            }
        }
    }

    fn ui(&self) -> Simulator<'_, Message> {
        self.ui_at(WINDOW)
    }

    fn ui_at(&self, size: Size) -> Simulator<'_, Message> {
        Simulator::with_size(iced::Settings::default(), size, view::view(&self.app))
    }

    /// Whether `label` is on screen when the window has the given size.
    fn shows_at(&self, label: &str, size: Size) -> bool {
        self.ui_at(size).find(label).is_ok()
    }

    /// Clicks the widget showing `label` and processes the resulting messages.
    async fn click(&mut self, label: &str) {
        let messages: Vec<_> = {
            let mut ui = self.ui();
            ui.click(label)
                .unwrap_or_else(|_| panic!("{label:?} should be on screen"));
            ui.into_messages().collect()
        };
        assert!(!messages.is_empty(), "clicking {label:?} did nothing");
        for message in messages {
            self.send(message).await;
        }
    }

    fn shows(&self, label: &str) -> bool {
        self.ui().find(label).is_ok()
    }

    /// Clicks the icon button with `id`. Returns what it produced.
    fn press_icon(&self, id: &'static str) -> Vec<Message> {
        let mut ui = self.ui();
        ui.click(iced::widget::Id::new(id))
            .unwrap_or_else(|_| panic!("{id:?} should be on screen"));
        ui.into_messages().collect()
    }

    /// Clicks the icon button with `id` and processes the resulting messages.
    async fn click_icon(&mut self, id: &'static str) {
        let messages = self.press_icon(id);
        assert!(!messages.is_empty(), "clicking {id:?} did nothing");
        for message in messages {
            self.send(message).await;
        }
    }

    /// Right clicks the first widget showing `label`. Returns what it produced.
    fn right_click(&self, label: &str) -> Vec<Message> {
        let mut ui = self.ui();
        let target = ui
            .find(label)
            .unwrap_or_else(|_| panic!("{label:?} should be on screen"));
        ui.point_at(target.bounds().center());
        let _ = ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Right,
            )),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Right,
            )),
        ]);
        ui.into_messages().collect()
    }

    fn snapshot(&self, name: &str) {
        let Some(dir) = std::env::var_os("MODBUST_SNAPSHOT_DIR") else {
            return;
        };
        let path = std::path::Path::new(&dir).join(name);
        let _ = std::fs::remove_file(path.with_extension("png"));
        let snapshot = self.ui().snapshot(&self.app.theme).unwrap();
        assert!(snapshot.matches_image(path).unwrap());
    }

    async fn fill_connection(&mut self, name: &str, slave: &Slave) {
        let addr = slave.local_addr();
        self.send(Message::NameChanged(name.into())).await;
        self.send(Message::HostChanged(addr.ip().to_string())).await;
        self.send(Message::PortChanged(addr.port().to_string()))
            .await;
        self.send(Message::TimeoutChanged("300".into())).await;
    }
}

fn slave(config: SimConfig) -> Slave {
    Slave::start("127.0.0.1:0", config).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn saves_device_and_lists_it() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.snapshot("01-empty");

    harness.fill_connection("Test bench", &sim).await;
    assert!(harness.app.has_unsaved_changes());
    harness.click("Save").await;

    let saved = harness.store().list().await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Test bench");
    assert_eq!(saved[0].connection.port, sim.local_addr().port());
    assert_eq!(harness.app.selected, Some(saved[0].id));
    assert!(!harness.app.has_unsaved_changes());
    assert!(harness.app.banner.is_none(), "success is not announced");
    assert!(harness.shows("Test bench"));
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_reads_and_renders_coils() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::AddressChanged("8".into())).await;
    harness.send(Message::QuantityChanged("24".into())).await;

    harness.click("Connect").await;
    assert!(harness.app.is_connected());
    assert!(harness.shows("Disconnect"));

    harness.click("Read").await;
    let readout = harness.app.readout.as_ref().expect("read should succeed");
    assert_eq!(readout.values.start(), 8);
    assert_eq!(readout.values.bits().unwrap().values(), &sim.coils()[8..32]);
    assert!(harness.shows("ON"));
    // Addresses 8..=31 span the rows labelled 8, 18 and 28, under columns 0-9:
    // the first row opens on the start address.
    for label in ["8", "18", "28", "9"] {
        assert!(
            harness.shows(label),
            "{label} should be a row or column label"
        );
    }
    assert!(
        !harness.shows("38"),
        "rows beyond the read range are not drawn"
    );
    assert_eq!(harness.app.log.successes(), 1);
    harness.snapshot("02-coils");

    harness.click("Disconnect").await;
    assert!(matches!(harness.app.link, Link::Disconnected));
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_reads_and_renders_discrete_inputs() {
    let sim = slave(SimConfig {
        coils: vec![false; 64],
        discrete_inputs: modbust_sim::default_input_pattern(64),
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::AddressChanged("8".into())).await;
    harness.send(Message::QuantityChanged("24".into())).await;
    harness.click("Connect").await;

    assert!(!harness.shows("Discrete inputs"));
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadDiscreteInputs))
        .await;
    assert!(harness.shows("Discrete inputs"));

    harness.click("Read").await;
    let readout = harness.app.readout.as_ref().expect("read should succeed");
    assert_eq!(readout.function, FunctionCode::ReadDiscreteInputs);
    assert_eq!(readout.values.start(), 8);
    assert_eq!(
        readout.values.bits().unwrap().values(),
        &sim.discrete_inputs()[8..32]
    );
    assert!(
        readout.values.bits().unwrap().count_on() > 0,
        "the input table has set bits, the coil table has none"
    );
    assert!(harness.shows("28"), "last input row should be rendered");
    assert_eq!(harness.app.log.successes(), 1);
    harness.snapshot("04-discrete-inputs");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_register_format_is_only_offered_for_registers() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    assert_eq!(harness.app.request.function, FunctionCode::ReadCoils);
    assert!(!harness.app.grid_shows_registers());

    harness.click("Read").await;
    assert!(harness.shows("ON"));
    assert!(
        !harness.app.grid_shows_registers(),
        "coils are always ON/OFF"
    );

    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.click("Read").await;
    assert!(harness.app.grid_shows_registers());

    harness
        .send(Message::FunctionSelected(FunctionCode::WriteMultipleCoils))
        .await;
    assert!(!harness.app.grid_shows_registers());
    harness
        .send(Message::FunctionSelected(
            FunctionCode::WriteMultipleRegisters,
        ))
        .await;
    assert!(harness.app.grid_shows_registers());
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadWriteMultipleRegisters,
        ))
        .await;
    assert!(harness.app.grid_shows_registers());
}

#[tokio::test(flavor = "multi_thread")]
async fn display_settings_reshape_the_grid() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::AddressChanged("8".into())).await;
    harness.send(Message::QuantityChanged("24".into())).await;
    harness.click("Connect").await;
    harness.click("Read").await;

    // Ten columns by default: the header counts to 9 and rows step by ten from 8.
    assert!(harness.shows("9"));
    assert!(harness.shows("18"));
    // The column settings sit in the card header, with no dialog to open.
    assert!(harness.shows("Columns"));
    assert!(harness.shows("Fit to window"));
    harness.snapshot("05-display-settings");

    harness.send(Message::ColumnsChanged("5".into())).await;
    assert!(!harness.shows("9"), "the header only counts to 4 now");
    assert!(harness.shows("23"), "rows step by five from 8: 8, 13, … 28");
    harness.snapshot("06-five-columns");

    // Unparsable input keeps the last sensible layout instead of breaking the grid.
    harness.send(Message::ColumnsChanged("0".into())).await;
    assert_eq!(harness.app.display.layout().columns, 10);

    assert_eq!(harness.app.display.columns, "0");
}

#[tokio::test(flavor = "multi_thread")]
async fn long_reads_scroll_inside_the_card() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::QuantityChanged("500".into())).await;
    harness.click("Connect").await;
    harness.click("Read").await;

    let readout = harness.app.readout.as_ref().expect("read should succeed");
    assert_eq!(readout.values.len(), 500);
    assert!(harness.shows("0"), "the first row is at the top");
    // The window is not stretched to fit 50 rows; the card scrolls instead.
    harness.snapshot("07-long-read");
}

#[tokio::test(flavor = "multi_thread")]
async fn fitted_bit_columns_follow_the_window_width() {
    const WIDE: Size = Size::new(1900.0, 860.0);
    const NARROW: Size = Size::new(900.0, 860.0);

    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::AddressChanged("8".into())).await;
    harness.send(Message::QuantityChanged("24".into())).await;
    harness.click("Connect").await;
    harness.click("Read").await;

    // A fixed count ignores the window: ten columns everywhere, header 0-9.
    for size in [WIDE, NARROW] {
        assert!(harness.shows_at("9", size));
        assert!(!harness.shows_at("17", size));
    }

    harness.send(Message::FitColumnsToggled(true)).await;
    assert!(harness.app.display.layout().fit);

    assert!(
        harness.shows_at("17", WIDE),
        "a wide window fits more than ten columns"
    );
    assert!(
        !harness.shows_at("17", NARROW),
        "a narrow window fits fewer"
    );
    assert!(
        harness.shows_at("0", NARROW),
        "there is always at least one column"
    );
    harness.snapshot("12-fit-bit-columns");

    // Back to the typed count.
    harness.send(Message::FitColumnsToggled(false)).await;
    assert!(!harness.shows_at("17", WIDE));
    assert!(harness.shows_at("9", WIDE));
}

#[tokio::test(flavor = "multi_thread")]
async fn fitted_register_columns_follow_the_window_width() {
    const WIDE: Size = Size::new(1900.0, 860.0);
    const NARROW: Size = Size::new(480.0, 2200.0);

    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.send(Message::AddressChanged("8".into())).await;
    harness.send(Message::QuantityChanged("24".into())).await;
    harness.click("Connect").await;
    harness.click("Read").await;

    // Ten columns until fitting is switched on: the header stops at 9.
    assert!(!harness.shows_at("13", WIDE));

    harness.send(Message::FitColumnsToggled(true)).await;
    // Wide: 14 columns, so the header reaches 13 and rows are labelled 8, 22.
    assert!(harness.shows_at("13", WIDE));
    // Narrow: a single column, so every address 8-31 labels its own row.
    assert!(harness.shows_at("27", NARROW));
    harness.snapshot("13-fit-register-columns");
}

#[tokio::test(flavor = "multi_thread")]
async fn display_settings_are_in_the_header_before_any_read() {
    let mut harness = Harness::new().await;
    assert!(harness.shows("Columns"));
    assert!(harness.shows("Fit to window"));
    assert!(
        !harness.shows("Reset"),
        "display settings have no reset button"
    );

    harness.send(Message::FitColumnsToggled(true)).await;
    assert!(harness.app.display.fit_columns);
    harness.snapshot("14-display-settings-fit");

    // A count that would be invalid is harmless while the count is not used.
    harness.send(Message::ColumnsChanged("0".into())).await;
    assert_eq!(harness.app.display.layout().columns, 10);

    harness.send(Message::FitColumnsToggled(false)).await;
    assert!(!harness.app.display.fit_columns);
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_reads_and_renders_holding_registers() {
    let sim = slave(SimConfig {
        // Distinct values with distinct high and low bytes, 0xFFFE to show the sign.
        holding_registers: vec![0x022B, 0x0000, 0x0064, 0xFFFE, 0x1234, 7, 8, 9, 10, 11],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.send(Message::AddressChanged("0".into())).await;
    harness.send(Message::QuantityChanged("10".into())).await;
    harness.click("Connect").await;
    assert!(harness.shows("Holding registers"));

    harness.click("Read").await;
    let readout = harness.app.readout.as_ref().expect("read should succeed");
    assert_eq!(readout.function, FunctionCode::ReadHoldingRegisters);
    let registers = readout.values.registers().expect("registers, not bits");
    assert_eq!(registers.values(), sim.holding_registers().as_slice());
    assert!(readout.values.bits().is_none());
    assert_eq!(harness.app.log.successes(), 1);

    // Unsigned decimal by default; ten columns, so all ten registers share row 0.
    assert!(harness.shows("555"));
    assert!(harness.shows("65534"));
    assert!(harness.shows("8"));
    assert!(!harness.shows("ON"), "registers are not drawn as bits");
    harness.snapshot("08-holding-registers");

    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Hex))
        .await;
    assert!(harness.shows("0x022B"));
    assert!(harness.shows("0xFFFE"));
    assert!(!harness.shows("555"));
    harness.snapshot("09-registers-hex");

    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Binary))
        .await;
    assert!(harness.shows("00000010 00101011"));
    assert!(harness.shows("11111111 11111110"));
    assert!(!harness.shows("0x022B"));
    harness.snapshot("15-registers-binary");

    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Signed))
        .await;
    assert!(harness.shows("-2"));
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_reads_and_renders_input_registers() {
    let sim = slave(SimConfig {
        // Holding and input tables differ, so reading the wrong one is caught.
        holding_registers: vec![0x1111; 10],
        input_registers: vec![0x022B, 0x0000, 0x0064, 0xFFFE, 0x1234, 7, 8, 9, 10, 11],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadInputRegisters))
        .await;
    harness.send(Message::QuantityChanged("10".into())).await;
    harness.click("Connect").await;
    assert!(harness.shows("Input registers"));

    harness.click("Read").await;
    let readout = harness.app.readout.as_ref().expect("read should succeed");
    assert_eq!(readout.function, FunctionCode::ReadInputRegisters);
    let registers = readout.values.registers().expect("registers, not bits");
    assert_eq!(registers.values(), sim.input_registers().as_slice());
    assert_eq!(harness.app.log.successes(), 1);

    assert!(harness.shows("555"));
    assert!(harness.shows("65534"));
    assert!(!harness.shows("4369"), "0x1111 is the holding table");
    assert!(!harness.shows("ON"), "registers are not drawn as bits");

    // The display settings apply to every register table.
    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Hex))
        .await;
    assert!(harness.shows("0x022B"));
    harness.snapshot("16-input-registers");
}

#[tokio::test(flavor = "multi_thread")]
async fn polling_highlights_changed_registers() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.send(Message::QuantityChanged("20".into())).await;
    harness.click("Connect").await;

    harness.send(Message::Send).await;
    sim.set_holding_register(10, 0xABCD);
    harness.send(Message::Send).await;

    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.values.registers().unwrap().get(10), Some(0xABCD));
    assert!(readout.changed(10));
    assert!(!readout.changed(11));
    harness.snapshot("10-registers-changed");

    // Reading a different table starts over instead of comparing registers to bits.
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadCoils))
        .await;
    harness.send(Message::Send).await;
    let readout = harness.app.readout.as_ref().unwrap();
    assert!(readout.previous.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_column_setting_reshapes_registers_too() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.send(Message::QuantityChanged("24".into())).await;
    harness.click("Connect").await;
    harness.click("Read").await;
    assert!(harness.shows("20"), "ten columns: rows 0, 10, 20");

    harness.send(Message::ColumnsChanged("4".into())).await;
    assert!(!harness.shows("9"), "the header only counts to 3 now");
    assert!(harness.shows("20"));
    harness.snapshot("11-registers-four-columns");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_function_and_format_are_remembered_across_launches() {
    let store = DeviceStore::in_memory().await.unwrap();

    // A fresh database starts on the defaults.
    let mut first = Harness::with_store(store.clone()).await;
    assert_eq!(first.app.request.function, FunctionCode::ReadCoils);
    assert_eq!(first.app.display.register_format, RegisterFormat::Unsigned);

    first
        .send(Message::FunctionSelected(FunctionCode::ReadInputRegisters))
        .await;
    first
        .send(Message::RegisterFormatSelected(RegisterFormat::Binary))
        .await;

    // The next launch picks both up again.
    let second = Harness::with_store(store.clone()).await;
    assert_eq!(
        second.app.request.function,
        FunctionCode::ReadInputRegisters
    );
    assert_eq!(second.app.display.register_format, RegisterFormat::Binary);
    assert!(second.shows("Input registers"));

    // Only the latest choice counts.
    let mut third = Harness::with_store(store.clone()).await;
    third
        .send(Message::FunctionSelected(FunctionCode::ReadDiscreteInputs))
        .await;
    let fourth = Harness::with_store(store).await;
    assert_eq!(
        fourth.app.request.function,
        FunctionCode::ReadDiscreteInputs
    );
    assert_eq!(fourth.app.display.register_format, RegisterFormat::Binary);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_theme_is_remembered_across_launches() {
    let store = DeviceStore::in_memory().await.unwrap();
    let mut first = Harness::with_store(store.clone()).await;
    assert_eq!(first.app.theme, Theme::TokyoNight);

    first.send(Message::ThemeSelected(Theme::Nord)).await;

    let second = Harness::with_store(store).await;
    assert_eq!(second.app.theme, Theme::Nord);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_settings_are_not_remembered() {
    let store = DeviceStore::in_memory().await.unwrap();
    let mut first = Harness::with_store(store.clone()).await;
    first.send(Message::ColumnsChanged("4".into())).await;
    first.send(Message::FitColumnsToggled(true)).await;
    first.send(Message::QuantityChanged("3".into())).await;

    let second = Harness::with_store(store).await;
    assert_eq!(second.app.display, Default::default());
    assert_eq!(second.app.request, Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn unusable_remembered_values_fall_back_to_the_defaults() {
    let store = DeviceStore::in_memory().await.unwrap();
    store.set_setting("request.function", "99").await.unwrap();
    store
        .set_setting("display.register_format", "octal")
        .await
        .unwrap();

    let harness = Harness::with_store(store).await;
    assert_eq!(harness.app.request.function, FunctionCode::ReadCoils);
    assert_eq!(
        harness.app.display.register_format,
        RegisterFormat::Unsigned
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_are_not_compared_across_functions() {
    let sim = slave(SimConfig {
        coils: vec![false; 16],
        discrete_inputs: vec![true; 16],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;

    harness.send(Message::Send).await;
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadDiscreteInputs))
        .await;
    harness.send(Message::Send).await;

    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.function, FunctionCode::ReadDiscreteInputs);
    assert!(
        readout.previous.is_none(),
        "coil state is not the previous input state"
    );
    assert!(!readout.changed(0));

    harness.send(Message::Send).await;
    let readout = harness.app.readout.as_ref().unwrap();
    assert!(readout.previous.is_some());
    assert!(!readout.changed(0));
}

#[tokio::test(flavor = "multi_thread")]
async fn polling_highlights_changed_coils() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::QuantityChanged("40".into())).await;
    harness.click("Connect").await;

    harness.send(Message::TogglePolling(true)).await;
    assert_eq!(harness.app.polling, Some(Duration::from_millis(1000)));
    assert!(
        harness.app.readout.is_some(),
        "enabling polling reads at once"
    );

    // Manual reads are blocked while polling.
    assert_eq!(harness.app.log.successes(), 1);
    harness.send(Message::Send).await;
    assert_eq!(harness.app.log.successes(), 1);
    assert!(
        harness.ui().click("Read").is_ok(),
        "the button is still drawn"
    );
    let mut ui = harness.ui();
    let _ = ui.click("Read");
    assert_eq!(ui.into_messages().count(), 0, "but it is disabled");

    let before = sim.coils()[5];
    sim.set_coil(5, !before);
    harness.send(Message::PollTick).await;

    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.values.bits().unwrap().get(5), Some(!before));
    assert!(readout.changed(5));
    assert!(!readout.changed(6));
    assert!(harness.shows("Polling every 1000 ms"));
    harness.snapshot("03-polling");

    harness.send(Message::TogglePolling(false)).await;
    harness.send(Message::PollTick).await;
    assert_eq!(
        harness.app.log.successes(),
        2,
        "ticks are ignored when not polling"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn slave_exception_is_reported_and_link_stays_up() {
    let sim = slave(SimConfig {
        coils: vec![false; 16],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Small", &sim).await;
    harness.send(Message::AddressChanged("10".into())).await;
    harness.send(Message::QuantityChanged("10".into())).await;
    harness.click("Connect").await;

    harness.click("Read").await;

    assert!(harness.app.is_connected());
    assert!(harness.app.readout.is_none());
    assert_eq!(harness.app.log.failures(), 1);
    assert_eq!(
        harness.app.log.entries().next().map(|entry| entry.kind),
        Some(LogKind::Failure)
    );
    assert!(harness.app.banner.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_failure_leaves_app_disconnected() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut harness = Harness::new().await;
    harness.send(Message::HostChanged("127.0.0.1".into())).await;
    harness.send(Message::PortChanged(port.to_string())).await;
    harness.send(Message::TimeoutChanged("200".into())).await;

    harness.click("Connect").await;

    assert!(matches!(harness.app.link, Link::Disconnected));
    assert!(harness.app.banner.is_some());
    assert_eq!(harness.app.log.failures(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn losing_the_slave_disconnects() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;
    harness.click("Read").await;
    assert_eq!(harness.app.log.successes(), 1);

    drop(sim);
    harness.send(Message::Send).await;

    assert!(matches!(harness.app.link, Link::Disconnected));
    assert!(harness.app.polling.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_needs_confirmation() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Doomed", &sim).await;
    harness.click("Save").await;

    harness.click("Delete").await;
    assert_eq!(harness.store().list().await.unwrap().len(), 1);
    assert!(harness.shows("Confirm delete"));

    harness.click("Confirm delete").await;
    assert!(harness.store().list().await.unwrap().is_empty());
    assert!(harness.app.banner.is_none(), "success is not announced");
    assert!(harness.app.selected.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_backs_out_of_a_pending_delete() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Keeper", &sim).await;
    harness.click("Save").await;

    // Cancel only exists while the delete waits for confirmation.
    assert!(!harness.shows("Cancel"));
    harness.click("Delete").await;
    assert!(harness.shows("Cancel"));
    assert!(harness.shows("Confirm delete"));
    harness.snapshot("17-delete-confirmation");

    harness.click("Cancel").await;
    assert!(!harness.app.confirm_delete);
    assert!(!harness.shows("Cancel"));
    assert!(!harness.shows("Confirm delete"));
    assert_eq!(harness.store().list().await.unwrap().len(), 1);
    assert!(harness.app.selected.is_some(), "still selected");

    // The button is back to a plain delete, which again needs confirming.
    harness.click("Delete").await;
    assert_eq!(harness.store().list().await.unwrap().len(), 1);
    assert!(harness.shows("Confirm delete"));
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_device_reconnects_to_the_selected_one() {
    let first_sim = slave(SimConfig::default());
    let second_sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("First", &first_sim).await;
    harness.click("Save").await;
    harness.send(Message::NewDevice).await;
    harness.fill_connection("Second", &second_sim).await;
    harness.click("Save").await;
    assert!(
        matches!(harness.app.link, Link::Disconnected),
        "saving does not connect"
    );

    harness.click("Connect").await;
    assert!(harness.app.is_connected());

    let first = harness
        .store()
        .find_by_name("First")
        .await
        .unwrap()
        .unwrap();
    harness.send(Message::SelectDevice(first.id)).await;

    assert_eq!(harness.app.form.name, "First");
    let Link::Connected { session } = &harness.app.link else {
        panic!("selecting a device connects");
    };
    assert_eq!(
        session.endpoint().to_string(),
        first_sim.local_addr().to_string()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_device_is_reopened_and_connected_on_launch() {
    let first_sim = slave(SimConfig::default());
    let second_sim = slave(SimConfig::default());
    let store = DeviceStore::in_memory().await.unwrap();
    let mut first = Harness::with_store(store.clone()).await;
    first.fill_connection("Alpha", &first_sim).await;
    first.click("Save").await;
    first.send(Message::NewDevice).await;
    first.fill_connection("Zulu", &second_sim).await;
    first.click("Save").await;
    let alpha = store.find_by_name("Alpha").await.unwrap().unwrap();
    first.send(Message::SelectDevice(alpha.id)).await;
    first
        .send(Message::SelectDevice(
            store.find_by_name("Zulu").await.unwrap().unwrap().id,
        ))
        .await;

    let second = Harness::with_store(store.clone()).await;
    assert_eq!(
        second.app.form.name, "Zulu",
        "not just the first in the list"
    );
    assert!(second.app.is_connected());
    assert!(
        !second.app.connection_open,
        "the form is folded away once the slave is reachable"
    );
    assert!(second.shows("Zulu"));
    assert!(!second.shows("Device name"));

    // A deleted favourite falls back to the first device.
    store
        .delete(store.find_by_name("Zulu").await.unwrap().unwrap().id)
        .await
        .unwrap();
    let third = Harness::with_store(store).await;
    assert_eq!(third.app.form.name, "Alpha");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_devices_the_connection_form_is_open() {
    let harness = Harness::new().await;
    assert!(harness.app.connection_open);
    assert!(harness.shows("Device name"));
    assert!(matches!(harness.app.link, Link::Disconnected));
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_connects_first_when_disconnected() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::QuantityChanged("8".into())).await;

    harness.click("Read").await;

    assert!(harness.app.is_connected());
    assert!(harness.app.pending.is_none());
    let readout = harness.app.readout.as_ref().expect("the read goes through");
    assert_eq!(readout.values.bits().unwrap().values(), &sim.coils()[..8]);
}

#[tokio::test(flavor = "multi_thread")]
async fn polling_connects_first_when_disconnected() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;

    harness.send(Message::TogglePolling(true)).await;

    assert!(harness.app.is_connected());
    assert_eq!(harness.app.polling, Some(Duration::from_millis(1000)));
    assert!(harness.app.readout.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_without_a_slave_reports_the_failed_connection_only() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut harness = Harness::new().await;
    harness.send(Message::HostChanged("127.0.0.1".into())).await;
    harness.send(Message::PortChanged(port.to_string())).await;
    harness.send(Message::TimeoutChanged("200".into())).await;

    harness.click("Read").await;

    assert!(matches!(harness.app.link, Link::Disconnected));
    assert!(
        harness.app.pending.is_none(),
        "the read is not retried later"
    );
    assert!(harness.app.readout.is_none());
    assert_eq!(harness.app.log.failures(), 1);
    assert!(harness.app.banner.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_needs_a_usable_endpoint() {
    let mut harness = Harness::new().await;
    harness.send(Message::HostChanged(String::new())).await;
    let mut ui = harness.ui();
    let _ = ui.click("Read");
    assert_eq!(ui.into_messages().count(), 0, "Read is disabled");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_connection_panel_folds_away_but_keeps_the_link_controls() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    assert!(harness.shows("Device name"));

    harness.click("Connection").await;
    assert!(!harness.app.connection_open);
    assert!(!harness.shows("Device name"));
    assert!(harness.shows("Connect"), "the link button stays reachable");
    assert!(harness.shows("Disconnected"));

    // Connecting from the folded panel works and the panel reports it.
    harness.click("Connect").await;
    assert!(harness.app.is_connected());
    assert!(harness.shows("Connected"));
    assert!(harness.shows("Disconnect"));
    harness.snapshot("18-connection-folded");

    harness.click("Connection").await;
    assert!(harness.shows("Device name"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_transaction_log_starts_folded_and_unfolds() {
    let sim = slave(SimConfig::default());
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Read").await;
    assert!(!harness.app.log_open, "folded by default");
    assert!(!harness.shows("Clear"));
    assert!(harness.shows("1 ok"), "the counters stay visible");
    harness.snapshot("19-log-folded");

    // Entries logged while it was folded are there when it opens.
    harness.click("Transaction log").await;
    assert!(harness.app.log_open);
    assert_eq!(harness.app.log.successes(), 1);
    assert!(harness.shows("Clear"));

    harness.click("Transaction log").await;
    assert!(!harness.app.log_open);
    assert!(!harness.shows("Clear"));
}

async fn prepare_write(harness: &mut Harness, address: &str, on: bool) {
    harness
        .send(Message::FunctionSelected(FunctionCode::WriteSingleCoil))
        .await;
    harness.send(Message::AddressChanged(address.into())).await;
    harness.send(Message::CoilValueSelected(on)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_a_coil_and_leaves_the_readout_alone() {
    let sim = slave(SimConfig {
        coils: vec![false; 32],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::QuantityChanged("8".into())).await;
    harness.click("Connect").await;
    harness.click("Read").await;
    let before = harness.app.readout.as_ref().unwrap().values.clone();

    prepare_write(&mut harness, "3", true).await;
    // The request bar turns into a write: one address and a state, no range.
    assert!(harness.shows("Write"));
    assert!(harness.shows("Value"));
    assert!(harness.shows("OFF"));
    assert!(!harness.shows("Quantity"));
    assert!(!harness.shows("Poll"));
    assert!(harness.shows("Set coil 3 to ON · PDU 05 00 03 FF 00"));

    harness.click("Write").await;

    assert!(sim.coils()[3]);
    assert_eq!(sim.coils().iter().filter(|&&on| on).count(), 1);
    assert_eq!(harness.app.log.successes(), 2);
    assert!(
        harness.app.banner.is_none(),
        "the log confirms a good write"
    );
    assert_eq!(
        harness.app.readout.as_ref().unwrap().values,
        before,
        "a write returns no data"
    );
    assert!(harness.app.polling.is_none());
    harness.snapshot("20-write-coil");

    // Reading back shows the change, highlighted like a poll would.
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadCoils))
        .await;
    harness.click("Read").await;
    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.values.bits().unwrap().get(3), Some(true));
    assert!(readout.changed(3));

    // And back off.
    prepare_write(&mut harness, "3", false).await;
    harness.click("Write").await;
    assert!(!sim.coils()[3]);
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_connects_first_when_disconnected() {
    let sim = slave(SimConfig {
        coils: vec![false; 8],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    prepare_write(&mut harness, "6", true).await;

    harness.click("Write").await;

    assert!(harness.app.is_connected());
    assert!(harness.app.pending.is_none());
    assert!(sim.coils()[6]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_write_is_logged_and_the_link_survives() {
    let sim = slave(SimConfig {
        coils: vec![false; 8],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;
    prepare_write(&mut harness, "8", true).await;

    harness.click("Write").await;

    assert_eq!(sim.coils(), vec![false; 8]);
    assert_eq!(harness.app.log.failures(), 1);
    assert_eq!(harness.app.log.successes(), 0);
    assert!(harness.app.banner.is_some());
    assert!(
        harness.app.is_connected(),
        "an exception is not a lost link"
    );
    assert!(harness.app.readout.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_are_never_polled() {
    let sim = slave(SimConfig {
        coils: vec![false; 8],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;

    // Polling a read, then switching to a write, stops the polling.
    harness.send(Message::TogglePolling(true)).await;
    assert!(harness.app.polling.is_some());
    prepare_write(&mut harness, "2", true).await;
    assert!(harness.app.polling.is_none());
    assert_eq!(
        sim.coils(),
        vec![false; 8],
        "switching function writes nothing"
    );

    // Polling cannot be switched on for a write...
    harness.send(Message::TogglePolling(true)).await;
    assert!(harness.app.polling.is_none());
    harness.send(Message::PollIntervalSubmitted).await;
    assert!(harness.app.polling.is_none());

    // ...and a tick that still arrives must not write either.
    harness.app.polling = Some(Duration::from_millis(1000));
    let successes = harness.app.log.successes();
    harness.send(Message::PollTick).await;
    assert!(harness.app.polling.is_none());
    assert_eq!(harness.app.log.successes(), successes);
    assert_eq!(sim.coils(), vec![false; 8]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_write_form_flags_a_bad_address() {
    let mut harness = Harness::new().await;
    prepare_write(&mut harness, "70000", true).await;

    let mut ui = harness.ui();
    let _ = ui.click("Write");
    assert_eq!(ui.into_messages().count(), 0, "Write is disabled");
}

/// A slave with coil 0 on and the rest off, read as eight coils.
async fn read_eight_coils() -> (Slave, Harness) {
    let mut coils = vec![false; 32];
    coils[0] = true;
    let sim = slave(SimConfig {
        coils,
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::QuantityChanged("8".into())).await;
    harness.click("Connect").await;
    harness.click("Read").await;
    (sim, harness)
}

fn logged(harness: &Harness, needle: &str) -> bool {
    harness
        .app
        .log
        .entries()
        .any(|entry| entry.summary.contains(needle))
}

#[tokio::test(flavor = "multi_thread")]
async fn right_clicking_a_coil_opens_a_menu_with_both_states() {
    let (_sim, mut harness) = read_eight_coils().await;
    assert!(harness.app.coil_menu.is_none());
    assert!(!harness.shows("Write 1"));

    // Coil 0 is the only one that is on, so it is the only "ON" cell.
    let messages = harness.right_click("ON");
    assert!(matches!(messages.as_slice(), [Message::CoilMenuOpened(0)]));
    for message in messages {
        harness.send(message).await;
    }

    assert_eq!(harness.app.coil_menu, Some(0));
    assert!(harness.shows("Write 0"));
    assert!(harness.shows("Write 1"));
    assert!(harness.shows("Coil 0"));
    harness.snapshot("21-coil-menu");
}

#[tokio::test(flavor = "multi_thread")]
async fn discrete_inputs_have_no_menu() {
    let (_sim, mut harness) = read_eight_coils().await;
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadDiscreteInputs))
        .await;
    harness.click("Read").await;
    assert!(harness.app.readout.is_some());

    // Whatever cell is hit, nothing opens.
    assert!(harness.right_click("OFF").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_writes_the_picked_state_and_the_grid_follows() {
    let (sim, mut harness) = read_eight_coils().await;

    harness.send(Message::CoilMenuOpened(3)).await;
    harness.click("Write 1").await;

    assert!(sim.coils()[3]);
    assert!(harness.app.coil_menu.is_none());
    assert!(
        !harness.shows("Write 1"),
        "picking an entry closes the menu"
    );
    // The read, the write and the read that shows its effect.
    assert_eq!(harness.app.log.successes(), 3);
    assert!(logged(&harness, "Write Single Coil"));
    assert!(logged(&harness, "address=3 value=ON"));
    assert!(
        harness.app.banner.is_none(),
        "the log confirms a good write"
    );
    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.values.bits().unwrap().get(3), Some(true));
    assert!(readout.changed(3));
    harness.snapshot("22-coil-menu-written");

    // And back to 0, on a coil that was on from the start.
    harness.send(Message::CoilMenuOpened(0)).await;
    harness.click("Write 0").await;
    assert!(!sim.coils()[0]);
    assert!(logged(&harness, "address=0 value=OFF"));
    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.values.bits().unwrap().get(0), Some(false));
    assert_eq!(harness.app.log.successes(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_write_goes_to_the_unit_that_was_read() {
    let (_sim, mut harness) = read_eight_coils().await;
    harness.send(Message::UnitIdChanged("9".into())).await;

    harness.send(Message::CoilMenuOpened(1)).await;
    harness.click("Write 1").await;

    let entry = harness
        .app
        .log
        .entries()
        .find(|entry| entry.summary.contains("Write Single Coil"))
        .unwrap();
    assert!(entry.detail.as_deref().unwrap().contains("unit 255 "));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_goes_away_without_writing() {
    let (sim, mut harness) = read_eight_coils().await;

    // Escape.
    harness.send(Message::CoilMenuOpened(2)).await;
    let messages: Vec<_> = {
        let mut ui = harness.ui();
        ui.tap_key(iced::keyboard::key::Named::Escape);
        ui.into_messages().collect()
    };
    assert!(matches!(messages.as_slice(), [Message::CoilMenuDismissed]));
    for message in messages {
        harness.send(message).await;
    }
    assert!(harness.app.coil_menu.is_none());

    // A press anywhere else.
    harness.send(Message::CoilMenuOpened(2)).await;
    let messages: Vec<_> = {
        let mut ui = harness.ui();
        ui.point_at(iced::Point::new(2.0, 2.0));
        let _ = ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Message::CoilMenuDismissed))
    );
    for message in messages {
        harness.send(message).await;
    }
    assert!(harness.app.coil_menu.is_none());

    assert_eq!(
        harness.app.log.successes(),
        1,
        "only the first read happened"
    );
    assert!(sim.coils().iter().filter(|&&on| on).count() == 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_does_not_outlive_the_connection_or_the_function() {
    let (_sim, mut harness) = read_eight_coils().await;

    harness.send(Message::CoilMenuOpened(2)).await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    assert!(harness.app.coil_menu.is_none());

    harness.send(Message::CoilMenuOpened(2)).await;
    harness.send(Message::Disconnect).await;
    assert!(harness.app.coil_menu.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_menu_write_is_logged_and_reported() {
    let (sim, mut harness) = read_eight_coils().await;
    // The slave lost most of its coils since the read.
    sim.update_coils(|coils| coils.truncate(4));

    harness.send(Message::CoilMenuOpened(5)).await;
    harness.click("Write 1").await;

    assert!(harness.app.is_connected());
    assert_eq!(harness.app.log.failures(), 1);
    assert!(harness.app.banner.is_some());
    assert!(harness.app.coil_menu.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_menu_write_while_polling_leaves_the_polling_alone() {
    let (sim, mut harness) = read_eight_coils().await;
    harness.send(Message::TogglePolling(true)).await;
    assert!(harness.app.polling.is_some());
    let successes = harness.app.log.successes();

    harness.send(Message::CoilMenuOpened(5)).await;
    harness.click("Write 1").await;

    assert!(sim.coils()[5]);
    assert!(harness.app.polling.is_some());
    // The write only. The next poll tick shows its effect.
    assert_eq!(harness.app.log.successes(), successes + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_a_register_and_leaves_the_readout_alone() {
    let sim = slave(SimConfig {
        holding_registers: vec![0x0102; 32],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::QuantityChanged("4".into())).await;
    harness.click("Connect").await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.click("Read").await;
    let before = harness.app.readout.as_ref().unwrap().values.clone();

    harness
        .send(Message::FunctionSelected(FunctionCode::WriteSingleRegister))
        .await;
    harness.send(Message::AddressChanged("3".into())).await;
    harness
        .send(Message::RegisterValueChanged("0xBEEF".into()))
        .await;
    // A register takes a number, not the ON/OFF choice of a coil.
    assert!(harness.shows("Value"));
    assert!(!harness.shows("ON"));
    assert!(!harness.shows("Quantity"));
    assert!(harness.shows("Set register 3 to 48879 · PDU 06 00 03 BE EF"));

    harness.click("Write").await;

    assert_eq!(sim.holding_registers()[3], 0xBEEF);
    assert_eq!(
        sim.holding_registers()
            .iter()
            .filter(|&&v| v == 0xBEEF)
            .count(),
        1
    );
    assert_eq!(harness.app.log.successes(), 2);
    assert!(logged(&harness, "Write Single Register"));
    assert!(logged(&harness, "address=3 value=48879"));
    assert!(
        harness.app.banner.is_none(),
        "the log confirms a good write"
    );
    assert_eq!(
        harness.app.readout.as_ref().unwrap().values,
        before,
        "a write returns no data"
    );
    assert!(harness.app.polling.is_none());
    harness.snapshot("23-write-register");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_register_value_out_of_range_is_not_sent() {
    let sim = slave(SimConfig {
        holding_registers: vec![5; 8],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;
    harness
        .send(Message::FunctionSelected(FunctionCode::WriteSingleRegister))
        .await;
    harness.send(Message::AddressChanged("1".into())).await;

    for bad in ["65536", "-1", "on"] {
        harness
            .send(Message::RegisterValueChanged(bad.into()))
            .await;
        assert!(harness.app.request().is_err(), "{bad:?}");
    }
    assert_eq!(sim.holding_registers(), vec![5; 8]);
    assert_eq!(harness.app.log.successes(), 0);
}

/// A connected harness that has read eight holding registers valued 1000..1008.
async fn read_eight_registers() -> (Slave, Harness) {
    let sim = slave(SimConfig {
        holding_registers: (1000..1032).collect(),
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.send(Message::QuantityChanged("8".into())).await;
    harness.click("Connect").await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.click("Read").await;
    (sim, harness)
}

#[tokio::test(flavor = "multi_thread")]
async fn right_clicking_a_holding_register_opens_a_menu_with_its_value() {
    let (_sim, mut harness) = read_eight_registers().await;
    assert!(harness.app.register_menu.is_none());
    assert!(!harness.shows("Write"));

    let messages = harness.right_click("1003");
    assert!(matches!(
        messages.as_slice(),
        [Message::RegisterMenuOpened(3)]
    ));
    for message in messages {
        harness.send(message).await;
    }

    let menu = harness.app.register_menu.as_ref().unwrap();
    assert_eq!((menu.address, menu.value.as_str()), (3, "1003"));
    assert!(harness.shows("Register 3"));
    assert!(harness.shows("Write"));
    harness.snapshot("24-register-menu");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_register_menu_starts_with_the_value_as_shown() {
    let (_sim, mut harness) = read_eight_registers().await;
    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Hex))
        .await;

    harness.send(Message::RegisterMenuOpened(1)).await;

    // 1001 is 0x03E9; it can be written back as typed.
    let value = harness.app.register_menu.as_ref().unwrap().value.clone();
    assert_eq!(value, "0x03E9");
    assert_eq!(parse_register_value(&value).unwrap(), 1001);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_register_menu_writes_the_typed_value_and_the_grid_follows() {
    let (sim, mut harness) = read_eight_registers().await;

    harness.send(Message::RegisterMenuOpened(3)).await;
    harness
        .send(Message::RegisterMenuValueChanged("0xBEEF".into()))
        .await;
    harness.click("Write").await;

    assert_eq!(sim.holding_registers()[3], 0xBEEF);
    assert_eq!(sim.holding_registers()[2], 1002, "only one register is set");
    assert!(harness.app.register_menu.is_none());
    assert!(!harness.shows("Register 3"), "writing closes the menu");
    // The read, the write and the read that shows its effect.
    assert_eq!(harness.app.log.successes(), 3);
    assert!(logged(&harness, "Write Single Register"));
    assert!(logged(&harness, "address=3 value=48879"));
    assert!(
        harness.app.banner.is_none(),
        "the log confirms a good write"
    );
    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.values.registers().unwrap().get(3), Some(48879));
    assert!(readout.changed(3));
    assert!(!readout.changed(2));
    harness.snapshot("25-register-menu-written");

    // Decimal works as well.
    harness.send(Message::RegisterMenuOpened(0)).await;
    harness
        .send(Message::RegisterMenuValueChanged("7".into()))
        .await;
    harness.send(Message::RegisterMenuSubmitted).await;
    assert_eq!(sim.holding_registers()[0], 7);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_a_register_cannot_hold_is_not_written() {
    let (sim, mut harness) = read_eight_registers().await;
    harness.send(Message::RegisterMenuOpened(2)).await;

    for bad in ["65536", "-1", "on", ""] {
        harness
            .send(Message::RegisterMenuValueChanged(bad.into()))
            .await;
        // The button does nothing, and neither does Enter.
        let mut ui = harness.ui();
        ui.click("Write").unwrap();
        assert_eq!(ui.into_messages().count(), 0, "{bad:?}");
        harness.send(Message::RegisterMenuSubmitted).await;
        assert!(harness.app.register_menu.is_some(), "{bad:?}");
    }

    assert_eq!(sim.holding_registers()[2], 1002);
    assert_eq!(harness.app.log.successes(), 1, "only the read happened");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_register_write_goes_to_the_unit_that_was_read() {
    let (_sim, mut harness) = read_eight_registers().await;
    harness.send(Message::UnitIdChanged("9".into())).await;

    harness.send(Message::RegisterMenuOpened(1)).await;
    harness.click("Write").await;

    let entry = harness
        .app
        .log
        .entries()
        .find(|entry| entry.summary.contains("Write Single Register"))
        .unwrap();
    assert!(entry.detail.as_deref().unwrap().contains("unit 255 "));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_register_menu_goes_away_without_writing() {
    let (sim, mut harness) = read_eight_registers().await;

    // Escape.
    harness.send(Message::RegisterMenuOpened(2)).await;
    let messages: Vec<_> = {
        let mut ui = harness.ui();
        ui.tap_key(iced::keyboard::key::Named::Escape);
        ui.into_messages().collect()
    };
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Message::RegisterMenuDismissed))
    );
    for message in messages {
        harness.send(message).await;
    }
    assert!(harness.app.register_menu.is_none());

    // A press anywhere else.
    harness.send(Message::RegisterMenuOpened(2)).await;
    let messages: Vec<_> = {
        let mut ui = harness.ui();
        ui.point_at(iced::Point::new(2.0, 2.0));
        let _ = ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Message::RegisterMenuDismissed))
    );
    for message in messages {
        harness.send(message).await;
    }
    assert!(harness.app.register_menu.is_none());

    assert_eq!(sim.holding_registers()[2], 1002);
    assert_eq!(harness.app.log.successes(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn input_registers_have_no_menu() {
    let (_sim, mut harness) = read_eight_registers().await;
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadInputRegisters))
        .await;
    harness.click("Read").await;
    assert!(harness.app.readout.is_some());

    let shown = harness
        .app
        .readout
        .as_ref()
        .and_then(|readout| readout.values.registers()?.get(0))
        .unwrap()
        .to_string();
    assert!(harness.right_click(&shown).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_register_menu_does_not_outlive_the_connection_or_the_function() {
    let (_sim, mut harness) = read_eight_registers().await;

    harness.send(Message::RegisterMenuOpened(2)).await;
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadCoils))
        .await;
    assert!(harness.app.register_menu.is_none());

    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.send(Message::RegisterMenuOpened(2)).await;
    harness.send(Message::Disconnect).await;
    assert!(harness.app.register_menu.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_register_write_is_logged_and_reported() {
    let (sim, mut harness) = read_eight_registers().await;
    // The slave lost most of its registers since the read.
    sim.update_holding_registers(|registers| registers.truncate(4));

    harness.send(Message::RegisterMenuOpened(5)).await;
    harness.click("Write").await;

    assert!(harness.app.is_connected());
    assert_eq!(harness.app.log.failures(), 1);
    assert!(harness.app.banner.is_some());
    assert!(harness.app.register_menu.is_none());
}

/// A connected harness with function 16 selected, to write `quantity` registers
/// from `address` on a slave whose registers all hold 5.
async fn block_write(address: &str, quantity: &str) -> (Slave, Harness) {
    let sim = slave(SimConfig {
        holding_registers: vec![5; 32],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::WriteMultipleRegisters,
        ))
        .await;
    harness.send(Message::AddressChanged(address.into())).await;
    harness
        .send(Message::QuantityChanged(quantity.into()))
        .await;
    (sim, harness)
}

async fn type_block(harness: &mut Harness, values: &[&str]) {
    for (offset, value) in values.iter().enumerate() {
        harness
            .send(Message::BlockValueChanged(offset, (*value).into()))
            .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_output_display_becomes_the_editor_of_a_block_write() {
    let (_sim, harness) = block_write("10", "6").await;

    // The request sizes the block like a read; the values are not asked for
    // there, and neither is a single write's value.
    assert!(harness.shows("Start address"));
    assert!(harness.shows("Quantity"));
    assert!(!harness.shows("Value"));
    assert!(!harness.shows("Poll interval (ms)"));
    assert!(harness.shows("Write"));
    assert!(harness.shows("Holding registers"));
    // The output display has a cell for every register, labelled by its address.
    assert!(harness.shows("6 to write · Tab next · Ctrl+Tab back"));
    assert!(harness.shows("10"));
    let pdu = harness.app.request().unwrap().pdu();
    assert!(harness.shows(&format!(
        "Set registers 10–15 · PDU {}",
        view::format::pdu_preview(&pdu)
    )));
    harness.snapshot("26-block-editor");
}

#[tokio::test(flavor = "multi_thread")]
async fn cells_default_to_zero_and_keep_what_was_typed() {
    let (_sim, mut harness) = block_write("0", "3").await;
    assert_eq!(
        harness.app.request.block_value(0, RegisterFormat::Unsigned),
        "0"
    );
    assert_eq!(
        harness.app.request.block_value(2, RegisterFormat::Unsigned),
        "0"
    );
    assert_eq!(harness.app.request().unwrap().pdu().len(), 12);

    type_block(&mut harness, &["7", "0x10", "300"]).await;
    assert_eq!(
        harness.app.request().unwrap().pdu(),
        [0x10, 0, 0, 0, 3, 6, 0, 7, 0, 0x10, 0x01, 0x2C]
    );

    // Fewer registers drop the last cells from the request, but not from
    // memory: growing again brings them back, and new ones start at zero.
    harness.send(Message::QuantityChanged("2".into())).await;
    assert_eq!(harness.app.request().unwrap().quantity(), 2);
    harness.send(Message::QuantityChanged("4".into())).await;
    let request = harness.app.request().unwrap();
    assert_eq!(request.pdu()[6..], [0, 7, 0, 0x10, 0x01, 0x2C, 0, 0]);

    // The values follow their position, not their address.
    harness.send(Message::AddressChanged("20".into())).await;
    assert_eq!(
        harness.app.request().unwrap().pdu()[6..],
        [0, 7, 0, 0x10, 0x01, 0x2C, 0, 0]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_block_is_written_from_the_start_address() {
    let (sim, mut harness) = block_write("10", "4").await;
    type_block(&mut harness, &["1", "0xBEEF", "65535", "0"]).await;

    harness.click("Write").await;

    assert_eq!(&sim.holding_registers()[9..15], [5, 1, 0xBEEF, 65535, 0, 5]);
    assert_eq!(harness.app.log.successes(), 1);
    assert!(logged(&harness, "Write Multiple Registers"));
    assert!(logged(
        &harness,
        "start=10 quantity=4 values=1 48879 65535 0"
    ));
    assert!(
        harness.app.banner.is_none(),
        "the log confirms a good write"
    );
    assert!(!harness.app.in_flight);
    // The editor keeps its values, so the write can be repeated or adjusted.
    assert_eq!(
        harness.app.request.block_value(1, RegisterFormat::Unsigned),
        "0xBEEF"
    );
    harness.snapshot("27-block-written");

    // The widest block allowed.
    harness.send(Message::AddressChanged("0".into())).await;
    harness.send(Message::QuantityChanged("123".into())).await;
    assert!(harness.app.request().is_ok());
    harness.send(Message::QuantityChanged("124".into())).await;
    assert!(harness.app.request().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cell_the_register_cannot_hold_blocks_the_write() {
    let (sim, mut harness) = block_write("10", "3").await;
    type_block(&mut harness, &["1", "70000", "3"]).await;

    let error = harness.app.request().unwrap_err().to_string();
    assert!(error.contains("register 11"), "names the cell: {error}");
    // The summary says what is wrong and the button does nothing.
    assert!(harness.shows(&error));
    let mut ui = harness.ui();
    ui.click("Write").unwrap();
    assert_eq!(ui.into_messages().count(), 0);
    assert_eq!(sim.holding_registers(), vec![5; 32]);

    for bad in ["", "-1", "on", "0x10000"] {
        harness
            .send(Message::BlockValueChanged(1, bad.into()))
            .await;
        assert!(harness.app.request().is_err(), "{bad:?}");
    }
    harness
        .send(Message::BlockValueChanged(1, "2".into()))
        .await;
    assert!(harness.app.request().is_ok());
    assert_eq!(harness.app.log.successes(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_does_not_fit_the_slave_is_logged_and_reported() {
    let (sim, mut harness) = block_write("30", "4").await;
    type_block(&mut harness, &["1", "2", "3", "4"]).await;

    harness.click("Write").await;

    // The slave refuses the whole block, not just the part past its table.
    assert_eq!(sim.holding_registers(), vec![5; 32]);
    assert!(harness.app.is_connected());
    assert_eq!(harness.app.log.failures(), 1);
    assert!(harness.app.banner.is_some());
    assert!(!harness.app.in_flight);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_cannot_run_past_the_address_space() {
    let (_sim, harness) = block_write("65535", "2").await;
    assert!(harness.app.request().is_err());
    assert!(harness.shows("Write"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_editor_asks_for_a_valid_block_first() {
    let (_sim, mut harness) = block_write("0", "").await;
    assert!(harness.shows("Set a valid start address and quantity to edit the values to write."));

    harness.send(Message::QuantityChanged("2".into())).await;
    harness.send(Message::AddressChanged("x".into())).await;
    assert!(harness.shows("Set a valid start address and quantity to edit the values to write."));

    harness.send(Message::AddressChanged("0".into())).await;
    assert!(!harness.shows("Set a valid start address and quantity to edit the values to write."));
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_show_their_readout_again_after_a_block_write() {
    let (_sim, mut harness) = block_write("0", "2").await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.click("Read").await;

    assert!(harness.app.readout.is_some());
    assert!(harness.shows("2 registers"));
    assert!(!harness.shows("to write"));
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_in_a_cell_reaches_the_form_and_enter_moves_on() {
    let (_sim, mut harness) = block_write("0", "3").await;
    type_block(&mut harness, &["0", "777", "0"]).await;

    let messages: Vec<_> = {
        let mut ui = harness.ui();
        ui.click("777").unwrap();
        let _ = ui.typewrite("1");
        ui.into_messages().collect()
    };
    let [Message::BlockValueChanged(1, typed)] = messages.as_slice() else {
        panic!("unexpected {messages:?}");
    };
    let typed = typed.clone();
    // The click put the cursor inside the value, so the digit went in there.
    assert!(typed.len() == 4 && typed.contains('1'), "{typed}");
    for message in messages {
        harness.send(message).await;
    }
    assert_eq!(
        harness.app.request.block_value(1, RegisterFormat::Unsigned),
        typed
    );
    // Only that cell changed.
    assert_eq!(
        harness.app.request.block_value(0, RegisterFormat::Unsigned),
        "0"
    );

    let messages: Vec<_> = {
        let mut ui = harness.ui();
        ui.click(typed.as_str()).unwrap();
        ui.tap_key(iced::keyboard::key::Named::Enter);
        ui.into_messages().collect()
    };
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, Message::BlockValueSubmitted(1))),
        "{messages:?}"
    );
    // Moving on writes nothing.
    for message in messages {
        harness.send(message).await;
    }
    assert_eq!(harness.app.log.successes(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_the_format_converts_what_was_typed() {
    let (_sim, mut harness) = block_write("0", "3").await;
    type_block(&mut harness, &["300", "0xFF", "7"]).await;
    let cells = |harness: &Harness| -> Vec<String> {
        let format = harness.app.display.register_format;
        (0..3)
            .map(|offset| harness.app.request.block_value(offset, format))
            .collect()
    };
    let pdu = harness.app.request().unwrap().pdu();
    assert_eq!(cells(&harness), ["300", "0xFF", "7"]);

    for (format, expected) in [
        (RegisterFormat::Hex, ["0x012C", "0x00FF", "0x0007"]),
        (
            RegisterFormat::Binary,
            [
                "00000001 00101100",
                "00000000 11111111",
                "00000000 00000111",
            ],
        ),
        (RegisterFormat::Signed, ["300", "255", "7"]),
        (RegisterFormat::Unsigned, ["300", "255", "7"]),
    ] {
        harness.send(Message::RegisterFormatSelected(format)).await;
        assert_eq!(cells(&harness), expected, "{format:?}");
        // The same registers are written whatever they are shown as.
        assert_eq!(harness.app.request().unwrap().pdu(), pdu, "{format:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_is_typed_in_the_chosen_format_and_written_as_numbers() {
    let (sim, mut harness) = block_write("4", "4").await;
    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Hex))
        .await;
    // Cells nobody edited are zero, shown the way the format shows zero.
    assert_eq!(
        harness.app.request.block_value(0, RegisterFormat::Hex),
        "0x0000"
    );
    type_block(&mut harness, &["BEEF", "0x10", "ff"]).await;
    harness.snapshot("28-block-editor-hex");

    harness.click("Write").await;
    assert_eq!(
        &sim.holding_registers()[3..9],
        [5, 0xBEEF, 0x10, 0xFF, 0, 5]
    );

    // Signed cells take negative numbers, written as two's complement.
    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Signed))
        .await;
    assert_eq!(
        harness.app.request.block_value(0, RegisterFormat::Signed),
        "-16657"
    );
    type_block(&mut harness, &["-1", "-32768", "32767", "0"]).await;
    harness.click("Write").await;
    assert_eq!(&sim.holding_registers()[4..8], [0xFFFF, 0x8000, 0x7FFF, 0]);

    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Binary))
        .await;
    type_block(&mut harness, &["00000001 00000010", "0b11", "1", "0"]).await;
    harness.snapshot("29-block-editor-binary");
    harness.click("Write").await;
    assert_eq!(&sim.holding_registers()[4..8], [0x0102, 3, 1, 0]);
    assert_eq!(harness.app.log.successes(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cell_that_is_not_a_number_stays_wrong_across_formats() {
    let (sim, mut harness) = block_write("0", "2").await;
    type_block(&mut harness, &["12", "twelve"]).await;
    assert!(harness.app.request().is_err());

    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Hex))
        .await;
    // The good cell moved with the format, the other had nothing to move.
    assert_eq!(
        harness.app.request.block_value(0, RegisterFormat::Hex),
        "0x000C"
    );
    assert_eq!(
        harness.app.request.block_value(1, RegisterFormat::Hex),
        "twelve"
    );
    let error = harness.app.request().unwrap_err().to_string();
    assert!(error.contains("register 1"), "{error}");
    assert!(harness.shows(&error));
    assert_eq!(sim.holding_registers(), vec![5; 32]);
}

/// A connected harness with function 15 selected, to write `quantity` coils
/// from `address` on a slave whose coils are all ON.
async fn coil_block_write(address: &str, quantity: &str) -> (Slave, Harness) {
    let sim = slave(SimConfig {
        coils: vec![true; 64],
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;
    harness
        .send(Message::FunctionSelected(FunctionCode::WriteMultipleCoils))
        .await;
    harness.send(Message::AddressChanged(address.into())).await;
    harness
        .send(Message::QuantityChanged(quantity.into()))
        .await;
    (sim, harness)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_output_display_becomes_the_editor_of_a_coil_block_write() {
    let (_sim, mut harness) = coil_block_write("10", "10").await;

    // Sized like a read, with the states asked for in the output display.
    assert!(harness.shows("Start address"));
    assert!(harness.shows("Quantity"));
    assert!(!harness.shows("Value"));
    assert!(!harness.shows("Poll interval (ms)"));
    assert!(harness.shows("Write"));
    assert!(harness.shows("Coils"));
    assert!(harness.shows("10 to write · click a coil to flip it"));
    assert!(harness.shows("All ON"));
    assert!(harness.shows("All OFF"));
    // Every coil starts OFF.
    let pdu = harness.app.request().unwrap().pdu();
    assert_eq!(pdu, [0x0F, 0x00, 0x0A, 0x00, 0x0A, 0x02, 0x00, 0x00]);
    assert!(harness.shows(&format!(
        "Set coils 10–19 · 0 ON · PDU {}",
        view::format::pdu_preview(&pdu)
    )));
    harness.snapshot("35-coil-block-editor");

    // Clicking a coil flips it, and the request follows.
    harness.click("OFF").await;
    assert!(harness.app.request.coil_block_value(0));
    assert!(!harness.app.request.coil_block_value(1));
    harness.click("OFF").await;
    assert!(harness.app.request.coil_block_value(1));
    assert_eq!(harness.app.request().unwrap().pdu()[6..], [0b11, 0]);
    harness.send(Message::BlockCoilToggled(0)).await;
    assert!(!harness.app.request.coil_block_value(0));
    harness.snapshot("36-coil-block-editor-set");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_coil_block_is_written_whole() {
    let (sim, mut harness) = coil_block_write("3", "10").await;
    for offset in [0, 2, 3, 9] {
        harness.send(Message::BlockCoilToggled(offset)).await;
    }

    harness.click("Write").await;

    // Coils 3..13 take the states; the neighbours keep what they had.
    let coils = sim.coils();
    let written: Vec<bool> = coils[3..13].to_vec();
    assert_eq!(
        written,
        [
            true, false, true, true, false, false, false, false, false, true
        ]
    );
    assert!(coils[..3].iter().all(|&on| on));
    assert!(coils[13..].iter().all(|&on| on));
    assert_eq!(harness.app.log.successes(), 1);
    assert!(logged(&harness, "Write Multiple Coils"));
    assert!(logged(&harness, "start=3 quantity=10 values=1011000001"));
    assert!(harness.app.banner.is_none());
    assert!(harness.app.polling.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn all_on_and_all_off_set_every_coil_of_the_block() {
    let (_sim, mut harness) = coil_block_write("0", "12").await;

    harness.click("All ON").await;
    assert!((0..12).all(|offset| harness.app.request.coil_block_value(offset)));
    assert_eq!(harness.app.request().unwrap().pdu()[6..], [0xFF, 0x0F]);

    harness.send(Message::BlockCoilToggled(5)).await;
    harness.click("All OFF").await;
    assert!((0..12).all(|offset| !harness.app.request.coil_block_value(offset)));

    // Only the coils of the block are set; the rest wait for a longer one.
    harness.send(Message::QuantityChanged("4".into())).await;
    harness.click("All ON").await;
    harness.send(Message::QuantityChanged("8".into())).await;
    assert_eq!(harness.app.request().unwrap().pdu()[6..], [0b0000_1111]);
}

#[tokio::test(flavor = "multi_thread")]
async fn coil_states_survive_resizing_the_block() {
    let (_sim, mut harness) = coil_block_write("0", "8").await;
    harness.send(Message::BlockCoilToggled(6)).await;

    harness.send(Message::QuantityChanged("4".into())).await;
    assert_eq!(harness.app.request().unwrap().pdu()[6..], [0]);
    harness.send(Message::QuantityChanged("8".into())).await;
    assert_eq!(harness.app.request().unwrap().pdu()[6..], [0b0100_0000]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_coil_block_is_limited_to_what_one_request_carries() {
    let (_sim, mut harness) = coil_block_write("0", "1968").await;
    assert!(harness.app.request().is_ok());

    for bad in ["1969", "0", "x"] {
        harness.send(Message::QuantityChanged(bad.into())).await;
        assert!(harness.app.request().is_err(), "{bad:?}");
    }
    // Past the last address.
    harness.send(Message::QuantityChanged("2".into())).await;
    harness.send(Message::AddressChanged("65535".into())).await;
    assert!(harness.app.request().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_coil_block_is_reported_and_changes_nothing() {
    let (sim, mut harness) = coil_block_write("63", "2").await;
    harness.send(Message::BlockCoilsFilled(false)).await;
    harness.send(Message::BlockCoilToggled(0)).await;

    harness.click("Write").await;

    assert_eq!(sim.coils(), vec![true; 64]);
    assert!(harness.app.banner.is_some());
    assert!(harness.app.is_connected());
}

/// A connected harness with function 23 selected on a slave whose registers
/// hold 100..132. The read is `read_quantity` registers from `read_address`;
/// the write is `write_quantity` registers from `write_address`.
async fn read_write(
    read_address: &str,
    read_quantity: &str,
    write_address: &str,
    write_quantity: &str,
) -> (Slave, Harness) {
    let sim = slave(SimConfig {
        holding_registers: (100..132).collect(),
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadWriteMultipleRegisters,
        ))
        .await;
    for message in [
        Message::AddressChanged(read_address.into()),
        Message::QuantityChanged(read_quantity.into()),
        Message::WriteAddressChanged(write_address.into()),
        Message::WriteQuantityChanged(write_quantity.into()),
    ] {
        harness.send(message).await;
    }
    (sim, harness)
}

fn read_registers_of(harness: &Harness) -> (u16, Vec<u16>) {
    match &harness.app.readout.as_ref().unwrap().values {
        modbust_core::function::Values::Registers(registers) => {
            (registers.start(), registers.values().to_vec())
        }
        other => panic!("unexpected readout {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_write_shows_what_it_writes_and_what_it_reads() {
    let (_sim, mut harness) = read_write("4", "6", "6", "3").await;

    for label in [
        "Read address",
        "Read quantity",
        "Write address",
        "Write quantity",
        "Write/Read",
        "Holding registers to write",
        "Holding registers read",
    ] {
        assert!(harness.shows(label), "{label}");
    }
    assert!(!harness.shows("Poll interval (ms)"));
    assert!(!harness.shows("Value"));
    // Side by side: what is written on the left, what is read on the right.
    {
        let mut ui = harness.ui();
        let write = ui.find("Holding registers to write").unwrap().bounds();
        let read = ui.find("Holding registers read").unwrap().bounds();
        assert!(read.x > write.x);
        assert_eq!(read.y, write.y);
    }
    let pdu = harness.app.request().unwrap().pdu();
    assert_eq!(pdu[..10], [0x17, 0, 4, 0, 6, 0, 6, 0, 3, 6]);
    assert!(harness.shows(&format!(
        "Set registers 6–8, then read 4–9 · PDU {}",
        view::format::pdu_preview(&pdu)
    )));
    harness.snapshot("37-read-write-editor");

    type_block(&mut harness, &["1", "2", "3"]).await;
    harness.click("Write/Read").await;
    harness.snapshot("38-read-write-result");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_write_writes_first_and_shows_the_read_as_holding_registers() {
    let (sim, mut harness) = read_write("4", "6", "6", "3").await;
    type_block(&mut harness, &["1", "2", "3"]).await;

    harness.click("Write/Read").await;

    assert_eq!(&sim.holding_registers()[5..10], [105, 1, 2, 3, 109]);
    // The read overlaps the write and shows it.
    assert_eq!(
        read_registers_of(&harness),
        (4, vec![104, 105, 1, 2, 3, 109])
    );
    let readout = harness.app.readout.as_ref().unwrap();
    assert_eq!(readout.function, FunctionCode::ReadHoldingRegisters);
    assert_eq!(harness.app.log.successes(), 1);
    assert!(logged(&harness, "Read/Write Multiple Registers"));
    assert!(logged(&harness, "write start=6 quantity=3 values=1 2 3"));
    assert!(harness.app.banner.is_none());
    assert!(harness.app.polling.is_none());
    assert!(harness.shows("6 registers"));

    // It is never repeated on its own.
    harness.send(Message::TogglePolling(true)).await;
    assert!(harness.app.polling.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_registers_a_read_write_read_can_be_written_one_by_one() {
    let (sim, mut harness) = read_write("0", "4", "10", "1").await;
    harness.click("Write/Read").await;
    assert_eq!(read_registers_of(&harness), (0, vec![100, 101, 102, 103]));

    harness.send(Message::RegisterMenuOpened(2)).await;
    harness
        .send(Message::RegisterMenuValueChanged("77".into()))
        .await;
    harness.send(Message::RegisterMenuSubmitted).await;

    assert_eq!(sim.holding_registers()[2], 77);
    // The readout was read again, with the register now changed.
    assert_eq!(read_registers_of(&harness).1, [100, 101, 77, 103]);
    assert!(harness.app.readout.as_ref().unwrap().changed(2));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_write_is_limited_to_what_one_request_carries() {
    let (_sim, mut harness) = read_write("0", "125", "0", "121").await;
    assert!(harness.app.request().is_ok());

    harness.send(Message::QuantityChanged("126".into())).await;
    assert!(harness.app.request.quantity().is_err());
    assert!(harness.app.request().is_err());
    harness.send(Message::QuantityChanged("125".into())).await;

    harness
        .send(Message::WriteQuantityChanged("122".into()))
        .await;
    assert!(harness.app.request.write_quantity().is_err());
    assert!(harness.app.request().is_err());
    // A write of 123 is fine for function 16 but not here.
    harness
        .send(Message::WriteQuantityChanged("0".into()))
        .await;
    assert!(harness.app.request().is_err());

    harness
        .send(Message::WriteQuantityChanged("2".into()))
        .await;
    harness
        .send(Message::WriteAddressChanged("65535".into()))
        .await;
    assert!(
        harness.app.request().is_err(),
        "runs past the last register"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_write_that_does_not_fit_is_reported_and_changes_nothing() {
    let (sim, mut harness) = read_write("31", "2", "0", "1").await;
    type_block(&mut harness, &["9"]).await;

    harness.click("Write/Read").await;

    assert_eq!(sim.holding_registers(), (100..132).collect::<Vec<u16>>());
    assert!(harness.app.banner.is_some());
    assert!(harness.app.is_connected());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_write_takes_floats_like_a_block_write() {
    let (sim, mut harness) = read_write("0", "4", "2", "4").await;
    harness.send(Message::RegisterFormatSelected(FLOAT)).await;
    assert_eq!(harness.app.request.block_cells(FLOAT), 2);
    type_block(&mut harness, &["1.5", "-123.456"]).await;

    harness.click("Write/Read").await;

    assert_eq!(
        sim.holding_registers()[..6],
        [100, 101, 0x3FC0, 0, 0xC2F6, 0xE979]
    );
    assert_eq!(read_registers_of(&harness).1, [100, 101, 0x3FC0, 0]);

    // Two registers per value, so an odd write quantity does not divide.
    harness
        .send(Message::WriteQuantityChanged("3".into()))
        .await;
    assert!(harness.app.request().is_err());
    assert_eq!(harness.app.request.block_cells(FLOAT), 1);
}

const FLOAT: RegisterFormat = RegisterFormat::Float(FloatOrder::Abcd);

/// A connected harness that has read `quantity` holding registers from
/// `address` of a slave holding `registers`.
async fn read_registers(registers: Vec<u16>, address: &str, quantity: &str) -> (Slave, Harness) {
    let sim = slave(SimConfig {
        holding_registers: registers,
        ..SimConfig::default()
    });
    let mut harness = Harness::new().await;
    harness.fill_connection("Bench", &sim).await;
    harness.click("Connect").await;
    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    harness.send(Message::AddressChanged(address.into())).await;
    harness
        .send(Message::QuantityChanged(quantity.into()))
        .await;
    harness.click("Read").await;
    (sim, harness)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_float_is_shown_across_the_two_registers_it_takes() {
    // 1.0, -123.456, 3.14 and a pair of zeros, high register first.
    let registers = vec![0x3F80, 0, 0xC2F6, 0xE979, 0x4048, 0xF5C3, 0, 0];
    let (_sim, mut harness) = read_registers(registers, "0", "8").await;
    assert!(!harness.shows("1.0"));

    harness.send(Message::RegisterFormatSelected(FLOAT)).await;
    for float in ["1.0", "-123.456", "3.14", "0.0"] {
        assert!(harness.shows(float), "{float}");
    }
    // A float replaces its two registers, not each of them.
    assert!(!harness.shows("16256"));
    harness.snapshot("30-float-read");

    // The same registers, with their words the other way round.
    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Float(
            FloatOrder::Cdab,
        )))
        .await;
    assert!(!harness.shows("1.0"));
    assert!(!harness.shows("3.14"));
}

#[tokio::test(flavor = "multi_thread")]
async fn floats_are_paired_from_the_address_that_was_read() {
    // Read three registers from 1: one float, and a register left over.
    let registers = vec![9, 0x3F80, 0, 0xC2F6, 7];
    let (_sim, mut harness) = read_registers(registers, "1", "3").await;
    harness.send(Message::RegisterFormatSelected(FLOAT)).await;

    assert!(harness.shows("1.0"));
    assert!(harness.shows("—"), "the odd register has no partner");
    assert!(!harness.shows("-123.456"));
    harness.snapshot("31-float-odd-read");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_float_is_written_to_two_registers_from_the_menu() {
    let (sim, mut harness) = read_registers(vec![0x3F80, 0, 0xC2F6, 0xE979], "0", "4").await;
    harness.send(Message::RegisterFormatSelected(FLOAT)).await;

    // The second float starts at register 2.
    harness.send(Message::RegisterMenuOpened(2)).await;
    let menu = harness.app.register_menu.as_ref().unwrap();
    assert_eq!((menu.address, menu.value.as_str()), (2, "-123.456"));
    assert!(harness.shows("Registers 2–3"));
    harness.snapshot("32-float-menu");

    harness
        .send(Message::RegisterMenuValueChanged("1.5".into()))
        .await;
    harness.send(Message::RegisterMenuSubmitted).await;

    // 1.5 is 0x3FC00000.
    assert_eq!(sim.holding_registers()[..4], [0x3F80, 0, 0x3FC0, 0]);
    assert!(logged(&harness, "Write Multiple Registers"));
    assert!(harness.app.register_menu.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_that_is_not_a_float_is_not_written_from_the_menu() {
    let (sim, mut harness) = read_registers(vec![1, 2, 3, 4], "0", "4").await;
    harness.send(Message::RegisterFormatSelected(FLOAT)).await;
    harness.send(Message::RegisterMenuOpened(0)).await;
    let writes = harness.app.log.successes();

    for bad in ["", "one", "1e50", "0x3F800000"] {
        harness
            .send(Message::RegisterMenuValueChanged(bad.into()))
            .await;
        harness.send(Message::RegisterMenuSubmitted).await;
        assert!(harness.app.register_menu.is_some(), "{bad:?}");
    }
    assert_eq!(harness.app.log.successes(), writes);
    assert_eq!(sim.holding_registers()[..4], [1, 2, 3, 4]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_of_floats_has_a_cell_for_every_two_registers() {
    let (sim, mut harness) = block_write("2", "4").await;
    harness.send(Message::RegisterFormatSelected(FLOAT)).await;
    assert_eq!(harness.app.request.block_cells(FLOAT), 2);
    assert_eq!(harness.app.request.block_value(1, FLOAT), "0.0");

    type_block(&mut harness, &["1.5", "-123.456"]).await;
    harness.snapshot("33-float-block-editor");
    harness.click("Write").await;

    assert_eq!(
        sim.holding_registers()[1..7],
        [5, 0x3FC0, 0, 0xC2F6, 0xE979, 5]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn floats_need_a_whole_number_of_registers_to_write() {
    let (sim, mut harness) = block_write("0", "3").await;
    harness.send(Message::RegisterFormatSelected(FLOAT)).await;

    assert_eq!(harness.app.request.block_cells(FLOAT), 1);
    assert!(harness.app.request().is_err());
    harness.snapshot("34-float-odd-block-editor");
    // Nothing to press: Write is not offered for a request that cannot be sent.
    assert_eq!(sim.holding_registers(), vec![5; 32]);

    harness.send(Message::QuantityChanged("4".into())).await;
    assert!(harness.app.request().is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_to_floats_regroups_what_was_typed() {
    let (_sim, mut harness) = block_write("0", "4").await;
    type_block(&mut harness, &["16256", "0", "1", "2"]).await;
    let pdu = harness.app.request().unwrap().pdu();
    let cells = |harness: &Harness, format| -> Vec<String> {
        (0..harness.app.request.block_cells(format))
            .map(|cell| harness.app.request.block_value(cell, format))
            .collect()
    };

    // 16256 and 0 are 0x3F80 and 0, the high and low half of 1.0.
    harness.send(Message::RegisterFormatSelected(FLOAT)).await;
    let floats = cells(&harness, FLOAT);
    assert_eq!(floats.len(), 2);
    assert_eq!(floats[0], "1.0");
    assert_eq!(harness.app.request().unwrap().pdu(), pdu);

    // Between float orders the registers stay and the numbers change.
    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Float(
            FloatOrder::Cdab,
        )))
        .await;
    assert_eq!(harness.app.request().unwrap().pdu(), pdu);

    harness
        .send(Message::RegisterFormatSelected(RegisterFormat::Hex))
        .await;
    assert_eq!(
        cells(&harness, RegisterFormat::Hex),
        ["0x3F80", "0x0000", "0x0001", "0x0002"]
    );
    assert_eq!(harness.app.request().unwrap().pdu(), pdu);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cell_that_is_not_a_float_is_empty_once_registers_are_regrouped() {
    let (_sim, mut harness) = block_write("0", "4").await;
    type_block(&mut harness, &["7", "oops", "9", "10"]).await;

    harness.send(Message::RegisterFormatSelected(FLOAT)).await;
    // The first pair holds a register nobody could read; the second is fine.
    assert!(harness.app.request().is_err());
    assert_eq!(harness.app.request.block_value(0, FLOAT), "");
    assert_ne!(harness.app.request.block_value(1, FLOAT), "");
}

/// How many actions the runtime is asked to perform for `message`.
async fn actions(harness: &mut Harness, message: Message) -> usize {
    match task::into_stream(harness.app.update(message)) {
        Some(stream) => stream.count().await,
        None => 0,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tab_moves_the_focus_within_the_block() {
    let (_sim, mut harness) = block_write("0", "3").await;

    // From a cell: focus the next one and select what it holds.
    let next = Message::BlockTabFrom {
        focused: Some(2),
        back: false,
    };
    assert_eq!(actions(&mut harness, next).await, 2);
    let back = Message::BlockTabFrom {
        focused: Some(0),
        back: true,
    };
    assert_eq!(actions(&mut harness, back).await, 2);

    // From any other field, Tab moves along the fields instead.
    let elsewhere = Message::BlockTabFrom {
        focused: None,
        back: false,
    };
    assert_eq!(actions(&mut harness, elsewhere).await, 1);

    // Moving around changes nothing.
    assert_eq!(harness.app.log.successes(), 0);
    assert_eq!(
        harness.app.request.block_value(0, RegisterFormat::Unsigned),
        "0"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn tab_does_nothing_outside_a_block_write() {
    let (_sim, mut harness) = read_eight_registers().await;
    assert_eq!(
        actions(&mut harness, Message::BlockTab { back: false }).await,
        0
    );
}

/// A harness with a saved device and, saved as "Setpoints", a read of holding
/// registers 4–9 in four hexadecimal columns.
async fn with_template(store: DeviceStore, sim: &Slave) -> Harness {
    let mut harness = Harness::with_store(store).await;
    harness.fill_connection("Bench", sim).await;
    harness.click("Save").await;
    for message in [
        Message::ToggleConnection,
        Message::FunctionSelected(FunctionCode::ReadHoldingRegisters),
        Message::AddressChanged("4".into()),
        Message::QuantityChanged("6".into()),
        Message::ColumnsChanged("4".into()),
        Message::RegisterFormatSelected(RegisterFormat::Hex),
    ] {
        harness.send(message).await;
    }
    harness.click_icon("save-template-as").await;
    harness
        .send(Message::TemplateNameChanged("Setpoints".into()))
        .await;
    harness.click_icon("save-template").await;
    harness
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_is_saved_as_a_template_of_the_device() {
    let sim = slave(SimConfig::default());
    let harness = with_template(DeviceStore::in_memory().await.unwrap(), &sim).await;

    let device = harness.app.selected.unwrap();
    let saved = harness.store().templates(device).await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Setpoints");
    assert_eq!(saved[0].function, FunctionCode::ReadHoldingRegisters);
    assert_eq!((saved[0].address, saved[0].quantity), (4, 6));
    assert_eq!((saved[0].columns, saved[0].format.as_str()), (4, "hex"));

    // It is now the request that is open, and its name is in the header.
    assert_eq!(harness.app.template, Some(saved[0].id));
    assert!(harness.app.template_name.is_none());
    assert_eq!(harness.app.request_name(), "Setpoints");
    assert!(!harness.app.is_modified());
}

#[tokio::test(flavor = "multi_thread")]
async fn selecting_a_template_fills_the_request_in() {
    let sim = slave(SimConfig::default());
    let store = DeviceStore::in_memory().await.unwrap();
    with_template(store.clone(), &sim).await;

    // The next launch opens a new request, with the template in the sidebar.
    let mut harness = Harness::with_store(store).await;
    assert!(harness.app.template.is_none());
    assert_eq!(harness.app.request_name(), "New request");
    for message in [
        Message::FunctionSelected(FunctionCode::ReadCoils),
        Message::RegisterFormatSelected(RegisterFormat::Signed),
        Message::FitColumnsToggled(true),
    ] {
        harness.send(message).await;
    }

    // Listed in the sidebar, below the devices.
    {
        let mut ui = harness.ui();
        let device = ui.find("Bench").unwrap().bounds();
        let template = ui.find("Setpoints").unwrap().bounds();
        assert!(template.y > device.y);
        assert!(template.x < ui.find("Start address").unwrap().bounds().x);
    }
    harness.click("Setpoints").await;

    let app = &harness.app;
    assert_eq!(app.request.function, FunctionCode::ReadHoldingRegisters);
    assert_eq!(app.request.address, "4");
    assert_eq!(app.request.quantity, "6");
    assert_eq!(app.display.columns, "4");
    assert!(!app.display.fit_columns);
    assert_eq!(app.display.register_format, RegisterFormat::Hex);
    assert!(!app.differs_from_template(app.selected_template().unwrap()));
    harness.click("Read").await;
    harness.snapshot("39-templates");
    let (start, values) = read_registers_of(&harness);
    assert_eq!((start, values.len()), (4, 6));

    // Back to a new request, which starts from the default range: from the
    // sidebar, or with the plus in the request panel.
    let saved = harness.app.templates[0].id;
    for from_panel in [false, true] {
        harness.send(Message::SelectTemplate(saved)).await;
        if from_panel {
            harness.click_icon("new-request").await;
        } else {
            harness.click("New request").await;
        }
        assert!(harness.app.template.is_none());
        assert_eq!(harness.app.request_name(), "New request");
        assert_eq!(harness.app.request.address, "0");
        assert_eq!(harness.app.request.quantity, "16");
        assert_eq!(harness.app.display.columns, "10");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_overwrites_the_template_and_saving_as_adds_one() {
    let sim = slave(SimConfig::default());
    let mut harness = with_template(DeviceStore::in_memory().await.unwrap(), &sim).await;
    let device = harness.app.selected.unwrap();
    let original = harness.app.template;

    // Nothing to save until something changes.
    assert!(harness.press_icon("save-template").is_empty());
    harness.send(Message::AddressChanged("0x10".into())).await;
    assert!(harness.app.is_modified());
    harness.click_icon("save-template").await;
    assert!(!harness.app.is_modified());
    let saved = harness.store().templates(device).await.unwrap();
    assert_eq!((saved.len(), saved[0].address), (1, 16));
    assert_eq!(harness.app.template, original);

    harness.send(Message::AddressChanged("20".into())).await;
    harness.click_icon("save-template-as").await;
    harness.snapshot("40-template-name");
    // A name that is taken is refused and can be corrected.
    harness
        .send(Message::TemplateNameChanged("setpoints".into()))
        .await;
    harness.send(Message::TemplateNameSubmitted).await;
    assert!(harness.app.banner.is_some());
    assert!(harness.app.template_name.is_some());
    harness
        .send(Message::TemplateNameChanged("Alarms".into()))
        .await;
    harness.send(Message::TemplateNameSubmitted).await;
    assert!(harness.app.banner.is_none(), "the earlier error is gone");

    let saved = harness.store().templates(device).await.unwrap();
    let saved: Vec<_> = saved.iter().map(|t| (t.name.as_str(), t.address)).collect();
    assert_eq!(saved, [("Alarms", 20), ("Setpoints", 16)]);
    assert_eq!(harness.app.selected_template().unwrap().name, "Alarms");
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_a_new_request_asks_for_a_name_which_can_be_cancelled() {
    let sim = slave(SimConfig::default());
    let mut harness = with_template(DeviceStore::in_memory().await.unwrap(), &sim).await;
    harness.send(Message::NewRequest).await;

    harness.click_icon("save-template").await;
    assert!(harness.app.template_name.is_some());
    // Without a name there is nothing to save. The first "Save" is the device's,
    // which is folded away, so the icon is the only one.
    assert!(harness.press_icon("save-template").is_empty());

    harness.click("Cancel").await;
    assert!(harness.app.template_name.is_none());
    assert_eq!(harness.app.templates.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_requests_are_filtered_by_name() {
    let sim = slave(SimConfig::default());
    let mut harness = with_template(DeviceStore::in_memory().await.unwrap(), &sim).await;
    harness.click_icon("save-template-as").await;
    harness
        .send(Message::TemplateNameChanged("Pump Alarms".into()))
        .await;
    harness.click_icon("save-template").await;

    // Typing in the field filters.
    let typed: Vec<_> = {
        let mut ui = harness.ui();
        ui.click(iced::widget::Id::new("request-filter")).unwrap();
        let _ = ui.typewrite("A");
        ui.into_messages().collect()
    };
    for message in typed {
        harness.send(message).await;
    }
    assert_eq!(harness.app.request_filter, "A");

    // Any part of the name, in any case. A new request is not a saved one, so it
    // stays.
    harness
        .send(Message::RequestFilterChanged("mP aLa".into()))
        .await;
    assert!(harness.shows("Pump Alarms"));
    assert!(!harness.shows("Setpoints"));
    assert!(harness.shows("New request"));
    harness.snapshot("42-request-filter");

    // Wildcards of the database are ordinary characters.
    harness
        .send(Message::RequestFilterChanged("%".into()))
        .await;
    assert!(!harness.shows("Pump Alarms"));
    assert!(!harness.shows("Setpoints"));

    // Saving a request the filter would hide clears the filter.
    harness.click_icon("save-template-as").await;
    harness
        .send(Message::TemplateNameChanged("Levels".into()))
        .await;
    harness.click_icon("save-template").await;
    assert!(harness.app.request_filter.is_empty());
    assert!(harness.shows("Setpoints"));

    // The filter does not carry over to another device.
    harness
        .send(Message::RequestFilterChanged("set".into()))
        .await;
    harness.send(Message::NewDevice).await;
    assert!(harness.app.request_filter.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn templates_follow_the_selected_device() {
    let sim = slave(SimConfig::default());
    let mut harness = with_template(DeviceStore::in_memory().await.unwrap(), &sim).await;
    let first = harness.app.selected.unwrap();

    // Without a saved device there is nothing to bind a template to.
    harness.send(Message::NewDevice).await;
    assert!(harness.app.templates.is_empty());
    assert!(harness.app.template.is_none());
    assert!(harness.press_icon("save-template-as").is_empty());

    harness.fill_connection("Other", &sim).await;
    harness.click("Save").await;
    assert!(harness.app.templates.is_empty());

    harness.send(Message::SelectDevice(first)).await;
    assert_eq!(harness.app.templates.len(), 1);
    assert!(harness.app.template.is_none(), "opens a new request");

    // A list that arrives late, for a device no longer selected, is dropped.
    let late = harness.store().templates(first).await.unwrap();
    harness.send(Message::NewDevice).await;
    harness
        .send(Message::TemplatesLoaded(first, Ok(late)))
        .await;
    assert!(harness.app.templates.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_template_stops_polling_and_sends_nothing() {
    let sim = slave(SimConfig {
        coils: vec![false; 32],
        ..SimConfig::default()
    });
    let mut harness = with_template(DeviceStore::in_memory().await.unwrap(), &sim).await;
    // A single write has no quantity field, so what is left in it is no obstacle.
    prepare_write(&mut harness, "3", true).await;
    harness.send(Message::QuantityChanged("x".into())).await;
    harness.click_icon("save-template-as").await;
    harness
        .send(Message::TemplateNameChanged("Start pump".into()))
        .await;
    harness.click_icon("save-template").await;
    let write = harness.app.selected_template().unwrap().clone();
    assert_eq!(write.quantity, 1);

    harness.send(Message::NewRequest).await;
    harness
        .send(Message::FunctionSelected(FunctionCode::ReadCoils))
        .await;
    harness.send(Message::TogglePolling(true)).await;
    assert!(harness.app.polling.is_some());
    harness.send(Message::SelectTemplate(write.id)).await;

    assert!(harness.app.polling.is_none());
    assert_eq!(harness.app.request.function, FunctionCode::WriteSingleCoil);
    assert_eq!(sim.coils(), vec![false; 32]);
}

#[tokio::test(flavor = "multi_thread")]
async fn reverting_brings_the_selected_template_back() {
    let sim = slave(SimConfig::default());
    let mut harness = with_template(DeviceStore::in_memory().await.unwrap(), &sim).await;
    let template = harness.app.template;
    assert!(harness.press_icon("revert-request").is_empty(), "unchanged");

    for message in [
        Message::FunctionSelected(FunctionCode::ReadCoils),
        Message::AddressChanged("x".into()),
        Message::QuantityChanged("9".into()),
        Message::ColumnsChanged("3".into()),
        Message::RegisterFormatSelected(RegisterFormat::Signed),
    ] {
        harness.send(message).await;
    }
    harness.snapshot("41-revert");
    harness.click_icon("revert-request").await;

    assert_eq!(harness.app.template, template);
    let app = &harness.app;
    assert_eq!(app.request.function, FunctionCode::ReadHoldingRegisters);
    assert_eq!(app.request.address, "4");
    assert_eq!(app.request.quantity, "6");
    assert_eq!(app.display.columns, "4");
    assert_eq!(app.display.register_format, RegisterFormat::Hex);
    assert!(!harness.app.is_modified());
    assert!(harness.press_icon("revert-request").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn reverting_a_new_request_blanks_it() {
    let mut harness = Harness::new().await;
    assert!(harness.press_icon("revert-request").is_empty(), "untouched");

    harness
        .send(Message::FunctionSelected(
            FunctionCode::ReadHoldingRegisters,
        ))
        .await;
    for message in [
        Message::AddressChanged("7".into()),
        Message::QuantityChanged("3".into()),
        Message::ColumnsChanged("5".into()),
    ] {
        harness.send(message).await;
    }
    harness.click_icon("revert-request").await;

    assert_eq!(harness.app.request.address, "0");
    assert_eq!(harness.app.request.quantity, "16");
    assert_eq!(harness.app.display.columns, "10");
    // The function is the choice of what to do, not an edit of it.
    assert_eq!(
        harness.app.request.function,
        FunctionCode::ReadHoldingRegisters
    );
    assert!(harness.press_icon("revert-request").is_empty());
}
