//! Saved connection profiles.

use crate::transport::{TcpParams, TransportError};
use std::fmt;

pub const MAX_NAME_LEN: usize = 64;
/// Unit identifier for a MODBUS/TCP server addressed by IP.
///
/// The TCP Messaging Guide requires `0xFF` here. A serial slave address belongs
/// in this field only when the peer is a gateway.
pub const DEFAULT_UNIT_ID: u8 = 0xFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(pub i64);

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A named slave with everything needed to talk to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: DeviceId,
    /// User configured slave name.
    pub name: String,
    pub connection: TcpParams,
    /// Unit identifier sent in the MBAP header of every request.
    pub unit_id: u8,
}

impl Device {
    pub fn draft(&self) -> DeviceDraft {
        DeviceDraft {
            name: self.name.clone(),
            connection: self.connection.clone(),
            unit_id: self.unit_id,
        }
    }
}

/// Device data that has not been persisted yet, or replaces an existing record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDraft {
    pub name: String,
    pub connection: TcpParams,
    pub unit_id: u8,
}

impl DeviceDraft {
    pub fn new(name: impl Into<String>, connection: TcpParams) -> Self {
        Self {
            name: name.into(),
            connection,
            unit_id: DEFAULT_UNIT_ID,
        }
    }

    pub fn with_unit_id(mut self, unit_id: u8) -> Self {
        self.unit_id = unit_id;
        self
    }

    /// Trims the free-text fields and checks every field.
    pub fn normalized(mut self) -> Result<Self, ValidationError> {
        self.name = self.name.trim().to_owned();
        self.connection.host = self.connection.host.trim().to_owned();

        if self.name.is_empty() {
            return Err(ValidationError::EmptyName);
        }
        if self.name.chars().count() > MAX_NAME_LEN {
            return Err(ValidationError::NameTooLong { max: MAX_NAME_LEN });
        }
        self.connection
            .validate()
            .map_err(ValidationError::Connection)?;
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    #[error("device name must not be empty")]
    EmptyName,

    #[error("device name must be at most {max} characters")]
    NameTooLong { max: usize },

    #[error(transparent)]
    Connection(TransportError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_whitespace() {
        let draft = DeviceDraft::new("  PLC 1 ", TcpParams::new(" 10.0.0.1 ", 502))
            .normalized()
            .unwrap();
        assert_eq!(draft.name, "PLC 1");
        assert_eq!(draft.connection.host, "10.0.0.1");
    }

    #[test]
    fn rejects_bad_drafts() {
        let params = TcpParams::new("10.0.0.1", 502);
        assert_eq!(
            DeviceDraft::new("   ", params.clone()).normalized(),
            Err(ValidationError::EmptyName)
        );
        assert_eq!(
            DeviceDraft::new("x".repeat(65), params).normalized(),
            Err(ValidationError::NameTooLong { max: MAX_NAME_LEN })
        );
        assert!(matches!(
            DeviceDraft::new("plc", TcpParams::new("", 502)).normalized(),
            Err(ValidationError::Connection(_))
        ));
    }
}
