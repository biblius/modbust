//! Saved requests, ready to be executed again on the device they belong to.

use crate::device::{DeviceId, MAX_NAME_LEN};
use crate::function::{FunctionCode, RequestError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TemplateId(pub i64);

/// A named request of a device and how to display its result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestTemplate {
    /// Primary key.
    pub id: TemplateId,
    /// The ID of the device the request is for.
    pub device_id: DeviceId,
    /// User-defined name of the request.
    pub name: String,
    /// The MODBUS function for the request.
    pub function: FunctionCode,
    /// Start register.
    pub address: u16,
    /// Amount of registers to read.
    pub quantity: u16,
    /// Cells per row of the result.
    pub columns: u16,
    /// Name of the register format, as defined by the frontend.
    pub format: String,
}

impl RequestTemplate {
    pub fn draft(&self) -> TemplateDraft {
        TemplateDraft {
            name: self.name.clone(),
            function: self.function,
            address: self.address,
            quantity: self.quantity,
            columns: self.columns,
            format: self.format.clone(),
        }
    }
}

/// Template data that has not been persisted yet, or replaces an existing record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateDraft {
    pub name: String,
    pub function: FunctionCode,
    pub address: u16,
    pub quantity: u16,
    pub columns: u16,
    pub format: String,
}

impl TemplateDraft {
    /// Trims the name and checks every field.
    pub fn normalized(mut self) -> Result<Self, TemplateError> {
        self.name = self.name.trim().to_owned();

        if self.name.is_empty() {
            return Err(TemplateError::EmptyName);
        }

        if self.name.chars().count() > MAX_NAME_LEN {
            return Err(TemplateError::NameTooLong { max: MAX_NAME_LEN });
        }

        let max = self.function.max_quantity();

        if !(1..=max).contains(&self.quantity) {
            return Err(RequestError::QuantityOutOfRange {
                quantity: self.quantity,
                max,
            }
            .into());
        }

        if self.address.checked_add(self.quantity - 1).is_none() {
            return Err(RequestError::AddressOverflow {
                start: self.address,
                quantity: self.quantity,
            }
            .into());
        }

        if self.columns == 0 {
            return Err(TemplateError::NoColumns);
        }

        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("request name must not be empty")]
    EmptyName,

    #[error("request name must be at most {max} characters")]
    NameTooLong { max: usize },

    #[error("a saved request needs at least one column")]
    NoColumns,

    #[error(transparent)]
    Request(#[from] RequestError),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> TemplateDraft {
        TemplateDraft {
            name: " Temperatures ".into(),
            function: FunctionCode::ReadHoldingRegisters,
            address: 10,
            quantity: 4,
            columns: 2,
            format: "hex".into(),
        }
    }

    #[test]
    fn normalizes_the_name() {
        assert_eq!(draft().normalized().unwrap().name, "Temperatures");
    }

    #[test]
    fn rejects_bad_drafts() {
        let check = |edit: fn(&mut TemplateDraft)| {
            let mut draft = draft();
            edit(&mut draft);
            draft.normalized()
        };
        assert_eq!(
            check(|d| d.name = "  ".into()),
            Err(TemplateError::EmptyName)
        );
        assert!(matches!(
            check(|d| d.name = "x".repeat(MAX_NAME_LEN + 1)),
            Err(TemplateError::NameTooLong { .. })
        ));
        assert_eq!(check(|d| d.columns = 0), Err(TemplateError::NoColumns));
        for bad in [
            check(|d| d.quantity = 0),
            check(|d| d.quantity = d.function.max_quantity() + 1),
        ] {
            assert!(matches!(
                bad,
                Err(TemplateError::Request(
                    RequestError::QuantityOutOfRange { .. }
                ))
            ));
        }
        assert!(matches!(
            check(|d| d.address = u16::MAX),
            Err(TemplateError::Request(RequestError::AddressOverflow { .. }))
        ));
    }

    #[test]
    fn the_last_address_can_be_reached() {
        let last = TemplateDraft {
            address: u16::MAX,
            quantity: 1,
            ..draft()
        };
        assert!(last.normalized().is_ok());
    }
}
