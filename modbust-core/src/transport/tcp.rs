//! MODBUS/TCP transport backed by libmodbus.

use std::ffi::{CStr, CString, c_int};
use std::ptr::NonNull;
use std::time::Duration;

use libmodbus_sys as ffi;

use super::{ModbusException, Transport, TransportError};

pub const DEFAULT_PORT: u16 = 502;
pub const DEFAULT_RESPONSE_TIMEOUT: Duration = Duration::from_millis(1000);
pub const MIN_RESPONSE_TIMEOUT: Duration = Duration::from_millis(1);
pub const MAX_RESPONSE_TIMEOUT: Duration = Duration::from_secs(3600);

/// Where and how to reach a MODBUS/TCP slave.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TcpParams {
    /// Host name, IPv4 or IPv6 address.
    pub host: String,
    pub port: u16,
    /// Applies to establishing the connection and to waiting for each response.
    pub response_timeout: Duration,
}

impl Default for TcpParams {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: DEFAULT_PORT,
            response_timeout: DEFAULT_RESPONSE_TIMEOUT,
        }
    }
}

impl TcpParams {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
            ..Self::default()
        }
    }

    pub fn with_response_timeout(mut self, timeout: Duration) -> Self {
        self.response_timeout = timeout;
        self
    }

    pub fn endpoint(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub fn validate(&self) -> Result<(), TransportError> {
        let host = self.host.trim();
        if host.is_empty() {
            return Err(TransportError::InvalidParams(
                "host must not be empty".into(),
            ));
        }
        if host.contains(char::is_whitespace) || host.contains('\0') {
            return Err(TransportError::InvalidParams(format!(
                "host {host:?} contains invalid characters"
            )));
        }
        if self.port == 0 {
            return Err(TransportError::InvalidParams("port must not be 0".into()));
        }
        if !(MIN_RESPONSE_TIMEOUT..=MAX_RESPONSE_TIMEOUT).contains(&self.response_timeout) {
            return Err(TransportError::InvalidParams(format!(
                "response timeout must be between {} ms and {} s",
                MIN_RESPONSE_TIMEOUT.as_millis(),
                MAX_RESPONSE_TIMEOUT.as_secs()
            )));
        }
        Ok(())
    }
}

/// Owns a libmodbus TCP context.
pub struct TcpTransport {
    ctx: NonNull<ffi::modbus_t>,
    params: TcpParams,
    connected: bool,
}

// SAFETY: a libmodbus context has no thread affinity; it only must not be used
// from two threads at once, which `&mut self` on every operation guarantees.
unsafe impl Send for TcpTransport {}

impl TcpTransport {
    pub fn new(params: TcpParams) -> Result<Self, TransportError> {
        params.validate()?;

        let node = CString::new(params.host.trim())
            .map_err(|_| TransportError::InvalidParams("host contains a NUL byte".into()))?;
        let service = CString::new(params.port.to_string()).expect("digits contain no NUL");

        // SAFETY: both pointers are valid NUL-terminated strings for the call;
        // libmodbus copies them into the context.
        let ctx = unsafe { ffi::modbus_new_tcp_pi(node.as_ptr(), service.as_ptr()) };
        let ctx = NonNull::new(ctx).ok_or_else(last_error)?;

        let transport = Self {
            ctx,
            params,
            connected: false,
        };

        let timeout = transport.params.response_timeout;
        // SAFETY: `ctx` is a live context owned by `transport`.
        unsafe {
            // Accept the full 0..=255 unit id range: gateways commonly route on
            // ids above 247 and a test tool must be able to probe them.
            check(ffi::modbus_enable_quirks(
                ctx.as_ptr(),
                ffi::MODBUS_QUIRK_MAX_SLAVE,
            ))?;
            check(ffi::modbus_set_response_timeout(
                ctx.as_ptr(),
                timeout.as_secs() as u32,
                timeout.subsec_micros(),
            ))?;
        }

        Ok(transport)
    }

    pub fn params(&self) -> &TcpParams {
        &self.params
    }

    /// Checks the link is up, resets the error state a failure will be read
    /// from, and addresses the transaction to `unit_id`.
    fn begin_transaction(&mut self, unit_id: u8) -> Result<(), TransportError> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        clear_error();
        // SAFETY: live context; any u8 is accepted with MODBUS_QUIRK_MAX_SLAVE.
        check(unsafe { ffi::modbus_set_slave(self.ctx.as_ptr(), c_int::from(unit_id)) })
    }

    /// Runs one of libmodbus' bit-read calls (`modbus_read_bits` for coils,
    /// `modbus_read_input_bits` for discrete inputs; both share a signature).
    fn read_bits(
        &mut self,
        read: unsafe extern "C" fn(*mut ffi::modbus_t, c_int, c_int, *mut u8) -> c_int,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<bool>, TransportError> {
        let bits = self.read_items(read, unit_id, address, quantity)?;
        Ok(bits.into_iter().map(|bit| bit != 0).collect())
    }

    /// Runs one of libmodbus' register-read calls (`modbus_read_registers` for
    /// holding registers, `modbus_read_input_registers` for input registers; both
    /// share a signature).
    fn read_registers(
        &mut self,
        read: unsafe extern "C" fn(*mut ffi::modbus_t, c_int, c_int, *mut u16) -> c_int,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<u16>, TransportError> {
        self.read_items(read, unit_id, address, quantity)
    }

    /// Shared body of the read calls: one `T` (a bit as `u8`, or a register as
    /// `u16`) per requested item, as libmodbus' `modbus_read_*` functions fill in.
    fn read_items<T: Default + Clone>(
        &mut self,
        read: unsafe extern "C" fn(*mut ffi::modbus_t, c_int, c_int, *mut T) -> c_int,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<T>, TransportError> {
        self.begin_transaction(unit_id)?;

        let mut buffer = vec![T::default(); usize::from(quantity)];
        // SAFETY: live context; `buffer` holds `quantity` items, which is the
        // maximum libmodbus writes for a `nb` of `quantity`.
        let rc = unsafe {
            read(
                self.ctx.as_ptr(),
                c_int::from(address),
                c_int::from(quantity),
                buffer.as_mut_ptr(),
            )
        };
        if rc < 0 {
            let error = last_error();
            return Err(self.on_transaction_error(error));
        }
        if rc as usize != buffer.len() {
            return Err(TransportError::InvalidResponse(format!(
                "expected {quantity} items, slave returned {rc}"
            )));
        }
        Ok(buffer)
    }

    /// Post-processes a failed transaction so the link stays usable.
    fn on_transaction_error(&mut self, error: TransportError) -> TransportError {
        match &error {
            TransportError::Timeout | TransportError::InvalidResponse(_) => {
                // Drop late or partial frames so they are not mistaken for the
                // answer to the next request.
                // SAFETY: live context.
                unsafe { ffi::modbus_flush(self.ctx.as_ptr()) };
            }
            TransportError::ConnectionLost(_) => self.disconnect(),
            _ => {}
        }
        error
    }
}

impl Transport for TcpTransport {
    fn endpoint(&self) -> String {
        self.params.endpoint()
    }

    fn connect(&mut self) -> Result<(), TransportError> {
        if self.connected {
            return Ok(());
        }
        clear_error();
        // SAFETY: live context.
        let rc = unsafe { ffi::modbus_connect(self.ctx.as_ptr()) };
        if rc < 0 {
            return Err(TransportError::Connect {
                endpoint: self.endpoint(),
                reason: last_error_message(),
            });
        }
        self.connected = true;
        tracing::debug!(endpoint = %self.endpoint(), "connected");
        Ok(())
    }

    fn disconnect(&mut self) {
        if self.connected {
            // SAFETY: live context; closing an open socket.
            unsafe { ffi::modbus_close(self.ctx.as_ptr()) };
            self.connected = false;
            tracing::debug!(endpoint = %self.endpoint(), "disconnected");
        }
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    fn read_coils(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<bool>, TransportError> {
        self.read_bits(ffi::modbus_read_bits, unit_id, address, quantity)
    }

    fn read_discrete_inputs(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<bool>, TransportError> {
        self.read_bits(ffi::modbus_read_input_bits, unit_id, address, quantity)
    }

    fn read_holding_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<u16>, TransportError> {
        self.read_registers(ffi::modbus_read_registers, unit_id, address, quantity)
    }

    fn read_input_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        quantity: u16,
    ) -> Result<Vec<u16>, TransportError> {
        self.read_registers(ffi::modbus_read_input_registers, unit_id, address, quantity)
    }

    fn write_single_coil(
        &mut self,
        unit_id: u8,
        address: u16,
        value: bool,
    ) -> Result<(), TransportError> {
        self.begin_transaction(unit_id)?;

        // SAFETY: live context. libmodbus compares the slave's echo of the
        // address and state with the request and fails when they differ.
        let rc = unsafe {
            ffi::modbus_write_bit(self.ctx.as_ptr(), c_int::from(address), c_int::from(value))
        };
        if rc < 0 {
            let error = last_error();
            return Err(self.on_transaction_error(error));
        }
        Ok(())
    }

    fn write_single_register(
        &mut self,
        unit_id: u8,
        address: u16,
        value: u16,
    ) -> Result<(), TransportError> {
        self.begin_transaction(unit_id)?;

        // SAFETY: live context. libmodbus compares the slave's echo of the
        // address and value with the request and fails when they differ.
        let rc =
            unsafe { ffi::modbus_write_register(self.ctx.as_ptr(), c_int::from(address), value) };
        if rc < 0 {
            let error = last_error();
            return Err(self.on_transaction_error(error));
        }
        Ok(())
    }

    fn write_coils(
        &mut self,
        unit_id: u8,
        address: u16,
        values: &[bool],
    ) -> Result<(), TransportError> {
        self.begin_transaction(unit_id)?;

        // libmodbus takes one byte per coil.
        let bits: Vec<u8> = values.iter().map(|&on| u8::from(on)).collect();
        // SAFETY: live context and a buffer of exactly `values.len()` bytes.
        // libmodbus compares the slave's echo of the address and quantity with
        // the request and fails when they differ.
        let rc = unsafe {
            ffi::modbus_write_bits(
                self.ctx.as_ptr(),
                c_int::from(address),
                values.len() as c_int,
                bits.as_ptr(),
            )
        };
        if rc < 0 {
            let error = last_error();
            return Err(self.on_transaction_error(error));
        }
        if usize::try_from(rc) != Ok(values.len()) {
            return Err(TransportError::InvalidResponse(format!(
                "wrote {} coils but the slave confirmed {rc}",
                values.len()
            )));
        }
        Ok(())
    }

    fn write_and_read_registers(
        &mut self,
        unit_id: u8,
        write_address: u16,
        values: &[u16],
        read_address: u16,
        read_quantity: u16,
    ) -> Result<Vec<u16>, TransportError> {
        self.begin_transaction(unit_id)?;

        let mut buffer = vec![0u16; usize::from(read_quantity)];
        // SAFETY: live context; `values` holds `values.len()` registers to send
        // and `buffer` has room for the `read_quantity` registers libmodbus
        // stores.
        let rc = unsafe {
            ffi::modbus_write_and_read_registers(
                self.ctx.as_ptr(),
                c_int::from(write_address),
                values.len() as c_int,
                values.as_ptr(),
                c_int::from(read_address),
                c_int::from(read_quantity),
                buffer.as_mut_ptr(),
            )
        };
        if rc < 0 {
            let error = last_error();
            return Err(self.on_transaction_error(error));
        }
        if usize::try_from(rc) != Ok(buffer.len()) {
            return Err(TransportError::InvalidResponse(format!(
                "expected {read_quantity} registers, slave returned {rc}"
            )));
        }
        Ok(buffer)
    }

    fn write_registers(
        &mut self,
        unit_id: u8,
        address: u16,
        values: &[u16],
    ) -> Result<(), TransportError> {
        self.begin_transaction(unit_id)?;

        // SAFETY: live context and a buffer of exactly `values.len()` registers.
        // libmodbus compares the slave's echo of the address and quantity with
        // the request and fails when they differ.
        let rc = unsafe {
            ffi::modbus_write_registers(
                self.ctx.as_ptr(),
                c_int::from(address),
                values.len() as c_int,
                values.as_ptr(),
            )
        };
        if rc < 0 {
            let error = last_error();
            return Err(self.on_transaction_error(error));
        }
        if usize::try_from(rc) != Ok(values.len()) {
            return Err(TransportError::InvalidResponse(format!(
                "wrote {} registers but the slave confirmed {rc}",
                values.len()
            )));
        }
        Ok(())
    }
}

impl Drop for TcpTransport {
    fn drop(&mut self) {
        self.disconnect();
        // SAFETY: the context was created by `modbus_new_tcp_pi` and is freed once.
        unsafe { ffi::modbus_free(self.ctx.as_ptr()) };
    }
}

fn check(rc: c_int) -> Result<(), TransportError> {
    if rc < 0 { Err(last_error()) } else { Ok(()) }
}

fn clear_error() {
    // SAFETY: resets the calling thread's error state.
    unsafe { ffi::modbust_clear_error() }
}

fn last_error_message() -> String {
    // SAFETY: reads the calling thread's errno.
    strerror(unsafe { ffi::modbust_errno() })
}

/// Error codes Winsock reports, which libmodbus' strerror does not know.
#[cfg(windows)]
const WINSOCK_ERRORS: std::ops::Range<c_int> = 10_000..12_000;

fn strerror(code: c_int) -> String {
    #[cfg(windows)]
    if WINSOCK_ERRORS.contains(&code) {
        let message = std::io::Error::from_raw_os_error(code).to_string();
        // Display appends " (os error N)"; callers add the code where they want it.
        return match message.rsplit_once(" (os error ") {
            Some((text, _)) => text.to_owned(),
            None => message,
        };
    }
    // SAFETY: modbus_strerror returns a pointer to a static or thread-local
    // NUL-terminated string that stays valid until the next call on this thread.
    unsafe { CStr::from_ptr(ffi::modbus_strerror(code)) }
        .to_string_lossy()
        .into_owned()
}

/// Translates the `errno` left behind by a failed libmodbus call.
fn last_error() -> TransportError {
    // SAFETY: reads the calling thread's errno.
    classify_errno(unsafe { ffi::modbust_errno() })
}

fn classify_errno(code: c_int) -> TransportError {
    // SAFETY: the shim functions only read platform constants.
    let (timed_out, link_lost) = unsafe {
        (
            ffi::modbust_etimedout(),
            ffi::modbust_is_link_error(code) != 0,
        )
    };

    let exception_range =
        (ffi::MODBUS_ENOBASE + 1)..(ffi::MODBUS_ENOBASE + ffi::MODBUS_EXCEPTION_MAX);
    if exception_range.contains(&code) {
        return TransportError::Exception(ModbusException::from_code(
            (code - ffi::MODBUS_ENOBASE) as u8,
        ));
    }
    if (ffi::EMBBADCRC..=ffi::EMBBADSLAVE).contains(&code) {
        return TransportError::InvalidResponse(strerror(code));
    }
    if code == timed_out {
        return TransportError::Timeout;
    }
    if link_lost {
        return TransportError::ConnectionLost(strerror(code));
    }
    TransportError::Os {
        code,
        message: strerror(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_brackets_ipv6() {
        assert_eq!(TcpParams::new("::1", 502).endpoint(), "[::1]:502");
        assert_eq!(
            TcpParams::new("plc.local", 1502).endpoint(),
            "plc.local:1502"
        );
    }

    #[test]
    fn rejects_invalid_params() {
        let cases = [
            TcpParams::new("", 502),
            TcpParams::new("bad host", 502),
            TcpParams::new("10.0.0.1", 0),
            TcpParams::new("10.0.0.1", 502).with_response_timeout(Duration::ZERO),
            TcpParams::new("10.0.0.1", 502).with_response_timeout(Duration::from_secs(7200)),
        ];
        for params in cases {
            assert!(
                matches!(params.validate(), Err(TransportError::InvalidParams(_))),
                "{params:?} should be rejected"
            );
        }
    }

    #[test]
    fn classifies_libmodbus_errors() {
        assert_eq!(
            classify_errno(ffi::EMBXILADD),
            TransportError::Exception(ModbusException::IllegalDataAddress)
        );
        assert!(matches!(
            classify_errno(ffi::EMBBADDATA),
            TransportError::InvalidResponse(_)
        ));
        assert_eq!(
            classify_errno(unsafe { ffi::modbust_etimedout() }),
            TransportError::Timeout
        );
    }

    #[test]
    fn read_without_connect_is_rejected() {
        let mut transport = TcpTransport::new(TcpParams::new("127.0.0.1", 1502)).unwrap();
        assert_eq!(
            transport.read_coils(1, 0, 8),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.read_discrete_inputs(1, 0, 8),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.read_holding_registers(1, 0, 8),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.read_input_registers(1, 0, 8),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.write_single_coil(1, 0, true),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.write_single_register(1, 0, 1),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.write_coils(1, 0, &[true, false]),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.write_and_read_registers(1, 0, &[1], 0, 1),
            Err(TransportError::NotConnected)
        );
        assert_eq!(
            transport.write_registers(1, 0, &[1, 2]),
            Err(TransportError::NotConnected)
        );
    }

    #[test]
    fn connect_failure_is_reported() {
        // Bind and immediately drop a listener to obtain a port nobody listens on.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut transport = TcpTransport::new(
            TcpParams::new("127.0.0.1", port).with_response_timeout(Duration::from_millis(200)),
        )
        .unwrap();
        assert!(matches!(
            transport.connect(),
            Err(TransportError::Connect { .. })
        ));
        assert!(!transport.is_connected());
    }
}
