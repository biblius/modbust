//! Single-bit data returned by the coil and discrete input read functions.

use crate::transport::TransportError;

/// States of a contiguous block of single-bit items (coils or discrete inputs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitValues {
    start: u16,
    values: Vec<bool>,
}

impl BitValues {
    pub fn new(start: u16, values: Vec<bool>) -> Self {
        Self { start, values }
    }

    /// Wraps the transport's answer, checking it covers exactly the request.
    pub(crate) fn from_response(
        start: u16,
        quantity: u16,
        values: Vec<bool>,
    ) -> Result<Self, TransportError> {
        if values.len() != usize::from(quantity) {
            return Err(TransportError::InvalidResponse(format!(
                "requested {quantity} bits but received {}",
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

    pub fn values(&self) -> &[bool] {
        &self.values
    }

    /// State of the item at an absolute address, if it is part of this block.
    pub fn get(&self, address: u16) -> Option<bool> {
        let offset = address.checked_sub(self.start)?;
        self.values.get(usize::from(offset)).copied()
    }

    /// `(address, state)` pairs in address order.
    pub fn iter(&self) -> impl Iterator<Item = (u16, bool)> + '_ {
        self.values
            .iter()
            .enumerate()
            .map(|(offset, &value)| (self.start + offset as u16, value))
    }

    pub fn count_on(&self) -> usize {
        self.values.iter().filter(|&&value| value).count()
    }

    /// Response data as packed on the wire: LSB of the first byte is the first item.
    pub fn packed(&self) -> Vec<u8> {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_bits_lsb_first() {
        // Example from the MODBUS spec: coils 20..38 = CD 6B 05.
        let bits = [
            1, 0, 1, 1, 0, 0, 1, 1, // 0xCD
            1, 1, 0, 1, 0, 1, 1, 0, // 0x6B
            1, 0, 1, // 0x05
        ];
        let values = BitValues::new(19, bits.iter().map(|&b| b == 1).collect());
        assert_eq!(values.packed(), vec![0xCD, 0x6B, 0x05]);
        assert_eq!(values.count_on(), 12);
    }

    #[test]
    fn lookup_is_by_absolute_address() {
        let values = BitValues::new(4, vec![true, false, true]);
        assert_eq!(values.get(3), None);
        assert_eq!(values.get(4), Some(true));
        assert_eq!(values.get(5), Some(false));
        assert_eq!(values.get(6), Some(true));
        assert_eq!(values.get(7), None);
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [(4, true), (5, false), (6, true)]
        );
    }

    #[test]
    fn response_length_is_checked() {
        assert!(BitValues::from_response(0, 3, vec![true; 3]).is_ok());
        assert!(matches!(
            BitValues::from_response(0, 3, vec![true; 2]),
            Err(TransportError::InvalidResponse(_))
        ));
    }
}
