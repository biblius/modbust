//! Command line definition.

use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "modbust",
    version,
    about = "MODBUS/TCP master for testing slaves",
    after_help = "License: LGPL-2.1-or-later. modbust is linked with libmodbus \
                  (https://libmodbus.org), which is covered by the same license."
)]
pub struct Cli {
    /// SQLite database holding saved devices [default: platform data directory]
    #[arg(long, global = true)]
    pub db: Option<PathBuf>,

    /// Increase log verbosity (-v, -vv)
    #[arg(short, long, global = true, action = ArgAction::Count)]
    pub verbose: u8,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Manage saved devices
    #[command(subcommand)]
    Device(DeviceCommand),

    // Each function is also its code: `1`, `01`, `0x01` and `0x1` are
    // `read-coils`. Help shows the bare number and the two-digit code. From
    // 10 up the bare number is decimal (`16`) and the two-digit code is hex
    // (`10`).
    /// Read coils (function 0x01, addresses 00001–09999)
    #[command(
        name = "read-coils",
        visible_aliases = ["fc01", "1", "01"],
        aliases = ["0x01", "0x1"]
    )]
    ReadCoils(ReadArgs),

    /// Read discrete inputs (function 0x02, addresses 10001–19999)
    #[command(
        name = "read-discrete-inputs",
        visible_aliases = ["fc02", "2", "02"],
        aliases = ["0x02", "0x2"]
    )]
    ReadDiscreteInputs(ReadArgs),

    /// Read holding registers (function 0x03, addresses 40001–49999)
    #[command(
        name = "read-holding-registers",
        visible_aliases = ["fc03", "3", "03"],
        aliases = ["0x03", "0x3"]
    )]
    ReadHoldingRegisters(ReadArgs),

    /// Read input registers (function 0x04, addresses 30001–39999)
    #[command(
        name = "read-input-registers",
        visible_aliases = ["fc04", "4", "04"],
        aliases = ["0x04", "0x4"]
    )]
    ReadInputRegisters(ReadArgs),

    /// Write a single coil (function 0x05, addresses 00001–09999)
    #[command(
        name = "write-single-coil",
        visible_aliases = ["fc05", "5", "05"],
        aliases = ["0x05", "0x5"]
    )]
    WriteSingleCoil(WriteCoilArgs),

    /// Write a single holding register (function 0x06, addresses 40001–49999)
    #[command(
        name = "write-single-register",
        visible_aliases = ["fc06", "6", "06"],
        aliases = ["0x06", "0x6"]
    )]
    WriteSingleRegister(WriteRegisterArgs),

    /// Write consecutive coils (function 0x0f, addresses 00001–09999)
    #[command(
        name = "write-multiple-coils",
        visible_aliases = ["fc0f", "15", "0f"],
        aliases = ["fc15", "0x0f", "0x0F", "0xf", "0xF"]
    )]
    WriteMultipleCoils(WriteCoilsArgs),

    /// Write consecutive holding registers (function 0x10, addresses 40001–49999)
    #[command(
        name = "write-multiple-registers",
        visible_aliases = ["fc10", "16", "10"],
        aliases = ["fc16", "0x10"]
    )]
    WriteMultipleRegisters(WriteRegistersArgs),

    /// Write consecutive holding registers, then read some back in the same
    /// request (function 0x17, addresses 40001–49999)
    #[command(
        name = "read-write-multiple-registers",
        visible_aliases = ["fc17", "23", "17"],
        aliases = ["fc23", "0x17"]
    )]
    ReadWriteMultipleRegisters(ReadWriteRegistersArgs),
}

#[derive(Debug, Subcommand)]
pub enum DeviceCommand {
    /// List saved devices
    #[command(visible_alias = "ls")]
    List,

    /// Show a saved device
    Show {
        /// Device name (case-insensitive)
        name: String,
    },

    /// Save a new device
    Add {
        /// Unique device name
        name: String,

        /// Host name or IP address
        #[arg(long)]
        host: String,

        #[arg(short, long, default_value_t = modbust_core::transport::tcp::DEFAULT_PORT)]
        port: u16,

        /// Unit identifier (0xFF for a TCP server addressed by IP)
        #[arg(short, long, default_value_t = modbust_core::device::DEFAULT_UNIT_ID)]
        unit: u8,

        /// Response timeout in milliseconds
        #[arg(long, default_value_t = 1000)]
        timeout_ms: u64,
    },

    /// Change a saved device
    Edit {
        /// Current device name (case-insensitive)
        name: String,

        /// New device name
        #[arg(long)]
        rename: Option<String>,

        #[command(flatten)]
        connection: ConnectionOverrides,
    },

    /// Delete a saved device
    #[command(visible_alias = "rm")]
    Remove {
        /// Device name (case-insensitive)
        name: String,
    },
}

/// Connection fields that can be set on top of a saved device.
#[derive(Debug, Default, Args)]
pub struct ConnectionOverrides {
    /// Host name or IP address
    #[arg(long)]
    pub host: Option<String>,

    #[arg(short, long)]
    pub port: Option<u16>,

    /// Unit identifier (0xFF for a TCP server addressed by IP)
    #[arg(short, long)]
    pub unit: Option<u8>,

    /// Response timeout in milliseconds
    #[arg(long)]
    pub timeout_ms: Option<u64>,
}

impl ConnectionOverrides {
    pub fn is_empty(&self) -> bool {
        self.host.is_none()
            && self.port.is_none()
            && self.unit.is_none()
            && self.timeout_ms.is_none()
    }
}

/// Which slave to talk to: a saved device, an ad-hoc host, or a device with overrides.
#[derive(Debug, Args)]
pub struct TargetArgs {
    /// Saved device to query; the connection options below override its settings
    #[arg(short, long, required_unless_present = "host")]
    pub device: Option<String>,

    #[command(flatten)]
    pub connection: ConnectionOverrides,
}

/// Arguments shared by all read functions.
#[derive(Debug, Args)]
pub struct ReadArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    /// First address (0-based protocol address)
    #[arg(short, long, default_value_t = 0)]
    pub address: u16,

    /// Number of items to read (1-2000 coils or inputs, 1-125 registers)
    #[arg(short = 'n', long, default_value_t = 1)]
    pub count: u16,

    /// Repeat the request every N milliseconds until interrupted
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub poll_ms: Option<u64>,

    /// Stop polling after this many requests
    #[arg(long, requires = "poll_ms", value_parser = clap::value_parser!(u64).range(1..))]
    pub times: Option<u64>,
}

/// Arguments of the single coil write.
#[derive(Debug, Args)]
pub struct WriteCoilArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    /// Coil address (0-based protocol address)
    #[arg(short, long)]
    pub address: u16,

    /// New state of the coil: on or off (also 1/0 or true/false)
    #[arg(value_name = "STATE", action = ArgAction::Set, value_parser = parse_coil_state)]
    pub state: bool,
}

fn parse_coil_state(raw: &str) -> Result<bool, String> {
    match raw.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => Ok(true),
        "off" | "0" | "false" => Ok(false),
        _ => Err("expected on or off".to_owned()),
    }
}

/// Arguments of the block coil write.
#[derive(Debug, Args)]
pub struct WriteCoilsArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    /// Address of the first coil (0-based protocol address)
    #[arg(short, long)]
    pub address: u16,

    /// States to set, one per coil from the first on (1 to 1968): on or off
    /// (also 1/0 or true/false)
    #[arg(
        value_name = "STATE",
        num_args = 1..,
        required = true,
        action = ArgAction::Append,
        value_parser = parse_coil_state
    )]
    pub states: Vec<bool>,
}

/// Arguments of the combined register write and read.
#[derive(Debug, Args)]
pub struct ReadWriteRegistersArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    /// First register to read (0-based protocol address)
    #[arg(short, long, default_value_t = 0)]
    pub address: u16,

    /// Number of registers to read, after the write (1-125)
    #[arg(short = 'n', long, default_value_t = 1)]
    pub count: u16,

    /// First register to write (0-based protocol address)
    #[arg(short = 'w', long)]
    pub write_address: u16,

    /// Values to store, one per register from the first on (1 to 121). Each is
    /// 0 to 65535, decimal or hexadecimal (0x…)
    #[arg(
        value_name = "VALUE",
        num_args = 1..,
        required = true,
        value_parser = parse_register_value
    )]
    pub values: Vec<u16>,
}

/// Arguments of the single register write.
#[derive(Debug, Args)]
pub struct WriteRegisterArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    /// Register address (0-based protocol address)
    #[arg(short, long)]
    pub address: u16,

    /// Value to store: 0 to 65535, decimal or hexadecimal (0x…)
    #[arg(value_name = "VALUE", value_parser = parse_register_value)]
    pub value: u16,
}

/// Arguments of the block register write.
#[derive(Debug, Args)]
pub struct WriteRegistersArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    /// Address of the first register (0-based protocol address)
    #[arg(short, long)]
    pub address: u16,

    /// Values to store, one per register from the first on (1 to 123). Each is
    /// 0 to 65535, decimal or hexadecimal (0x…)
    #[arg(
        value_name = "VALUE",
        num_args = 1..,
        required = true,
        value_parser = parse_register_value
    )]
    pub values: Vec<u16>,
}

fn parse_register_value(raw: &str) -> Result<u16, String> {
    let trimmed = raw.trim();
    let parsed = match trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => trimmed.parse::<u16>(),
    };
    parsed.map_err(|_| "expected 0 to 65535, decimal or 0x hexadecimal".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn read_coils_requires_a_target() {
        assert!(Cli::try_parse_from(["modbust", "read-coils", "-n", "4"]).is_err());
        assert!(Cli::try_parse_from(["modbust", "fc01", "--host", "10.0.0.1"]).is_ok());
        assert!(Cli::try_parse_from(["modbust", "read-coils", "-d", "plc", "-u", "3"]).is_ok());
    }

    #[test]
    fn read_discrete_inputs_requires_a_target() {
        assert!(Cli::try_parse_from(["modbust", "read-discrete-inputs", "-n", "4"]).is_err());
        assert!(Cli::try_parse_from(["modbust", "fc02", "--host", "10.0.0.1"]).is_ok());
        assert!(
            Cli::try_parse_from(["modbust", "read-discrete-inputs", "-d", "plc", "-u", "3"])
                .is_ok()
        );
    }

    #[test]
    fn read_functions_parse_to_their_own_command() {
        let coils = Cli::try_parse_from(["modbust", "fc01", "--host", "h"]).unwrap();
        assert!(matches!(coils.command, Command::ReadCoils(_)));
        let inputs = Cli::try_parse_from(["modbust", "fc02", "--host", "h"]).unwrap();
        assert!(matches!(inputs.command, Command::ReadDiscreteInputs(_)));
    }

    #[test]
    fn read_holding_registers_requires_a_target() {
        assert!(Cli::try_parse_from(["modbust", "read-holding-registers", "-n", "4"]).is_err());
        assert!(Cli::try_parse_from(["modbust", "fc03", "--host", "10.0.0.1"]).is_ok());
        let parsed = Cli::try_parse_from(["modbust", "fc03", "-d", "plc"]).unwrap();
        assert!(matches!(parsed.command, Command::ReadHoldingRegisters(_)));
    }

    #[test]
    fn read_input_registers_requires_a_target() {
        assert!(Cli::try_parse_from(["modbust", "read-input-registers", "-n", "4"]).is_err());
        assert!(Cli::try_parse_from(["modbust", "fc04", "--host", "10.0.0.1"]).is_ok());
        let parsed = Cli::try_parse_from(["modbust", "fc04", "-d", "plc"]).unwrap();
        assert!(matches!(parsed.command, Command::ReadInputRegisters(_)));
    }

    #[test]
    fn write_single_coil_needs_a_target_an_address_and_a_state() {
        let parse = |args: &[&str]| {
            let mut argv = vec!["modbust"];
            argv.extend_from_slice(args);
            Cli::try_parse_from(argv)
        };
        assert!(parse(&["fc05", "-a", "3", "on"]).is_err(), "no target");
        assert!(parse(&["fc05", "--host", "h", "on"]).is_err(), "no address");
        assert!(
            parse(&["fc05", "--host", "h", "-a", "3"]).is_err(),
            "no state"
        );
        assert!(parse(&["fc05", "--host", "h", "-a", "3", "maybe"]).is_err());
        assert!(parse(&["fc05", "--host", "h", "-a", "70000", "on"]).is_err());
        assert!(parse(&["write-single-coil", "-d", "plc", "-a", "3", "on"]).is_ok());
    }

    #[test]
    fn register_values_are_decimal_or_hex_within_16_bits() {
        let value = |raw: &str| match Cli::try_parse_from([
            "modbust", "fc06", "--host", "h", "-a", "0", raw,
        ]) {
            Ok(parsed) => match parsed.command {
                Command::WriteSingleRegister(args) => Ok(args.value),
                other => panic!("unexpected command {other:?}"),
            },
            Err(_) => Err(()),
        };
        assert_eq!(value("0"), Ok(0));
        assert_eq!(value("43"), Ok(43));
        assert_eq!(value("65535"), Ok(65535));
        assert_eq!(value("0xBEEF"), Ok(0xBEEF));
        assert_eq!(value("0x2b"), Ok(0x2B));
        assert_eq!(value("65536"), Err(()));
        assert_eq!(value("0x10000"), Err(()));
        assert_eq!(value("-1"), Err(()));
        assert_eq!(value("on"), Err(()));
    }

    #[test]
    fn a_block_write_takes_one_value_per_register() {
        let values = |extra: &[&str]| {
            let mut argv = vec!["modbust", "fc16", "--host", "h", "-a", "4"];
            argv.extend(extra);
            match Cli::try_parse_from(argv) {
                Ok(parsed) => match parsed.command {
                    Command::WriteMultipleRegisters(args) => Ok((args.address, args.values)),
                    other => panic!("unexpected command {other:?}"),
                },
                Err(_) => Err(()),
            }
        };
        assert_eq!(values(&["7"]), Ok((4, vec![7])));
        assert_eq!(
            values(&["1", "0xFF", "65535"]),
            Ok((4, vec![1, 255, 65535]))
        );
        assert_eq!(values(&[]), Err(()));
        assert_eq!(values(&["1", "65536"]), Err(()));
        assert_eq!(values(&["1", "on"]), Err(()));
    }

    #[test]
    fn a_coil_block_write_takes_one_state_per_coil() {
        let states = |extra: &[&str]| {
            let mut argv = vec!["modbust", "fc15", "--host", "h", "-a", "4"];
            argv.extend(extra);
            match Cli::try_parse_from(argv) {
                Ok(parsed) => match parsed.command {
                    Command::WriteMultipleCoils(args) => Ok((args.address, args.states)),
                    other => panic!("unexpected command {other:?}"),
                },
                Err(_) => Err(()),
            }
        };
        assert_eq!(states(&["on"]), Ok((4, vec![true])));
        assert_eq!(
            states(&["1", "off", "true", "0"]),
            Ok((4, vec![true, false, true, false]))
        );
        assert_eq!(states(&[]), Err(()));
        assert_eq!(states(&["on", "maybe"]), Err(()));
        assert_eq!(states(&["on", "2"]), Err(()));
    }

    #[test]
    fn a_read_write_needs_where_to_write_and_what() {
        let parse = |extra: &[&str]| {
            let mut argv = vec!["modbust", "fc17", "--host", "h"];
            argv.extend(extra);
            match Cli::try_parse_from(argv) {
                Ok(parsed) => match parsed.command {
                    Command::ReadWriteMultipleRegisters(args) => {
                        Ok((args.address, args.count, args.write_address, args.values))
                    }
                    other => panic!("unexpected command {other:?}"),
                },
                Err(_) => Err(()),
            }
        };
        assert_eq!(
            parse(&["-a", "2", "-n", "4", "-w", "9", "1", "0xFF"]),
            Ok((2, 4, 9, vec![1, 255]))
        );
        // Reading from the start of the table, one register, is the default.
        assert_eq!(parse(&["-w", "9", "7"]), Ok((0, 1, 9, vec![7])));
        assert_eq!(parse(&["7"]), Err(()), "no write address");
        assert_eq!(parse(&["-w", "9"]), Err(()), "no values");
        assert_eq!(parse(&["-w", "9", "65536"]), Err(()));
    }

    #[test]
    fn coil_states_have_several_spellings() {
        let state = |raw: &str| match Cli::try_parse_from([
            "modbust", "fc05", "--host", "h", "-a", "0", raw,
        ])
        .unwrap()
        .command
        {
            Command::WriteSingleCoil(args) => args.state,
            other => panic!("unexpected command {other:?}"),
        };
        for on in ["on", "ON", "1", "true", "True"] {
            assert!(state(on), "{on}");
        }
        for off in ["off", "Off", "0", "false"] {
            assert!(!state(off), "{off}");
        }
    }

    /// Every way a function code can be written: `5`, `05`, `0x05`, `0x5`.
    fn code_spellings(code: u8) -> Vec<String> {
        let mut spellings = vec![
            code.to_string(),
            format!("{code:02x}"),
            format!("0x{code:02x}"),
            format!("0x{code:x}"),
        ];
        spellings.sort();
        spellings.dedup();
        spellings
    }

    fn function_of(command: &Command) -> Option<modbust_core::function::FunctionCode> {
        use modbust_core::function::FunctionCode;
        match command {
            Command::ReadCoils(_) => Some(FunctionCode::ReadCoils),
            Command::ReadDiscreteInputs(_) => Some(FunctionCode::ReadDiscreteInputs),
            Command::ReadHoldingRegisters(_) => Some(FunctionCode::ReadHoldingRegisters),
            Command::ReadInputRegisters(_) => Some(FunctionCode::ReadInputRegisters),
            Command::WriteSingleCoil(_) => Some(FunctionCode::WriteSingleCoil),
            Command::WriteSingleRegister(_) => Some(FunctionCode::WriteSingleRegister),
            Command::WriteMultipleCoils(_) => Some(FunctionCode::WriteMultipleCoils),
            Command::ReadWriteMultipleRegisters(_) => {
                Some(FunctionCode::ReadWriteMultipleRegisters)
            }
            Command::WriteMultipleRegisters(_) => Some(FunctionCode::WriteMultipleRegisters),
            Command::Device(_) => None,
        }
    }

    #[test]
    fn a_function_code_is_enough_to_name_its_command() {
        use modbust_core::function::FunctionCode;

        let definition = Cli::command();
        for function in FunctionCode::ALL {
            let code = function.code();
            let command = definition
                .find_subcommand(format!("fc{code:02x}"))
                .unwrap_or_else(|| panic!("no command for {function}"));
            let name = command.get_name().to_owned();
            let visible: Vec<_> = command.get_visible_aliases().collect();

            for spelling in code_spellings(code) {
                let found = definition
                    .find_subcommand(spelling.as_str())
                    .unwrap_or_else(|| panic!("{spelling} is not an alias of {name}"));
                assert_eq!(found.get_name(), name);

                let mut argv = vec![
                    "modbust".to_owned(),
                    spelling.clone(),
                    "--host".to_owned(),
                    "h".to_owned(),
                ];
                if function.is_write() {
                    // A coil takes a state, a register takes a value.
                    let value = match function {
                        FunctionCode::WriteSingleRegister
                        | FunctionCode::WriteMultipleRegisters
                        | FunctionCode::ReadWriteMultipleRegisters => "1",
                        _ => "on",
                    };
                    if *function == FunctionCode::ReadWriteMultipleRegisters {
                        argv.extend(["-w".to_owned(), "0".to_owned()]);
                    }
                    argv.extend(["-a".to_owned(), "0".to_owned(), value.to_owned()]);
                }
                let parsed = Cli::try_parse_from(&argv).unwrap();
                assert_eq!(function_of(&parsed.command), Some(*function));
            }

            // The number itself is what help offers; the 0x forms just work.
            let number = code.to_string();
            let two_digits = format!("{code:02x}");
            assert!(visible.contains(&number.as_str()));
            assert!(visible.contains(&two_digits.as_str()));
        }
    }

    #[test]
    fn every_read_command_help_names_its_conventional_range() {
        let command = Cli::command();
        for function in modbust_core::function::FunctionCode::ALL {
            let alias = format!("fc{:02x}", function.code());
            let subcommand = command
                .find_subcommand(&alias)
                .unwrap_or_else(|| panic!("no command for {function}"));
            let about = subcommand.get_about().unwrap().to_string();
            assert!(
                about.contains(function.conventional_range()),
                "{alias}: {about}"
            );
            assert!(
                about.contains(&format!("0x{:02x}", function.code())),
                "{about}"
            );
        }
    }

    #[test]
    fn times_requires_poll() {
        assert!(
            Cli::try_parse_from(["modbust", "read-coils", "--host", "h", "--times", "3"]).is_err()
        );
        assert!(Cli::try_parse_from(["modbust", "fc02", "--host", "h", "--times", "3"]).is_err());
    }
}
