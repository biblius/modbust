//! A deliberately small MODBUS/TCP slave.
//!
//! It is independent of libmodbus so it can serve as a neutral counterpart in
//! tests of the master implementation. Functions 0x01 (Read Coils), 0x02
//! (Read Discrete Inputs), 0x03 (Read Holding Registers), 0x04 (Read Input
//! Registers), 0x05 (Write Single Coil), 0x06 (Write Single Register), 0x0F
//! (Write Multiple Coils), 0x10 (Write Multiple Registers) and 0x17
//! (Read/Write Multiple Registers) are implemented; every other function is answered with exception 0x01.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const MAX_READ_BITS: u16 = 2000;
const MAX_READ_REGISTERS: u16 = 125;
const MAX_WRITE_COILS: u16 = 1968;
const MAX_WRITE_REGISTERS: u16 = 123;
const MAX_READ_WRITE_WRITE_REGISTERS: u16 = 121;

const FUNCTION_READ_COILS: u8 = 0x01;
const FUNCTION_READ_DISCRETE_INPUTS: u8 = 0x02;
const FUNCTION_READ_HOLDING_REGISTERS: u8 = 0x03;
const FUNCTION_READ_INPUT_REGISTERS: u8 = 0x04;
const FUNCTION_WRITE_SINGLE_COIL: u8 = 0x05;
const FUNCTION_WRITE_SINGLE_REGISTER: u8 = 0x06;
const FUNCTION_WRITE_MULTIPLE_COILS: u8 = 0x0F;
const FUNCTION_WRITE_MULTIPLE_REGISTERS: u8 = 0x10;
const FUNCTION_READ_WRITE_MULTIPLE_REGISTERS: u8 = 0x17;

const EXCEPTION_ILLEGAL_FUNCTION: u8 = 0x01;
const EXCEPTION_ILLEGAL_DATA_ADDRESS: u8 = 0x02;
const EXCEPTION_ILLEGAL_DATA_VALUE: u8 = 0x03;

/// The slave's data model. The length of each table is the number of
/// addressable items of that kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tables {
    pub coils: Vec<bool>,
    pub discrete_inputs: Vec<bool>,
    pub holding_registers: Vec<u16>,
    pub input_registers: Vec<u16>,
}

#[derive(Debug, Clone)]
pub struct SimConfig {
    /// Initial coil table.
    pub coils: Vec<bool>,
    /// Initial discrete input table.
    pub discrete_inputs: Vec<bool>,
    /// Initial holding register table.
    pub holding_registers: Vec<u16>,
    /// Initial input register table.
    pub input_registers: Vec<u16>,
    /// Only answer requests for this unit id. `None` answers every unit.
    pub unit_id: Option<u8>,
    /// Artificial delay before each response.
    pub response_delay: Duration,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            coils: default_pattern(1024),
            discrete_inputs: default_input_pattern(1024),
            holding_registers: default_register_pattern(1024),
            input_registers: default_input_register_pattern(1024),
            unit_id: None,
            response_delay: Duration::ZERO,
        }
    }
}

/// Every third coil is on, starting with coil 0.
pub fn default_pattern(len: usize) -> Vec<bool> {
    (0..len).map(|address| address % 3 == 0).collect()
}

/// Two of every five discrete inputs are on, starting with input 0. Differs from
/// [`default_pattern`] so the two tables are easy to tell apart.
pub fn default_input_pattern(len: usize) -> Vec<bool> {
    (0..len).map(|address| address % 5 < 2).collect()
}

/// `address * 0x0123 + 0x0102`, wrapping. High and low bytes differ, so a
/// master that mixes up the byte order reads visibly wrong values.
pub fn default_register_pattern(len: usize) -> Vec<u16> {
    (0..len)
        .map(|address| (address as u16).wrapping_mul(0x0123).wrapping_add(0x0102))
        .collect()
}

/// `0xF000 - address * 0x0057`, wrapping. Differs from
/// [`default_register_pattern`] so the two register tables are easy to tell apart.
pub fn default_input_register_pattern(len: usize) -> Vec<u16> {
    (0..len)
        .map(|address| 0xF000u16.wrapping_sub((address as u16).wrapping_mul(0x0057)))
        .collect()
}

/// A running simulator. Stops when dropped.
pub struct Simulator {
    local_addr: SocketAddr,
    tables: Arc<Mutex<Tables>>,
    shutdown: Arc<AtomicBool>,
    acceptor: Option<JoinHandle<()>>,
}

impl Simulator {
    pub fn start(bind: impl ToSocketAddrs, config: SimConfig) -> io::Result<Self> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        let local_addr = listener.local_addr()?;

        let tables = Arc::new(Mutex::new(Tables {
            coils: config.coils,
            discrete_inputs: config.discrete_inputs,
            holding_registers: config.holding_registers,
            input_registers: config.input_registers,
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let shared = Shared {
            tables: Arc::clone(&tables),
            shutdown: Arc::clone(&shutdown),
            unit_id: config.unit_id,
            response_delay: config.response_delay,
        };

        let acceptor = thread::Builder::new()
            .name("modbust-sim-accept".into())
            .spawn(move || accept_loop(listener, shared))?;

        Ok(Self {
            local_addr,
            tables,
            shutdown,
            acceptor: Some(acceptor),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn coil_count(&self) -> usize {
        self.tables.lock().unwrap().coils.len()
    }

    pub fn discrete_input_count(&self) -> usize {
        self.tables.lock().unwrap().discrete_inputs.len()
    }

    pub fn holding_register_count(&self) -> usize {
        self.tables.lock().unwrap().holding_registers.len()
    }

    pub fn input_register_count(&self) -> usize {
        self.tables.lock().unwrap().input_registers.len()
    }

    pub fn set_coil(&self, address: u16, value: bool) {
        self.update_coils(|coils| {
            if let Some(coil) = coils.get_mut(usize::from(address)) {
                *coil = value;
            }
        });
    }

    pub fn set_discrete_input(&self, address: u16, value: bool) {
        self.update_discrete_inputs(|inputs| {
            if let Some(input) = inputs.get_mut(usize::from(address)) {
                *input = value;
            }
        });
    }

    pub fn set_holding_register(&self, address: u16, value: u16) {
        self.update_holding_registers(|registers| {
            if let Some(register) = registers.get_mut(usize::from(address)) {
                *register = value;
            }
        });
    }

    pub fn set_input_register(&self, address: u16, value: u16) {
        self.update_input_registers(|registers| {
            if let Some(register) = registers.get_mut(usize::from(address)) {
                *register = value;
            }
        });
    }

    pub fn coils(&self) -> Vec<bool> {
        self.tables.lock().unwrap().coils.clone()
    }

    pub fn discrete_inputs(&self) -> Vec<bool> {
        self.tables.lock().unwrap().discrete_inputs.clone()
    }

    pub fn holding_registers(&self) -> Vec<u16> {
        self.tables.lock().unwrap().holding_registers.clone()
    }

    pub fn input_registers(&self) -> Vec<u16> {
        self.tables.lock().unwrap().input_registers.clone()
    }

    /// Applies `change` to the coil table under the lock.
    pub fn update_coils(&self, change: impl FnOnce(&mut Vec<bool>)) {
        change(&mut self.tables.lock().unwrap().coils);
    }

    /// Applies `change` to the discrete input table under the lock.
    pub fn update_discrete_inputs(&self, change: impl FnOnce(&mut Vec<bool>)) {
        change(&mut self.tables.lock().unwrap().discrete_inputs);
    }

    /// Applies `change` to the holding register table under the lock.
    pub fn update_holding_registers(&self, change: impl FnOnce(&mut Vec<u16>)) {
        change(&mut self.tables.lock().unwrap().holding_registers);
    }

    /// Applies `change` to the input register table under the lock.
    pub fn update_input_registers(&self, change: impl FnOnce(&mut Vec<u16>)) {
        change(&mut self.tables.lock().unwrap().input_registers);
    }
}

impl Drop for Simulator {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
    }
}

#[derive(Clone)]
struct Shared {
    tables: Arc<Mutex<Tables>>,
    shutdown: Arc<AtomicBool>,
    unit_id: Option<u8>,
    response_delay: Duration,
}

impl Shared {
    fn stopped(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
    }
}

fn accept_loop(listener: TcpListener, shared: Shared) {
    let mut clients = Vec::new();
    while !shared.stopped() {
        match listener.accept() {
            Ok((stream, _)) => {
                let shared = shared.clone();
                clients.push(thread::spawn(move || {
                    let _ = serve(stream, &shared);
                }));
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(POLL_INTERVAL),
            Err(_) => thread::sleep(POLL_INTERVAL),
        }
        clients.retain(|client| !client.is_finished());
    }
    for client in clients {
        let _ = client.join();
    }
}

fn serve(mut stream: TcpStream, shared: &Shared) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(POLL_INTERVAL))?;
    stream.set_nodelay(true)?;

    loop {
        let mut header = [0u8; 7];
        if !read_full(&mut stream, &mut header, shared)? {
            return Ok(());
        }
        let transaction = [header[0], header[1]];
        let protocol = u16::from_be_bytes([header[2], header[3]]);
        let length = usize::from(u16::from_be_bytes([header[4], header[5]]));
        let unit = header[6];

        if protocol != 0 || !(2..=254).contains(&length) {
            return Ok(());
        }
        let mut pdu = vec![0u8; length - 1];
        if !read_full(&mut stream, &mut pdu, shared)? {
            return Ok(());
        }

        if shared.unit_id.is_some_and(|expected| expected != unit) {
            continue;
        }

        let response = handle_pdu(&pdu, &mut shared.tables.lock().unwrap());
        if !shared.response_delay.is_zero() {
            thread::sleep(shared.response_delay);
        }

        let mut frame = Vec::with_capacity(7 + response.len());
        frame.extend_from_slice(&transaction);
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(&(response.len() as u16 + 1).to_be_bytes());
        frame.push(unit);
        frame.extend_from_slice(&response);
        stream.write_all(&frame)?;
    }
}

/// Fills `buf` completely. Returns `false` on orderly shutdown or EOF.
fn read_full(stream: &mut TcpStream, buf: &mut [u8], shared: &Shared) -> io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        if shared.stopped() {
            return Ok(false);
        }
        match stream.read(&mut buf[filled..]) {
            Ok(0) => return Ok(false),
            Ok(read) => filled += read,
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

/// Builds the response PDU for a request PDU, applying writes to `tables`.
pub fn handle_pdu(pdu: &[u8], tables: &mut Tables) -> Vec<u8> {
    let Some(&function) = pdu.first() else {
        return exception(0, EXCEPTION_ILLEGAL_FUNCTION);
    };
    match function {
        FUNCTION_READ_COILS => read_bits(function, pdu, &tables.coils),
        FUNCTION_READ_DISCRETE_INPUTS => read_bits(function, pdu, &tables.discrete_inputs),
        FUNCTION_READ_HOLDING_REGISTERS => read_registers(function, pdu, &tables.holding_registers),
        FUNCTION_READ_INPUT_REGISTERS => read_registers(function, pdu, &tables.input_registers),
        FUNCTION_WRITE_SINGLE_COIL => write_single_coil(pdu, &mut tables.coils),
        FUNCTION_WRITE_SINGLE_REGISTER => write_single_register(pdu, &mut tables.holding_registers),
        FUNCTION_WRITE_MULTIPLE_COILS => write_multiple_coils(pdu, &mut tables.coils),
        FUNCTION_WRITE_MULTIPLE_REGISTERS => {
            write_multiple_registers(pdu, &mut tables.holding_registers)
        }
        FUNCTION_READ_WRITE_MULTIPLE_REGISTERS => {
            read_write_multiple_registers(pdu, &mut tables.holding_registers)
        }
        other => exception(other, EXCEPTION_ILLEGAL_FUNCTION),
    }
}

/// Validates a read request PDU and returns the `start..end` range to answer,
/// or the exception response to send instead.
fn read_range(
    function: u8,
    pdu: &[u8],
    max_quantity: u16,
    table_len: usize,
) -> Result<std::ops::Range<usize>, Vec<u8>> {
    if pdu.len() != 5 {
        return Err(exception(function, EXCEPTION_ILLEGAL_DATA_VALUE));
    }
    let start = usize::from(u16::from_be_bytes([pdu[1], pdu[2]]));
    let quantity = u16::from_be_bytes([pdu[3], pdu[4]]);
    if quantity == 0 || quantity > max_quantity {
        return Err(exception(function, EXCEPTION_ILLEGAL_DATA_VALUE));
    }
    let end = start + usize::from(quantity);
    if end > table_len {
        return Err(exception(function, EXCEPTION_ILLEGAL_DATA_ADDRESS));
    }
    Ok(start..end)
}

/// Shared implementation of the bit-read functions 0x01 and 0x02.
fn read_bits(function: u8, pdu: &[u8], table: &[bool]) -> Vec<u8> {
    let range = match read_range(function, pdu, MAX_READ_BITS, table.len()) {
        Ok(range) => range,
        Err(response) => return response,
    };

    let data = table[range]
        .chunks(8)
        .map(|chunk| {
            chunk
                .iter()
                .enumerate()
                .fold(0u8, |byte, (bit, &on)| byte | (u8::from(on) << bit))
        })
        .collect::<Vec<_>>();

    let mut response = Vec::with_capacity(2 + data.len());
    response.push(function);
    response.push(data.len() as u8);
    response.extend_from_slice(&data);
    response
}

/// Shared implementation of the register-read functions 0x03 and 0x04: each
/// register goes out big-endian.
fn read_registers(function: u8, pdu: &[u8], table: &[u16]) -> Vec<u8> {
    let range = match read_range(function, pdu, MAX_READ_REGISTERS, table.len()) {
        Ok(range) => range,
        Err(response) => return response,
    };

    let mut response = Vec::with_capacity(2 + range.len() * 2);
    response.push(function);
    response.push((range.len() * 2) as u8);
    for value in &table[range] {
        response.extend_from_slice(&value.to_be_bytes());
    }
    response
}

/// Function 0x05: sets one coil and echoes the request. The state must be
/// exactly `0xFF00` (ON) or `0x0000` (OFF).
fn write_single_coil(pdu: &[u8], coils: &mut [bool]) -> Vec<u8> {
    let function = FUNCTION_WRITE_SINGLE_COIL;
    if pdu.len() != 5 {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    let address = usize::from(u16::from_be_bytes([pdu[1], pdu[2]]));
    let on = match u16::from_be_bytes([pdu[3], pdu[4]]) {
        0xFF00 => true,
        0x0000 => false,
        _ => return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE),
    };
    let Some(coil) = coils.get_mut(address) else {
        return exception(function, EXCEPTION_ILLEGAL_DATA_ADDRESS);
    };
    *coil = on;
    pdu.to_vec()
}

/// Function 0x06: sets one holding register and echoes the request. Every value
/// is valid, so only the address can be rejected.
fn write_single_register(pdu: &[u8], registers: &mut [u16]) -> Vec<u8> {
    let function = FUNCTION_WRITE_SINGLE_REGISTER;
    if pdu.len() != 5 {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    let address = usize::from(u16::from_be_bytes([pdu[1], pdu[2]]));
    let value = u16::from_be_bytes([pdu[3], pdu[4]]);
    let Some(register) = registers.get_mut(address) else {
        return exception(function, EXCEPTION_ILLEGAL_DATA_ADDRESS);
    };
    *register = value;
    pdu.to_vec()
}

/// Function 0x0F: sets a block of coils and answers with the start address and
/// quantity. The block is applied whole or not at all. The padding bits of the
/// last byte are ignored.
fn write_multiple_coils(pdu: &[u8], coils: &mut [bool]) -> Vec<u8> {
    let function = FUNCTION_WRITE_MULTIPLE_COILS;
    if pdu.len() < 6 {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    let start = usize::from(u16::from_be_bytes([pdu[1], pdu[2]]));
    let quantity = u16::from_be_bytes([pdu[3], pdu[4]]);
    let byte_count = usize::from(pdu[5]);
    if quantity == 0
        || quantity > MAX_WRITE_COILS
        || byte_count != usize::from(quantity).div_ceil(8)
        || pdu.len() != 6 + byte_count
    {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    let Some(block) = coils.get_mut(start..start + usize::from(quantity)) else {
        return exception(function, EXCEPTION_ILLEGAL_DATA_ADDRESS);
    };
    for (index, coil) in block.iter_mut().enumerate() {
        *coil = pdu[6 + index / 8] >> (index % 8) & 1 == 1;
    }
    pdu[..5].to_vec()
}

/// Function 0x10: sets a block of holding registers and answers with the start
/// address and quantity. The block is applied whole or not at all.
fn write_multiple_registers(pdu: &[u8], registers: &mut [u16]) -> Vec<u8> {
    let function = FUNCTION_WRITE_MULTIPLE_REGISTERS;
    if pdu.len() < 6 {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    let start = usize::from(u16::from_be_bytes([pdu[1], pdu[2]]));
    let quantity = u16::from_be_bytes([pdu[3], pdu[4]]);
    let byte_count = usize::from(pdu[5]);
    if quantity == 0
        || quantity > MAX_WRITE_REGISTERS
        || byte_count != 2 * usize::from(quantity)
        || pdu.len() != 6 + byte_count
    {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    let Some(block) = registers.get_mut(start..start + usize::from(quantity)) else {
        return exception(function, EXCEPTION_ILLEGAL_DATA_ADDRESS);
    };
    // The byte count was checked above, so these are exactly the values.
    let (values, _) = pdu[6..].as_chunks::<2>();
    for (register, &bytes) in block.iter_mut().zip(values) {
        *register = u16::from_be_bytes(bytes);
    }
    pdu[..5].to_vec()
}

/// Function 0x17: sets a block of holding registers, then answers with a block
/// read after the write. Both ranges are checked before anything changes, so
/// the request is applied whole or not at all.
fn read_write_multiple_registers(pdu: &[u8], registers: &mut [u16]) -> Vec<u8> {
    let function = FUNCTION_READ_WRITE_MULTIPLE_REGISTERS;
    if pdu.len() < 10 {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    let word = |at: usize| u16::from_be_bytes([pdu[at], pdu[at + 1]]);
    let read_start = usize::from(word(1));
    let read_quantity = usize::from(word(3));
    let write_start = usize::from(word(5));
    let write_quantity = usize::from(word(7));
    let byte_count = usize::from(pdu[9]);
    if read_quantity == 0
        || read_quantity > usize::from(MAX_READ_REGISTERS)
        || write_quantity == 0
        || write_quantity > usize::from(MAX_READ_WRITE_WRITE_REGISTERS)
        || byte_count != 2 * write_quantity
        || pdu.len() != 10 + byte_count
    {
        return exception(function, EXCEPTION_ILLEGAL_DATA_VALUE);
    }
    if write_start + write_quantity > registers.len()
        || read_start + read_quantity > registers.len()
    {
        return exception(function, EXCEPTION_ILLEGAL_DATA_ADDRESS);
    }
    // The byte count was checked above, so these are exactly the values.
    let (values, _) = pdu[10..].as_chunks::<2>();
    for (register, &bytes) in registers[write_start..].iter_mut().zip(values) {
        *register = u16::from_be_bytes(bytes);
    }

    let mut response = Vec::with_capacity(2 + 2 * read_quantity);
    response.push(function);
    response.push((2 * read_quantity) as u8);
    for value in &registers[read_start..read_start + read_quantity] {
        response.extend_from_slice(&value.to_be_bytes());
    }
    response
}

fn exception(function: u8, code: u8) -> Vec<u8> {
    vec![function | 0x80, code]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(coils: Vec<bool>, discrete_inputs: Vec<bool>) -> Tables {
        Tables {
            coils,
            discrete_inputs,
            holding_registers: vec![0; 16],
            input_registers: vec![0; 16],
        }
    }

    #[test]
    fn spec_example_read_coils() {
        // MODBUS Application Protocol v1.1b3, §6.1: coils 20-38 → CD 6B 05.
        let mut coils = vec![false; 64];
        let bits = [1, 0, 1, 1, 0, 0, 1, 1, 1, 1, 0, 1, 0, 1, 1, 0, 1, 0, 1];
        for (offset, bit) in bits.iter().enumerate() {
            coils[19 + offset] = *bit == 1;
        }
        let response = handle_pdu(
            &[0x01, 0x00, 0x13, 0x00, 0x13],
            &mut tables(coils, vec![false; 64]),
        );
        assert_eq!(response, vec![0x01, 0x03, 0xCD, 0x6B, 0x05]);
    }

    #[test]
    fn spec_example_read_discrete_inputs() {
        // §6.2: inputs 197-218 → AC DB 35.
        let mut inputs = vec![false; 256];
        let bits = [
            0, 0, 1, 1, 0, 1, 0, 1, // 0xAC
            1, 1, 0, 1, 1, 0, 1, 1, // 0xDB
            1, 0, 1, 0, 1, 1, // 0x35
        ];
        for (offset, bit) in bits.iter().enumerate() {
            inputs[196 + offset] = *bit == 1;
        }
        let response = handle_pdu(
            &[0x02, 0x00, 0xC4, 0x00, 0x16],
            &mut tables(vec![true; 256], inputs),
        );
        assert_eq!(response, vec![0x02, 0x03, 0xAC, 0xDB, 0x35]);
    }

    #[test]
    fn spec_example_read_holding_registers() {
        // §6.3: registers 108-110 hold 022B, 0000, 0064.
        let mut t = tables(vec![false; 8], vec![false; 8]);
        t.holding_registers = vec![0; 200];
        t.holding_registers[107..110].copy_from_slice(&[0x022B, 0x0000, 0x0064]);
        assert_eq!(
            handle_pdu(&[0x03, 0x00, 0x6B, 0x00, 0x03], &mut t),
            vec![0x03, 0x06, 0x02, 0x2B, 0x00, 0x00, 0x00, 0x64]
        );
    }

    #[test]
    fn spec_example_read_input_registers() {
        // §6.4: input register 9 holds 000A.
        let mut t = tables(vec![false; 8], vec![false; 8]);
        t.input_registers = vec![0; 16];
        t.input_registers[8] = 0x000A;
        assert_eq!(
            handle_pdu(&[0x04, 0x00, 0x08, 0x00, 0x01], &mut t),
            vec![0x04, 0x02, 0x00, 0x0A]
        );
    }

    #[test]
    fn input_registers_are_a_separate_table_from_holding_registers() {
        let mut t = tables(vec![], vec![]);
        t.holding_registers = vec![0x1111; 4];
        t.input_registers = vec![0x2222; 2];
        assert_eq!(
            handle_pdu(&[0x03, 0, 0, 0, 1], &mut t),
            vec![0x03, 0x02, 0x11, 0x11]
        );
        assert_eq!(
            handle_pdu(&[0x04, 0, 0, 0, 1], &mut t),
            vec![0x04, 0x02, 0x22, 0x22]
        );
        // The input table is shorter, so address 3 only exists for function 0x03.
        assert_eq!(handle_pdu(&[0x04, 0, 3, 0, 1], &mut t), vec![0x84, 0x02]);
        assert_eq!(handle_pdu(&[0x03, 0, 3, 0, 1], &mut t).len(), 4);
    }

    #[test]
    fn input_register_exceptions() {
        let mut t = tables(vec![], vec![]);
        t.input_registers = vec![1; 200];
        let error = |code| vec![0x84, code];
        assert_eq!(handle_pdu(&[0x04, 0, 195, 0, 10], &mut t), error(0x02));
        assert_eq!(handle_pdu(&[0x04, 0, 0, 0, 0], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x04, 0, 0, 0, 126], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x04, 0, 0], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x04, 0, 0, 0, 125], &mut t).len(), 2 + 250);
    }

    #[test]
    fn register_exceptions() {
        let mut t = tables(vec![], vec![]);
        let error = |code| vec![0x83, code];
        assert_eq!(handle_pdu(&[0x03, 0, 10, 0, 10], &mut t), error(0x02));
        assert_eq!(handle_pdu(&[0x03, 0, 0, 0, 0], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x03, 0, 0, 0, 126], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x03, 0, 0], &mut t), error(0x03));
        // The limit is 125 registers, not the 2000 bits allowed for bit reads.
        let mut big = tables(vec![], vec![]);
        big.holding_registers = vec![1; 200];
        assert_eq!(handle_pdu(&[0x03, 0, 0, 0, 125], &mut big).len(), 2 + 250);
    }

    #[test]
    fn tables_are_independent() {
        let mut t = tables(vec![true; 8], vec![false; 8]);
        assert_eq!(
            handle_pdu(&[0x01, 0, 0, 0, 8], &mut t),
            vec![0x01, 0x01, 0xFF]
        );
        assert_eq!(
            handle_pdu(&[0x02, 0, 0, 0, 8], &mut t),
            vec![0x02, 0x01, 0x00]
        );
    }

    #[test]
    fn spec_example_write_single_coil() {
        // §6.5: coil 173 ON is acknowledged by echoing the request.
        let mut t = tables(vec![false; 256], vec![]);
        let request = [0x05, 0x00, 0xAC, 0xFF, 0x00];
        assert_eq!(handle_pdu(&request, &mut t), request.to_vec());
        assert!(t.coils[172]);
        assert_eq!(t.coils.iter().filter(|&&on| on).count(), 1);

        let off = [0x05, 0x00, 0xAC, 0x00, 0x00];
        assert_eq!(handle_pdu(&off, &mut t), off.to_vec());
        assert!(!t.coils[172]);
    }

    #[test]
    fn written_coils_are_read_back() {
        let mut t = tables(vec![false; 16], vec![false; 16]);
        handle_pdu(&[0x05, 0, 9, 0xFF, 0], &mut t);
        assert_eq!(
            handle_pdu(&[0x01, 0, 8, 0, 3], &mut t),
            vec![0x01, 0x01, 0b010]
        );
        // Discrete inputs are a different table and stay untouched.
        assert_eq!(handle_pdu(&[0x02, 0, 8, 0, 3], &mut t), vec![0x02, 0x01, 0]);
    }

    #[test]
    fn write_single_coil_exceptions() {
        let mut t = tables(vec![false; 16], vec![]);
        let error = |code| vec![0x85, code];
        // Only 0xFF00 and 0x0000 are states.
        assert_eq!(handle_pdu(&[0x05, 0, 0, 0x00, 0x01], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x05, 0, 0, 0xFF, 0x01], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x05, 0, 0, 0x12, 0x34], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x05, 0, 0, 0xFF], &mut t), error(0x03));
        // The table has 16 coils.
        assert_eq!(handle_pdu(&[0x05, 0, 16, 0xFF, 0], &mut t), error(0x02));
        assert!(
            t.coils.iter().all(|&on| !on),
            "rejected writes change nothing"
        );
    }

    #[test]
    fn spec_example_write_single_register() {
        // §6.6: register 2 set to 0x0003 is acknowledged by echoing the request.
        let mut t = tables(vec![], vec![]);
        t.holding_registers = vec![0; 16];
        let request = [0x06, 0x00, 0x02, 0x00, 0x03];
        assert_eq!(handle_pdu(&request, &mut t), request.to_vec());
        assert_eq!(t.holding_registers[2], 3);
        assert_eq!(t.holding_registers.iter().filter(|&&v| v != 0).count(), 1);
        assert_eq!(
            handle_pdu(&[0x03, 0, 2, 0, 1], &mut t),
            vec![0x03, 0x02, 0x00, 0x03]
        );
    }

    #[test]
    fn write_single_register_exceptions() {
        let mut t = tables(vec![], vec![]);
        t.holding_registers = vec![0; 16];
        let error = |code| vec![0x86, code];
        // The table has 16 registers. Any value is valid, so only the address and
        // the length of the request can be wrong.
        assert_eq!(handle_pdu(&[0x06, 0, 16, 0, 1], &mut t), error(0x02));
        assert_eq!(handle_pdu(&[0x06, 0, 0], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x06, 0, 0, 0, 1, 0], &mut t), error(0x03));
        assert!(t.holding_registers.iter().all(|&v| v == 0));
        // Coils and registers are separate tables.
        t.coils = vec![false; 16];
        handle_pdu(&[0x06, 0, 1, 0x12, 0x34], &mut t);
        assert!(t.coils.iter().all(|&on| !on));
    }

    #[test]
    fn spec_example_write_multiple_coils() {
        // §6.11: coils 20-29 set to ON OFF ON ON OFF OFF ON ON ON OFF, which is
        // CD 01, acknowledged with the start address and quantity.
        let mut t = tables(vec![false; 64], vec![false; 64]);
        let request = [0x0F, 0x00, 0x13, 0x00, 0x0A, 0x02, 0xCD, 0x01];
        assert_eq!(
            handle_pdu(&request, &mut t),
            vec![0x0F, 0x00, 0x13, 0x00, 0x0A]
        );
        let on: Vec<usize> = (0..64).filter(|&i| t.coils[i]).collect();
        assert_eq!(on, [19, 21, 22, 25, 26, 27]);
        assert!(t.discrete_inputs.iter().all(|&on| !on));

        // Written coils are read back.
        assert_eq!(
            handle_pdu(&[0x01, 0x00, 0x13, 0x00, 0x0A], &mut t),
            vec![0x01, 0x02, 0xCD, 0x01]
        );
    }

    #[test]
    fn write_multiple_coils_ignores_the_padding_and_overwrites_with_off() {
        let mut t = tables(vec![true; 16], vec![]);
        // Three coils; the five padding bits are set but belong to no coil.
        assert_eq!(
            handle_pdu(&[0x0F, 0, 2, 0, 3, 1, 0b1111_1010], &mut t),
            vec![0x0F, 0, 2, 0, 3]
        );
        assert_eq!(&t.coils[..7], [true, true, false, true, false, true, true]);
    }

    #[test]
    fn write_multiple_coils_exceptions() {
        let mut t = tables(vec![false; 16], vec![]);
        let error = |code| vec![0x8F, code];
        // Past the end of the 16 coils: all or nothing.
        assert_eq!(
            handle_pdu(&[0x0F, 0, 15, 0, 2, 1, 0b11], &mut t),
            error(0x02)
        );
        // Quantity zero, over 1968, a byte count that disagrees with it, and a
        // request cut short or padded.
        assert_eq!(handle_pdu(&[0x0F, 0, 0, 0, 0, 0], &mut t), error(0x03));
        let mut long = vec![0x0F, 0, 0, 0x07, 0xB1, 247];
        long.extend([0xFF; 247]);
        assert_eq!(handle_pdu(&long, &mut t), error(0x03));
        assert_eq!(
            handle_pdu(&[0x0F, 0, 0, 0, 9, 1, 0xFF], &mut t),
            error(0x03)
        );
        assert_eq!(
            handle_pdu(&[0x0F, 0, 0, 0, 2, 1, 0xFF, 0xFF], &mut t),
            error(0x03)
        );
        assert_eq!(handle_pdu(&[0x0F, 0, 0, 0, 2, 1], &mut t), error(0x03));
        assert_eq!(handle_pdu(&[0x0F, 0, 0], &mut t), error(0x03));
        assert!(t.coils.iter().all(|&on| !on));
    }

    #[test]
    fn spec_example_write_multiple_registers() {
        // §6.12: registers 2-3 set to 0x000A and 0x0102, acknowledged with the
        // start address and quantity.
        let mut t = tables(vec![], vec![]);
        let request = [0x10, 0x00, 0x01, 0x00, 0x02, 0x04, 0x00, 0x0A, 0x01, 0x02];
        assert_eq!(
            handle_pdu(&request, &mut t),
            vec![0x10, 0x00, 0x01, 0x00, 0x02]
        );
        assert_eq!(&t.holding_registers[..4], [0, 0x000A, 0x0102, 0]);
        assert_eq!(t.holding_registers.iter().filter(|&&v| v != 0).count(), 2);
        assert!(t.input_registers.iter().all(|&v| v == 0));
    }

    #[test]
    fn write_multiple_registers_exceptions() {
        let mut t = tables(vec![], vec![]);
        let error = |code| vec![0x90, code];
        // Past the end of the 16 registers: all or nothing.
        assert_eq!(
            handle_pdu(&[0x10, 0, 15, 0, 2, 4, 0, 1, 0, 2], &mut t),
            error(0x02)
        );
        // Quantity zero, over 123, a byte count that disagrees with it, and a
        // request cut short or padded.
        assert_eq!(handle_pdu(&[0x10, 0, 0, 0, 0, 0], &mut t), error(0x03));
        let mut long = vec![0x10, 0, 0, 0, 124, 248];
        long.extend([0; 248]);
        assert_eq!(handle_pdu(&long, &mut t), error(0x03));
        assert_eq!(
            handle_pdu(&[0x10, 0, 0, 0, 2, 2, 0, 1], &mut t),
            error(0x03)
        );
        assert_eq!(
            handle_pdu(&[0x10, 0, 0, 0, 2, 4, 0, 1, 0], &mut t),
            error(0x03)
        );
        assert_eq!(
            handle_pdu(&[0x10, 0, 0, 0, 1, 2, 0, 1, 0], &mut t),
            error(0x03)
        );
        assert_eq!(handle_pdu(&[0x10, 0, 0], &mut t), error(0x03));
        assert!(t.holding_registers.iter().all(|&v| v == 0));
    }

    #[test]
    fn spec_example_read_write_multiple_registers() {
        // §6.17: write 00FF to registers 15-17 and read registers 4-9. The
        // read comes after the write, and the answer holds only what was read.
        let mut t = tables(vec![], vec![]);
        t.holding_registers = (0..32).collect();
        let request = [
            0x17, 0x00, 0x03, 0x00, 0x06, 0x00, 0x0E, 0x00, 0x03, 0x06, 0x00, 0xFF, 0x00, 0xFF,
            0x00, 0xFF,
        ];
        let mut expected = vec![0x17, 12];
        for value in 3u16..9 {
            expected.extend(value.to_be_bytes());
        }
        assert_eq!(handle_pdu(&request, &mut t), expected);
        assert_eq!(&t.holding_registers[13..18], [13, 0xFF, 0xFF, 0xFF, 17]);
        assert_eq!(
            t.holding_registers.iter().filter(|&&v| v == 0xFF).count(),
            3
        );
        assert!(t.input_registers.iter().all(|&v| v == 0));
    }

    #[test]
    fn the_read_of_a_read_write_sees_its_write() {
        let mut t = tables(vec![], vec![]);
        // Write 7 8 from register 2, read registers 1 to 4.
        let response = handle_pdu(&[0x17, 0, 1, 0, 4, 0, 2, 0, 2, 4, 0, 7, 0, 8], &mut t);
        assert_eq!(response, [0x17, 8, 0, 0, 0, 7, 0, 8, 0, 0]);
    }

    #[test]
    fn read_write_multiple_registers_exceptions() {
        let mut t = tables(vec![], vec![]);
        let error = |code| vec![0x97, code];
        // Either range past the end of the 16 registers: all or nothing.
        assert_eq!(
            handle_pdu(&[0x17, 0, 15, 0, 2, 0, 0, 0, 1, 2, 0, 1], &mut t),
            error(0x02)
        );
        assert_eq!(
            handle_pdu(&[0x17, 0, 0, 0, 1, 0, 15, 0, 2, 4, 0, 1, 0, 2], &mut t),
            error(0x02)
        );
        // Quantities of zero or over the limits, a byte count that disagrees,
        // and a request cut short or padded.
        assert_eq!(
            handle_pdu(&[0x17, 0, 0, 0, 0, 0, 0, 0, 1, 2, 0, 1], &mut t),
            error(0x03)
        );
        assert_eq!(
            handle_pdu(&[0x17, 0, 0, 0, 126, 0, 0, 0, 1, 2, 0, 1], &mut t),
            error(0x03)
        );
        assert_eq!(
            handle_pdu(&[0x17, 0, 0, 0, 1, 0, 0, 0, 0, 0], &mut t),
            error(0x03)
        );
        let mut long = vec![0x17, 0, 0, 0, 1, 0, 0, 0, 122, 244];
        long.extend([0; 244]);
        assert_eq!(handle_pdu(&long, &mut t), error(0x03));
        assert_eq!(
            handle_pdu(&[0x17, 0, 0, 0, 1, 0, 0, 0, 2, 2, 0, 1], &mut t),
            error(0x03)
        );
        assert_eq!(
            handle_pdu(&[0x17, 0, 0, 0, 1, 0, 0, 0, 1, 2, 0, 1, 0], &mut t),
            error(0x03)
        );
        assert_eq!(handle_pdu(&[0x17, 0, 0], &mut t), error(0x03));
        assert!(t.holding_registers.iter().all(|&v| v == 0));
    }

    #[test]
    fn exceptions() {
        let mut t = tables(vec![false; 16], vec![false; 16]);
        // Read Exception Status is not implemented.
        assert_eq!(handle_pdu(&[0x07], &mut t), vec![0x87, 0x01]);
        for function in [0x01, 0x02] {
            let error = |code| vec![function | 0x80, code];
            assert_eq!(handle_pdu(&[function, 0, 10, 0, 10], &mut t), error(0x02));
            assert_eq!(handle_pdu(&[function, 0, 0, 0, 0], &mut t), error(0x03));
            assert_eq!(
                handle_pdu(&[function, 0, 0, 0x07, 0xD1], &mut t),
                error(0x03)
            );
            assert_eq!(handle_pdu(&[function, 0, 0], &mut t), error(0x03));
        }
    }
}
