//! Editable form state and its conversion into core types.
//!
//! Text inputs hold raw strings; parsing happens here so the view can flag
//! invalid fields and the controller only ever sees validated values.

use std::time::Duration;

use modbust_core::device::{DEFAULT_UNIT_ID, Device, DeviceDraft};
use modbust_core::function::{FunctionCode, ReadWriteMultipleRegisters, Request, RequestError};
use modbust_core::transport::TcpParams;
use modbust_core::transport::tcp::{DEFAULT_PORT, DEFAULT_RESPONSE_TIMEOUT, MAX_RESPONSE_TIMEOUT};

pub use crate::formats::RegisterFormat;

pub const DEFAULT_GRID_COLUMNS: u16 = 10;
pub const MAX_GRID_COLUMNS: u16 = 64;
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 1000;
pub const MIN_POLL_INTERVAL_MS: u64 = 10;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormError {
    #[error("{field}: {reason}")]
    Field { field: &'static str, reason: String },

    /// One of the values of a block write, held by the registers `first` to `last`.
    #[error("{}: {reason}", registers_label(.first, .last))]
    Register {
        first: u16,
        last: u16,
        reason: String,
    },

    #[error(transparent)]
    Request(#[from] RequestError),
}

fn registers_label(first: &u16, last: &u16) -> String {
    if first == last {
        format!("register {first}")
    } else {
        format!("registers {first}–{last}")
    }
}

fn field(field: &'static str, reason: impl Into<String>) -> FormError {
    FormError::Field {
        field,
        reason: reason.into(),
    }
}

/// Parses a decimal or `0x`-prefixed hexadecimal integer no larger than `max`.
fn parse_int<T>(raw: &str, name: &'static str, max: T) -> Result<T, FormError>
where
    T: TryFrom<u64> + Into<u64> + Copy + std::fmt::Display,
{
    let raw = raw.trim();
    let parsed = match raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => raw.parse::<u64>(),
    };
    match parsed {
        Ok(value) if value <= max.into() => {
            T::try_from(value).map_err(|_| field(name, format!("must be at most {max}")))
        }
        Ok(_) => Err(field(name, format!("must be at most {max}"))),
        Err(_) if raw.is_empty() => Err(field(name, "is required")),
        Err(_) => Err(field(name, "must be a number")),
    }
}

/// A value to store in a register: 0 to 65535, decimal or `0x` hexadecimal.
pub fn parse_register_value(raw: &str) -> Result<u16, FormError> {
    parse_int(raw, "Value", u16::MAX)
}

/// Connection parameters as typed by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceForm {
    pub name: String,
    pub host: String,
    pub port: String,
    pub unit_id: String,
    pub timeout_ms: String,
}

impl Default for DeviceForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: "127.0.0.1".into(),
            port: DEFAULT_PORT.to_string(),
            unit_id: DEFAULT_UNIT_ID.to_string(),
            timeout_ms: DEFAULT_RESPONSE_TIMEOUT.as_millis().to_string(),
        }
    }
}

impl DeviceForm {
    pub fn from_device(device: &Device) -> Self {
        Self {
            name: device.name.clone(),
            host: device.connection.host.clone(),
            port: device.connection.port.to_string(),
            unit_id: device.unit_id.to_string(),
            timeout_ms: device.connection.response_timeout.as_millis().to_string(),
        }
    }

    pub fn host(&self) -> Result<String, FormError> {
        let host = self.host.trim();
        if host.is_empty() {
            return Err(field("Host", "is required"));
        }
        if host.contains(char::is_whitespace) {
            return Err(field("Host", "must not contain spaces"));
        }
        Ok(host.to_owned())
    }

    pub fn port(&self) -> Result<u16, FormError> {
        match parse_int(&self.port, "Port", u16::MAX)? {
            0 => Err(field("Port", "must not be 0")),
            port => Ok(port),
        }
    }

    pub fn unit_id(&self) -> Result<u8, FormError> {
        parse_int(&self.unit_id, "Unit id", u8::MAX)
    }

    pub fn timeout(&self) -> Result<Duration, FormError> {
        let max = MAX_RESPONSE_TIMEOUT.as_millis() as u64;
        match parse_int(&self.timeout_ms, "Timeout", max)? {
            0 => Err(field("Timeout", "must be at least 1 ms")),
            ms => Ok(Duration::from_millis(ms)),
        }
    }

    pub fn connection(&self) -> Result<TcpParams, FormError> {
        let params = TcpParams {
            host: self.host()?,
            port: self.port()?,
            response_timeout: self.timeout()?,
        };
        params
            .validate()
            .map_err(|error| field("Connection", error.to_string()))?;
        Ok(params)
    }

    pub fn draft(&self) -> Result<DeviceDraft, FormError> {
        if self.name.trim().is_empty() {
            return Err(field("Name", "is required"));
        }
        Ok(DeviceDraft::new(self.name.trim(), self.connection()?).with_unit_id(self.unit_id()?))
    }

    /// Whether the form differs from what is stored for `device`.
    pub fn differs_from(&self, device: &Device) -> bool {
        self.draft()
            .map(|draft| draft != device.draft())
            .unwrap_or(true)
    }
}

/// Request parameters as typed by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestForm {
    pub function: FunctionCode,
    pub address: String,
    pub quantity: String,
    /// Where function 0x17 writes. Its address and quantity above are what it
    /// reads.
    pub write_address: String,
    /// How many registers function 0x17 writes.
    pub write_quantity: String,
    /// State a coil write sets: `true` for ON.
    pub coil_value: bool,
    /// Value a register write stores, decimal or `0x` hexadecimal.
    pub register_value: String,
    /// Values a block write stores, one per register from the start address on,
    /// as typed in the register format of the display. A cell that was never
    /// edited is `None` and reads as zero in whatever format is chosen. Cells
    /// past the quantity are kept in case it grows again.
    pub block: Vec<Option<String>>,
    /// States a coil block write sets, one per coil from the start address on.
    /// Coils past the end read as OFF; those past the quantity are kept in case
    /// it grows again.
    pub coil_block: Vec<bool>,
    pub poll_interval_ms: String,
}

impl Default for RequestForm {
    fn default() -> Self {
        Self {
            function: FunctionCode::ReadCoils,
            address: "0".into(),
            quantity: "16".into(),
            write_address: "0".into(),
            write_quantity: "1".into(),
            coil_value: false,
            register_value: "0".into(),
            block: Vec::new(),
            coil_block: Vec::new(),
            poll_interval_ms: DEFAULT_POLL_INTERVAL_MS.to_string(),
        }
    }
}

impl RequestForm {
    pub fn address(&self) -> Result<u16, FormError> {
        parse_int(&self.address, "Start address", u16::MAX)
    }

    pub fn quantity(&self) -> Result<u16, FormError> {
        match parse_int(&self.quantity, "Quantity", self.function.max_quantity())? {
            0 => Err(field("Quantity", "must be at least 1")),
            quantity => Ok(quantity),
        }
    }

    pub fn write_address(&self) -> Result<u16, FormError> {
        parse_int(&self.write_address, "Write address", u16::MAX)
    }

    pub fn write_quantity(&self) -> Result<u16, FormError> {
        match parse_int(
            &self.write_quantity,
            "Write quantity",
            ReadWriteMultipleRegisters::MAX_WRITE_QUANTITY,
        )? {
            0 => Err(field("Write quantity", "must be at least 1")),
            quantity => Ok(quantity),
        }
    }

    /// Whether the output display takes register values to write: with function
    /// 0x10 and function 0x17.
    pub fn writes_register_block(&self) -> bool {
        matches!(
            self.function,
            FunctionCode::WriteMultipleRegisters | FunctionCode::ReadWriteMultipleRegisters
        )
    }

    /// First register of the block the cells of the output display are written to.
    pub fn block_start(&self) -> Result<u16, FormError> {
        match self.function {
            FunctionCode::ReadWriteMultipleRegisters => self.write_address(),
            _ => self.address(),
        }
    }

    /// How many registers that block has.
    pub fn block_quantity(&self) -> Result<u16, FormError> {
        match self.function {
            FunctionCode::ReadWriteMultipleRegisters => self.write_quantity(),
            _ => self.quantity(),
        }
    }

    pub fn register_value(&self) -> Result<u16, FormError> {
        parse_register_value(&self.register_value)
    }

    /// The state the coil block write sets the coil at `offset` from the start to.
    pub fn coil_block_value(&self, offset: usize) -> bool {
        self.coil_block.get(offset).copied().unwrap_or(false)
    }

    pub fn toggle_coil_block(&mut self, offset: usize) {
        let on = self.coil_block_value(offset);
        self.set_coil_block_value(offset, !on);
    }

    pub fn set_coil_block_value(&mut self, offset: usize, on: bool) {
        if self.coil_block.len() <= offset {
            self.coil_block.resize(offset + 1, false);
        }
        self.coil_block[offset] = on;
    }

    /// Sets every coil of a block of `quantity` coils to `on`.
    pub fn fill_coil_block(&mut self, quantity: usize, on: bool) {
        for offset in 0..quantity {
            self.set_coil_block_value(offset, on);
        }
    }

    /// What the cell of the block write at `cell` shows in `format`. A cell is
    /// one value, which for a float is two registers.
    pub fn block_value(&self, cell: usize, format: RegisterFormat) -> String {
        match self.block.get(cell) {
            Some(Some(text)) => text.clone(),
            _ => format.zero(),
        }
    }

    pub fn set_block_value(&mut self, cell: usize, value: String) {
        if self.block.len() <= cell {
            self.block.resize(cell + 1, None);
        }
        self.block[cell] = Some(value);
    }

    /// How many values a block of the quantity typed holds in `format`. A
    /// register left over, when the quantity is not a multiple of what one value
    /// takes, has no cell.
    pub fn block_cells(&self, format: RegisterFormat) -> usize {
        self.block_quantity()
            .map_or(0, |quantity| usize::from(quantity) / format.words())
    }

    /// The registers of the cell at `cell`, whose first register is `address`,
    /// read as `format`.
    pub fn block_cell(
        &self,
        cell: usize,
        address: u16,
        format: RegisterFormat,
    ) -> Result<Vec<u16>, FormError> {
        format
            .parse(&self.block_value(cell, format))
            .map_err(|reason| FormError::Register {
                first: address,
                last: address.saturating_add(format.words() as u16 - 1),
                reason,
            })
    }

    /// Rewrites the typed cells from one register format to another, so every
    /// register keeps its value. A cell that is not a valid value in `from` has
    /// nothing to carry over: it stays as typed when both formats take the same
    /// number of registers, and is emptied when the registers are regrouped.
    pub fn convert_block(&mut self, from: RegisterFormat, to: RegisterFormat) {
        if from.words() == to.words() {
            for cell in self.block.iter_mut().flatten() {
                if let Ok(words) = from.parse(cell) {
                    *cell = to.format(&words);
                }
            }
            return;
        }

        // A float is two registers, so the cells no longer line up with the
        // registers. Go through the registers: each with its value, if it has
        // one, and whether anyone typed it.
        let mut registers: Vec<(Option<u16>, bool)> = Vec::new();
        for cell in &self.block {
            match cell {
                None => registers.extend(vec![(Some(0), false); from.words()]),
                Some(text) => match from.parse(text) {
                    Ok(words) => registers.extend(words.into_iter().map(|word| (Some(word), true))),
                    Err(_) => registers.extend(vec![(None, true); from.words()]),
                },
            }
        }
        self.block = registers
            .chunks(to.words())
            .map(|group| {
                if group.iter().all(|&(_, typed)| !typed) {
                    return None;
                }
                let words: Option<Vec<u16>> = group.iter().map(|&(word, _)| word).collect();
                Some(match words {
                    Some(mut words) => {
                        // The last group may be short of a register.
                        words.resize(to.words(), 0);
                        to.format(&words)
                    }
                    None => String::new(),
                })
            })
            .collect();
    }

    /// The registers of the cells of a block of `quantity` registers from
    /// `start`, as typed in `format`. `quantity_field` names the field to blame
    /// when the quantity cannot be split into whole values.
    fn block_registers(
        &self,
        start: u16,
        quantity: u16,
        quantity_field: &'static str,
        format: RegisterFormat,
    ) -> Result<Vec<u16>, FormError> {
        let quantity = usize::from(quantity);
        let words = format.words();
        if quantity % words != 0 {
            return Err(field(
                quantity_field,
                format!(
                    "must be a multiple of {words}, as {format} takes {words} registers per value"
                ),
            ));
        }
        let mut values = Vec::with_capacity(quantity);
        for cell in 0..quantity / words {
            let at = start.saturating_add((cell * words) as u16);
            values.extend(self.block_cell(cell, at, format)?);
        }
        Ok(values)
    }

    /// The request the form describes. `format` is the register format the
    /// cells of a block write are typed in.
    pub fn request(&self, format: RegisterFormat) -> Result<Request, FormError> {
        let address = self.address()?;
        match self.function {
            // A write covers exactly one coil, so the quantity does not apply.
            FunctionCode::WriteSingleCoil => Ok(Request::write_coil(address, self.coil_value)),
            FunctionCode::WriteSingleRegister => {
                Ok(Request::write_register(address, self.register_value()?))
            }
            FunctionCode::WriteMultipleCoils => {
                let quantity = usize::from(self.quantity()?);
                let values = (0..quantity).map(|n| self.coil_block_value(n)).collect();
                Ok(Request::write_coils(address, values)?)
            }
            FunctionCode::WriteMultipleRegisters => {
                let values = self.block_registers(address, self.quantity()?, "Quantity", format)?;
                Ok(Request::write_registers(address, values)?)
            }
            FunctionCode::ReadWriteMultipleRegisters => {
                let read_quantity = self.quantity()?;
                let write_address = self.write_address()?;
                let values = self.block_registers(
                    write_address,
                    self.write_quantity()?,
                    "Write quantity",
                    format,
                )?;
                Ok(Request::read_write_registers(
                    address,
                    read_quantity,
                    write_address,
                    values,
                )?)
            }
            function => Ok(Request::read(function, address, self.quantity()?)?),
        }
    }

    pub fn poll_interval(&self) -> Result<Duration, FormError> {
        let ms = parse_int(&self.poll_interval_ms, "Poll interval", 3_600_000u64)?;
        if ms < MIN_POLL_INTERVAL_MS {
            return Err(field(
                "Poll interval",
                format!("must be at least {MIN_POLL_INTERVAL_MS} ms"),
            ));
        }
        Ok(Duration::from_millis(ms))
    }
}

/// Shape of the result grid that is actually drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridLayout {
    /// Cells per row. When `fit` is set this is only the fallback: the view
    /// works out how many columns fit the space it is given.
    pub columns: u16,
    /// Use as many columns as fit the available width.
    pub fit: bool,
}

/// Output display settings as typed by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayForm {
    /// Cells per row, for bit and register tables alike.
    pub columns: String,
    /// Fit as many columns as the window allows, ignoring `columns`.
    pub fit_columns: bool,
    pub register_format: RegisterFormat,
}

impl Default for DisplayForm {
    fn default() -> Self {
        Self {
            columns: DEFAULT_GRID_COLUMNS.to_string(),
            fit_columns: false,
            register_format: RegisterFormat::default(),
        }
    }
}

impl DisplayForm {
    pub fn columns(&self) -> Result<u16, FormError> {
        parse_columns(&self.columns, "Columns")
    }

    /// The layout to draw. A column count that does not parse keeps its
    /// default, so half-typed input never breaks the grid.
    pub fn layout(&self) -> GridLayout {
        GridLayout {
            columns: self.columns().unwrap_or(DEFAULT_GRID_COLUMNS),
            fit: self.fit_columns,
        }
    }
}

fn parse_columns(raw: &str, name: &'static str) -> Result<u16, FormError> {
    match parse_int(raw, name, MAX_GRID_COLUMNS)? {
        0 => Err(field(name, "must be at least 1")),
        columns => Ok(columns),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use modbust_core::device::DeviceId;
    use modbust_core::function::{ReadCoils, ReadDiscreteInputs};

    #[test]
    fn parses_decimal_and_hex() {
        assert_eq!(parse_int(" 42 ", "x", u16::MAX), Ok(42));
        assert_eq!(parse_int("0x1F", "x", u16::MAX), Ok(31));
        assert_eq!(parse_int("0XfF", "x", u16::MAX), Ok(255));
        assert!(parse_int("65536", "x", u16::MAX).is_err());
        assert!(parse_int("256", "x", u8::MAX).is_err());
        assert!(parse_int("11", "x", 10u64).is_err());
        assert!(parse_int("", "x", u16::MAX).is_err());
        assert!(parse_int("-1", "x", u16::MAX).is_err());
        assert!(parse_int("0xZZ", "x", u16::MAX).is_err());
    }

    #[test]
    fn default_device_form_is_valid() {
        let form = DeviceForm::default();
        assert!(form.connection().is_ok());
        assert!(form.draft().is_err(), "a name is still required to save");
    }

    #[test]
    fn device_form_round_trip() {
        let device = Device {
            id: DeviceId(1),
            name: "PLC".into(),
            connection: TcpParams::new("10.0.0.2", 1502)
                .with_response_timeout(Duration::from_millis(300)),
            unit_id: 3,
        };
        let form = DeviceForm::from_device(&device);
        assert_eq!(form.draft().unwrap(), device.draft());
        assert!(!form.differs_from(&device));

        let edited = DeviceForm {
            unit_id: "4".into(),
            ..form
        };
        assert!(edited.differs_from(&device));
    }

    #[test]
    fn rejects_bad_connection_fields() {
        let base = DeviceForm::default();
        for form in [
            DeviceForm {
                host: "  ".into(),
                ..base.clone()
            },
            DeviceForm {
                host: "plc 1".into(),
                ..base.clone()
            },
            DeviceForm {
                port: "0".into(),
                ..base.clone()
            },
            DeviceForm {
                port: "70000".into(),
                ..base.clone()
            },
            DeviceForm {
                timeout_ms: "0".into(),
                ..base.clone()
            },
            DeviceForm {
                timeout_ms: "99999999".into(),
                ..base
            },
        ] {
            assert!(form.connection().is_err(), "{form:?}");
        }
    }

    #[test]
    fn builds_requests() {
        let form = RequestForm {
            address: "0x10".into(),
            quantity: "8".into(),
            ..RequestForm::default()
        };
        assert_eq!(
            form.request(RegisterFormat::Unsigned).unwrap(),
            Request::from(ReadCoils::new(16, 8).unwrap())
        );

        let inputs = RequestForm {
            function: FunctionCode::ReadDiscreteInputs,
            ..form.clone()
        };
        assert_eq!(
            inputs.request(RegisterFormat::Unsigned).unwrap(),
            Request::from(ReadDiscreteInputs::new(16, 8).unwrap())
        );
        assert_ne!(
            inputs.request(RegisterFormat::Unsigned).unwrap(),
            form.request(RegisterFormat::Unsigned).unwrap()
        );

        for &function in FunctionCode::ALL.iter().filter(|f| !f.is_write()) {
            let too_many = RequestForm {
                function,
                quantity: (function.max_quantity() + 1).to_string(),
                ..RequestForm::default()
            };
            assert!(too_many.quantity().is_err(), "{function}");
            assert!(
                too_many.request(RegisterFormat::Unsigned).is_err(),
                "{function}"
            );

            let at_limit = RequestForm {
                function,
                quantity: function.max_quantity().to_string(),
                ..RequestForm::default()
            };
            assert!(
                at_limit.request(RegisterFormat::Unsigned).is_ok(),
                "{function}"
            );
        }

        let past_end = RequestForm {
            address: "65535".into(),
            quantity: "2".into(),
            ..RequestForm::default()
        };
        assert!(matches!(
            past_end.request(RegisterFormat::Unsigned),
            Err(FormError::Request(_))
        ));
    }

    #[test]
    fn display_form_defaults() {
        let form = DisplayForm::default();
        assert_eq!(form.columns(), Ok(10));
        assert_eq!(
            form.layout(),
            GridLayout {
                columns: 10,
                fit: false
            }
        );
        assert_eq!(form.register_format, RegisterFormat::Unsigned);
    }

    #[test]
    fn columns_accept_hex_and_fitting_is_a_flag() {
        let form = DisplayForm {
            columns: "0x10".into(),
            fit_columns: true,
            ..DisplayForm::default()
        };
        assert_eq!(
            form.layout(),
            GridLayout {
                columns: 16,
                fit: true
            }
        );
    }

    #[test]
    fn display_form_rejects_out_of_range_counts() {
        for raw in ["", "0", "65", "x", "-1"] {
            let form = DisplayForm {
                columns: raw.into(),
                ..DisplayForm::default()
            };
            assert!(form.columns().is_err(), "{raw:?}");
            assert_eq!(form.layout().columns, DEFAULT_GRID_COLUMNS, "{raw:?}");
        }
    }

    #[test]
    fn converting_the_block_keeps_every_value() {
        use RegisterFormat::*;
        let mut form = RequestForm::default();
        form.set_block_value(0, "-2".into());
        form.set_block_value(1, "0xFF".into());
        form.set_block_value(2, "junk".into());
        form.set_block_value(4, "7".into());

        form.convert_block(Signed, Hex);
        assert_eq!(form.block_value(0, Hex), "0xFFFE");
        assert_eq!(form.block_value(1, Hex), "0x00FF");
        assert_eq!(form.block_value(4, Hex), "0x0007");
        // What is not a number has nothing to convert and is left to be fixed.
        assert_eq!(form.block_value(2, Hex), "junk");

        form.convert_block(Hex, Binary);
        assert_eq!(form.block_value(0, Binary), "11111111 11111110");
        assert_eq!(form.block_value(4, Binary), "00000000 00000111");

        form.convert_block(Binary, Unsigned);
        assert_eq!(form.block_value(0, Unsigned), "65534");
        form.convert_block(Unsigned, Signed);
        assert_eq!(form.block_value(0, Signed), "-2");
        assert_eq!(form.block_value(1, Signed), "255");
    }

    #[test]
    fn cells_never_edited_are_zero_in_any_format() {
        use RegisterFormat::*;
        let mut form = RequestForm::default();
        form.set_block_value(2, "5".into());
        // Cell 1 sits in the gap that setting cell 2 opened.
        for (format, zero) in [
            (Unsigned, "0"),
            (Signed, "0"),
            (Hex, "0x0000"),
            (Binary, "00000000 00000000"),
        ] {
            assert_eq!(form.block_value(1, format), zero);
            assert_eq!(form.block_value(9, format), zero);
        }
        // Converting leaves them alone, so they follow the format by themselves.
        form.convert_block(Unsigned, Hex);
        assert_eq!(form.block_value(1, Hex), "0x0000");
    }

    #[test]
    fn a_block_is_typed_in_the_given_format() {
        use RegisterFormat::*;
        let mut form = RequestForm {
            function: FunctionCode::WriteMultipleRegisters,
            address: "4".into(),
            quantity: "3".into(),
            ..RequestForm::default()
        };
        form.set_block_value(0, "-2".into());
        form.set_block_value(1, "7".into());

        let request = form.request(Signed).unwrap();
        assert_eq!(request.pdu()[6..], [0xFF, 0xFE, 0x00, 0x07, 0, 0]);
        // The same text means something else, or nothing, in another format.
        assert_eq!(
            form.request(Unsigned).unwrap_err().to_string(),
            "register 4: must be a number from 0 to 65535"
        );
        form.set_block_value(0, "10".into());
        assert_eq!(form.request(Hex).unwrap().pdu()[6..8], [0x00, 0x10]);
        assert_eq!(form.request(Unsigned).unwrap().pdu()[6..8], [0x00, 0x0A]);
    }

    #[test]
    fn a_write_form_builds_a_coil_write_and_ignores_the_quantity() {
        let form = RequestForm {
            function: FunctionCode::WriteSingleCoil,
            address: "0x10".into(),
            quantity: "not a number".into(),
            coil_value: true,
            ..RequestForm::default()
        };
        assert_eq!(
            form.request(RegisterFormat::Unsigned).unwrap(),
            Request::write_coil(16, true)
        );

        let off = RequestForm {
            coil_value: false,
            ..form.clone()
        };
        assert_eq!(
            off.request(RegisterFormat::Unsigned).unwrap(),
            Request::write_coil(16, false)
        );

        let bad_address = RequestForm {
            address: "70000".into(),
            ..form
        };
        assert!(matches!(
            bad_address.request(RegisterFormat::Unsigned),
            Err(FormError::Field { .. })
        ));
    }

    #[test]
    fn a_register_write_form_builds_a_register_write() {
        let form = RequestForm {
            function: FunctionCode::WriteSingleRegister,
            address: "40".into(),
            quantity: "not a number".into(),
            register_value: "0xBEEF".into(),
            ..RequestForm::default()
        };
        assert_eq!(
            form.request(RegisterFormat::Unsigned).unwrap(),
            Request::write_register(40, 0xBEEF)
        );

        let decimal = RequestForm {
            register_value: "43".into(),
            ..form.clone()
        };
        assert_eq!(
            decimal.request(RegisterFormat::Unsigned).unwrap(),
            Request::write_register(40, 43)
        );

        for bad in ["65536", "-1", "on", ""] {
            let form = RequestForm {
                register_value: bad.into(),
                ..form.clone()
            };
            assert!(
                matches!(
                    form.request(RegisterFormat::Unsigned),
                    Err(FormError::Field { .. })
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn poll_interval_has_a_floor() {
        let form = RequestForm {
            poll_interval_ms: "5".into(),
            ..RequestForm::default()
        };
        assert!(form.poll_interval().is_err());
        let form = RequestForm {
            poll_interval_ms: "250".into(),
            ..RequestForm::default()
        };
        assert_eq!(form.poll_interval(), Ok(Duration::from_millis(250)));
    }
}
