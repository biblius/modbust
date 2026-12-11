//! Function code 0x03, Read Holding Registers.

use super::{RegisterValues, RequestError, check_range};
use crate::transport::{Transport, TransportError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReadHoldingRegisters {
    start: u16,
    quantity: u16,
}

impl ReadHoldingRegisters {
    pub const FUNCTION_CODE: u8 = 0x03;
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
        let values = transport.read_holding_registers(unit_id, self.start, self.quantity)?;
        RegisterValues::from_response(self.start, self.quantity, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.3: registers 108-110.
        let request = ReadHoldingRegisters::new(0x006B, 0x0003).unwrap();
        assert_eq!(request.pdu(), [0x03, 0x00, 0x6B, 0x00, 0x03]);
        assert_eq!(request.end(), 0x006B + 2);
    }

    #[test]
    fn validates_on_construction() {
        assert!(ReadHoldingRegisters::new(0, 0).is_err());
        assert!(ReadHoldingRegisters::new(0, 126).is_err());
        assert!(ReadHoldingRegisters::new(0, 125).is_ok());
        assert!(ReadHoldingRegisters::new(65535, 2).is_err());
        assert!(ReadHoldingRegisters::new(65535, 1).is_ok());
    }

    #[test]
    fn reads_from_the_holding_register_table() {
        let mut transport = FakeTransport {
            connected: true,
            holding_registers: (0..32).map(|i| i * 100).collect(),
            ..FakeTransport::default()
        };

        let result = ReadHoldingRegisters::new(2, 3)
            .unwrap()
            .execute(&mut transport, 9)
            .unwrap();

        assert_eq!(transport.calls, vec![(0x03, 9, 2, 3)]);
        assert_eq!(result.start(), 2);
        assert_eq!(result.values(), [200, 300, 400]);
    }

    #[test]
    fn short_response_is_invalid() {
        let mut transport = FakeTransport {
            connected: true,
            holding_registers: vec![1; 16],
            short_by: 1,
            ..FakeTransport::default()
        };
        let result = ReadHoldingRegisters::new(0, 4)
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(result, Err(TransportError::InvalidResponse(_))));
    }
}
