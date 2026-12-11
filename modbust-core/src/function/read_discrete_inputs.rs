//! Function code 0x02, Read Discrete Inputs.

use super::{BitValues, RequestError, check_range};
use crate::transport::{Transport, TransportError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReadDiscreteInputs {
    start: u16,
    quantity: u16,
}

impl ReadDiscreteInputs {
    pub const FUNCTION_CODE: u8 = 0x02;
    /// Protocol limit for discrete inputs per request.
    pub const MAX_QUANTITY: u16 = 2000;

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

    /// Address of the last input covered by this request.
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
    ) -> Result<BitValues, TransportError> {
        let values = transport.read_discrete_inputs(unit_id, self.start, self.quantity)?;
        BitValues::from_response(self.start, self.quantity, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.2: inputs 197-218.
        let request = ReadDiscreteInputs::new(0x00C4, 0x0016).unwrap();
        assert_eq!(request.pdu(), [0x02, 0x00, 0xC4, 0x00, 0x16]);
        assert_eq!(request.end(), 0x00C4 + 0x15);
    }

    #[test]
    fn validates_on_construction() {
        assert!(ReadDiscreteInputs::new(0, 0).is_err());
        assert!(ReadDiscreteInputs::new(0, 2001).is_err());
        assert!(ReadDiscreteInputs::new(65000, 1000).is_err());
        assert!(ReadDiscreteInputs::new(65535, 1).is_ok());
    }

    #[test]
    fn reads_from_the_input_table_not_the_coil_table() {
        let mut transport = FakeTransport::with_coils(vec![false; 32]);
        transport.discrete_inputs = (0..32).map(|i| i % 2 == 0).collect();

        let result = ReadDiscreteInputs::new(2, 4)
            .unwrap()
            .execute(&mut transport, 9)
            .unwrap();

        assert_eq!(transport.calls, vec![(0x02, 9, 2, 4)]);
        assert_eq!(result.start(), 2);
        assert_eq!(result.values(), [true, false, true, false]);
    }

    #[test]
    fn short_response_is_invalid() {
        let mut transport = FakeTransport::with_coils(Vec::new());
        transport.discrete_inputs = vec![true; 16];
        transport.short_by = 1;
        let result = ReadDiscreteInputs::new(0, 8)
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(result, Err(TransportError::InvalidResponse(_))));
    }
}
