//! 16-bit data returned by the register read functions.

use crate::transport::TransportError;

/// Contents of a contiguous block of 16-bit registers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterValues {
    start: u16,
    values: Vec<u16>,
}

impl RegisterValues {
    pub fn new(start: u16, values: Vec<u16>) -> Self {
        Self { start, values }
    }

    /// Wraps the transport's answer, checking it covers exactly the request.
    pub(crate) fn from_response(
        start: u16,
        quantity: u16,
        values: Vec<u16>,
    ) -> Result<Self, TransportError> {
        if values.len() != usize::from(quantity) {
            return Err(TransportError::InvalidResponse(format!(
                "requested {quantity} registers but received {}",
                values.len()
            )));
        }
        Ok(Self { start, values })
    }

    pub fn start(&self) -> u16 {
        self.start
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn values(&self) -> &[u16] {
        &self.values
    }

    /// Value of the register at an absolute address, if it is part of this block.
    pub fn get(&self, address: u16) -> Option<u16> {
        let offset = address.checked_sub(self.start)?;
        self.values.get(usize::from(offset)).copied()
    }

    /// `(address, value)` pairs in address order.
    pub fn iter(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        self.values
            .iter()
            .enumerate()
            .map(|(offset, &value)| (self.start + offset as u16, value))
    }

    /// Response data as sent on the wire: each register big-endian.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.values
            .iter()
            .flat_map(|value| value.to_be_bytes())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialises_big_endian() {
        // MODBUS Application Protocol v1.1b3, §6.3: registers 108-110.
        let values = RegisterValues::new(107, vec![0x022B, 0x0000, 0x0064]);
        assert_eq!(values.to_bytes(), [0x02, 0x2B, 0x00, 0x00, 0x00, 0x64]);
    }

    #[test]
    fn lookup_is_by_absolute_address() {
        let values = RegisterValues::new(4, vec![10, 20, 30]);
        assert_eq!(values.get(3), None);
        assert_eq!(values.get(4), Some(10));
        assert_eq!(values.get(6), Some(30));
        assert_eq!(values.get(7), None);
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [(4, 10), (5, 20), (6, 30)]
        );
    }

    #[test]
    fn response_length_is_checked() {
        assert!(RegisterValues::from_response(0, 3, vec![0; 3]).is_ok());
        assert!(matches!(
            RegisterValues::from_response(0, 3, vec![0; 2]),
            Err(TransportError::InvalidResponse(_))
        ));
    }
}
