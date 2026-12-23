//! Function code 0x05, Write Single Coil.

use std::fmt;

use crate::transport::{Transport, TransportError};

/// How the coil state travels on the wire: `0xFF00` is ON, `0x0000` is OFF and
/// nothing else is a valid state.
const ON: [u8; 2] = [0xFF, 0x00];
const OFF: [u8; 2] = [0x00, 0x00];

/// Sets one coil. A slave acknowledges by echoing the request, so the same type
/// describes the write that was asked for and the one that was confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WriteSingleCoil {
    address: u16,
    value: bool,
}

impl WriteSingleCoil {
    pub const FUNCTION_CODE: u8 = 0x05;

    /// A write always covers exactly one coil.
    pub const QUANTITY: u16 = 1;

    /// Every address and state is representable, so there is nothing to reject.
    pub fn new(address: u16, value: bool) -> Self {
        Self { address, value }
    }

    pub fn address(&self) -> u16 {
        self.address
    }

    /// The state the coil is set to: `true` for ON.
    pub fn value(&self) -> bool {
        self.value
    }

    pub fn pdu(&self) -> [u8; 5] {
        let [address_hi, address_lo] = self.address.to_be_bytes();
        let [value_hi, value_lo] = if self.value { ON } else { OFF };
        [
            Self::FUNCTION_CODE,
            address_hi,
            address_lo,
            value_hi,
            value_lo,
        ]
    }

    /// Writes the coil and returns what the slave confirmed.
    pub fn execute(
        &self,
        transport: &mut dyn Transport,
        unit_id: u8,
    ) -> Result<WriteSingleCoil, TransportError> {
        transport.write_single_coil(unit_id, self.address, self.value)?;
        Ok(*self)
    }
}

/// `address=5 value=ON`
impl fmt::Display for WriteSingleCoil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "address={} value={}",
            self.address,
            if self.value { "ON" } else { "OFF" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.5: coil 173 ON.
        assert_eq!(
            WriteSingleCoil::new(0x00AC, true).pdu(),
            [0x05, 0x00, 0xAC, 0xFF, 0x00]
        );
        assert_eq!(
            WriteSingleCoil::new(0x00AC, false).pdu(),
            [0x05, 0x00, 0xAC, 0x00, 0x00]
        );
        assert_eq!(
            WriteSingleCoil::new(u16::MAX, true).pdu(),
            [0x05, 0xFF, 0xFF, 0xFF, 0x00]
        );
    }

    #[test]
    fn executes_against_transport() {
        let mut transport = FakeTransport::with_coils(vec![false; 16]);

        let confirmed = WriteSingleCoil::new(9, true)
            .execute(&mut transport, 7)
            .unwrap();

        assert_eq!(confirmed, WriteSingleCoil::new(9, true));
        assert_eq!(transport.calls, vec![(0x05, 7, 9, 1)]);
        assert!(transport.coils[9]);
        assert_eq!(transport.coils.iter().filter(|&&on| on).count(), 1);

        WriteSingleCoil::new(9, false)
            .execute(&mut transport, 7)
            .unwrap();
        assert!(!transport.coils[9]);
    }

    #[test]
    fn transport_errors_propagate() {
        let mut transport = FakeTransport::with_coils(vec![false; 16]);
        transport.fail_with = Some(TransportError::Timeout);
        let result = WriteSingleCoil::new(0, true).execute(&mut transport, 1);
        assert_eq!(result, Err(TransportError::Timeout));
        assert!(!transport.coils[0], "a failed write changes nothing");
    }

    #[test]
    fn displays_address_and_state() {
        assert_eq!(
            WriteSingleCoil::new(5, true).to_string(),
            "address=5 value=ON"
        );
        assert_eq!(
            WriteSingleCoil::new(5, false).to_string(),
            "address=5 value=OFF"
        );
    }
}
