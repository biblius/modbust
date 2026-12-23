//! Runs the `modbust` binary end to end against the simulator.

use std::path::{Path, PathBuf};
use std::process::{self, Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use modbust_sim::{SimConfig, Simulator};

/// A uniquely named directory under the system temp dir, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("modbust-cli-test-{}-{id}", process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn modbust(db: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_modbust"))
        .arg("--db")
        .arg(db)
        .args(args)
        .env_remove("RUST_LOG")
        .output()
        .expect("failed to run modbust")
}

/// Stdout of a command that must have succeeded.
fn stdout(output: &Output) -> String {
    assert!(
        output.status.success(),
        "command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).expect("stdout should be text")
}

/// The cells of every table row in `text`, borders and padding removed. The
/// header is the first row of a table that has one.
fn rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|line| line.starts_with('│'))
        .map(|line| {
            line.trim_matches('│')
                .split('│')
                .map(|cell| cell.trim().to_owned())
                .collect()
        })
        .collect()
}

/// What the bit grid in `rows` shows for `address`: `ON`, `OFF` or empty.
fn bit_at(rows: &[Vec<String>], address: usize) -> &str {
    let label = (address / 10 * 10).to_string();
    let row = rows
        .iter()
        .skip(1)
        .find(|row| row[0] == label)
        .unwrap_or_else(|| panic!("no row {label} for address {address}"));
    &row[1 + address % 10]
}

fn on_off(on: bool) -> &'static str {
    if on { "ON" } else { "OFF" }
}

#[test]
fn device_lifecycle() {
    let dir = TempDir::new();
    let db = dir.path().join("devices.db");

    let added = stdout(&modbust(
        &db,
        &[
            "device",
            "add",
            "PLC-1",
            "--host",
            "10.1.2.3",
            "--port",
            "1502",
            "--unit",
            "9",
            "--timeout-ms",
            "250",
        ],
    ));
    assert!(added.contains("PLC-1"), "{added}");

    let duplicate = modbust(&db, &["device", "add", "plc-1", "--host", "10.1.2.4"]);
    assert!(!duplicate.status.success());

    let listed = rows(&stdout(&modbust(&db, &["device", "list"])));
    assert_eq!(listed[0], ["NAME", "ENDPOINT", "UNIT", "TIMEOUT"]);
    assert_eq!(listed[1], ["PLC-1", "10.1.2.3:1502", "9", "250 ms"]);

    assert!(
        modbust(
            &db,
            &["device", "edit", "plc-1", "--rename", "PLC-A", "-u", "4"]
        )
        .status
        .success()
    );
    let shown = rows(&stdout(&modbust(&db, &["device", "show", "plc-a"])));
    assert_eq!(
        shown,
        [
            ["Name", "PLC-A"],
            ["Host", "10.1.2.3"],
            ["Port", "1502"],
            ["Unit id", "4"],
            ["Timeout", "250 ms"],
        ]
    );
    assert_eq!(rows(&stdout(&modbust(&db, &["device", "list"]))).len(), 2);

    assert!(
        modbust(&db, &["device", "remove", "PLC-A"])
            .status
            .success()
    );
    let listed = stdout(&modbust(&db, &["device", "list"]));
    assert!(
        rows(&listed).is_empty(),
        "no table without devices: {listed}"
    );

    assert!(!modbust(&db, &["device", "show", "PLC-A"]).status.success());
}

#[test]
fn reads_coils_from_ad_hoc_host() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start("127.0.0.1:0", SimConfig::default()).unwrap();
    let port = simulator.local_addr().port().to_string();

    let output = stdout(&modbust(
        &db,
        &[
            "read-coils",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-a",
            "3",
            "-n",
            "5",
        ],
    ));

    assert!(output.contains("0x01 Read Coils (00001–09999)"), "{output}");
    assert!(output.contains("unit 255"), "{output}");
    assert!(output.contains("request 01 00 03 00 05"), "{output}");

    let grid = rows(&output);
    assert_eq!(grid[0][0], "ADDRESS");
    assert_eq!(
        grid[0][1..],
        ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
    );
    let expected = &simulator.coils()[3..8];
    for (offset, &coil) in expected.iter().enumerate() {
        assert_eq!(
            bit_at(&grid, 3 + offset),
            on_off(coil),
            "address {}",
            3 + offset
        );
    }
    for outside in [0, 2, 8, 9] {
        assert_eq!(bit_at(&grid, outside), "", "address {outside} was not read");
    }
    assert!(!db.exists(), "ad-hoc reads must not create the database");
}

#[test]
fn reads_discrete_inputs_from_ad_hoc_host() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    // Inputs and coils differ, so reading the wrong table would be caught.
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            coils: vec![false; 64],
            discrete_inputs: modbust_sim::default_input_pattern(64),
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    for command in ["read-discrete-inputs", "fc02"] {
        let output = stdout(&modbust(
            &db,
            &[
                command,
                "--host",
                "127.0.0.1",
                "-p",
                &port,
                "-a",
                "3",
                "-n",
                "9",
            ],
        ));

        assert!(
            output.contains("0x02 Read Discrete Inputs (10001–19999)"),
            "{output}"
        );
        assert!(output.contains("request 02 00 03 00 09"), "{output}");
        let grid = rows(&output);
        let expected = &simulator.discrete_inputs()[3..12];
        for (offset, &input) in expected.iter().enumerate() {
            assert_eq!(
                bit_at(&grid, 3 + offset),
                on_off(input),
                "address {}",
                3 + offset
            );
        }
        assert_eq!(bit_at(&grid, 12), "");
    }
    assert!(!db.exists(), "ad-hoc reads must not create the database");
}

#[test]
fn reads_holding_registers_from_ad_hoc_host() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: vec![0x022B, 0x0000, 0x0064, 0xFFFE, 0x8001],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    for command in ["read-holding-registers", "fc03"] {
        let output = stdout(&modbust(
            &db,
            &[
                command,
                "--host",
                "127.0.0.1",
                "-p",
                &port,
                "-a",
                "1",
                "-n",
                "4",
            ],
        ));

        assert!(
            output.contains("0x03 Read Holding Registers (40001–49999)"),
            "{output}"
        );
        assert!(output.contains("request 03 00 01 00 04"), "{output}");
        let table = rows(&output);
        assert_eq!(table[0], ["ADDRESS", "UNSIGNED", "SIGNED", "HEX", "BINARY"]);
        assert_eq!(table.len(), 5, "header and four registers");
        assert_eq!(table[1], ["1", "0", "0", "0x0000", "00000000 00000000"]);
        assert_eq!(table[2], ["2", "100", "100", "0x0064", "00000000 01100100"]);
        assert_eq!(
            table[3],
            ["3", "65534", "-2", "0xFFFE", "11111111 11111110"]
        );
        assert_eq!(
            table[4],
            ["4", "32769", "-32767", "0x8001", "10000000 00000001"]
        );
    }
    assert!(!db.exists(), "ad-hoc reads must not create the database");
}

#[test]
fn reads_input_registers_from_ad_hoc_host() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    // Holding and input registers differ, so reading the wrong table would be caught.
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: vec![0x1111; 8],
            input_registers: vec![0x022B, 0x0000, 0x0064, 0xFFFE, 0x8001],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    for command in ["read-input-registers", "fc04"] {
        let output = stdout(&modbust(
            &db,
            &[
                command,
                "--host",
                "127.0.0.1",
                "-p",
                &port,
                "-a",
                "1",
                "-n",
                "4",
            ],
        ));

        assert!(
            output.contains("0x04 Read Input Registers (30001–39999)"),
            "{output}"
        );
        assert!(output.contains("request 04 00 01 00 04"), "{output}");
        let table = rows(&output);
        assert_eq!(table[0], ["ADDRESS", "UNSIGNED", "SIGNED", "HEX", "BINARY"]);
        assert_eq!(table.len(), 5, "header and four registers");
        assert_eq!(table[1], ["1", "0", "0", "0x0000", "00000000 00000000"]);
        assert_eq!(table[2], ["2", "100", "100", "0x0064", "00000000 01100100"]);
        assert_eq!(
            table[3],
            ["3", "65534", "-2", "0xFFFE", "11111111 11111110"]
        );
        assert_eq!(
            table[4],
            ["4", "32769", "-32767", "0x8001", "10000000 00000001"]
        );
    }
    assert!(!db.exists(), "ad-hoc reads must not create the database");
}

#[test]
fn input_register_errors_fail_the_command() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            input_registers: vec![0; 8],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    let out_of_range = modbust(
        &db,
        &[
            "fc04",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-a",
            "4",
            "-n",
            "8",
        ],
    );
    assert!(!out_of_range.status.success());

    let too_many = modbust(
        &db,
        &["fc04", "--host", "127.0.0.1", "-p", &port, "-n", "126"],
    );
    assert!(!too_many.status.success());
}

#[test]
fn register_errors_fail_the_command() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: vec![0; 8],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    let out_of_range = modbust(
        &db,
        &[
            "fc03",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-a",
            "4",
            "-n",
            "8",
        ],
    );
    assert!(!out_of_range.status.success());

    // 126 registers does not fit a response PDU; rejected before anything is sent.
    let too_many = modbust(
        &db,
        &["fc03", "--host", "127.0.0.1", "-p", &port, "-n", "126"],
    );
    assert!(!too_many.status.success());
}

#[test]
fn discrete_input_errors_fail_the_command() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            discrete_inputs: vec![true; 8],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    let out_of_range = modbust(
        &db,
        &[
            "fc02",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-a",
            "4",
            "-n",
            "8",
        ],
    );
    assert!(!out_of_range.status.success());

    // Too many bits is rejected before anything is sent.
    let too_many = modbust(
        &db,
        &["fc02", "--host", "127.0.0.1", "-p", &port, "-n", "2001"],
    );
    assert!(!too_many.status.success());
}

#[test]
fn reads_coils_from_saved_device_with_override() {
    let dir = TempDir::new();
    let db = dir.path().join("devices.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            unit_id: Some(7),
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    stdout(&modbust(
        &db,
        &[
            "device",
            "add",
            "sim",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-u",
            "1",
            "--timeout-ms",
            "200",
        ],
    ));

    // Saved unit 1 is ignored by the simulator.
    let wrong_unit = modbust(&db, &["fc01", "-d", "sim", "-n", "4"]);
    assert!(!wrong_unit.status.success());

    let output = stdout(&modbust(&db, &["fc01", "-d", "sim", "-u", "7", "-n", "4"]));
    assert!(output.contains("unit 7"), "{output}");
    let grid = rows(&output);
    for address in 0..4 {
        assert_ne!(bit_at(&grid, address), "", "address {address}");
    }
    assert_eq!(bit_at(&grid, 4), "");
}

#[test]
fn polls_a_fixed_number_of_times() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start("127.0.0.1:0", SimConfig::default()).unwrap();
    let port = simulator.local_addr().port().to_string();

    let output = modbust(
        &db,
        &[
            "read-coils",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-n",
            "2",
            "--poll-ms",
            "10",
            "--times",
            "3",
        ],
    );
    let stdout = stdout(&output);

    // Piped output is never cleared, so every poll is still there, in order.
    let polls: Vec<_> = stdout
        .lines()
        .filter_map(|line| line.split("poll #").nth(1))
        .collect();
    assert_eq!(polls, ["1", "2", "3"]);
    assert!(!stdout.contains('\x1b'), "no escape codes when piped");
    assert_eq!(rows(&stdout).len(), 3 * 2, "a header and a row per poll");
}

#[test]
fn writes_a_coil_and_reads_it_back() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            coils: vec![false; 64],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    for (command, state, on) in [("write-single-coil", "on", true), ("fc05", "off", false)] {
        let output = stdout(&modbust(
            &db,
            &[
                command,
                "--host",
                "127.0.0.1",
                "-p",
                &port,
                "-a",
                "12",
                state,
            ],
        ));

        assert!(
            output.contains("0x05 Write Single Coil (00001–09999)"),
            "{output}"
        );
        assert!(output.contains("unit 255"), "{output}");
        let request = if on {
            "05 00 0C FF 00"
        } else {
            "05 00 0C 00 00"
        };
        assert!(output.contains(&format!("request {request}")), "{output}");
        assert!(
            output.contains(&format!("coil 12 set to {}", on_off(on))),
            "{output}"
        );
        assert_eq!(simulator.coils()[12], on);
    }

    // Written through the CLI, read through the CLI.
    simulator.set_coil(12, false);
    stdout(&modbust(
        &db,
        &["fc05", "--host", "127.0.0.1", "-p", &port, "-a", "12", "1"],
    ));
    let read = stdout(&modbust(
        &db,
        &[
            "fc01",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-a",
            "10",
            "-n",
            "5",
        ],
    ));
    let grid = rows(&read);
    assert_eq!(bit_at(&grid, 12), "ON");
    assert_eq!(bit_at(&grid, 11), "OFF");
    assert_eq!(bit_at(&grid, 13), "OFF");
    assert!(!db.exists(), "ad-hoc writes must not create the database");
}

#[test]
fn writes_to_a_saved_device_with_its_unit() {
    let dir = TempDir::new();
    let db = dir.path().join("devices.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            coils: vec![false; 16],
            unit_id: Some(9),
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();
    stdout(&modbust(
        &db,
        &[
            "device",
            "add",
            "plc",
            "--host",
            "127.0.0.1",
            "-p",
            &port,
            "-u",
            "9",
            "--timeout-ms",
            "300",
        ],
    ));

    let output = stdout(&modbust(&db, &["fc05", "-d", "plc", "-a", "4", "on"]));

    assert!(output.contains("unit 9"), "{output}");
    assert!(simulator.coils()[4]);
}

#[test]
fn a_rejected_write_fails_and_changes_nothing() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            coils: vec![false; 8],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    let output = modbust(
        &db,
        &["fc05", "--host", "127.0.0.1", "-p", &port, "-a", "8", "on"],
    );

    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "nothing is printed as a success");
    assert_eq!(simulator.coils(), vec![false; 8]);
}

#[test]
fn writes_a_register_and_reads_it_back() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: vec![0; 64],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    for (command, value, expected) in [
        ("write-single-register", "0xBEEF", 0xBEEF_u16),
        ("fc06", "43", 43),
    ] {
        let output = stdout(&modbust(
            &db,
            &[
                command,
                "--host",
                "127.0.0.1",
                "-p",
                &port,
                "-a",
                "12",
                value,
            ],
        ));

        assert!(
            output.contains("0x06 Write Single Register (40001–49999)"),
            "{output}"
        );
        assert!(output.contains("unit 255"), "{output}");
        assert!(output.contains("request 06 00 0C"), "{output}");
        assert!(
            output.contains(&format!("register 12 set to {expected} (0x{expected:04X})")),
            "{output}"
        );
        assert_eq!(simulator.holding_registers()[12], expected);
    }
    assert!(!db.exists(), "ad-hoc writes must not create the database");
}

#[test]
fn writes_a_block_of_registers_and_reads_it_back() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: vec![0; 64],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();
    let target = ["--host", "127.0.0.1", "-p", &port];

    let mut args = vec!["write-multiple-registers"];
    args.extend(target);
    args.extend(["-a", "10", "1", "0xBEEF", "300"]);
    let output = stdout(&modbust(&db, &args));

    assert!(
        output.contains("0x10 Write Multiple Registers (40001–49999)"),
        "{output}"
    );
    assert!(output.contains("unit 255"), "{output}");
    assert!(
        output.contains("request 10 00 0A 00 03 06 00 01 BE EF 01 2C"),
        "{output}"
    );
    assert!(output.contains("3 registers set from 10 to 12"), "{output}");
    assert!(output.contains("0xBEEF"), "{output}");
    assert_eq!(
        &simulator.holding_registers()[9..14],
        [0, 1, 0xBEEF, 300, 0]
    );

    // The numeric alias, and what was written reads back.
    let mut args = vec!["fc16"];
    args.extend(target);
    args.extend(["-a", "0", "9", "8"]);
    stdout(&modbust(&db, &args));
    assert_eq!(&simulator.holding_registers()[..3], [9, 8, 0]);
    assert!(!db.exists(), "ad-hoc writes must not create the database");
}

#[test]
fn a_block_write_that_does_not_fit_fails_without_writing() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: vec![5; 16],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    // Too many values for one request: nothing is sent.
    let many: Vec<String> = (0..124).map(|n| n.to_string()).collect();
    let mut args = vec!["fc16", "--host", "127.0.0.1", "-p", &port, "-a", "0"];
    args.extend(many.iter().map(String::as_str));
    assert!(!modbust(&db, &args).status.success());

    // Past the end of the slave's table: the slave refuses the whole block.
    let args = [
        "fc16",
        "--host",
        "127.0.0.1",
        "-p",
        &port,
        "-a",
        "15",
        "1",
        "2",
    ];
    assert!(!modbust(&db, &args).status.success());

    assert_eq!(simulator.holding_registers(), vec![5; 16]);
}

#[test]
fn writes_a_block_of_coils_and_reads_it_back() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            coils: vec![false; 64],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();
    let target = ["--host", "127.0.0.1", "-p", &port];

    let mut args = vec!["write-multiple-coils"];
    args.extend(target);
    args.extend(["-a", "10", "on", "off", "1", "true", "0"]);
    let output = stdout(&modbust(&db, &args));

    assert!(
        output.contains("0x0F Write Multiple Coils (00001–09999)"),
        "{output}"
    );
    assert!(output.contains("unit 255"), "{output}");
    assert!(output.contains("request 0F 00 0A 00 05 01 0D"), "{output}");
    assert!(
        output.contains("5 coils set from 10 to 14, 3 on"),
        "{output}"
    );
    let on: Vec<usize> = (0..64).filter(|&i| simulator.coils()[i]).collect();
    assert_eq!(on, [10, 12, 13]);

    // The numeric alias.
    let mut args = vec!["fc15"];
    args.extend(target);
    args.extend(["-a", "0", "1", "1"]);
    stdout(&modbust(&db, &args));
    assert_eq!(&simulator.coils()[..3], [true, true, false]);
    assert!(!db.exists(), "ad-hoc writes must not create the database");
}

#[test]
fn a_coil_block_write_that_does_not_fit_fails_without_writing() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            coils: vec![false; 16],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();

    // Too many states for one request: nothing is sent.
    let many = vec!["on"; 1969];
    let mut args = vec!["fc15", "--host", "127.0.0.1", "-p", &port, "-a", "0"];
    args.extend(many);
    assert!(!modbust(&db, &args).status.success());

    // Past the end of the slave's table: the slave refuses the whole block.
    let args = [
        "fc15",
        "--host",
        "127.0.0.1",
        "-p",
        &port,
        "-a",
        "15",
        "on",
        "on",
    ];
    assert!(!modbust(&db, &args).status.success());

    assert_eq!(simulator.coils(), vec![false; 16]);
}

#[test]
fn writes_registers_and_reads_back_in_one_request() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: (100..164).collect(),
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();
    let target = ["--host", "127.0.0.1", "-p", &port];

    let mut args = vec!["read-write-multiple-registers"];
    args.extend(target);
    args.extend(["-a", "10", "-n", "4", "-w", "11", "0xBEEF", "300"]);
    let output = stdout(&modbust(&db, &args));

    assert!(
        output.contains("0x17 Read/Write Multiple Registers (40001–49999)"),
        "{output}"
    );
    assert!(output.contains("unit 255"), "{output}");
    assert!(
        output.contains("request 17 00 0A 00 04 00 0B 00 02 04 BE EF 01 2C"),
        "{output}"
    );
    assert!(
        output.contains("2 registers set from 11 to 12, 4 registers read"),
        "{output}"
    );
    // What was read comes after the write, so it shows the new values.
    assert!(output.contains("0xBEEF"), "{output}");
    assert!(output.contains("110"), "{output}");
    assert!(output.contains("113"), "{output}");
    assert_eq!(
        &simulator.holding_registers()[10..14],
        [110, 0xBEEF, 300, 113]
    );

    // The numeric alias.
    let mut args = vec!["fc23"];
    args.extend(target);
    args.extend(["-w", "0", "5"]);
    stdout(&modbust(&db, &args));
    assert_eq!(simulator.holding_registers()[0], 5);
    assert!(!db.exists(), "ad-hoc writes must not create the database");
}

#[test]
fn a_read_write_that_does_not_fit_fails_without_writing() {
    let dir = TempDir::new();
    let db = dir.path().join("unused.db");
    let simulator = Simulator::start(
        "127.0.0.1:0",
        SimConfig {
            holding_registers: vec![5; 16],
            ..SimConfig::default()
        },
    )
    .unwrap();
    let port = simulator.local_addr().port().to_string();
    let target = ["--host", "127.0.0.1", "-p", &port];

    // Too much to read or to write for one request: nothing is sent.
    let mut args = vec!["fc17"];
    args.extend(target);
    args.extend(["-n", "126", "-w", "0", "1"]);
    assert!(!modbust(&db, &args).status.success());
    let many: Vec<String> = (0..122).map(|n| n.to_string()).collect();
    let mut args = vec!["fc17"];
    args.extend(target);
    args.extend(["-w", "0"]);
    args.extend(many.iter().map(String::as_str));
    assert!(!modbust(&db, &args).status.success());

    // The read runs past the slave's table: the write is not applied either.
    let mut args = vec!["fc17"];
    args.extend(target);
    args.extend(["-a", "15", "-n", "2", "-w", "0", "1"]);
    assert!(!modbust(&db, &args).status.success());

    assert_eq!(simulator.holding_registers(), vec![5; 16]);
}
