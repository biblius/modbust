//! Function code 0x01, Read Coils.

use super::{BitValues, RequestError, check_range};
use crate::transport::{Transport, TransportError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReadCoils {
    start: u16,
    quantity: u16,
}

impl ReadCoils {
    pub const FUNCTION_CODE: u8 = 0x01;
    /// Protocol limit for coils per request.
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

    /// Address of the last coil covered by this request.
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
        let values = transport.read_coils(unit_id, self.start, self.quantity)?;
        BitValues::from_response(self.start, self.quantity, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    #[test]
    fn builds_pdu() {
        let request = ReadCoils::new(0x0013, 0x0013).unwrap();
        assert_eq!(request.pdu(), [0x01, 0x00, 0x13, 0x00, 0x13]);
        assert_eq!(request.end(), 0x0025);
    }

    #[test]
    fn validates_on_construction() {
        assert!(ReadCoils::new(0, 0).is_err());
        assert!(ReadCoils::new(0, 2001).is_err());
        assert!(ReadCoils::new(65000, 1000).is_err());
        assert!(ReadCoils::new(65535, 1).is_ok());
    }

    #[test]
    fn executes_against_transport() {
        let coils = (0..32).map(|i| i % 3 == 0).collect::<Vec<_>>();
        let mut transport = FakeTransport::with_coils(coils.clone());
        let request = ReadCoils::new(4, 10).unwrap();

        let result = request.execute(&mut transport, 7).unwrap();

        assert_eq!(transport.calls, vec![(0x01, 7, 4, 10)]);
        assert_eq!(result.start(), 4);
        assert_eq!(result.values(), &coils[4..14]);
    }

    #[test]
    fn short_response_is_invalid() {
        let mut transport = FakeTransport::with_coils(vec![true; 16]);
        transport.short_by = 1;
        let result = ReadCoils::new(0, 8).unwrap().execute(&mut transport, 1);
        assert!(matches!(result, Err(TransportError::InvalidResponse(_))));
    }

    #[test]
    fn transport_errors_propagate() {
        let mut transport = FakeTransport::with_coils(vec![true; 16]);
        transport.fail_with = Some(TransportError::Timeout);
        let result = ReadCoils::new(0, 8).unwrap().execute(&mut transport, 1);
        assert_eq!(result, Err(TransportError::Timeout));
    }
}
