//! Core library of modbust, a MODBUS master (client) for testing slaves.
//!
//! The crate is split into layers that only depend downwards:
//!
//! - [`transport`]: communication layer. Owns the link to a slave and performs
//!   raw MODBUS transactions through libmodbus.
//! - [`function`]: MODBUS function layer. Validated, protocol-level requests
//!   and their decoded responses, executed against any [`transport::Transport`].
//! - [`session`]: async facade that runs a transport on a dedicated worker
//!   thread so frontends never block on network I/O.
//! - [`device`], [`template`] and [`storage`]: saved connection profiles and
//!   their request templates, persisted in SQLite.
//!
//! Frontends (CLI, GUI) only talk to this crate, never to libmodbus directly.

pub mod device;
pub mod error;
pub mod function;
pub mod session;
pub mod storage;
pub mod template;
pub mod transport;

pub use error::{Error, Result};

/// Version of the libmodbus library linked into this build.
pub fn libmodbus_version() -> (u32, u32, u32) {
    // SAFETY: plain `const unsigned int` globals exported by libmodbus.
    unsafe {
        (
            libmodbus_sys::libmodbus_version_major,
            libmodbus_sys::libmodbus_version_minor,
            libmodbus_sys::libmodbus_version_micro,
        )
    }
}
