//! Terminal rendering of command results.

use std::io::Write;
use std::time::Duration;

use modbust_core::device::Device;
use modbust_core::function::{
    BitValues, RegisterValues, RegistersExchanged, Request, WriteMultipleCoils,
    WriteMultipleRegisters, WriteSingleCoil, WriteSingleRegister, format_pdu,
};
use modbust_core::transport::TcpParams;

use crate::table::{Align, Table};

/// Cells per row of the bit grid, matching the GUI.
const BIT_COLUMNS: u16 = 10;

/// Erases the terminal so the next poll result replaces the previous one.
/// Piped output is left alone, so redirected polls keep every result.
pub fn clear_screen() {
    let sequence = clear_sequence(std::io::IsTerminal::is_terminal(&std::io::stdout()));
    if sequence.is_empty() {
        return;
    }
    print!("{sequence}");
    let _ = std::io::stdout().flush();
}

/// The control sequence that erases a terminal, or nothing when there is no
/// terminal to erase.
fn clear_sequence(is_terminal: bool) -> &'static str {
    if is_terminal {
        // Erase the display, then move the cursor to the top left.
        "\x1b[2J\x1b[H"
    } else {
        ""
    }
}

fn timeout_cell(device: &Device) -> String {
    format!("{} ms", device.connection.response_timeout.as_millis())
}

pub fn devices(devices: &[Device]) {
    if devices.is_empty() {
        println!("No saved devices. Add one with `modbust device add <NAME> --host <HOST>`.");
        return;
    }

    let mut table = Table::new([Align::Left, Align::Left, Align::Right, Align::Right])
        .with_header(["NAME", "ENDPOINT", "UNIT", "TIMEOUT"]);
    for device in devices {
        table.push([
            device.name.clone(),
            device.connection.endpoint(),
            device.unit_id.to_string(),
            timeout_cell(device),
        ]);
    }
    print!("{}", table.render());
}

pub fn device(device: &Device) {
    let mut table = Table::new([Align::Left, Align::Left]);
    table.push(["Name".to_owned(), device.name.clone()]);
    table.push(["Host".to_owned(), device.connection.host.clone()]);
    table.push(["Port".to_owned(), device.connection.port.to_string()]);
    table.push(["Unit id".to_owned(), device.unit_id.to_string()]);
    table.push(["Timeout".to_owned(), timeout_cell(device)]);
    print!("{}", table.render());
}

pub fn saved(device: &Device, verb: &str) {
    println!(
        "{verb} device {:?} ({}, unit {})",
        device.name,
        device.connection.endpoint(),
        device.unit_id
    );
}

pub fn removed(device: &Device) {
    println!("Removed device {:?}", device.name);
}

/// What a read printed alongside its values.
pub struct Shown<'a> {
    pub connection: &'a TcpParams,
    pub unit_id: u8,
    pub request: &'a Request,
    pub round_trip: Duration,
    /// Number of the poll, when polling.
    pub sequence: Option<u64>,
}

impl Shown<'_> {
    /// Two lines naming the function and slave, then the request bytes, a
    /// summary of the result and the round trip.
    fn heading(&self, summary: &str) -> String {
        let mut who = format!(
            "{} · {} · unit {}",
            self.request.function(),
            self.connection.endpoint(),
            self.unit_id
        );
        if let Some(sequence) = self.sequence {
            who.push_str(&format!(" · poll #{sequence}"));
        }
        format!(
            "{who}\nrequest {} · {summary} · {:.1} ms\n",
            format_pdu(&self.request.pdu()),
            self.round_trip.as_secs_f64() * 1000.0
        )
    }
}

/// Prints the result of a single-bit read (coils or discrete inputs).
pub fn bits(shown: &Shown<'_>, values: &BitValues) {
    let on = values.count_on();
    let summary = format!("{on} on, {} off", values.len() - on);
    print!("{}{}", shown.heading(&summary), bit_grid(values));
}

/// Prints the result of a register read.
pub fn registers(shown: &Shown<'_>, values: &RegisterValues) {
    let summary = format!("{} registers", values.len());
    print!("{}{}", shown.heading(&summary), register_table(values));
}

/// Prints the acknowledgement of a coil write.
pub fn coil_written(shown: &Shown<'_>, write: &WriteSingleCoil) {
    let summary = format!(
        "coil {} set to {}",
        write.address(),
        if write.value() { "ON" } else { "OFF" }
    );
    print!("{}", shown.heading(&summary));
}

/// Prints the acknowledgement of a register write.
pub fn register_written(shown: &Shown<'_>, write: &WriteSingleRegister) {
    let summary = format!(
        "register {} set to {} (0x{:04X})",
        write.address(),
        write.value(),
        write.value()
    );
    print!("{}", shown.heading(&summary));
}

/// Prints the acknowledgement of a coil block write, with the states that were set.
pub fn coils_written(shown: &Shown<'_>, write: &WriteMultipleCoils) {
    let summary = format!(
        "{} coils set from {} to {}, {} on",
        write.quantity(),
        write.start(),
        write.end(),
        write.count_on()
    );
    let values = BitValues::new(write.start(), write.values().to_vec());
    print!("{}{}", shown.heading(&summary), bit_grid(&values));
}

/// Prints what a read/write read, headed by how much it wrote.
pub fn registers_exchanged(shown: &Shown<'_>, exchanged: &RegistersExchanged) {
    let written = exchanged.written().len() as u16;
    let summary = format!(
        "{written} registers set from {} to {}, {} registers read",
        exchanged.write_start(),
        exchanged.write_start() + (written - 1),
        exchanged.read().len()
    );
    print!(
        "{}{}",
        shown.heading(&summary),
        register_table(exchanged.read())
    );
}

/// Prints the acknowledgement of a block write, with the values that were set.
pub fn registers_written(shown: &Shown<'_>, write: &WriteMultipleRegisters) {
    let summary = format!(
        "{} registers set from {} to {}",
        write.quantity(),
        write.start(),
        write.end()
    );
    let values = RegisterValues::new(write.start(), write.values().to_vec());
    print!("{}{}", shown.heading(&summary), register_table(&values));
}

/// Renders registers one per line in every common interpretation.
pub fn register_table(values: &RegisterValues) -> String {
    let mut table = Table::new([
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Left,
    ])
    .with_header(["ADDRESS", "UNSIGNED", "SIGNED", "HEX", "BINARY"]);
    for (address, value) in values.iter() {
        table.push([
            address.to_string(),
            value.to_string(),
            (value as i16).to_string(),
            format!("0x{value:04X}"),
            binary(value),
        ]);
    }
    table.render()
}

/// `00000010 00101011`
fn binary(value: u16) -> String {
    format!("{:08b} {:08b}", value >> 8, value & 0xFF)
}

/// Renders bits as a grid like the GUI's: the column number above, and on the
/// left the address of each row's first column. Rows start at multiples of the
/// column count, so a cell's address is its row label plus its column. Cells
/// outside the read stay empty.
pub fn bit_grid(values: &BitValues) -> String {
    let mut align = vec![Align::Right];
    align.extend((0..BIT_COLUMNS).map(|_| Align::Center));
    let mut header = vec!["ADDRESS".to_owned()];
    header.extend((0..BIT_COLUMNS).map(|column| column.to_string()));
    // As wide as `OFF`, so a column of only `ON` is not narrower.
    let mut table = Table::new(align).with_min_width(3).with_header(header);

    let columns = u32::from(BIT_COLUMNS);
    let first = u32::from(values.start()) / columns * columns;
    let end = u32::from(values.start()) + values.len() as u32;
    for label in (first..end).step_by(BIT_COLUMNS as usize) {
        let mut row = vec![label.to_string()];
        row.extend((0..columns).map(|column| {
            match u16::try_from(label + column)
                .ok()
                .and_then(|address| values.get(address))
            {
                Some(true) => "ON",
                Some(false) => "OFF",
                None => "",
            }
            .to_owned()
        }));
        table.push(row);
    }
    table.render()
}

pub fn poll_error(connection: &TcpParams, unit_id: u8, sequence: u64, error: &modbust_core::Error) {
    eprintln!(
        "poll #{sequence} · {} · unit {unit_id} · error: {error}",
        connection.endpoint()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cells of every row of a rendered table, borders removed.
    fn cells(table: &str) -> Vec<Vec<String>> {
        table
            .lines()
            .filter(|line| line.starts_with('│'))
            .map(|line| {
                line.trim_matches('│')
                    .split('│')
                    .map(|cell| cell.trim().to_owned())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn grid_rows_are_labelled_with_the_address_of_their_first_column() {
        let values = BitValues::new(
            6,
            vec![
                true, false, true, true, false, false, false, false, true, true,
            ],
        );
        let rows = cells(&bit_grid(&values));
        assert_eq!(rows.len(), 3, "header and rows 0 and 10");
        assert_eq!(rows[0][0], "ADDRESS");
        assert_eq!(
            rows[0][1..],
            ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        );

        // Addresses 0-5 are before the read; 6-9 are its first four bits.
        assert_eq!(rows[1][0], "0");
        assert_eq!(
            rows[1][1..],
            ["", "", "", "", "", "", "ON", "OFF", "ON", "ON"]
        );
        // 10-15 are the rest; 16-19 are past the end.
        assert_eq!(rows[2][0], "10");
        assert_eq!(
            rows[2][1..],
            ["OFF", "OFF", "OFF", "OFF", "ON", "ON", "", "", "", ""]
        );
    }

    #[test]
    fn grid_does_not_overflow_the_address_space() {
        let values = BitValues::new(u16::MAX, vec![true]);
        let rows = cells(&bit_grid(&values));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][0], "65530");
        assert_eq!(rows[1][6], "ON");
    }

    #[test]
    fn register_table_shows_every_interpretation() {
        let values = RegisterValues::new(107, vec![0x022B, 0xFFFF, 0x8000]);
        let rows = cells(&register_table(&values));
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0], ["ADDRESS", "UNSIGNED", "SIGNED", "HEX", "BINARY"]);
        assert_eq!(
            rows[1],
            ["107", "555", "555", "0x022B", "00000010 00101011"]
        );
        assert_eq!(
            rows[2],
            ["108", "65535", "-1", "0xFFFF", "11111111 11111111"]
        );
        assert_eq!(
            rows[3],
            ["109", "32768", "-32768", "0x8000", "10000000 00000000"]
        );
    }

    #[test]
    fn screen_is_cleared_only_on_a_terminal() {
        assert_eq!(clear_sequence(true), "\x1b[2J\x1b[H");
        assert!(clear_sequence(false).is_empty());
    }
}
