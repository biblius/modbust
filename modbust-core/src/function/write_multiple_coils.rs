//! Function code 0x0F, Write Multiple Coils.

use std::fmt;

use super::{RequestError, check_range};
use crate::transport::{Transport, TransportError};

/// Sets a contiguous block of coils. A slave acknowledges with the start
/// address and quantity it applied, so the same type describes the write that
/// was asked for and, once the slave echoed it, the one that was confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WriteMultipleCoils {
    start: u16,
    values: Vec<bool>,
}

impl WriteMultipleCoils {
    pub const FUNCTION_CODE: u8 = 0x0F;
    /// Most coils one request may carry, so that the PDU (6 bytes of header and
    /// one bit per coil) stays within 253 bytes (MODBUS Application Protocol
    /// v1.1b3, §6.11).
    pub const MAX_QUANTITY: u16 = 1968;

    /// Rejects an empty or too long block, and one that runs past address 65535.
    pub fn new(start: u16, values: Vec<bool>) -> Result<Self, RequestError> {
        let quantity = u16::try_from(values.len()).unwrap_or(u16::MAX);
        check_range(start, quantity, Self::MAX_QUANTITY)?;
        Ok(Self { start, values })
    }

    pub fn start(&self) -> u16 {
        self.start
    }

    pub fn quantity(&self) -> u16 {
        self.values.len() as u16
    }

    /// Last address written.
    pub fn end(&self) -> u16 {
        self.start + (self.quantity() - 1)
    }

    pub fn values(&self) -> &[bool] {
        &self.values
    }

    /// How many of the coils are on.
    pub fn count_on(&self) -> usize {
        self.values.iter().filter(|&&on| on).count()
    }

    /// Function, start address, quantity, byte count and the coils packed with
    /// the first one in the least significant bit of the first byte.
    pub fn pdu(&self) -> Vec<u8> {
        let packed = self.packed();
        let mut pdu = Vec::with_capacity(6 + packed.len());
        pdu.push(Self::FUNCTION_CODE);
        pdu.extend_from_slice(&self.start.to_be_bytes());
        pdu.extend_from_slice(&self.quantity().to_be_bytes());
        pdu.push(packed.len() as u8);
        pdu.extend_from_slice(&packed);
        pdu
    }

    fn packed(&self) -> Vec<u8> {
        self.values
            .chunks(8)
            .map(|chunk| {
                chunk
                    .iter()
                    .enumerate()
                    .fold(0u8, |byte, (bit, &on)| byte | (u8::from(on) << bit))
            })
            .collect()
    }

    /// Writes the coils and returns what the slave confirmed.
    pub fn execute(
        &self,
        transport: &mut dyn Transport,
        unit_id: u8,
    ) -> Result<WriteMultipleCoils, TransportError> {
        transport.write_coils(unit_id, self.start, &self.values)?;
        Ok(self.clone())
    }
}

/// `start=10 quantity=3 values=1 0 1`. Long blocks are cut short; the PDU in
/// the log has all of them.
impl fmt::Display for WriteMultipleCoils {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SHOWN: usize = 16;
        write!(
            f,
            "start={} quantity={} values=",
            self.start,
            self.quantity()
        )?;
        for &on in self.values.iter().take(SHOWN) {
            f.write_str(if on { "1" } else { "0" })?;
        }
        if self.values.len() > SHOWN {
            f.write_str("…")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    fn bits(pattern: &str) -> Vec<bool> {
        pattern.chars().map(|c| c == '1').collect()
    }

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.11: ten coils from address 20,
        // ON OFF ON ON OFF OFF ON ON ON OFF packed as CD 01.
        let values = bits("1011001110");
        assert_eq!(
            WriteMultipleCoils::new(19, values).unwrap().pdu(),
            [0x0F, 0x00, 0x13, 0x00, 0x0A, 0x02, 0xCD, 0x01]
        );
    }

    #[test]
    fn limits() {
        assert!(WriteMultipleCoils::new(0, vec![true; 1968]).is_ok());
        assert!(WriteMultipleCoils::new(65535 - 1967, vec![true; 1968]).is_ok());
        assert_eq!(
            WriteMultipleCoils::new(0, vec![]),
            Err(RequestError::QuantityOutOfRange {
                quantity: 0,
                max: 1968
            })
        );
        assert_eq!(
            WriteMultipleCoils::new(0, vec![true; 1969]),
            Err(RequestError::QuantityOutOfRange {
                quantity: 1969,
                max: 1968
            })
        );
        assert_eq!(
            WriteMultipleCoils::new(65535, vec![true; 2]),
            Err(RequestError::AddressOverflow {
                start: 65535,
                quantity: 2
            })
        );
        // The largest request is 252 bytes, within the PDU limit of 253.
        assert_eq!(
            WriteMultipleCoils::new(0, vec![true; 1968])
                .unwrap()
                .pdu()
                .len(),
            252
        );
    }

    #[test]
    fn the_last_byte_is_padded_with_zeros() {
        let pdu = WriteMultipleCoils::new(0, bits("111111111")).unwrap().pdu();
        assert_eq!(&pdu[5..], [0x02, 0xFF, 0x01]);
    }

    #[test]
    fn covers_its_coils() {
        let write = WriteMultipleCoils::new(40, bits("101")).unwrap();
        assert_eq!((write.start(), write.end(), write.quantity()), (40, 42, 3));
        assert_eq!(write.values(), [true, false, true]);
        assert_eq!(write.count_on(), 2);
    }

    #[test]
    fn executes_against_transport() {
        let mut transport = FakeTransport::with_coils(vec![false; 16]);

        let confirmed = WriteMultipleCoils::new(4, bits("1101"))
            .unwrap()
            .execute(&mut transport, 7)
            .unwrap();

        assert_eq!(confirmed.values(), bits("1101"));
        assert_eq!(transport.calls, vec![(0x0F, 7, 4, 4)]);
        assert_eq!(transport.coils, bits("0000110100000000"));
    }

    #[test]
    fn transport_errors_propagate() {
        let mut transport = FakeTransport::with_coils(vec![true; 16]);
        transport.fail_with = Some(TransportError::Timeout);
        let result = WriteMultipleCoils::new(0, bits("00"))
            .unwrap()
            .execute(&mut transport, 1);
        assert_eq!(result, Err(TransportError::Timeout));
        assert_eq!(transport.coils, vec![true; 16]);
    }

    #[test]
    fn a_slave_rejecting_the_range_changes_nothing() {
        let mut transport = FakeTransport::with_coils(vec![true; 4]);
        let result = WriteMultipleCoils::new(3, bits("00"))
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(result, Err(TransportError::Exception(_))));
        assert_eq!(transport.coils, vec![true; 4]);
    }

    #[test]
    fn display_is_compact() {
        assert_eq!(
            WriteMultipleCoils::new(10, bits("101"))
                .unwrap()
                .to_string(),
            "start=10 quantity=3 values=101"
        );
        assert_eq!(
            WriteMultipleCoils::new(0, vec![true; 20])
                .unwrap()
                .to_string(),
            "start=0 quantity=20 values=1111111111111111…"
        );
    }
}
