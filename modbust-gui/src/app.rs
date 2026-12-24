//! Application state and message handling (the controller).
//!
//! Rendering lives in [`crate::view`]; everything here is about state
//! transitions and the async work they trigger through the core library.

use std::time::Duration;

use chrono::{DateTime, Local};
use iced::advanced::widget::{Id, Operation, operate, operation::Focusable, operation::Outcome};
use iced::keyboard::{self, key};
use iced::widget::operation;
use iced::{Event, Rectangle, Subscription, Task, Theme, event};
use modbust_core::Error;
use modbust_core::device::{Device, DeviceId};
use modbust_core::function::{FunctionCode, Request, Values, format_pdu};
use modbust_core::session::{Exchange, Session};
use modbust_core::storage::DeviceStore;
use modbust_core::template::{RequestTemplate, TemplateDraft, TemplateId};

use crate::forms::{DeviceForm, DisplayForm, FormError, RegisterFormat, RequestForm};
use crate::log::{LogKind, TransactionLog};
use crate::preferences::{self, Preferences};

/// What opening the database yields: the store, the saved devices and the
/// remembered preferences.
pub type Opened = (DeviceStore, Vec<Device>, Preferences);

#[derive(Debug, Clone)]
pub enum Message {
    StoreOpened(Result<Opened, Error>),

    SelectDevice(DeviceId),
    NewDevice,
    NameChanged(String),
    HostChanged(String),
    PortChanged(String),
    UnitIdChanged(String),
    TimeoutChanged(String),
    SaveDevice,
    DeviceSaved(Result<Device, Error>),
    DeleteDevice,
    CancelDelete,
    DeviceDeleted(Result<DeviceId, Error>),

    Connect,
    Connected(Result<Session, Error>),
    Disconnect,

    FunctionSelected(FunctionCode),
    AddressChanged(String),
    QuantityChanged(String),
    CoilValueSelected(bool),
    RegisterValueChanged(String),
    /// Where function 0x17 writes, and how many registers.
    WriteAddressChanged(String),
    WriteQuantityChanged(String),
    /// A cell of the block write, by its offset from the start address.
    BlockValueChanged(usize, String),
    /// Enter in a cell moves on to the next one.
    BlockValueSubmitted(usize),
    /// A coil of the coil block write, by its offset from the start address.
    BlockCoilToggled(usize),
    /// Every coil of the coil block write set to ON or OFF.
    BlockCoilsFilled(bool),
    /// Tab (or, going back, Ctrl+Tab) while the block is being edited.
    BlockTab {
        back: bool,
    },
    /// Which cell had the focus when Tab was pressed, if any.
    BlockTabFrom {
        focused: Option<usize>,
        back: bool,
    },
    PollIntervalChanged(String),
    PollIntervalSubmitted,
    /// Sends the request in the form: a read, or a one-shot write.
    Send,
    TogglePolling(bool),
    PollTick,
    RequestFinished {
        unit_id: u8,
        request: Request,
        source: Source,
        result: Result<Exchange, Error>,
    },

    /// Right click on a coil of the output display.
    CoilMenuOpened(u16),
    CoilMenuDismissed,

    /// Right click on a holding register of the output display.
    RegisterMenuOpened(u16),
    RegisterMenuValueChanged(String),
    RegisterMenuDismissed,
    /// Write button or Enter in the register menu. Writes the typed value to
    /// the unit the register was read from.
    RegisterMenuSubmitted,
    /// A coil write picked from that menu. It goes to the unit the coil was
    /// read from, whatever the unit id field says by now.
    WriteCoil {
        unit_id: u8,
        address: u16,
        value: bool,
    },

    ColumnsChanged(String),
    FitColumnsToggled(bool),
    RegisterFormatSelected(RegisterFormat),

    TemplatesLoaded(DeviceId, Result<Vec<RequestTemplate>, Error>),
    /// Fills the request and display settings in from a template.
    SelectTemplate(TemplateId),
    /// Starts over with a request that is not saved.
    NewRequest,
    RequestFilterChanged(String),
    /// Undoes the edits: back to the template, or to a blank new request.
    RevertRequest,
    /// Overwrites the selected template. A new request asks for a name first.
    SaveTemplate,
    /// Opens the field for the name of a new template.
    SaveTemplateAs,
    TemplateNameChanged(String),
    TemplateNameSubmitted,
    TemplateNameDismissed,
    TemplateSaved(Result<RequestTemplate, Error>),

    ToggleConnection,
    ToggleLog,
    ClearLog,
    ThemeSelected(Theme),
    DismissBanner,
}

/// What the user asked for while there was no connection yet; done as soon as
/// the connection is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Send,
    Poll,
    Coil {
        unit_id: u8,
        address: u16,
        value: bool,
    },
    Register {
        unit_id: u8,
        address: u16,
        value: u16,
    },
    /// Two registers at once, such as a float.
    RegisterPair {
        unit_id: u8,
        address: u16,
        words: [u16; 2],
    },
}

/// Where a request came from, which decides what happens once it is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The request bar or the poll timer. One at a time: see `App::in_flight`.
    Form,
    /// The coil menu of the output display. The display is read again
    /// afterwards, so it shows what the slave holds now.
    Grid,
}

pub enum Storage {
    Loading,
    Ready(DeviceStore),
    Unavailable(String),
}

pub enum Link {
    Disconnected,
    Connecting { endpoint: String },
    Connected { session: Session },
}

/// Latest successful read, kept together with the one before it so the view
/// can highlight items that changed between polls.
pub struct Readout {
    pub function: FunctionCode,
    pub values: Values,
    pub previous: Option<Values>,
    pub unit_id: u8,
    pub round_trip: Duration,
    pub at: DateTime<Local>,
}

impl Readout {
    /// Whether the item at `address` differs from the previous read.
    pub fn changed(&self, address: u16) -> bool {
        match (&self.values, &self.previous) {
            (Values::Bits(now), Some(Values::Bits(before))) => {
                matches!((now.get(address), before.get(address)), (Some(a), Some(b)) if a != b)
            }
            (Values::Registers(now), Some(Values::Registers(before))) => {
                matches!((now.get(address), before.get(address)), (Some(a), Some(b)) if a != b)
            }
            _ => false,
        }
    }
}

/// One line describing what a read returned, for the transaction log.
fn describe(values: &Values) -> String {
    match values {
        Values::Bits(bits) => format!(
            "{} on / {} off",
            bits.count_on(),
            bits.len() - bits.count_on()
        ),
        Values::Registers(registers) => format!("{} registers", registers.len()),
    }
}

pub struct App {
    pub storage: Storage,
    pub devices: Vec<Device>,
    pub selected: Option<DeviceId>,
    pub form: DeviceForm,
    pub confirm_delete: bool,
    pub link: Link,
    pub request: RequestForm,
    /// Request templates of the selected device.
    pub templates: Vec<RequestTemplate>,
    /// The template the request came from; `None` for a new request.
    pub template: Option<TemplateId>,
    /// Name typed for a new template, while the field for it is open.
    pub template_name: Option<String>,
    /// Narrows the list of saved requests down by name.
    pub request_filter: String,
    /// Active polling interval; `None` when not polling.
    pub polling: Option<Duration>,
    pub in_flight: bool,
    pub readout: Option<Readout>,
    pub log: TransactionLog,
    /// What went wrong, until dismissed. Success needs no announcement.
    pub banner: Option<String>,
    pub theme: Theme,
    pub display: DisplayForm,
    /// Whether the connection form is expanded.
    pub connection_open: bool,
    /// Whether the transaction log is expanded.
    pub log_open: bool,
    /// Waits for the connection that is being established.
    pub pending: Option<Intent>,
    /// Address of the coil whose menu is open.
    pub coil_menu: Option<u16>,
    /// The open menu of a holding register.
    pub register_menu: Option<RegisterMenu>,
}

/// Menu of a holding register: where it is and the value typed so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterMenu {
    pub address: u16,
    pub value: String,
}

/// The cell Tab leads to from `offset` among `cells`, wrapping at the ends.
pub fn tab_target(offset: usize, cells: usize, back: bool) -> usize {
    if back {
        (offset + cells - 1) % cells
    } else {
        (offset + 1) % cells
    }
}

/// Tab while nothing has used it: next cell, or with Ctrl (or Shift) the one
/// before.
fn tab_pressed(event: Event, status: event::Status, _window: iced::window::Id) -> Option<Message> {
    match (event, status) {
        (
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(key::Named::Tab),
                modifiers,
                ..
            }),
            event::Status::Ignored,
        ) => Some(Message::BlockTab {
            back: modifiers.control() || modifiers.shift(),
        }),
        _ => None,
    }
}

/// Finds which of the first `cells` block cells has the focus.
struct FocusedCell {
    cells: usize,
    found: Option<usize>,
}

impl Operation<Option<usize>> for FocusedCell {
    fn focusable(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if let (true, Some(id)) = (state.is_focused(), id) {
            self.found = (0..self.cells).find(|&offset| *id == block_cell_id(offset));
        }
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<usize>>)) {
        operate(self);
    }

    fn finish(&self) -> Outcome<Option<usize>> {
        Outcome::Some(self.found)
    }
}

/// Id of the cell of the block write at `offset`, so Enter can move to the next.
pub fn block_cell_id(offset: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("block-cell-{offset}"))
}

/// Id of the value field of the register menu, so it can be focused on open.
pub const REGISTER_MENU_INPUT: &str = "register-menu-value";

/// Id of the name field of a new template, so it can be focused on open.
pub const TEMPLATE_NAME_INPUT: &str = "template-name";
pub const REQUEST_FILTER_INPUT: &str = "request-filter";

impl App {
    pub fn boot() -> (Self, Task<Message>) {
        let app = Self {
            storage: Storage::Loading,
            devices: Vec::new(),
            selected: None,
            form: DeviceForm::default(),
            confirm_delete: false,
            link: Link::Disconnected,
            request: RequestForm::default(),
            templates: Vec::new(),
            template: None,
            template_name: None,
            request_filter: String::new(),
            polling: None,
            in_flight: false,
            readout: None,
            log: TransactionLog::default(),
            banner: None,
            theme: Theme::TokyoNight,
            display: DisplayForm::default(),
            connection_open: true,
            log_open: false,
            pending: None,
            coil_menu: None,
            register_menu: None,
        };
        (app, Task::perform(open_store(), Message::StoreOpened))
    }

    pub fn title(&self) -> String {
        match &self.link {
            Link::Connected { session } => format!("modbust — {}", session.endpoint()),
            _ => "modbust".into(),
        }
    }

    pub fn theme(&self) -> Theme {
        self.theme.clone()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let polling = match (&self.link, self.polling) {
            (Link::Connected { .. }, Some(interval)) => {
                iced::time::every(interval).map(|_| Message::PollTick)
            }
            _ => Subscription::none(),
        };
        // Tab only means something to the app while the block is being edited.
        let tabs = if self.request.writes_register_block() {
            event::listen_with(tab_pressed)
        } else {
            Subscription::none()
        };
        Subscription::batch([polling, tabs])
    }

    /// The request the form describes, with the block typed in the register
    /// format of the display.
    pub fn request(&self) -> Result<Request, FormError> {
        self.request.request(self.display.register_format)
    }

    /// First step of Tab: find out which cell has the focus.
    fn find_block_focus(&self, back: bool) -> Task<Message> {
        if !self.request.writes_register_block() {
            return Task::none();
        }
        let cells = self.request.block_cells(self.display.register_format);
        operate(FocusedCell { cells, found: None })
            .map(move |focused| Message::BlockTabFrom { focused, back })
    }

    /// Second step of Tab: moves the focus on from `focused`, wrapping around
    /// the ends of the block. From anywhere else the focus just moves along the
    /// fields, so Tab from the quantity enters the first cell.
    fn tab_block(&self, focused: Option<usize>, back: bool) -> Task<Message> {
        let cells = self.request.block_cells(self.display.register_format);
        match focused {
            Some(offset) if cells > 0 => {
                let target = block_cell_id(tab_target(offset, cells, back));
                Task::batch([
                    operation::focus(target.clone()),
                    operation::select_all(target),
                ])
            }
            _ if back => operation::focus_previous(),
            _ => operation::focus_next(),
        }
    }

    pub fn selected_device(&self) -> Option<&Device> {
        let id = self.selected?;
        self.devices.iter().find(|device| device.id == id)
    }

    pub fn selected_template(&self) -> Option<&RequestTemplate> {
        let id = self.template?;
        self.templates.iter().find(|template| template.id == id)
    }

    /// The saved requests whose name contains the filter, whatever the case, like
    /// `ILIKE %filter%`.
    pub fn filtered_templates(&self) -> impl Iterator<Item = &RequestTemplate> {
        let term = self.request_filter.to_lowercase();
        self.templates
            .iter()
            .filter(move |template| template.name.to_lowercase().contains(&term))
    }

    /// What the request is called: the name of its template, if it has one.
    pub fn request_name(&self) -> &str {
        self.selected_template()
            .map_or("New request", |template| template.name.as_str())
    }

    /// Whether the request has edits that its template does not.
    pub fn is_modified(&self) -> bool {
        self.selected_template()
            .is_some_and(|template| self.differs_from_template(template))
    }

    /// What a template called `name` would hold for the request as it is now.
    pub fn template_draft(&self, name: &str) -> Result<TemplateDraft, FormError> {
        let function = self.request.function;
        Ok(TemplateDraft {
            name: name.to_owned(),
            function,
            address: self.request.address()?,
            quantity: match function {
                // Always one item, and the form does not ask for a quantity.
                FunctionCode::WriteSingleCoil | FunctionCode::WriteSingleRegister => 1,
                _ => self.request.quantity()?,
            },
            columns: if self.display.fit_columns {
                // The count is not used while fitting, so it may be anything.
                self.display.layout().columns
            } else {
                self.display.columns()?
            },
            format: self.display.register_format.id().to_owned(),
        })
    }

    /// Whether the request was edited since `template` was selected or saved.
    pub fn differs_from_template(&self, template: &RequestTemplate) -> bool {
        self.template_draft(&template.name)
            .map_or(true, |draft| draft != template.draft())
    }

    /// The form and display of a new request. Like at launch, only the function
    /// and the format carry over.
    fn blank_request(&self) -> (RequestForm, DisplayForm) {
        (
            RequestForm {
                function: self.request.function,
                poll_interval_ms: self.request.poll_interval_ms.clone(),
                ..RequestForm::default()
            },
            DisplayForm {
                register_format: self.display.register_format,
                ..DisplayForm::default()
            },
        )
    }

    /// Whether there is anything for a revert to undo.
    pub fn can_revert(&self) -> bool {
        match self.selected_template() {
            Some(template) => self.differs_from_template(template),
            None => {
                let (request, display) = self.blank_request();
                self.request != request || self.display != display
            }
        }
    }

    pub fn has_unsaved_changes(&self) -> bool {
        match self.selected_device() {
            Some(device) => self.form.differs_from(device),
            None => !self.form.name.trim().is_empty(),
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.link, Link::Connected { .. })
    }

    /// Whether the value grid holds registers, the only cells a register
    /// format applies to. Coils and discrete inputs are always ON/OFF.
    pub fn grid_shows_registers(&self) -> bool {
        match self.request.function {
            FunctionCode::WriteMultipleRegisters | FunctionCode::ReadWriteMultipleRegisters => true,
            FunctionCode::WriteMultipleCoils => false,
            function => match &self.readout {
                Some(readout) => readout.values.registers().is_some(),
                None => !matches!(
                    function,
                    FunctionCode::ReadCoils
                        | FunctionCode::ReadDiscreteInputs
                        | FunctionCode::WriteSingleCoil
                ),
            },
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::StoreOpened(Ok((store, devices, preferences))) => {
                self.storage = Storage::Ready(store);
                self.devices = devices;
                if let Some(function) = preferences.function {
                    self.request.function = function;
                }
                if let Some(format) = preferences.register_format {
                    self.display.register_format = format;
                }
                if let Some(theme) = preferences.theme {
                    self.theme = theme;
                }
                // Reopen the device used last, or the first one.
                let device = preferences
                    .device
                    .and_then(|id| self.devices.iter().find(|device| device.id == id))
                    .or(self.devices.first());
                if let Some(device) = device {
                    self.selected = Some(device.id);
                    self.form = DeviceForm::from_device(device);
                    // Connecting is automatic, so the form is only for changes.
                    self.connection_open = false;
                    let id = device.id;
                    return Task::batch([self.connect(), self.load_templates(id)]);
                }
            }
            Message::StoreOpened(Err(error)) => {
                tracing::error!(%error, "could not open device database");
                self.storage = Storage::Unavailable(error.to_string());
                self.error(format!("Saved devices are unavailable: {error}"));
            }

            Message::SelectDevice(id) => {
                if self.selected == Some(id) {
                    return Task::none();
                }
                if let Some(device) = self.devices.iter().find(|device| device.id == id) {
                    self.form = DeviceForm::from_device(device);
                    self.selected = Some(id);
                    self.confirm_delete = false;
                    self.disconnect();
                    self.clear_templates();
                    let connect = self.connect();
                    return match self.ready_store() {
                        Some(store) => Task::batch([
                            connect,
                            self.load_templates(id),
                            Task::future(preferences::save_device(store, id)).discard(),
                        ]),
                        None => connect,
                    };
                }
            }
            Message::NewDevice => {
                self.selected = None;
                self.form = DeviceForm::default();
                self.confirm_delete = false;
                self.connection_open = true;
                self.disconnect();
                self.clear_templates();
            }
            Message::NameChanged(value) => self.edit_form(|form| form.name = value),
            Message::HostChanged(value) => self.edit_form(|form| form.host = value),
            Message::PortChanged(value) => self.edit_form(|form| form.port = value),
            Message::UnitIdChanged(value) => self.edit_form(|form| form.unit_id = value),
            Message::TimeoutChanged(value) => self.edit_form(|form| form.timeout_ms = value),

            Message::SaveDevice => return self.save_device(),
            Message::DeviceSaved(Ok(device)) => {
                let newly_selected = self.selected != Some(device.id);
                let id = device.id;
                self.banner = None;
                self.form = DeviceForm::from_device(&device);
                self.selected = Some(device.id);
                match self.devices.iter_mut().find(|known| known.id == device.id) {
                    Some(known) => *known = device,
                    None => self.devices.push(device),
                }
                self.devices
                    .sort_by_key(|device| (device.name.to_lowercase(), device.id));
                if let (true, Some(store)) = (newly_selected, self.ready_store()) {
                    return Task::future(preferences::save_device(store, id)).discard();
                }
            }
            Message::DeviceSaved(Err(error)) => self.error(error.to_string()),

            Message::DeleteDevice => return self.delete_device(),
            Message::CancelDelete => self.confirm_delete = false,
            Message::DeviceDeleted(Ok(id)) => {
                if let Some(index) = self.devices.iter().position(|device| device.id == id) {
                    self.devices.remove(index);
                    self.banner = None;
                }
                if self.selected == Some(id) {
                    self.selected = None;
                    self.form = DeviceForm::default();
                    self.clear_templates();
                }
            }
            Message::DeviceDeleted(Err(error)) => self.error(error.to_string()),

            Message::Connect => return self.connect(),
            Message::Connected(result) => return self.on_connected(result),
            Message::Disconnect => self.disconnect(),

            Message::FunctionSelected(function) => {
                let changed = self.request.function != function;
                self.request.function = function;
                self.coil_menu = None;
                self.register_menu = None;
                // Polling would repeat the write on every tick.
                if function.is_write() {
                    self.polling = None;
                }
                if let (true, Some(store)) = (changed, self.ready_store()) {
                    return Task::future(preferences::save_function(store, function)).discard();
                }
            }
            Message::AddressChanged(value) => self.request.address = value,
            Message::QuantityChanged(value) => self.request.quantity = value,
            Message::CoilValueSelected(value) => self.request.coil_value = value,
            Message::RegisterValueChanged(value) => self.request.register_value = value,
            Message::WriteAddressChanged(value) => self.request.write_address = value,
            Message::WriteQuantityChanged(value) => self.request.write_quantity = value,
            Message::BlockValueChanged(offset, value) => {
                self.request.set_block_value(offset, value);
            }
            Message::BlockCoilToggled(offset) => self.request.toggle_coil_block(offset),
            Message::BlockCoilsFilled(on) => {
                let quantity = self.request.quantity().map_or(0, usize::from);
                self.request.fill_coil_block(quantity, on);
            }
            Message::BlockTab { back } => return self.find_block_focus(back),
            Message::BlockTabFrom { focused, back } => return self.tab_block(focused, back),
            Message::BlockValueSubmitted(offset) => {
                let next = offset + 1;
                if next < self.request.block_cells(self.display.register_format) {
                    return Task::batch([
                        operation::focus(block_cell_id(next)),
                        operation::select_all(block_cell_id(next)),
                    ]);
                }
            }
            Message::PollIntervalChanged(value) => self.request.poll_interval_ms = value,
            Message::PollIntervalSubmitted => {
                if self.polling.is_some() {
                    return self.start_polling();
                }
            }
            // Manual requests would race with the poll ticks.
            Message::Send if self.polling.is_none() => return self.perform(Intent::Send),
            Message::Send => {}
            // Writes are one-shot: repeating them is never what the user wants.
            Message::TogglePolling(true) if self.request.function.is_write() => {}
            Message::TogglePolling(true) => return self.perform(Intent::Poll),
            Message::TogglePolling(false) => self.polling = None,
            Message::PollTick => {
                if self.polling.is_some() {
                    if self.request.function.is_write() {
                        self.polling = None;
                    } else {
                        return self.send_request();
                    }
                }
            }
            Message::RequestFinished {
                unit_id,
                request,
                source,
                result,
            } => return self.on_request_finished(unit_id, &request, source, result),

            Message::CoilMenuOpened(address) => self.coil_menu = Some(address),
            Message::CoilMenuDismissed => self.coil_menu = None,

            Message::RegisterMenuOpened(address) => return self.open_register_menu(address),
            Message::RegisterMenuValueChanged(value) => {
                if let Some(menu) = &mut self.register_menu {
                    menu.value = value;
                }
            }
            Message::RegisterMenuDismissed => self.register_menu = None,
            Message::RegisterMenuSubmitted => return self.submit_register_menu(),
            Message::WriteCoil {
                unit_id,
                address,
                value,
            } => {
                self.coil_menu = None;
                return self.perform(Intent::Coil {
                    unit_id,
                    address,
                    value,
                });
            }

            Message::ColumnsChanged(value) => self.display.columns = value,
            Message::FitColumnsToggled(fit) => self.display.fit_columns = fit,
            Message::RegisterFormatSelected(format) => {
                let from = self.display.register_format;
                let changed = from != format;
                // What was typed for a block write keeps its value.
                self.request.convert_block(from, format);
                self.display.register_format = format;
                // Its value was typed in the old format and for the old grouping.
                self.register_menu = None;
                if let (true, Some(store)) = (changed, self.ready_store()) {
                    return Task::future(preferences::save_register_format(store, format))
                        .discard();
                }
            }

            Message::TemplatesLoaded(device, result) => {
                // Another device may have been selected meanwhile.
                if self.selected == Some(device) {
                    match result {
                        Ok(templates) => self.templates = templates,
                        Err(error) => {
                            self.error(format!("Saved requests are unavailable: {error}"));
                        }
                    }
                }
            }
            Message::SelectTemplate(id) => return self.select_template(id),
            Message::NewRequest => {
                (self.request, self.display) = self.blank_request();
                self.template = None;
                self.template_name = None;
            }
            Message::RequestFilterChanged(value) => self.request_filter = value,
            Message::RevertRequest => {
                return match self.template {
                    Some(id) => self.select_template(id),
                    None => self.update(Message::NewRequest),
                };
            }
            Message::SaveTemplate => {
                let Some(template) = self.selected_template() else {
                    return self.open_template_name();
                };
                let (id, name) = (template.id, template.name.clone());
                return self.save_template(Some(id), &name);
            }
            Message::SaveTemplateAs => return self.open_template_name(),
            Message::TemplateNameChanged(value) => {
                if let Some(name) = &mut self.template_name {
                    *name = value;
                }
            }
            Message::TemplateNameSubmitted => {
                if let Some(name) = self.template_name.clone() {
                    return self.save_template(None, &name);
                }
            }
            Message::TemplateNameDismissed => self.template_name = None,
            Message::TemplateSaved(Ok(template)) => {
                if self.selected != Some(template.device_id) {
                    return Task::none();
                }
                self.banner = None;
                match self.templates.iter_mut().find(|t| t.id == template.id) {
                    Some(known) => *known = template,
                    None => {
                        self.template = Some(template.id);
                        self.template_name = None;
                        self.templates.push(template);
                        self.templates
                            .sort_by_key(|template| (template.name.to_lowercase(), template.id));
                        if !self
                            .filtered_templates()
                            .any(|t| Some(t.id) == self.template)
                        {
                            self.request_filter.clear();
                        }
                    }
                }
            }
            // The name field stays open, so a name that is taken can be changed.
            Message::TemplateSaved(Err(error)) => self.error(error.to_string()),

            Message::ToggleConnection => self.connection_open = !self.connection_open,
            Message::ToggleLog => self.log_open = !self.log_open,
            Message::ClearLog => self.log.clear(),
            Message::ThemeSelected(theme) => {
                let changed = self.theme != theme;
                self.theme = theme.clone();
                if let (true, Some(store)) = (changed, self.ready_store()) {
                    return Task::future(preferences::save_theme(store, theme)).discard();
                }
            }
            Message::DismissBanner => self.banner = None,
        }
        Task::none()
    }

    /// The open database, when there is one.
    fn ready_store(&self) -> Option<DeviceStore> {
        match &self.storage {
            Storage::Ready(store) => Some(store.clone()),
            _ => None,
        }
    }

    fn error(&mut self, text: impl Into<String>) {
        self.banner = Some(text.into());
    }

    fn edit_form(&mut self, edit: impl FnOnce(&mut DeviceForm)) {
        edit(&mut self.form);
        self.confirm_delete = false;
    }

    fn save_device(&mut self) -> Task<Message> {
        let Storage::Ready(store) = &self.storage else {
            self.error("Saved devices are unavailable");
            return Task::none();
        };
        let draft = match self.form.draft() {
            Ok(draft) => draft,
            Err(error) => {
                self.error(error.to_string());
                return Task::none();
            }
        };
        let store = store.clone();
        let selected = self.selected;
        Task::perform(
            async move {
                let saved = match selected {
                    Some(id) => store.update(id, draft).await,
                    None => store.create(draft).await,
                };
                saved.map_err(Error::from)
            },
            Message::DeviceSaved,
        )
    }

    fn load_templates(&self, device: DeviceId) -> Task<Message> {
        let Some(store) = self.ready_store() else {
            return Task::none();
        };
        Task::perform(
            async move { store.templates(device).await.map_err(Error::from) },
            move |result| Message::TemplatesLoaded(device, result),
        )
    }

    /// Forgets the templates of the device that was selected. The request stays
    /// as it is, now as a new one.
    fn clear_templates(&mut self) {
        self.templates.clear();
        self.template = None;
        self.template_name = None;
        self.request_filter.clear();
    }

    fn select_template(&mut self, id: TemplateId) -> Task<Message> {
        let Some(template) = self.templates.iter().find(|template| template.id == id) else {
            return Task::none();
        };
        let function = template.function;
        let format = RegisterFormat::from_id(&template.format).unwrap_or_default();
        self.request.address = template.address.to_string();
        self.request.quantity = template.quantity.to_string();
        self.display.columns = template.columns.to_string();
        self.display.fit_columns = false;
        self.template = Some(id);
        self.template_name = None;
        // These two have consequences, such as a write ending the polling.
        Task::batch([
            self.update(Message::FunctionSelected(function)),
            self.update(Message::RegisterFormatSelected(format)),
        ])
    }

    fn open_template_name(&mut self) -> Task<Message> {
        self.template_name = Some(String::new());
        operation::focus(TEMPLATE_NAME_INPUT)
    }

    /// Stores the request under `name`: over the template `id`, or as a new one.
    fn save_template(&mut self, id: Option<TemplateId>, name: &str) -> Task<Message> {
        let (Some(store), Some(device)) = (self.ready_store(), self.selected) else {
            self.error("Save the device first to keep requests for it");
            return Task::none();
        };
        let draft = match self.template_draft(name) {
            Ok(draft) => draft,
            Err(error) => {
                self.error(error.to_string());
                return Task::none();
            }
        };
        Task::perform(
            async move {
                match id {
                    Some(id) => store.update_template(id, draft).await,
                    None => store.create_template(device, draft).await,
                }
                .map_err(Error::from)
            },
            Message::TemplateSaved,
        )
    }

    fn delete_device(&mut self) -> Task<Message> {
        let (Storage::Ready(store), Some(id)) = (&self.storage, self.selected) else {
            return Task::none();
        };
        if !self.confirm_delete {
            self.confirm_delete = true;
            return Task::none();
        }
        self.confirm_delete = false;
        let store = store.clone();
        Task::perform(
            async move { store.delete(id).await.map(|()| id).map_err(Error::from) },
            Message::DeviceDeleted,
        )
    }

    fn connect(&mut self) -> Task<Message> {
        if !matches!(self.link, Link::Disconnected) {
            return Task::none();
        }
        let params = match self.form.connection() {
            Ok(params) => params,
            Err(error) => {
                self.error(error.to_string());
                return Task::none();
            }
        };
        let endpoint = params.endpoint();
        self.log.event(format!("Connecting to {endpoint}"));
        self.link = Link::Connecting { endpoint };
        self.banner = None;
        Task::perform(Session::connect_tcp(params), Message::Connected)
    }

    fn on_connected(&mut self, result: Result<Session, Error>) -> Task<Message> {
        // Ignore late results when the user cancelled the attempt meanwhile.
        if !matches!(self.link, Link::Connecting { .. }) {
            return Task::none();
        }
        match result {
            Ok(session) => {
                self.log
                    .event(format!("Connected to {}", session.endpoint()));
                self.link = Link::Connected { session };
                match self.pending.take() {
                    Some(intent) => self.run_intent(intent),
                    None => Task::none(),
                }
            }
            Err(error) => {
                self.link = Link::Disconnected;
                self.pending = None;
                self.log.push(LogKind::Failure, error.to_string(), None);
                self.error(error.to_string());
                Task::none()
            }
        }
    }

    /// Reads once or starts polling, connecting first if there is no link yet.
    fn perform(&mut self, intent: Intent) -> Task<Message> {
        match self.link {
            Link::Connected { .. } => self.run_intent(intent),
            Link::Connecting { .. } => {
                self.pending = Some(intent);
                Task::none()
            }
            Link::Disconnected => {
                let connecting = self.connect();
                if matches!(self.link, Link::Connecting { .. }) {
                    self.pending = Some(intent);
                }
                connecting
            }
        }
    }

    /// Does what the user asked for, on a link that is up.
    fn run_intent(&mut self, intent: Intent) -> Task<Message> {
        match intent {
            Intent::Send => self.send_request(),
            Intent::Poll => self.start_polling(),
            Intent::Coil {
                unit_id,
                address,
                value,
            } => self.execute(unit_id, Request::write_coil(address, value), Source::Grid),
            Intent::Register {
                unit_id,
                address,
                value,
            } => self.execute(
                unit_id,
                Request::write_register(address, value),
                Source::Grid,
            ),
            Intent::RegisterPair {
                unit_id,
                address,
                words,
            } => match Request::write_registers(address, words.to_vec()) {
                Ok(request) => self.execute(unit_id, request, Source::Grid),
                Err(error) => {
                    self.error(error.to_string());
                    Task::none()
                }
            },
        }
    }

    /// Opens the menu of the register at `address`, with its current value in
    /// the field and the cursor in it, so typing replaces the value.
    fn open_register_menu(&mut self, address: u16) -> Task<Message> {
        // A value is as many registers as the format says, from `address` on.
        let format = self.display.register_format;
        let current: Option<Vec<u16>> = self.readout.as_ref().and_then(|readout| {
            let registers = readout.values.registers()?;
            (0..format.words() as u16)
                .map(|offset| registers.get(address.checked_add(offset)?))
                .collect()
        });
        let value = current.map_or_else(String::new, |words| format.format(&words));
        self.coil_menu = None;
        self.register_menu = Some(RegisterMenu { address, value });
        Task::batch([
            operation::focus(REGISTER_MENU_INPUT),
            operation::select_all(REGISTER_MENU_INPUT),
        ])
    }

    /// Writes the value typed in the register menu, read as the format of the
    /// display: one register with function 06, a float with function 16. An
    /// invalid value leaves the menu open and sends nothing.
    fn submit_register_menu(&mut self) -> Task<Message> {
        let (Some(menu), Some(readout)) = (&self.register_menu, &self.readout) else {
            return Task::none();
        };
        let Ok(words) = self.display.register_format.parse(&menu.value) else {
            return Task::none();
        };
        let (unit_id, address) = (readout.unit_id, menu.address);
        self.register_menu = None;
        self.perform(match words[..] {
            [value] => Intent::Register {
                unit_id,
                address,
                value,
            },
            [first, second] => Intent::RegisterPair {
                unit_id,
                address,
                words: [first, second],
            },
            _ => return Task::none(),
        })
    }

    fn disconnect(&mut self) {
        self.polling = None;
        self.pending = None;
        self.coil_menu = None;
        self.register_menu = None;
        match std::mem::replace(&mut self.link, Link::Disconnected) {
            Link::Connected { session } => {
                self.log
                    .event(format!("Disconnected from {}", session.endpoint()));
            }
            Link::Connecting { endpoint } => {
                self.log
                    .event(format!("Cancelled connecting to {endpoint}"));
            }
            Link::Disconnected => {}
        }
    }

    fn start_polling(&mut self) -> Task<Message> {
        if !self.is_connected() || self.request.function.is_write() {
            return Task::none();
        }
        match self.request.poll_interval() {
            Ok(interval) => {
                self.polling = Some(interval);
                self.send_request()
            }
            Err(error) => {
                self.polling = None;
                self.error(error.to_string());
                Task::none()
            }
        }
    }

    fn send_request(&mut self) -> Task<Message> {
        if !self.is_connected() || self.in_flight {
            return Task::none();
        }
        let parsed = self
            .request
            .request(self.display.register_format)
            .and_then(|request| Ok((request, self.form.unit_id()?)));
        let (request, unit_id) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => {
                self.polling = None;
                self.error(error.to_string());
                return Task::none();
            }
        };

        self.execute(unit_id, request, Source::Form)
    }

    /// Sends `request` over the open link.
    fn execute(&mut self, unit_id: u8, request: Request, source: Source) -> Task<Message> {
        let Link::Connected { session } = &self.link else {
            return Task::none();
        };
        if source == Source::Form {
            self.in_flight = true;
        }
        let session = session.clone();
        Task::perform(
            async move {
                let result = session.execute(unit_id, request.clone()).await;
                (unit_id, request, result)
            },
            move |(unit_id, request, result)| Message::RequestFinished {
                unit_id,
                request,
                source,
                result,
            },
        )
    }

    /// Reads the range of the output display again, so a write is reflected in it.
    fn refresh_readout(&mut self) -> Task<Message> {
        // Polling does it on its own, and soon.
        if self.polling.is_some() {
            return Task::none();
        }
        let Some(readout) = &self.readout else {
            return Task::none();
        };
        let Ok(len) = u16::try_from(readout.values.len()) else {
            return Task::none();
        };
        let (unit_id, function, start) =
            (readout.unit_id, readout.function, readout.values.start());
        match Request::read(function, start, len) {
            Ok(request) => self.execute(unit_id, request, Source::Form),
            Err(_) => Task::none(),
        }
    }

    fn on_request_finished(
        &mut self,
        unit_id: u8,
        request: &Request,
        source: Source,
        result: Result<Exchange, Error>,
    ) -> Task<Message> {
        if source == Source::Form {
            self.in_flight = false;
        }
        let detail = Some(format!(
            "unit {unit_id} · PDU {}",
            format_pdu(&request.pdu())
        ));

        match result {
            Ok(exchange) => {
                let function = exchange.response.function();
                let round_trip = exchange.round_trip;
                let Some(values) = exchange.response.into_values() else {
                    // A write returns no data, so the readout keeps showing the
                    // last read.
                    self.log.push(
                        LogKind::Success,
                        format!(
                            "{request} → acknowledged in {}",
                            crate::view::format::round_trip(round_trip)
                        ),
                        detail,
                    );
                    // The log has the confirmation; a banner would only repeat it.
                    // Drop an error from earlier so it doesn't sit above a good write.
                    self.banner = None;
                    return match source {
                        Source::Grid => self.refresh_readout(),
                        Source::Form => Task::none(),
                    };
                };
                // What a read/write read is a read of the holding registers like
                // any other, so it is shown, compared and refreshed as one.
                let function = match function {
                    FunctionCode::ReadWriteMultipleRegisters => FunctionCode::ReadHoldingRegisters,
                    function => function,
                };
                self.log.push(
                    LogKind::Success,
                    format!(
                        "{request} → {} in {}",
                        describe(&values),
                        crate::view::format::round_trip(round_trip)
                    ),
                    detail,
                );
                // Changes are only meaningful against the same table of the same unit.
                let previous = self
                    .readout
                    .take()
                    .filter(|readout| readout.function == function && readout.unit_id == unit_id)
                    .map(|readout| readout.values);
                self.readout = Some(Readout {
                    function,
                    values,
                    previous,
                    unit_id,
                    round_trip,
                    at: Local::now(),
                });
                if function != FunctionCode::ReadCoils {
                    self.coil_menu = None;
                }
                if function != FunctionCode::ReadHoldingRegisters {
                    self.register_menu = None;
                }
            }
            Err(error) => {
                self.log
                    .push(LogKind::Failure, format!("{request} → {error}"), detail);
                let link_lost = match &self.link {
                    Link::Connected { session } => session.is_closed(),
                    _ => false,
                };
                if link_lost {
                    self.disconnect();
                    self.error(format!("Connection lost: {error}"));
                } else if self.polling.is_none() || request.function().is_write() {
                    self.error(error.to_string());
                }
            }
        }
        Task::none()
    }
}

async fn open_store() -> Result<Opened, Error> {
    load(DeviceStore::open_default().await?).await
}

/// Reads everything the app needs from an open database.
pub async fn load(store: DeviceStore) -> Result<Opened, Error> {
    let devices = store.list().await?;
    let preferences = Preferences::load(&store).await;
    Ok((store, devices, preferences))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_wraps_around_the_block() {
        assert_eq!(tab_target(0, 4, false), 1);
        assert_eq!(tab_target(2, 4, false), 3);
        assert_eq!(tab_target(3, 4, false), 0);
        assert_eq!(tab_target(3, 4, true), 2);
        assert_eq!(tab_target(1, 4, true), 0);
        assert_eq!(tab_target(0, 4, true), 3);
        // A block of one has nowhere else to go.
        assert_eq!(tab_target(0, 1, false), 0);
        assert_eq!(tab_target(0, 1, true), 0);
    }

    fn press(key: key::Named, modifiers: keyboard::Modifiers) -> Event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key),
            modified_key: keyboard::Key::Named(key),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    }

    fn window() -> iced::window::Id {
        iced::window::Id::unique()
    }

    #[test]
    fn tab_goes_forward_and_ctrl_tab_goes_back() {
        let ignored = event::Status::Ignored;
        let tab = |modifiers| tab_pressed(press(key::Named::Tab, modifiers), ignored, window());

        assert!(matches!(
            tab(keyboard::Modifiers::empty()),
            Some(Message::BlockTab { back: false })
        ));
        assert!(matches!(
            tab(keyboard::Modifiers::CTRL),
            Some(Message::BlockTab { back: true })
        ));
        // Shift+Tab is how most programs go back, so it does too.
        assert!(matches!(
            tab(keyboard::Modifiers::SHIFT),
            Some(Message::BlockTab { back: true })
        ));
    }

    #[test]
    fn only_the_keys_nothing_else_used_are_tab() {
        let none = keyboard::Modifiers::empty();
        // Something else already took the press.
        assert!(
            tab_pressed(
                press(key::Named::Tab, none),
                event::Status::Captured,
                window()
            )
            .is_none()
        );
        for other in [key::Named::Enter, key::Named::ArrowDown, key::Named::Space] {
            assert!(
                tab_pressed(press(other, none), event::Status::Ignored, window()).is_none(),
                "{other:?}"
            );
        }
    }

    /// A widget that is focused or not.
    struct Field(bool);

    impl Focusable for Field {
        fn is_focused(&self) -> bool {
            self.0
        }
        fn focus(&mut self) {
            self.0 = true;
        }
        fn unfocus(&mut self) {
            self.0 = false;
        }
    }

    /// What the operation finds when the widgets with these ids are visited in
    /// order, the focused ones being the `true` ones.
    fn found(cells: usize, widgets: &[(Option<Id>, bool)]) -> Option<usize> {
        let mut operation = FocusedCell { cells, found: None };
        for (id, focused) in widgets {
            operation.focusable(id.as_ref(), Rectangle::default(), &mut Field(*focused));
        }
        match operation.finish() {
            Outcome::Some(found) => found,
            _ => panic!("the operation always has an answer"),
        }
    }

    #[test]
    fn the_focused_cell_is_found_by_its_id() {
        let cell = |offset| Some(block_cell_id(offset));
        let widgets = [
            (None, false),
            (cell(0), false),
            (cell(1), true),
            (cell(2), false),
        ];
        assert_eq!(found(3, &widgets), Some(1));

        // Nothing focused, something else focused, or a cell past the block.
        assert_eq!(found(3, &[(cell(0), false), (cell(1), false)]), None);
        assert_eq!(found(3, &[(Some(Id::new("elsewhere")), true)]), None);
        assert_eq!(found(3, &[(None, true)]), None);
        assert_eq!(found(3, &[(cell(3), true)]), None);
        assert_eq!(found(0, &[(cell(0), true)]), None);
    }
}
