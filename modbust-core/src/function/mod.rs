//! MODBUS function layer.
//!
//! Requests are validated against the protocol limits when constructed, so a
//! [`Request`] value is always something a compliant slave could answer.
//! Execution is delegated to a [`Transport`].

mod bits;
mod read_coils;
mod read_discrete_inputs;
mod read_holding_registers;
mod read_input_registers;
mod read_write_multiple_registers;
mod registers;
mod write_multiple_coils;
mod write_multiple_registers;
mod write_single_coil;
mod write_single_register;

use std::fmt;

pub use bits::Bits;
pub use read_coils::ReadCoils;
pub use read_discrete_inputs::ReadDiscreteInputs;
pub use read_holding_registers::ReadHoldingRegisters;
pub use read_input_registers::ReadInputRegisters;
pub use read_write_multiple_registers::{ReadWriteMultipleRegisters, RegistersExchanged};
pub use registers::RegisterValues;
pub use write_multiple_coils::WriteMultipleCoils;
pub use write_multiple_registers::WriteMultipleRegisters;
pub use write_single_coil::WriteSingleCoil;
pub use write_single_register::WriteSingleRegister;

use crate::transport::{Transport, TransportError};

/// Function codes supported by modbust.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FunctionCode {
    ReadCoils,
    ReadDiscreteInputs,
    ReadHoldingRegisters,
    ReadInputRegisters,
    WriteSingleCoil,
    WriteSingleRegister,
    WriteMultipleCoils,
    WriteMultipleRegisters,
    ReadWriteMultipleRegisters,
}

impl FunctionCode {
    pub const ALL: &'static [FunctionCode] = &[
        FunctionCode::ReadCoils,
        FunctionCode::ReadDiscreteInputs,
        FunctionCode::ReadHoldingRegisters,
        FunctionCode::ReadInputRegisters,
        FunctionCode::WriteSingleCoil,
        FunctionCode::WriteSingleRegister,
        FunctionCode::WriteMultipleCoils,
        FunctionCode::WriteMultipleRegisters,
        FunctionCode::ReadWriteMultipleRegisters,
    ];

    /// The function with the given function code, if modbust supports it.
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|function| function.code() == code)
    }

    pub fn code(self) -> u8 {
        match self {
            Self::ReadCoils => ReadCoils::FUNCTION_CODE,
            Self::ReadDiscreteInputs => ReadDiscreteInputs::FUNCTION_CODE,
            Self::ReadHoldingRegisters => ReadHoldingRegisters::FUNCTION_CODE,
            Self::ReadInputRegisters => ReadInputRegisters::FUNCTION_CODE,
            Self::WriteSingleCoil => WriteSingleCoil::FUNCTION_CODE,
            Self::WriteSingleRegister => WriteSingleRegister::FUNCTION_CODE,
            Self::WriteMultipleCoils => WriteMultipleCoils::FUNCTION_CODE,
            Self::WriteMultipleRegisters => WriteMultipleRegisters::FUNCTION_CODE,
            Self::ReadWriteMultipleRegisters => ReadWriteMultipleRegisters::FUNCTION_CODE,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ReadCoils => "Read Coils",
            Self::ReadDiscreteInputs => "Read Discrete Inputs",
            Self::ReadHoldingRegisters => "Read Holding Registers",
            Self::ReadInputRegisters => "Read Input Registers",
            Self::WriteSingleCoil => "Write Single Coil",
            Self::WriteSingleRegister => "Write Single Register",
            Self::WriteMultipleCoils => "Write Multiple Coils",
            Self::WriteMultipleRegisters => "Write Multiple Registers",
            Self::ReadWriteMultipleRegisters => "Read/Write Multiple Registers",
        }
    }

    /// The conventional five-digit reference numbers of the table the function
    /// reads or writes. The leading digit names the table (0 coils, 1 discrete inputs,
    /// 3 input registers, 4 holding registers) and the rest counts from 1, so
    /// protocol address 0 of the coil table is reference 00001. It is a
    /// naming convention only; nothing on the wire carries it.
    pub fn conventional_range(self) -> &'static str {
        match self {
            Self::ReadCoils | Self::WriteSingleCoil | Self::WriteMultipleCoils => "00001–09999",
            Self::WriteSingleRegister
            | Self::WriteMultipleRegisters
            | Self::ReadWriteMultipleRegisters => "40001–49999",
            Self::ReadDiscreteInputs => "10001–19999",
            Self::ReadInputRegisters => "30001–39999",
            Self::ReadHoldingRegisters => "40001–49999",
        }
    }

    /// Largest quantity a single request of this function may ask for. For
    /// function 0x17 that is the quantity it reads; it writes fewer.
    pub fn max_quantity(self) -> u16 {
        match self {
            Self::ReadCoils => ReadCoils::MAX_QUANTITY,
            Self::ReadDiscreteInputs => ReadDiscreteInputs::MAX_QUANTITY,
            Self::ReadHoldingRegisters => ReadHoldingRegisters::MAX_QUANTITY,
            Self::ReadInputRegisters => ReadInputRegisters::MAX_QUANTITY,
            Self::WriteSingleCoil => WriteSingleCoil::QUANTITY,
            Self::WriteSingleRegister => WriteSingleRegister::QUANTITY,
            Self::WriteMultipleCoils => WriteMultipleCoils::MAX_QUANTITY,
            Self::WriteMultipleRegisters => WriteMultipleRegisters::MAX_QUANTITY,
            Self::ReadWriteMultipleRegisters => ReadWriteMultipleRegisters::MAX_READ_QUANTITY,
        }
    }

    /// Name of the data table the function reads from or writes to.
    pub fn table(self) -> &'static str {
        match self {
            Self::ReadCoils | Self::WriteSingleCoil | Self::WriteMultipleCoils => "Coils",
            Self::WriteSingleRegister
            | Self::WriteMultipleRegisters
            | Self::ReadWriteMultipleRegisters => "Holding registers",
            Self::ReadDiscreteInputs => "Discrete inputs",
            Self::ReadHoldingRegisters => "Holding registers",
            Self::ReadInputRegisters => "Input registers",
        }
    }

    /// Whether the function returns 16-bit registers rather than single bits.
    pub fn reads_registers(self) -> bool {
        match self {
            Self::ReadCoils
            | Self::ReadDiscreteInputs
            | Self::WriteSingleCoil
            | Self::WriteSingleRegister
            | Self::WriteMultipleCoils
            | Self::WriteMultipleRegisters => false,
            Self::ReadHoldingRegisters
            | Self::ReadInputRegisters
            | Self::ReadWriteMultipleRegisters => true,
        }
    }

    /// Whether the function changes data on the slave. Such requests must never
    /// be repeated automatically.
    pub fn is_write(self) -> bool {
        match self {
            Self::WriteSingleCoil
            | Self::WriteSingleRegister
            | Self::WriteMultipleCoils
            | Self::WriteMultipleRegisters
            | Self::ReadWriteMultipleRegisters => true,
            Self::ReadCoils
            | Self::ReadDiscreteInputs
            | Self::ReadHoldingRegisters
            | Self::ReadInputRegisters => false,
        }
    }
}

/// `0x03 Read Holding Registers (40001–49999)`
impl fmt::Display for FunctionCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "0x{:02X} {} ({})",
            self.code(),
            self.name(),
            self.conventional_range()
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    #[error("quantity must be between 1 and {max}, got {quantity}")]
    QuantityOutOfRange { quantity: u16, max: u16 },

    #[error("{quantity} items starting at address {start} exceed the last address 65535")]
    AddressOverflow { start: u16, quantity: u16 },

    #[error("function 0x{code:02X} writes and cannot be built as a read")]
    NotARead { code: u8 },
}

/// A validated request for any supported function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    ReadCoils(ReadCoils),
    ReadDiscreteInputs(ReadDiscreteInputs),
    ReadHoldingRegisters(ReadHoldingRegisters),
    ReadInputRegisters(ReadInputRegisters),
    WriteSingleCoil(WriteSingleCoil),
    WriteSingleRegister(WriteSingleRegister),
    WriteMultipleCoils(WriteMultipleCoils),
    WriteMultipleRegisters(WriteMultipleRegisters),
    ReadWriteMultipleRegisters(ReadWriteMultipleRegisters),
}

impl Request {
    /// Builds the read request for `function`, validating the range. Write
    /// functions are not reads and are rejected.
    pub fn read(function: FunctionCode, start: u16, quantity: u16) -> Result<Self, RequestError> {
        Ok(match function {
            FunctionCode::WriteSingleCoil
            | FunctionCode::WriteSingleRegister
            | FunctionCode::WriteMultipleCoils
            | FunctionCode::WriteMultipleRegisters
            | FunctionCode::ReadWriteMultipleRegisters => {
                return Err(RequestError::NotARead {
                    code: function.code(),
                });
            }
            FunctionCode::ReadCoils => ReadCoils::new(start, quantity)?.into(),
            FunctionCode::ReadDiscreteInputs => ReadDiscreteInputs::new(start, quantity)?.into(),
            FunctionCode::ReadHoldingRegisters => {
                ReadHoldingRegisters::new(start, quantity)?.into()
            }
            FunctionCode::ReadInputRegisters => ReadInputRegisters::new(start, quantity)?.into(),
        })
    }

    /// Builds the request that sets the coil at `address` to `value`.
    pub fn write_coil(address: u16, value: bool) -> Self {
        WriteSingleCoil::new(address, value).into()
    }

    /// Builds the request that sets the holding register at `address` to `value`.
    pub fn write_register(address: u16, value: u16) -> Self {
        WriteSingleRegister::new(address, value).into()
    }

    /// Builds the request that sets the coils from `start` on to `values`,
    /// validating the range.
    pub fn write_coils(start: u16, values: Vec<bool>) -> Result<Self, RequestError> {
        Ok(WriteMultipleCoils::new(start, values)?.into())
    }

    /// Builds the request that sets the holding registers from `start` on to
    /// `values`, validating the range.
    pub fn write_registers(start: u16, values: Vec<u16>) -> Result<Self, RequestError> {
        Ok(WriteMultipleRegisters::new(start, values)?.into())
    }

    /// Builds the request that sets the holding registers from `write_start` on
    /// to `values` and then reads `read_quantity` holding registers from
    /// `read_start`, validating both ranges.
    pub fn read_write_registers(
        read_start: u16,
        read_quantity: u16,
        write_start: u16,
        values: Vec<u16>,
    ) -> Result<Self, RequestError> {
        Ok(ReadWriteMultipleRegisters::new(read_start, read_quantity, write_start, values)?.into())
    }

    pub fn function(&self) -> FunctionCode {
        match self {
            Self::WriteSingleCoil(_) => FunctionCode::WriteSingleCoil,
            Self::WriteSingleRegister(_) => FunctionCode::WriteSingleRegister,
            Self::WriteMultipleCoils(_) => FunctionCode::WriteMultipleCoils,
            Self::WriteMultipleRegisters(_) => FunctionCode::WriteMultipleRegisters,
            Self::ReadWriteMultipleRegisters(_) => FunctionCode::ReadWriteMultipleRegisters,
            Self::ReadCoils(_) => FunctionCode::ReadCoils,
            Self::ReadDiscreteInputs(_) => FunctionCode::ReadDiscreteInputs,
            Self::ReadHoldingRegisters(_) => FunctionCode::ReadHoldingRegisters,
            Self::ReadInputRegisters(_) => FunctionCode::ReadInputRegisters,
        }
    }

    /// First address covered by the request. For function 0x17 that is the
    /// first register it reads.
    pub fn start(&self) -> u16 {
        match self {
            Self::ReadCoils(request) => request.start(),
            Self::ReadDiscreteInputs(request) => request.start(),
            Self::ReadHoldingRegisters(request) => request.start(),
            Self::ReadInputRegisters(request) => request.start(),
            Self::WriteSingleCoil(request) => request.address(),
            Self::WriteSingleRegister(request) => request.address(),
            Self::WriteMultipleCoils(request) => request.start(),
            Self::WriteMultipleRegisters(request) => request.start(),
            Self::ReadWriteMultipleRegisters(request) => request.read_start(),
        }
    }

    pub fn quantity(&self) -> u16 {
        match self {
            Self::ReadCoils(request) => request.quantity(),
            Self::ReadDiscreteInputs(request) => request.quantity(),
            Self::ReadHoldingRegisters(request) => request.quantity(),
            Self::ReadInputRegisters(request) => request.quantity(),
            Self::WriteSingleCoil(_) => WriteSingleCoil::QUANTITY,
            Self::WriteSingleRegister(_) => WriteSingleRegister::QUANTITY,
            Self::WriteMultipleCoils(request) => request.quantity(),
            Self::WriteMultipleRegisters(request) => request.quantity(),
            Self::ReadWriteMultipleRegisters(request) => request.read_quantity(),
        }
    }

    /// Last address covered by the request (the last one read, for function 0x17).
    pub fn end(&self) -> u16 {
        match self {
            Self::ReadCoils(request) => request.end(),
            Self::ReadDiscreteInputs(request) => request.end(),
            Self::ReadHoldingRegisters(request) => request.end(),
            Self::ReadInputRegisters(request) => request.end(),
            Self::WriteSingleCoil(request) => request.address(),
            Self::WriteSingleRegister(request) => request.address(),
            Self::WriteMultipleCoils(request) => request.end(),
            Self::WriteMultipleRegisters(request) => request.end(),
            Self::ReadWriteMultipleRegisters(request) => request.read_end(),
        }
    }

    /// Request PDU as it goes on the wire (function code + data).
    pub fn pdu(&self) -> Vec<u8> {
        match self {
            Self::ReadCoils(request) => request.pdu().to_vec(),
            Self::ReadDiscreteInputs(request) => request.pdu().to_vec(),
            Self::ReadHoldingRegisters(request) => request.pdu().to_vec(),
            Self::ReadInputRegisters(request) => request.pdu().to_vec(),
            Self::WriteSingleCoil(request) => request.pdu().to_vec(),
            Self::WriteSingleRegister(request) => request.pdu().to_vec(),
            Self::WriteMultipleCoils(request) => request.pdu(),
            Self::WriteMultipleRegisters(request) => request.pdu(),
            Self::ReadWriteMultipleRegisters(request) => request.pdu(),
        }
    }

    pub fn execute(
        &self,
        transport: &mut dyn Transport,
        unit_id: u8,
    ) -> Result<Response, TransportError> {
        match self {
            Self::ReadCoils(request) => request.execute(transport, unit_id).map(Response::Coils),
            Self::ReadDiscreteInputs(request) => request
                .execute(transport, unit_id)
                .map(Response::DiscreteInputs),
            Self::ReadHoldingRegisters(request) => request
                .execute(transport, unit_id)
                .map(Response::HoldingRegisters),
            Self::ReadInputRegisters(request) => request
                .execute(transport, unit_id)
                .map(Response::InputRegisters),
            Self::WriteSingleCoil(request) => request
                .execute(transport, unit_id)
                .map(Response::CoilWritten),
            Self::WriteSingleRegister(request) => request
                .execute(transport, unit_id)
                .map(Response::RegisterWritten),
            Self::WriteMultipleCoils(request) => request
                .execute(transport, unit_id)
                .map(Response::CoilsWritten),
            Self::WriteMultipleRegisters(request) => request
                .execute(transport, unit_id)
                .map(Response::RegistersWritten),
            Self::ReadWriteMultipleRegisters(request) => request
                .execute(transport, unit_id)
                .map(Response::RegistersExchanged),
        }
    }
}

impl From<ReadCoils> for Request {
    fn from(request: ReadCoils) -> Self {
        Self::ReadCoils(request)
    }
}

impl From<ReadDiscreteInputs> for Request {
    fn from(request: ReadDiscreteInputs) -> Self {
        Self::ReadDiscreteInputs(request)
    }
}

impl From<ReadHoldingRegisters> for Request {
    fn from(request: ReadHoldingRegisters) -> Self {
        Self::ReadHoldingRegisters(request)
    }
}

impl From<ReadInputRegisters> for Request {
    fn from(request: ReadInputRegisters) -> Self {
        Self::ReadInputRegisters(request)
    }
}

impl From<WriteSingleCoil> for Request {
    fn from(request: WriteSingleCoil) -> Self {
        Self::WriteSingleCoil(request)
    }
}

impl From<WriteSingleRegister> for Request {
    fn from(request: WriteSingleRegister) -> Self {
        Self::WriteSingleRegister(request)
    }
}

impl From<WriteMultipleCoils> for Request {
    fn from(request: WriteMultipleCoils) -> Self {
        Self::WriteMultipleCoils(request)
    }
}

impl From<ReadWriteMultipleRegisters> for Request {
    fn from(request: ReadWriteMultipleRegisters) -> Self {
        Self::ReadWriteMultipleRegisters(request)
    }
}

impl From<WriteMultipleRegisters> for Request {
    fn from(request: WriteMultipleRegisters) -> Self {
        Self::WriteMultipleRegisters(request)
    }
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let function = self.function();
        match self {
            Self::WriteSingleCoil(write) => {
                return write!(f, "0x{:02X} {} {write}", function.code(), function.name());
            }
            Self::WriteSingleRegister(write) => {
                return write!(f, "0x{:02X} {} {write}", function.code(), function.name());
            }
            Self::WriteMultipleCoils(write) => {
                return write!(f, "0x{:02X} {} {write}", function.code(), function.name());
            }
            Self::WriteMultipleRegisters(write) => {
                return write!(f, "0x{:02X} {} {write}", function.code(), function.name());
            }
            Self::ReadWriteMultipleRegisters(request) => {
                return write!(f, "0x{:02X} {} {request}", function.code(), function.name());
            }
            _ => {}
        }
        write!(
            f,
            "0x{:02X} {} start={} quantity={}",
            function.code(),
            function.name(),
            self.start(),
            self.quantity()
        )
    }
}

/// Decoded response to a [`Request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// Function code 0x01, Read Coils.
    Coils(Bits),
    /// Function code 0x02, Read Discrete Inputs.
    DiscreteInputs(Bits),
    /// Function code 0x03, Read Holding Registers.
    HoldingRegisters(RegisterValues),
    /// Function code 0x04, Read Input Registers.
    InputRegisters(RegisterValues),
    /// Function code 0x05, Write Single Coil. The write the slave confirmed.
    CoilWritten(WriteSingleCoil),
    /// Function code 0x06, Write Single Register. The write the slave confirmed.
    RegisterWritten(WriteSingleRegister),
    /// Function code 0x0F, Write Multiple Coils. The write the slave confirmed.
    CoilsWritten(WriteMultipleCoils),
    /// Function code 0x10, Write Multiple Registers. The write the slave confirmed.
    RegistersWritten(WriteMultipleRegisters),
    /// Function code 0x17, Read/Write Multiple Registers.
    /// The registers a read/write read, once its write was applied.
    RegistersExchanged(RegistersExchanged),
}

impl Response {
    pub fn function(&self) -> FunctionCode {
        match self {
            Self::CoilWritten(_) => FunctionCode::WriteSingleCoil,
            Self::RegisterWritten(_) => FunctionCode::WriteSingleRegister,
            Self::CoilsWritten(_) => FunctionCode::WriteMultipleCoils,
            Self::RegistersWritten(_) => FunctionCode::WriteMultipleRegisters,
            Self::RegistersExchanged(_) => FunctionCode::ReadWriteMultipleRegisters,
            Self::Coils(_) => FunctionCode::ReadCoils,
            Self::DiscreteInputs(_) => FunctionCode::ReadDiscreteInputs,
            Self::HoldingRegisters(_) => FunctionCode::ReadHoldingRegisters,
            Self::InputRegisters(_) => FunctionCode::ReadInputRegisters,
        }
    }

    /// The bit values, for the functions that read single bits.
    pub fn bits(&self) -> Option<&Bits> {
        match self {
            Self::Coils(values) | Self::DiscreteInputs(values) => Some(values),
            Self::HoldingRegisters(_)
            | Self::InputRegisters(_)
            | Self::CoilWritten(_)
            | Self::RegisterWritten(_)
            | Self::CoilsWritten(_)
            | Self::RegistersWritten(_)
            | Self::RegistersExchanged(_) => None,
        }
    }

    /// The register values, for the functions that read 16-bit registers.
    pub fn registers(&self) -> Option<&RegisterValues> {
        match self {
            Self::HoldingRegisters(values) | Self::InputRegisters(values) => Some(values),
            Self::RegistersExchanged(exchanged) => Some(exchanged.read()),
            Self::Coils(_)
            | Self::DiscreteInputs(_)
            | Self::CoilWritten(_)
            | Self::RegisterWritten(_)
            | Self::CoilsWritten(_)
            | Self::RegistersWritten(_) => None,
        }
    }

    /// The write the slave confirmed, for the write functions.
    pub fn written_coil(&self) -> Option<&WriteSingleCoil> {
        match self {
            Self::CoilWritten(write) => Some(write),
            _ => None,
        }
    }

    /// The register write the slave confirmed.
    pub fn written_register(&self) -> Option<&WriteSingleRegister> {
        match self {
            Self::RegisterWritten(write) => Some(write),
            _ => None,
        }
    }

    /// The data without the table it came from. Writes return no data, apart
    /// from the read half of a read/write.
    pub fn into_values(self) -> Option<Values> {
        match self {
            Self::Coils(values) | Self::DiscreteInputs(values) => Some(Values::Bits(values)),
            Self::HoldingRegisters(values) | Self::InputRegisters(values) => {
                Some(Values::Registers(values))
            }
            Self::RegistersExchanged(exchanged) => Some(Values::Registers(exchanged.into_read())),
            Self::CoilWritten(_)
            | Self::RegisterWritten(_)
            | Self::CoilsWritten(_)
            | Self::RegistersWritten(_) => None,
        }
    }

    /// The coil block write the slave confirmed.
    pub fn written_coils(&self) -> Option<&WriteMultipleCoils> {
        match self {
            Self::CoilsWritten(write) => Some(write),
            _ => None,
        }
    }

    /// What a read/write wrote and read.
    pub fn exchanged_registers(&self) -> Option<&RegistersExchanged> {
        match self {
            Self::RegistersExchanged(exchanged) => Some(exchanged),
            _ => None,
        }
    }

    /// The block write the slave confirmed.
    pub fn written_registers(&self) -> Option<&WriteMultipleRegisters> {
        match self {
            Self::RegistersWritten(write) => Some(write),
            _ => None,
        }
    }
}

/// Data returned by a read, independent of which table it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Values {
    Bits(Bits),
    Registers(RegisterValues),
}

impl Values {
    pub fn start(&self) -> u16 {
        match self {
            Self::Bits(values) => values.start(),
            Self::Registers(values) => values.start(),
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Bits(values) => values.len(),
            Self::Registers(values) => values.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn bits(&self) -> Option<&Bits> {
        match self {
            Self::Bits(values) => Some(values),
            Self::Registers(_) => None,
        }
    }

    pub fn registers(&self) -> Option<&RegisterValues> {
        match self {
            Self::Registers(values) => Some(values),
            Self::Bits(_) => None,
        }
    }
}

/// Request PDU shared by the read functions: function, start address, quantity.
fn read_pdu(function: u8, start: u16, quantity: u16) -> [u8; 5] {
    let [start_hi, start_lo] = start.to_be_bytes();

    let [qty_hi, qty_lo] = quantity.to_be_bytes();

    [function, start_hi, start_lo, qty_hi, qty_lo]
}

/// Checks that `quantity` items starting at `start` fit the protocol limits.
fn check_range(start: u16, quantity: u16, max: u16) -> Result<(), RequestError> {
    if quantity == 0 || quantity > max {
        return Err(RequestError::QuantityOutOfRange { quantity, max });
    }

    if start as u32 + quantity as u32 > u16::MAX as u32 + 1 {
        return Err(RequestError::AddressOverflow { start, quantity });
    }

    Ok(())
}

/// Formats a PDU as space separated hex bytes, e.g. `01 00 0A 00 10`.
pub fn format_pdu(pdu: &[u8]) -> String {
    pdu.iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
pub(crate) mod testing {
    use crate::transport::{Transport, TransportError};

    /// In-memory transport used to test the function and session layers.
    #[derive(Debug, Default)]
    pub struct FakeTransport {
        pub coils: Vec<bool>,
        pub discrete_inputs: Vec<bool>,
        pub holding_registers: Vec<u16>,
        pub input_registers: Vec<u16>,
        pub connected: bool,
        pub fail_with: Option<TransportError>,
        pub short_by: usize,
        /// `(function code, unit id, address, quantity)` of every request.
        pub calls: Vec<(u8, u8, u16, u16)>,
    }

    impl FakeTransport {
        pub fn with_coils(coils: Vec<bool>) -> Self {
            Self {
                coils,
                connected: true,
                ..Self::default()
            }
        }

        pub fn with_holding_registers(holding_registers: Vec<u16>) -> Self {
            Self {
                holding_registers,
                connected: true,
                ..Self::default()
            }
        }

        fn read(
            &mut self,
            function: u8,
            unit_id: u8,
            address: u16,
            quantity: u16,
        ) -> Result<Vec<bool>, TransportError> {
            self.calls.push((function, unit_id, address, quantity));
            if let Some(error) = self.fail_with.clone() {
                return Err(error);
            }
            let table = if function == 0x01 {
                &self.coils
            } else {
                &self.discrete_inputs
            };
            let start = usize::from(address);
            let end = start + usize::from(quantity) - self.short_by;
            Ok(table[start..end].to_vec())
        }
    }

    impl FakeTransport {
        fn read_registers(
            &mut self,
            function: u8,
            unit_id: u8,
            address: u16,
            quantity: u16,
        ) -> Result<Vec<u16>, TransportError> {
            self.calls.push((function, unit_id, address, quantity));
            if let Some(error) = self.fail_with.clone() {
                return Err(error);
            }
            let table = if function == 0x03 {
                &self.holding_registers
            } else {
                &self.input_registers
            };
            let start = usize::from(address);
            let end = start + usize::from(quantity) - self.short_by;
            Ok(table[start..end].to_vec())
        }
    }

    impl Transport for FakeTransport {
        fn endpoint(&self) -> String {
            "fake".into()
        }

        fn connect(&mut self) -> Result<(), TransportError> {
            self.connected = true;
            Ok(())
        }

        fn disconnect(&mut self) {
            self.connected = false;
        }

        fn is_connected(&self) -> bool {
            self.connected
        }

        fn read_coils(
            &mut self,
            unit_id: u8,
            address: u16,
            quantity: u16,
        ) -> Result<Vec<bool>, TransportError> {
            self.read(0x01, unit_id, address, quantity)
        }

        fn read_discrete_inputs(
            &mut self,
            unit_id: u8,
            address: u16,
            quantity: u16,
        ) -> Result<Vec<bool>, TransportError> {
            self.read(0x02, unit_id, address, quantity)
        }

        fn read_holding_registers(
            &mut self,
            unit_id: u8,
            address: u16,
            quantity: u16,
        ) -> Result<Vec<u16>, TransportError> {
            self.read_registers(0x03, unit_id, address, quantity)
        }

        fn read_input_registers(
            &mut self,
            unit_id: u8,
            address: u16,
            quantity: u16,
        ) -> Result<Vec<u16>, TransportError> {
            self.read_registers(0x04, unit_id, address, quantity)
        }

        fn write_single_coil(
            &mut self,
            unit_id: u8,
            address: u16,
            value: bool,
        ) -> Result<(), TransportError> {
            self.calls.push((0x05, unit_id, address, 1));
            if let Some(error) = self.fail_with.clone() {
                return Err(error);
            }
            match self.coils.get_mut(usize::from(address)) {
                Some(coil) => {
                    *coil = value;
                    Ok(())
                }
                None => Err(TransportError::Exception(
                    crate::transport::ModbusException::IllegalDataAddress,
                )),
            }
        }

        fn write_coils(
            &mut self,
            unit_id: u8,
            address: u16,
            values: &[bool],
        ) -> Result<(), TransportError> {
            self.calls
                .push((0x0F, unit_id, address, values.len() as u16));
            if let Some(error) = self.fail_with.clone() {
                return Err(error);
            }
            // All or nothing, like a slave.
            let start = usize::from(address);
            match self.coils.get_mut(start..start + values.len()) {
                Some(coils) => {
                    coils.copy_from_slice(values);
                    Ok(())
                }
                None => Err(TransportError::Exception(
                    crate::transport::ModbusException::IllegalDataAddress,
                )),
            }
        }

        fn write_and_read_registers(
            &mut self,
            unit_id: u8,
            write_address: u16,
            values: &[u16],
            read_address: u16,
            read_quantity: u16,
        ) -> Result<Vec<u16>, TransportError> {
            self.calls
                .push((0x17, unit_id, write_address, values.len() as u16));
            if let Some(error) = self.fail_with.clone() {
                return Err(error);
            }
            // Both ranges are checked before anything changes, like a slave.
            let illegal =
                || TransportError::Exception(crate::transport::ModbusException::IllegalDataAddress);
            let write_start = usize::from(write_address);
            let read_start = usize::from(read_address);
            let read_end = read_start + usize::from(read_quantity);
            if write_start + values.len() > self.holding_registers.len()
                || read_end > self.holding_registers.len()
            {
                return Err(illegal());
            }
            self.holding_registers[write_start..write_start + values.len()].copy_from_slice(values);
            Ok(self.holding_registers[read_start..read_end - self.short_by].to_vec())
        }

        fn write_registers(
            &mut self,
            unit_id: u8,
            address: u16,
            values: &[u16],
        ) -> Result<(), TransportError> {
            self.calls
                .push((0x10, unit_id, address, values.len() as u16));
            if let Some(error) = self.fail_with.clone() {
                return Err(error);
            }
            // All or nothing, like a slave.
            let start = usize::from(address);
            match self.holding_registers.get_mut(start..start + values.len()) {
                Some(registers) => {
                    registers.copy_from_slice(values);
                    Ok(())
                }
                None => Err(TransportError::Exception(
                    crate::transport::ModbusException::IllegalDataAddress,
                )),
            }
        }

        fn write_single_register(
            &mut self,
            unit_id: u8,
            address: u16,
            value: u16,
        ) -> Result<(), TransportError> {
            self.calls.push((0x06, unit_id, address, 1));
            if let Some(error) = self.fail_with.clone() {
                return Err(error);
            }
            match self.holding_registers.get_mut(usize::from(address)) {
                Some(register) => {
                    *register = value;
                    Ok(())
                }
                None => Err(TransportError::Exception(
                    crate::transport::ModbusException::IllegalDataAddress,
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_limits() {
        assert!(check_range(0, 1, 2000).is_ok());
        assert!(check_range(0, 2000, 2000).is_ok());
        assert!(check_range(65535, 1, 2000).is_ok());
        assert!(check_range(64536, 1000, 2000).is_ok());
        assert_eq!(
            check_range(0, 0, 2000),
            Err(RequestError::QuantityOutOfRange {
                quantity: 0,
                max: 2000
            })
        );
        assert_eq!(
            check_range(0, 2001, 2000),
            Err(RequestError::QuantityOutOfRange {
                quantity: 2001,
                max: 2000
            })
        );
        assert_eq!(
            check_range(65535, 2, 2000),
            Err(RequestError::AddressOverflow {
                start: 65535,
                quantity: 2
            })
        );
    }

    #[test]
    fn pdu_hex_formatting() {
        assert_eq!(
            format_pdu(&[0x01, 0x00, 0x0A, 0x00, 0x10]),
            "01 00 0A 00 10"
        );
        assert_eq!(format_pdu(&[]), "");
    }

    #[test]
    fn every_read_function_builds_its_own_request() {
        for &function in FunctionCode::ALL.iter().filter(|f| !f.is_write()) {
            let request = Request::read(function, 10, 5).unwrap();
            assert_eq!(request.function(), function);
            assert_eq!(request.start(), 10);
            assert_eq!(request.quantity(), 5);
            assert_eq!(request.end(), 14);
            assert_eq!(request.pdu(), [function.code(), 0, 10, 0, 5]);
            assert!(Request::read(function, 0, function.max_quantity() + 1).is_err());
        }
    }

    #[test]
    fn execution_wraps_values_in_the_matching_response() {
        use testing::FakeTransport;

        let mut transport = FakeTransport::with_coils(vec![true; 8]);
        transport.discrete_inputs = vec![false; 8];

        let coils = Request::read(FunctionCode::ReadCoils, 0, 8)
            .unwrap()
            .execute(&mut transport, 1)
            .unwrap();
        assert!(matches!(coils, Response::Coils(_)));
        assert_eq!(coils.bits().unwrap().count_on(), 8);

        let inputs = Request::read(FunctionCode::ReadDiscreteInputs, 0, 8)
            .unwrap()
            .execute(&mut transport, 1)
            .unwrap();
        assert!(matches!(inputs, Response::DiscreteInputs(_)));
        assert_eq!(inputs.function(), FunctionCode::ReadDiscreteInputs);
        assert_eq!(inputs.bits().unwrap().count_on(), 0);
        assert!(inputs.registers().is_none());

        transport.holding_registers = vec![0x022B, 0, 0x0064];
        let registers = Request::read(FunctionCode::ReadHoldingRegisters, 0, 3)
            .unwrap()
            .execute(&mut transport, 1)
            .unwrap();
        assert!(matches!(registers, Response::HoldingRegisters(_)));
        assert_eq!(registers.function(), FunctionCode::ReadHoldingRegisters);
        assert!(registers.bits().is_none());
        assert_eq!(registers.registers().unwrap().values(), [0x022B, 0, 0x64]);
        assert_eq!(registers.into_values().unwrap().len(), 3);

        transport.input_registers = vec![1, 2, 3];
        let input_registers = Request::read(FunctionCode::ReadInputRegisters, 0, 3)
            .unwrap()
            .execute(&mut transport, 1)
            .unwrap();
        assert!(matches!(input_registers, Response::InputRegisters(_)));
        assert_eq!(input_registers.function(), FunctionCode::ReadInputRegisters);
        assert!(input_registers.bits().is_none());
        assert_eq!(input_registers.registers().unwrap().values(), [1, 2, 3]);
        assert!(matches!(
            input_registers.into_values(),
            Some(Values::Registers(_))
        ));
    }

    #[test]
    fn only_register_functions_read_registers() {
        assert!(!FunctionCode::ReadCoils.reads_registers());
        assert!(!FunctionCode::ReadDiscreteInputs.reads_registers());
        assert!(FunctionCode::ReadHoldingRegisters.reads_registers());
        assert!(FunctionCode::ReadInputRegisters.reads_registers());
        assert_eq!(FunctionCode::ReadHoldingRegisters.max_quantity(), 125);
        assert_eq!(FunctionCode::ReadInputRegisters.max_quantity(), 125);
    }

    #[test]
    fn codes_round_trip_and_unknown_codes_are_rejected() {
        for &function in FunctionCode::ALL {
            assert_eq!(FunctionCode::from_code(function.code()), Some(function));
        }
        for code in [0x00, 0x07, 0x11, 0x85, 0xFF] {
            assert_eq!(FunctionCode::from_code(code), None);
        }
    }

    #[test]
    fn conventional_ranges_follow_the_table_prefixes() {
        let ranges: Vec<_> = FunctionCode::ALL
            .iter()
            .map(|function| function.conventional_range())
            .collect();
        assert_eq!(
            ranges,
            [
                "00001–09999",
                "10001–19999",
                "40001–49999",
                "30001–39999",
                "00001–09999",
                "40001–49999",
                "00001–09999",
                "40001–49999",
                "40001–49999"
            ]
        );
    }

    #[test]
    fn display_names_the_function_and_its_range() {
        assert_eq!(
            FunctionCode::ReadHoldingRegisters.to_string(),
            "0x03 Read Holding Registers (40001–49999)"
        );
        assert_eq!(
            FunctionCode::ReadInputRegisters.to_string(),
            "0x04 Read Input Registers (30001–39999)"
        );
        // Requests stay compact for logs.
        let request = Request::read(FunctionCode::ReadCoils, 5, 3).unwrap();
        assert_eq!(request.to_string(), "0x01 Read Coils start=5 quantity=3");
        assert_eq!(
            Request::write_coil(5, true).to_string(),
            "0x05 Write Single Coil address=5 value=ON"
        );
        assert_eq!(
            FunctionCode::WriteSingleCoil.to_string(),
            "0x05 Write Single Coil (00001–09999)"
        );
    }

    #[test]
    fn only_write_functions_write() {
        for &function in FunctionCode::ALL {
            assert_eq!(
                function.is_write(),
                matches!(
                    function,
                    FunctionCode::WriteSingleCoil
                        | FunctionCode::WriteSingleRegister
                        | FunctionCode::WriteMultipleCoils
                        | FunctionCode::WriteMultipleRegisters
                        | FunctionCode::ReadWriteMultipleRegisters
                )
            );
        }
        assert_eq!(
            FunctionCode::WriteSingleRegister.table(),
            "Holding registers"
        );
        assert_eq!(FunctionCode::WriteSingleRegister.max_quantity(), 1);
        assert!(!FunctionCode::WriteSingleRegister.reads_registers());
        assert!(!FunctionCode::WriteSingleCoil.reads_registers());
        assert_eq!(FunctionCode::WriteSingleCoil.table(), "Coils");
        assert_eq!(FunctionCode::WriteSingleCoil.max_quantity(), 1);
    }

    #[test]
    fn writes_are_not_built_as_reads() {
        assert_eq!(
            Request::read(FunctionCode::WriteSingleCoil, 0, 1),
            Err(RequestError::NotARead { code: 0x05 })
        );
        assert_eq!(
            Request::read(FunctionCode::WriteSingleRegister, 0, 1),
            Err(RequestError::NotARead { code: 0x06 })
        );
        assert_eq!(
            Request::read(FunctionCode::WriteMultipleCoils, 0, 1),
            Err(RequestError::NotARead { code: 0x0F })
        );
        assert_eq!(
            Request::read(FunctionCode::WriteMultipleRegisters, 0, 1),
            Err(RequestError::NotARead { code: 0x10 })
        );
        assert_eq!(
            Request::read(FunctionCode::ReadWriteMultipleRegisters, 0, 1),
            Err(RequestError::NotARead { code: 0x17 })
        );
    }

    #[test]
    fn a_register_write_request_covers_its_single_register() {
        let request = Request::write_register(40, 0xBEEF);
        assert_eq!(request.function(), FunctionCode::WriteSingleRegister);
        assert_eq!(request.start(), 40);
        assert_eq!(request.end(), 40);
        assert_eq!(request.quantity(), 1);
        assert_eq!(request.pdu(), [0x06, 0x00, 0x28, 0xBE, 0xEF]);
        assert_eq!(
            request.to_string(),
            "0x06 Write Single Register address=40 value=48879"
        );
    }

    #[test]
    fn executing_a_register_write_confirms_it_and_returns_no_data() {
        use testing::FakeTransport;

        let mut transport = FakeTransport::with_holding_registers(vec![0; 8]);
        let response = Request::write_register(2, 300)
            .execute(&mut transport, 1)
            .unwrap();

        assert_eq!(response.function(), FunctionCode::WriteSingleRegister);
        assert_eq!(
            response.written_register(),
            Some(&WriteSingleRegister::new(2, 300))
        );
        assert!(response.written_coil().is_none());
        assert!(response.bits().is_none());
        assert!(response.registers().is_none());
        assert_eq!(response.into_values(), None);
        assert_eq!(transport.holding_registers[2], 300);

        let rejected = Request::write_register(8, 1).execute(&mut transport, 1);
        assert!(matches!(rejected, Err(TransportError::Exception(_))));
        assert_eq!(
            transport.holding_registers[..8]
                .iter()
                .filter(|&&v| v != 0)
                .count(),
            1
        );
    }

    #[test]
    fn a_read_write_request_covers_what_it_reads() {
        let request = Request::read_write_registers(3, 6, 14, vec![0x00FF; 3]).unwrap();
        assert_eq!(request.function(), FunctionCode::ReadWriteMultipleRegisters);
        assert_eq!(
            (request.start(), request.end(), request.quantity()),
            (3, 8, 6)
        );
        assert_eq!(request.pdu()[..10], [0x17, 0, 3, 0, 6, 0, 14, 0, 3, 6]);
        assert_eq!(
            request.to_string(),
            "0x17 Read/Write Multiple Registers read start=3 quantity=6 · write start=14 quantity=3 values=255 255 255"
        );
        assert_eq!(
            FunctionCode::from_code(0x17),
            Some(FunctionCode::ReadWriteMultipleRegisters)
        );
        let function = FunctionCode::ReadWriteMultipleRegisters;
        assert_eq!(function.max_quantity(), 125);
        assert_eq!(function.table(), "Holding registers");
        assert_eq!(
            function.to_string(),
            "0x17 Read/Write Multiple Registers (40001–49999)"
        );
        assert!(function.reads_registers());
        assert!(function.is_write(), "it writes, so it is never repeated");
        assert!(Request::read_write_registers(0, 126, 0, vec![0]).is_err());
        assert!(Request::read_write_registers(0, 1, 0, vec![0; 122]).is_err());
        assert!(Request::read_write_registers(0, 1, 0, vec![]).is_err());
    }

    #[test]
    fn executing_a_read_write_returns_the_registers_read_after_the_write() {
        use testing::FakeTransport;

        let mut transport = FakeTransport::with_holding_registers(vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let response = Request::read_write_registers(1, 4, 3, vec![40, 50])
            .unwrap()
            .execute(&mut transport, 1)
            .unwrap();

        assert_eq!(
            response.function(),
            FunctionCode::ReadWriteMultipleRegisters
        );
        let exchanged = response.exchanged_registers().unwrap();
        assert_eq!(
            (exchanged.write_start(), exchanged.written()),
            (3, &[40, 50][..])
        );
        assert_eq!(response.registers().unwrap().values(), [2, 3, 40, 50]);
        assert!(response.bits().is_none());
        assert!(response.written_registers().is_none());
        assert_eq!(transport.holding_registers, [1, 2, 3, 40, 50, 6, 7, 8]);
        let values = response.into_values().unwrap();
        assert_eq!((values.start(), values.len()), (1, 4));

        // Out of range on either side: nothing is written.
        for (read, write) in [(6, 0), (0, 7)] {
            let rejected = Request::read_write_registers(read, 3, write, vec![9, 9])
                .unwrap()
                .execute(&mut transport, 1);
            assert!(matches!(rejected, Err(TransportError::Exception(_))));
        }
        assert_eq!(transport.holding_registers, [1, 2, 3, 40, 50, 6, 7, 8]);
    }

    #[test]
    fn a_coil_block_write_request_covers_its_coils() {
        let request = Request::write_coils(19, vec![true, false, true]).unwrap();
        assert_eq!(request.function(), FunctionCode::WriteMultipleCoils);
        assert_eq!(request.start(), 19);
        assert_eq!(request.end(), 21);
        assert_eq!(request.quantity(), 3);
        assert_eq!(request.pdu(), [0x0F, 0x00, 0x13, 0x00, 0x03, 0x01, 0b101]);
        assert_eq!(
            request.to_string(),
            "0x0F Write Multiple Coils start=19 quantity=3 values=101"
        );
        assert_eq!(
            FunctionCode::from_code(0x0F),
            Some(FunctionCode::WriteMultipleCoils)
        );
        assert_eq!(FunctionCode::WriteMultipleCoils.max_quantity(), 1968);
        assert_eq!(FunctionCode::WriteMultipleCoils.table(), "Coils");
        assert!(!FunctionCode::WriteMultipleCoils.reads_registers());
        assert!(Request::write_coils(0, vec![]).is_err());
        assert!(Request::write_coils(0, vec![true; 1969]).is_err());
    }

    #[test]
    fn executing_a_coil_block_write_confirms_it_and_returns_no_data() {
        use testing::FakeTransport;

        let mut transport = FakeTransport::with_coils(vec![false; 8]);
        let response = Request::write_coils(2, vec![true, true, false])
            .unwrap()
            .execute(&mut transport, 1)
            .unwrap();

        assert_eq!(response.function(), FunctionCode::WriteMultipleCoils);
        assert_eq!(response.written_coils().unwrap().count_on(), 2);
        assert!(response.written_coil().is_none());
        assert!(response.written_registers().is_none());
        assert!(response.bits().is_none());
        assert_eq!(response.into_values(), None);
        assert_eq!(
            transport.coils,
            [false, false, true, true, false, false, false, false]
        );

        // The block runs past the table: nothing is written.
        let rejected = Request::write_coils(7, vec![true, true])
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(rejected, Err(TransportError::Exception(_))));
        assert_eq!(transport.coils.iter().filter(|&&on| on).count(), 2);
    }

    #[test]
    fn a_block_write_request_covers_its_registers() {
        let request = Request::write_registers(40, vec![0x000A, 0x0102, 3]).unwrap();
        assert_eq!(request.function(), FunctionCode::WriteMultipleRegisters);
        assert_eq!(request.start(), 40);
        assert_eq!(request.end(), 42);
        assert_eq!(request.quantity(), 3);
        assert_eq!(
            request.pdu(),
            [
                0x10, 0x00, 0x28, 0x00, 0x03, 0x06, 0x00, 0x0A, 0x01, 0x02, 0x00, 0x03
            ]
        );
        assert_eq!(
            request.to_string(),
            "0x10 Write Multiple Registers start=40 quantity=3 values=10 258 3"
        );
        assert_eq!(FunctionCode::WriteMultipleRegisters.max_quantity(), 123);
        assert_eq!(
            FunctionCode::WriteMultipleRegisters.table(),
            "Holding registers"
        );
        assert!(!FunctionCode::WriteMultipleRegisters.reads_registers());
        assert!(Request::write_registers(0, vec![]).is_err());
        assert!(Request::write_registers(0, vec![0; 124]).is_err());
    }

    #[test]
    fn executing_a_block_write_confirms_it_and_returns_no_data() {
        use testing::FakeTransport;

        let mut transport = FakeTransport::with_holding_registers(vec![0; 8]);
        let response = Request::write_registers(2, vec![11, 22, 33])
            .unwrap()
            .execute(&mut transport, 1)
            .unwrap();

        assert_eq!(response.function(), FunctionCode::WriteMultipleRegisters);
        assert_eq!(response.written_registers().unwrap().values(), [11, 22, 33]);
        assert!(response.written_register().is_none());
        assert!(response.bits().is_none());
        assert!(response.registers().is_none());
        assert_eq!(response.into_values(), None);
        assert_eq!(transport.holding_registers, [0, 0, 11, 22, 33, 0, 0, 0]);

        // The block runs past the table: nothing is written.
        let rejected = Request::write_registers(6, vec![1, 2, 3])
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(rejected, Err(TransportError::Exception(_))));
        assert_eq!(transport.holding_registers, [0, 0, 11, 22, 33, 0, 0, 0]);
    }

    #[test]
    fn a_write_request_covers_its_single_coil() {
        let request = Request::write_coil(300, true);
        assert_eq!(request.function(), FunctionCode::WriteSingleCoil);
        assert_eq!(request.start(), 300);
        assert_eq!(request.end(), 300);
        assert_eq!(request.quantity(), 1);
        assert_eq!(request.pdu(), [0x05, 0x01, 0x2C, 0xFF, 0x00]);
    }

    #[test]
    fn executing_a_write_confirms_it_and_returns_no_data() {
        use testing::FakeTransport;

        let mut transport = FakeTransport::with_coils(vec![false; 8]);
        let response = Request::write_coil(3, true)
            .execute(&mut transport, 1)
            .unwrap();

        assert!(matches!(response, Response::CoilWritten(_)));
        assert_eq!(response.function(), FunctionCode::WriteSingleCoil);
        assert_eq!(
            response.written_coil(),
            Some(&WriteSingleCoil::new(3, true))
        );
        assert!(response.bits().is_none());
        assert!(response.registers().is_none());
        assert_eq!(response.into_values(), None);
        assert!(transport.coils[3]);

        // A slave that rejects the address leaves the table alone.
        let rejected = Request::write_coil(8, true).execute(&mut transport, 1);
        assert!(matches!(rejected, Err(TransportError::Exception(_))));
        assert_eq!(transport.coils.iter().filter(|&&on| on).count(), 1);
    }
}
