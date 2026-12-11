//! Function code 0x17, Read/Write Multiple Registers.

use std::fmt;

use super::{RegisterValues, RequestError, check_range};
use crate::transport::{Transport, TransportError};

/// Writes a block of holding registers and, in the same transaction, reads a
/// block back. The slave performs the write first, so a read that overlaps the
/// write sees the new values (MODBUS Application Protocol v1.1b3, §6.17).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReadWriteMultipleRegisters {
    read_start: u16,
    read_quantity: u16,
    write_start: u16,
    values: Vec<u16>,
}

impl ReadWriteMultipleRegisters {
    pub const FUNCTION_CODE: u8 = 0x17;
    /// Most registers one request may read, as for function 0x03.
    pub const MAX_READ_QUANTITY: u16 = 125;
    /// Most registers one request may write. The request PDU carries 10 bytes
    /// of header and two per register, and stays within 253 bytes.
    pub const MAX_WRITE_QUANTITY: u16 = 121;

    /// Rejects an empty or too long read or write, and one that runs past
    /// address 65535.
    pub fn new(
        read_start: u16,
        read_quantity: u16,
        write_start: u16,
        values: Vec<u16>,
    ) -> Result<Self, RequestError> {
        check_range(read_start, read_quantity, Self::MAX_READ_QUANTITY)?;
        let write_quantity = u16::try_from(values.len()).unwrap_or(u16::MAX);
        check_range(write_start, write_quantity, Self::MAX_WRITE_QUANTITY)?;
        Ok(Self {
            read_start,
            read_quantity,
            write_start,
            values,
        })
    }

    pub fn read_start(&self) -> u16 {
        self.read_start
    }

    pub fn read_quantity(&self) -> u16 {
        self.read_quantity
    }

    /// Last address read.
    pub fn read_end(&self) -> u16 {
        self.read_start + (self.read_quantity - 1)
    }

    pub fn write_start(&self) -> u16 {
        self.write_start
    }

    pub fn write_quantity(&self) -> u16 {
        self.values.len() as u16
    }

    /// Last address written.
    pub fn write_end(&self) -> u16 {
        self.write_start + (self.write_quantity() - 1)
    }

    pub fn values(&self) -> &[u16] {
        &self.values
    }

    /// Function, read start and quantity, write start and quantity, byte count
    /// and the big-endian values to write.
    pub fn pdu(&self) -> Vec<u8> {
        let mut pdu = Vec::with_capacity(10 + 2 * self.values.len());
        pdu.push(Self::FUNCTION_CODE);
        pdu.extend_from_slice(&self.read_start.to_be_bytes());
        pdu.extend_from_slice(&self.read_quantity.to_be_bytes());
        pdu.extend_from_slice(&self.write_start.to_be_bytes());
        pdu.extend_from_slice(&self.write_quantity().to_be_bytes());
        pdu.push((2 * self.values.len()) as u8);
        for value in &self.values {
            pdu.extend_from_slice(&value.to_be_bytes());
        }
        pdu
    }

    /// Writes, reads, and returns what the slave answered with.
    pub fn execute(
        &self,
        transport: &mut dyn Transport,
        unit_id: u8,
    ) -> Result<RegistersExchanged, TransportError> {
        let values = transport.write_and_read_registers(
            unit_id,
            self.write_start,
            &self.values,
            self.read_start,
            self.read_quantity,
        )?;
        Ok(RegistersExchanged {
            write_start: self.write_start,
            written: self.values.clone(),
            read: RegisterValues::from_response(self.read_start, self.read_quantity, values)?,
        })
    }
}

/// `read start=0 quantity=4 · write start=5 quantity=3 values=1 2 3`. A long
/// block is cut short; the PDU in the log has all of it.
impl fmt::Display for ReadWriteMultipleRegisters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SHOWN: usize = 8;
        write!(
            f,
            "read start={} quantity={} · write start={} quantity={} values=",
            self.read_start,
            self.read_quantity,
            self.write_start,
            self.write_quantity()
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

/// What came of a read/write: the registers that were read, and the block that
/// was written before them. The slave does not echo the write; it is only
/// acknowledged by answering at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistersExchanged {
    write_start: u16,
    written: Vec<u16>,
    read: RegisterValues,
}

impl RegistersExchanged {
    pub fn write_start(&self) -> u16 {
        self.write_start
    }

    pub fn written(&self) -> &[u16] {
        &self.written
    }

    /// The registers read, after the write was applied.
    pub fn read(&self) -> &RegisterValues {
        &self.read
    }

    pub fn into_read(self) -> RegisterValues {
        self.read
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;

    fn request() -> ReadWriteMultipleRegisters {
        ReadWriteMultipleRegisters::new(3, 6, 14, vec![0x00FF, 0x00FF, 0x00FF]).unwrap()
    }

    #[test]
    fn builds_pdu() {
        // MODBUS Application Protocol v1.1b3, §6.17: read six registers from
        // 4, write three from 15 with the value 00FF each.
        assert_eq!(
            request().pdu(),
            [
                0x17, 0x00, 0x03, 0x00, 0x06, 0x00, 0x0E, 0x00, 0x03, 0x06, 0x00, 0xFF, 0x00, 0xFF,
                0x00, 0xFF
            ]
        );
    }

    #[test]
    fn limits() {
        let write = |quantity: usize| ReadWriteMultipleRegisters::new(0, 1, 0, vec![0; quantity]);
        let read = |quantity: u16| ReadWriteMultipleRegisters::new(0, quantity, 0, vec![0]);
        assert!(write(121).is_ok());
        assert!(read(125).is_ok());
        assert_eq!(
            write(0),
            Err(RequestError::QuantityOutOfRange {
                quantity: 0,
                max: 121
            })
        );
        assert_eq!(
            write(122),
            Err(RequestError::QuantityOutOfRange {
                quantity: 122,
                max: 121
            })
        );
        assert_eq!(
            read(0),
            Err(RequestError::QuantityOutOfRange {
                quantity: 0,
                max: 125
            })
        );
        assert_eq!(
            read(126),
            Err(RequestError::QuantityOutOfRange {
                quantity: 126,
                max: 125
            })
        );
        // Each block must end by 65535 on its own.
        assert!(
            ReadWriteMultipleRegisters::new(65535 - 124, 125, 65535 - 120, vec![0; 121]).is_ok()
        );
        assert_eq!(
            ReadWriteMultipleRegisters::new(65535, 2, 0, vec![0]),
            Err(RequestError::AddressOverflow {
                start: 65535,
                quantity: 2
            })
        );
        assert_eq!(
            ReadWriteMultipleRegisters::new(0, 1, 65535, vec![0; 2]),
            Err(RequestError::AddressOverflow {
                start: 65535,
                quantity: 2
            })
        );
        // The largest request is 252 bytes, within the PDU limit of 253.
        assert_eq!(write(121).unwrap().pdu().len(), 252);
    }

    #[test]
    fn covers_both_ranges() {
        let request = request();
        assert_eq!(
            (
                request.read_start(),
                request.read_end(),
                request.read_quantity()
            ),
            (3, 8, 6)
        );
        assert_eq!(
            (
                request.write_start(),
                request.write_end(),
                request.write_quantity()
            ),
            (14, 16, 3)
        );
    }

    #[test]
    fn executes_against_transport() {
        let mut transport = FakeTransport::with_holding_registers((100..120).collect());

        let exchanged = ReadWriteMultipleRegisters::new(2, 4, 4, vec![7, 8])
            .unwrap()
            .execute(&mut transport, 7)
            .unwrap();

        assert_eq!(exchanged.write_start(), 4);
        assert_eq!(exchanged.written(), [7, 8]);
        // The write happens first, so the read overlapping it sees the new values.
        assert_eq!(exchanged.read().start(), 2);
        assert_eq!(exchanged.read().values(), [102, 103, 7, 8]);
        assert_eq!(&transport.holding_registers[3..7], [103, 7, 8, 106]);
        assert_eq!(transport.calls, vec![(0x17, 7, 4, 2)]);
    }

    #[test]
    fn transport_errors_propagate() {
        let mut transport = FakeTransport::with_holding_registers(vec![5; 16]);
        transport.fail_with = Some(TransportError::Timeout);
        let result = ReadWriteMultipleRegisters::new(0, 2, 4, vec![1, 2])
            .unwrap()
            .execute(&mut transport, 1);
        assert_eq!(result, Err(TransportError::Timeout));
        assert_eq!(transport.holding_registers, vec![5; 16]);
    }

    #[test]
    fn a_slave_rejecting_either_range_changes_nothing() {
        for (read_start, write_start) in [(15, 0), (0, 15)] {
            let mut transport = FakeTransport::with_holding_registers(vec![5; 16]);
            let result = ReadWriteMultipleRegisters::new(read_start, 2, write_start, vec![1, 2])
                .unwrap()
                .execute(&mut transport, 1);
            assert!(matches!(result, Err(TransportError::Exception(_))));
            assert_eq!(transport.holding_registers, vec![5; 16]);
        }
    }

    #[test]
    fn a_short_answer_is_invalid() {
        let mut transport = FakeTransport::with_holding_registers(vec![5; 16]);
        transport.short_by = 1;
        let result = ReadWriteMultipleRegisters::new(0, 4, 8, vec![1])
            .unwrap()
            .execute(&mut transport, 1);
        assert!(matches!(result, Err(TransportError::InvalidResponse(_))));
    }

    #[test]
    fn display_is_compact() {
        assert_eq!(
            request().to_string(),
            "read start=3 quantity=6 · write start=14 quantity=3 values=255 255 255"
        );
        assert_eq!(
            ReadWriteMultipleRegisters::new(0, 1, 0, (1..=20).collect())
                .unwrap()
                .to_string(),
            "read start=0 quantity=1 · write start=0 quantity=20 values=1 2 3 4 5 6 7 8 …"
        );
    }
}
