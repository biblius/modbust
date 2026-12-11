//! Communication layer.
//!
//! A [`Transport`] owns the link to a single slave and executes primitive
//! MODBUS transactions on it. It knows nothing about request validation or
//! presentation; that lives in [`crate::function`].

mod error;
pub mod tcp;

pub use error::{ModbusException, TransportError};
pub use tcp::{TcpParams, TcpTransport};

/// A blocking link to a MODBUS slave.
///
/// Implementations are driven from a single thread at a time; see
/// [`crate::session::Session`] for the async, thread-safe wrapper.
pub trait Transport {
    /// Human readable description of the remote end, e.g. `10.0.0.5:502`.
    fn endpoint(&self) -> String;

    fn connect(&mut self) -> Result<(), TransportError>;

    fn disconnect(&mut self);

    fn is_connected(&self) -> bool;

    /// Function code 0x01. Returns exactly `quantity` coil states on success.
    fn read_coils(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<bool>, TransportError>;

    /// Function code 0x02. Returns exactly `quantity` input states on success.
    fn read_discrete_inputs(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<bool>, TransportError>;

    /// Function code 0x03. Returns exactly `quantity` register values on success.
    fn read_holding_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<u16>, TransportError>;

    /// Function code 0x04. Returns exactly `quantity` register values on success.
    fn read_input_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<u16>, TransportError>;

    /// Function code 0x05. Succeeds only when the slave confirmed the write.
    fn write_single_coil(
        &mut self,
        unit_id: u8,
        address: u16,
        value: bool,
    ) -> Result<(), TransportError>;

    /// Function code 0x06. Succeeds only when the slave confirmed the write.
    fn write_single_register(
        &mut self,
        unit_id: u8,
        address: u16,
        value: u16,
    ) -> Result<(), TransportError>;

    /// Function code 0x0F. Succeeds only when the slave confirmed the whole block.
    fn write_coils(
        &mut self,
        unit_id: u8,
        address: u16,
        values: &[bool],
    ) -> Result<(), TransportError>;

    /// Function code 0x17. Writes `values` from `write_address`, then reads
    /// exactly `read_quantity` registers from `read_address`; the read sees the
    /// write.
    fn write_and_read_registers(
        &mut self,
        unit_id: u8,
        write_address: u16,
        values: &[u16],
        read_address: u16,
        read_quantity: u16,
    ) -> Result<Vec<u16>, TransportError>;

    /// Function code 0x10. Succeeds only when the slave confirmed the whole block.
    fn write_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        values: &[u16],
    ) -> Result<(), TransportError>;
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn endpoint(&self) -> String {
        (**self).endpoint()
    }

    fn connect(&mut self) -> Result<(), TransportError> {
        (**self).connect()
    }

    fn disconnect(&mut self) {
        (**self).disconnect()
    }

    fn is_connected(&self) -> bool {
        (**self).is_connected()
    }

    fn read_coils(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<bool>, TransportError> {
        (**self).read_coils(unit_id, address, quantity)
    }

    fn read_discrete_inputs(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<bool>, TransportError> {
        (**self).read_discrete_inputs(unit_id, address, quantity)
    }

    fn read_holding_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<u16>, TransportError> {
        (**self).read_holding_registers(unit_id, address, quantity)
    }

    fn read_input_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<u16>, TransportError> {
        (**self).read_input_registers(unit_id, address, quantity)
    }

    fn write_single_coil(
        &mut self,
        unit_id: u8,
        address: u16,
        value: bool,
    ) -> Result<(), TransportError> {
        (**self).write_single_coil(unit_id, address, value)
    }

    fn write_single_register(
        &mut self,
        unit_id: u8,
        address: u16,
        value: u16,
    ) -> Result<(), TransportError> {
        (**self).write_single_register(unit_id, address, value)
    }

    fn write_coils(
        &mut self,
        unit_id: u8,
        address: u16,
        values: &[bool],
    ) -> Result<(), TransportError> {
        (**self).write_coils(unit_id, address, values)
    }

    fn write_and_read_registers(
        &mut self,
        unit_id: u8,
        write_address: u16,
        values: &[u16],
        read_address: u16,
        read_quantity: u16,
    ) -> Result<Vec<u16>, TransportError> {
        (**self).write_and_read_registers(
            unit_id,
            write_address,
            values,
            read_address,
            read_quantity,
        )
    }

    fn write_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        values: &[u16],
    ) -> Result<(), TransportError> {
        (**self).write_registers(unit_id, address, values)
    }
}
