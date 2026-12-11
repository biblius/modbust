//! Function code 0x06, Write Single Register.

use std::fmt;

use crate::transport::{Transport, TransportError};

/// Sets one holding register. A slave acknowledges by echoing the request, so the
/// same type describes the write that was asked for and the one that was confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WriteSingleRegister {
    address: u16,
    value: u16,
}

impl WriteSingleRegister {
    pub const FUNCTION_CODE: u8 = 0x06;
    /// A write always covers exactly one register.
    pub const QUANTITY: u16 = 1;

    /// Every address and value is representable, so there is nothing to reject.
    pub fn new(address: u16, value: u16) -> Self {
        Self { address, value }
    }

    pub fn address(&self) -> u16 {
        self.address
    }

    pub fn value(&self) -> u16 {
        self.value
    }

    pub fn pdu(&self) -> [u8; 5] {
        let [address_hi, address_lo] = self.address.to_be_bytes();
        let [value_hi, value_lo] = self.value.to_be_bytes();
        [
            Self::FUNCTION_CODE,
            address_hi,
            address_lo,
            value_hi,
            value_lo,
        ]
    }

    /// Writes the register and returns what the slave confirmed.
    pub fn execute(
        &self,
        transport: &mut dyn Transport,
        unit_id: u8,
    ) -> Result<WriteSingleRegister, TransportError> {
        transport.write_single_register(unit_id, self.address, self.value)?;
        Ok(*self)
    }
}

/// `address=5 value=43`
impl fmt::Display for WriteSingleRegister {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "address={} value={}", self.address, self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.6: register 1 set to 0x0003.
        assert_eq!(
            WriteSingleRegister::new(0x0001, 0x0003).pdu(),
            [0x06, 0x00, 0x01, 0x00, 0x03]
        );
        assert_eq!(
            WriteSingleRegister::new(u16::MAX, u16::MAX).pdu(),
            [0x06, 0xFF, 0xFF, 0xFF, 0xFF]
        );
    }

    #[test]
    fn executes_against_transport() {
        let mut transport = FakeTransport::with_holding_registers(vec![0; 16]);

        let confirmed = WriteSingleRegister::new(9, 0xBEEF)
            .execute(&mut transport, 7)
            .unwrap();

        assert_eq!(confirmed, WriteSingleRegister::new(9, 0xBEEF));
        assert_eq!(transport.calls, vec![(0x06, 7, 9, 1)]);
        assert_eq!(transport.holding_registers[9], 0xBEEF);
        assert_eq!(
            transport
                .holding_registers
                .iter()
                .filter(|&&v| v != 0)
                .count(),
            1
        );
    }

    #[test]
    fn transport_errors_propagate() {
        let mut transport = FakeTransport::with_holding_registers(vec![7; 16]);
        transport.fail_with = Some(TransportError::Timeout);
        let result = WriteSingleRegister::new(0, 1).execute(&mut transport, 1);
        assert_eq!(result, Err(TransportError::Timeout));
        assert_eq!(
            transport.holding_registers[0], 7,
            "a failed write changes nothing"
        );
    }

    #[test]
    fn displays_address_and_value() {
        assert_eq!(
            WriteSingleRegister::new(5, 43).to_string(),
            "address=5 value=43"
        );
    }
}
