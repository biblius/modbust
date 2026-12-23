//! Raw FFI bindings to [libmodbus](https://libmodbus.org).
//!
//! Only the client-side (master) API is declared. The declarations mirror
//! `modbus.h` / `modbus-tcp.h` of libmodbus 3.2.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_uint};
use std::marker::{PhantomData, PhantomPinned};

/// Opaque libmodbus context.
///
/// The layout lives in libmodbus' private headers. Callers only ever hold a
/// `*mut modbus_t`. The marker keeps the type `!Send`, `!Sync`, and `!Unpin`.
#[repr(C)]
pub struct modbus_t {
    _data: (),
    _marker: PhantomData<(*mut u8, PhantomPinned)>,
}

pub type modbus_error_recovery_mode = c_uint;
pub const MODBUS_ERROR_RECOVERY_NONE: modbus_error_recovery_mode = 0;
pub const MODBUS_ERROR_RECOVERY_LINK: modbus_error_recovery_mode = 1 << 1;
pub const MODBUS_ERROR_RECOVERY_PROTOCOL: modbus_error_recovery_mode = 1 << 2;

pub const MODBUS_QUIRK_NONE: c_uint = 0;
pub const MODBUS_QUIRK_MAX_SLAVE: c_uint = 1 << 1;
pub const MODBUS_QUIRK_REPLY_TO_BROADCAST: c_uint = 1 << 2;
pub const MODBUS_QUIRK_ALL: c_uint = 0xFF;

pub const MODBUS_FC_READ_COILS: u8 = 0x01;
pub const MODBUS_FC_READ_DISCRETE_INPUTS: u8 = 0x02;
pub const MODBUS_FC_READ_HOLDING_REGISTERS: u8 = 0x03;
pub const MODBUS_FC_READ_INPUT_REGISTERS: u8 = 0x04;
pub const MODBUS_FC_WRITE_SINGLE_COIL: u8 = 0x05;
pub const MODBUS_FC_WRITE_SINGLE_REGISTER: u8 = 0x06;
pub const MODBUS_FC_WRITE_MULTIPLE_COILS: u8 = 0x0F;
pub const MODBUS_FC_WRITE_MULTIPLE_REGISTERS: u8 = 0x10;

pub const MODBUS_BROADCAST_ADDRESS: c_int = 0;
pub const MODBUS_TCP_DEFAULT_PORT: c_int = 502;
pub const MODBUS_TCP_SLAVE: c_int = 0xFF;

pub const MODBUS_MAX_READ_BITS: c_int = 2000;
pub const MODBUS_MAX_WRITE_BITS: c_int = 1968;
pub const MODBUS_MAX_READ_REGISTERS: c_int = 125;
pub const MODBUS_MAX_WRITE_REGISTERS: c_int = 123;
pub const MODBUS_MAX_PDU_LENGTH: c_int = 253;
pub const MODBUS_TCP_MAX_ADU_LENGTH: c_int = 260;

/// Base for libmodbus-specific `errno` values.
pub const MODBUS_ENOBASE: c_int = 112_345_678;

pub const MODBUS_EXCEPTION_ILLEGAL_FUNCTION: c_int = 0x01;
pub const MODBUS_EXCEPTION_ILLEGAL_DATA_ADDRESS: c_int = 0x02;
pub const MODBUS_EXCEPTION_ILLEGAL_DATA_VALUE: c_int = 0x03;
pub const MODBUS_EXCEPTION_SLAVE_OR_SERVER_FAILURE: c_int = 0x04;
pub const MODBUS_EXCEPTION_ACKNOWLEDGE: c_int = 0x05;
pub const MODBUS_EXCEPTION_SLAVE_OR_SERVER_BUSY: c_int = 0x06;
pub const MODBUS_EXCEPTION_NEGATIVE_ACKNOWLEDGE: c_int = 0x07;
pub const MODBUS_EXCEPTION_MEMORY_PARITY: c_int = 0x08;
pub const MODBUS_EXCEPTION_NOT_DEFINED: c_int = 0x09;
pub const MODBUS_EXCEPTION_GATEWAY_PATH: c_int = 0x0A;
pub const MODBUS_EXCEPTION_GATEWAY_TARGET: c_int = 0x0B;
pub const MODBUS_EXCEPTION_MAX: c_int = 0x0C;

pub const EMBXILFUN: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_ILLEGAL_FUNCTION;
pub const EMBXILADD: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_ILLEGAL_DATA_ADDRESS;
pub const EMBXILVAL: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_ILLEGAL_DATA_VALUE;
pub const EMBXSFAIL: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_SLAVE_OR_SERVER_FAILURE;
pub const EMBXACK: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_ACKNOWLEDGE;
pub const EMBXSBUSY: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_SLAVE_OR_SERVER_BUSY;
pub const EMBXNACK: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_NEGATIVE_ACKNOWLEDGE;
pub const EMBXMEMPAR: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_MEMORY_PARITY;
pub const EMBXGPATH: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_GATEWAY_PATH;
pub const EMBXGTAR: c_int = MODBUS_ENOBASE + MODBUS_EXCEPTION_GATEWAY_TARGET;

pub const EMBBADCRC: c_int = EMBXGTAR + 1;
pub const EMBBADDATA: c_int = EMBXGTAR + 2;
pub const EMBBADEXC: c_int = EMBXGTAR + 3;
pub const EMBUNKEXC: c_int = EMBXGTAR + 4;
pub const EMBMDATA: c_int = EMBXGTAR + 5;
pub const EMBBADSLAVE: c_int = EMBXGTAR + 6;

unsafe extern "C" {
    pub static libmodbus_version_major: c_uint;
    pub static libmodbus_version_minor: c_uint;
    pub static libmodbus_version_micro: c_uint;

    pub fn modbus_new_tcp(ip_address: *const c_char, port: c_int) -> *mut modbus_t;
    pub fn modbus_new_tcp_pi(node: *const c_char, service: *const c_char) -> *mut modbus_t;

    pub fn modbus_set_slave(ctx: *mut modbus_t, slave: c_int) -> c_int;
    pub fn modbus_get_slave(ctx: *mut modbus_t) -> c_int;
    pub fn modbus_set_error_recovery(
        ctx: *mut modbus_t,
        error_recovery: modbus_error_recovery_mode,
    ) -> c_int;
    pub fn modbus_get_socket(ctx: *mut modbus_t) -> c_int;

    pub fn modbus_get_response_timeout(
        ctx: *mut modbus_t,
        to_sec: *mut u32,
        to_usec: *mut u32,
    ) -> c_int;
    pub fn modbus_set_response_timeout(ctx: *mut modbus_t, to_sec: u32, to_usec: u32) -> c_int;
    pub fn modbus_get_byte_timeout(
        ctx: *mut modbus_t,
        to_sec: *mut u32,
        to_usec: *mut u32,
    ) -> c_int;
    pub fn modbus_set_byte_timeout(ctx: *mut modbus_t, to_sec: u32, to_usec: u32) -> c_int;

    pub fn modbus_get_header_length(ctx: *mut modbus_t) -> c_int;

    pub fn modbus_connect(ctx: *mut modbus_t) -> c_int;
    pub fn modbus_close(ctx: *mut modbus_t);
    pub fn modbus_free(ctx: *mut modbus_t);
    pub fn modbus_flush(ctx: *mut modbus_t) -> c_int;
    pub fn modbus_set_debug(ctx: *mut modbus_t, flag: c_int) -> c_int;

    pub fn modbus_strerror(errnum: c_int) -> *const c_char;

    pub fn modbus_read_bits(ctx: *mut modbus_t, addr: c_int, nb: c_int, dest: *mut u8) -> c_int;
    pub fn modbus_read_input_bits(
        ctx: *mut modbus_t,
        addr: c_int,
        nb: c_int,
        dest: *mut u8,
    ) -> c_int;
    pub fn modbus_read_registers(
        ctx: *mut modbus_t,
        addr: c_int,
        nb: c_int,
        dest: *mut u16,
    ) -> c_int;
    pub fn modbus_read_input_registers(
        ctx: *mut modbus_t,
        addr: c_int,
        nb: c_int,
        dest: *mut u16,
    ) -> c_int;
    pub fn modbus_write_bit(ctx: *mut modbus_t, coil_addr: c_int, status: c_int) -> c_int;
    pub fn modbus_write_register(ctx: *mut modbus_t, reg_addr: c_int, value: u16) -> c_int;
    pub fn modbus_write_bits(ctx: *mut modbus_t, addr: c_int, nb: c_int, data: *const u8) -> c_int;
    pub fn modbus_write_registers(
        ctx: *mut modbus_t,
        addr: c_int,
        nb: c_int,
        data: *const u16,
    ) -> c_int;

    pub fn modbus_write_and_read_registers(
        ctx: *mut modbus_t,
        write_addr: c_int,
        write_nb: c_int,
        src: *const u16,
        read_addr: c_int,
        read_nb: c_int,
        dest: *mut u16,
    ) -> c_int;

    pub fn modbus_enable_quirks(ctx: *mut modbus_t, quirks_mask: c_uint) -> c_int;
    pub fn modbus_disable_quirks(ctx: *mut modbus_t, quirks_mask: c_uint) -> c_int;
}

// Helpers from `shim/errno.c`, compiled against the same C runtime as libmodbus.
unsafe extern "C" {
    /// Error code of the last failed libmodbus call: the C runtime's `errno`, or
    /// on Windows the Winsock error when the socket layer failed. Only meaningful when [`modbust_clear_error`] ran before that call.
    pub fn modbust_errno() -> c_int;

    /// Resets the error state [`modbust_errno`] reads.
    pub fn modbust_clear_error();

    /// Value of `ETIMEDOUT` as libmodbus sees it on this platform.
    pub fn modbust_etimedout() -> c_int;

    /// Non-zero when `code` means the socket is gone and must be reopened.
    pub fn modbust_is_link_error(code: c_int) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn links_and_reports_version() {
        let (major, minor) = unsafe { (libmodbus_version_major, libmodbus_version_minor) };
        assert_eq!(major, 3);
        assert!(minor >= 1);
    }

    /// The compiled library must be the release the submodule is checked out at.
    #[test]
    fn linked_version_matches_submodule() {
        let Some(expected) = option_env!("LIBMODBUS_SYS_BUNDLED_VERSION") else {
            return;
        };
        let (major, minor, micro) = unsafe {
            (
                libmodbus_version_major,
                libmodbus_version_minor,
                libmodbus_version_micro,
            )
        };
        assert_eq!(format!("{major}.{minor}.{micro}"), expected);
    }

    #[test]
    fn strerror_knows_modbus_exceptions() {
        let message = unsafe { CStr::from_ptr(modbus_strerror(EMBXILADD)) };
        assert!(!message.to_bytes().is_empty());
    }

    #[test]
    fn context_lifecycle() {
        let node = c"127.0.0.1";
        let service = c"1502";
        unsafe {
            let ctx = modbus_new_tcp_pi(node.as_ptr(), service.as_ptr());
            assert!(!ctx.is_null());
            assert_eq!(modbus_set_slave(ctx, 17), 0);
            assert_eq!(modbus_get_slave(ctx), 17);
            modbus_free(ctx);
        }
    }
}
