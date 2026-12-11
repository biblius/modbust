//! Function code 0x04, Read Input Registers.

use super::{RegisterValues, RequestError, check_range};
use crate::transport::{Transport, TransportError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReadInputRegisters {
    start: u16,
    quantity: u16,
}

impl ReadInputRegisters {
    pub const FUNCTION_CODE: u8 = 0x04;
    /// Protocol limit for registers per request (a response PDU holds 250 data bytes).
    pub const MAX_QUANTITY: u16 = 125;

    pub fn new(start: u16, quantity: u16) -> Result<Self, RequestError> {
        check_range(start, quantity, Self::MAX_QUANTITY)?;
        Ok(Self { start, quantity })
    }

    pub fn start(&self) -> u16 {
        self.start
    }

    pub fn quantity(&self) -> u16 {
        self.quantity
    }

    /// Address of the last register covered by this request.
    pub fn end(&self) -> u16 {
        self.start + (self.quantity - 1)
    }

    pub fn pdu(&self) -> [u8; 5] {
        super::read_pdu(Self::FUNCTION_CODE, self.start, self.quantity)
    }

    pub fn execute(
        &self,
        transport: &mut dyn Transport,
        unit_id: u8,
    ) -> Result<RegisterValues, TransportError> {
        let values = transport.read_input_registers(unit_id, self.start, self.quantity)?;
        RegisterValues::from_response(self.start, self.quantity, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.4: register 9 (address 0x0008).
        let request = ReadInputRegisters::new(0x0008, 0x0001).unwrap();
        assert_eq!(request.pdu(), [0x04, 0x00, 0x08, 0x00, 0x01]);
        assert_eq!(request.end(), 0x0008);
    }

    #[test]
    fn validates_on_construction() {
        assert!(ReadInputRegisters::new(0, 0).is_err());
        assert!(ReadInputRegisters::new(0, 126).is_err());
        assert!(ReadInputRegisters::new(0, 125).is_ok());
        assert!(ReadInputRegisters::new(65535, 2).is_err());
        assert!(ReadInputRegisters::new(65535, 1).is_ok());
    }

    #[test]
    fn reads_from_the_input_register_table() {
        let mut transport = FakeTransport {
            connected: true,
            input_registers: (0..32).map(|i| i * 100).collect(),
            // A different table with different content: reading it would be caught.
            holding_registers: vec![7; 32],
            ..FakeTransport::default()
        };

        let result = ReadInputRegisters::new(2, 3)
            .unwrap()
            .execute(&mut transport, 9)
            .unwrap();

        assert_eq!(transport.calls, vec![(0x04, 9, 2, 3)]);
        assert_eq!(result.start(), 2);
        assert_eq!(result.values(), [200, 300, 400]);
    }

    #[test]
    fn short_response_is_invalid() {
        let mut transport = FakeTransport {
            connected: true,
            input_registers: vec![1; 16],
            short_by: 1,
            ..FakeTransport::default()
        };
        let result = ReadInputRegisters::new(0, 4)
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(result, Err(TransportError::InvalidResponse(_))));
    }
}
