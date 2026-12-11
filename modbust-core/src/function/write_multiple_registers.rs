//! Function code 0x10, Write Multiple Registers.

use std::fmt;

use super::{RequestError, check_range};
use crate::transport::{Transport, TransportError};

/// Sets a contiguous block of holding registers. A slave acknowledges with the
/// start address and quantity it applied, so the same type describes the write
/// that was asked for and, once the slave echoed it, the one that was confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WriteMultipleRegisters {
    start: u16,
    values: Vec<u16>,
}

impl WriteMultipleRegisters {
    pub const FUNCTION_CODE: u8 = 0x10;
    /// Most registers one request may carry, so that the PDU (6 bytes of header
    /// and two per register) stays within 253 bytes (MODBUS Application Protocol
    /// v1.1b3, §6.12).
    pub const MAX_QUANTITY: u16 = 123;

    /// Rejects an empty or too long block, and one that runs past address 65535.
    pub fn new(start: u16, values: Vec<u16>) -> Result<Self, RequestError> {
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

    pub fn values(&self) -> &[u16] {
        &self.values
    }

    /// Function, start address, quantity, byte count and the big-endian values.
    pub fn pdu(&self) -> Vec<u8> {
        let mut pdu = Vec::with_capacity(6 + 2 * self.values.len());
        pdu.push(Self::FUNCTION_CODE);
        pdu.extend_from_slice(&self.start.to_be_bytes());
        pdu.extend_from_slice(&self.quantity().to_be_bytes());
        pdu.push((2 * self.values.len()) as u8);
        for value in &self.values {
            pdu.extend_from_slice(&value.to_be_bytes());
        }
        pdu
    }

    /// Writes the registers and returns what the slave confirmed.
    pub fn execute(
        &self,
        transport: &mut dyn Transport,
        unit_id: u8,
    ) -> Result<WriteMultipleRegisters, TransportError> {
        transport.write_registers(unit_id, self.start, &self.values)?;
        Ok(self.clone())
    }
}

/// `start=10 quantity=3 values=1 2 3`. Long blocks are cut short; the PDU in
/// the log has all of them.
impl fmt::Display for WriteMultipleRegisters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SHOWN: usize = 8;
        write!(
            f,
            "start={} quantity={} values=",
            self.start,
            self.quantity()
        )?;
        for (index, value) in self.values.iter().take(SHOWN).enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{value}")?;
        }
        if self.values.len() > SHOWN {
            f.write_str(" …")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.12: registers 2 and 3 set to
        // 0x000A and 0x0102.
        assert_eq!(
            WriteMultipleRegisters::new(0x0001, vec![0x000A, 0x0102])
                .unwrap()
                .pdu(),
            [0x10, 0x00, 0x01, 0x00, 0x02, 0x04, 0x00, 0x0A, 0x01, 0x02]
        );
    }

    #[test]
    fn limits() {
        assert!(WriteMultipleRegisters::new(0, vec![0; 123]).is_ok());
        assert!(WriteMultipleRegisters::new(65535 - 122, vec![0; 123]).is_ok());
        assert_eq!(
            WriteMultipleRegisters::new(0, vec![]),
            Err(RequestError::QuantityOutOfRange {
                quantity: 0,
                max: 123
            })
        );
        assert_eq!(
            WriteMultipleRegisters::new(0, vec![0; 124]),
            Err(RequestError::QuantityOutOfRange {
                quantity: 124,
                max: 123
            })
        );
        assert_eq!(
            WriteMultipleRegisters::new(65535, vec![0; 2]),
            Err(RequestError::AddressOverflow {
                start: 65535,
                quantity: 2
            })
        );
        // The largest request is 252 bytes, within the PDU limit of 253.
        assert_eq!(
            WriteMultipleRegisters::new(0, vec![0; 123])
                .unwrap()
                .pdu()
                .len(),
            252
        );
    }

    #[test]
    fn covers_its_registers() {
        let write = WriteMultipleRegisters::new(40, vec![1, 2, 3]).unwrap();
        assert_eq!((write.start(), write.end(), write.quantity()), (40, 42, 3));
        assert_eq!(write.values(), [1, 2, 3]);
    }

    #[test]
    fn executes_against_transport() {
        let mut transport = FakeTransport::with_holding_registers(vec![0; 16]);

        let confirmed = WriteMultipleRegisters::new(4, vec![7, 8, 9])
            .unwrap()
            .execute(&mut transport, 7)
            .unwrap();

        assert_eq!(confirmed.values(), [7, 8, 9]);
        assert_eq!(transport.calls, vec![(0x10, 7, 4, 3)]);
        assert_eq!(&transport.holding_registers[3..8], [0, 7, 8, 9, 0]);
    }

    #[test]
    fn transport_errors_propagate() {
        let mut transport = FakeTransport::with_holding_registers(vec![5; 16]);
        transport.fail_with = Some(TransportError::Timeout);
        let result = WriteMultipleRegisters::new(0, vec![1, 2])
            .unwrap()
            .execute(&mut transport, 1);
        assert_eq!(result, Err(TransportError::Timeout));
        assert_eq!(transport.holding_registers, vec![5; 16]);
    }

    #[test]
    fn a_slave_rejecting_the_range_changes_nothing() {
        let mut transport = FakeTransport::with_holding_registers(vec![5; 4]);
        let result = WriteMultipleRegisters::new(3, vec![1, 2])
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(result, Err(TransportError::Exception(_))));
        assert_eq!(transport.holding_registers, vec![5; 4]);
    }

    #[test]
    fn display_is_compact() {
        assert_eq!(
            WriteMultipleRegisters::new(10, vec![1, 2, 3])
                .unwrap()
                .to_string(),
            "start=10 quantity=3 values=1 2 3"
        );
        assert_eq!(
            WriteMultipleRegisters::new(0, (1..=20).collect())
                .unwrap()
                .to_string(),
            "start=0 quantity=20 values=1 2 3 4 5 6 7 8 …"
        );
    }
}
