use std::net::SocketAddr;
use std::thread;
use std::time::Duration;

use clap::Parser;
use modbust_sim::{
    SimConfig, Simulator, default_input_pattern, default_input_register_pattern, default_pattern,
    default_register_pattern,
};

/// Minimal MODBUS/TCP slave for trying out modbust without hardware.
#[derive(Debug, Parser)]
#[command(version)]
struct Args {
    /// Address to listen on.
    #[arg(long, default_value = "127.0.0.1:1502")]
    bind: SocketAddr,

    /// Number of addressable coils.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=65536))]
    coils: u32,

    /// Number of addressable discrete inputs.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=65536))]
    inputs: u32,

    /// Number of addressable holding registers.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=65536))]
    registers: u32,

    /// Number of addressable input registers.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=65536))]
    input_registers: u32,

    /// Only answer this unit id (others time out). Answers every unit if omitted.
    #[arg(long)]
    unit: Option<u8>,

    /// Delay before each response, in milliseconds.
    #[arg(long, default_value_t = 0)]
    delay_ms: u64,

    /// Animate the tables every N milliseconds (0 = static): coil and input
    /// patterns shift by one address, holding registers count up by one and
    /// input registers count down by one. Written coils move with the pattern,
    /// so use 0 to keep a written value where it is.
    #[arg(long, default_value_t = 1000)]
    animate_ms: u64,
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();
    let simulator = Simulator::start(
        args.bind,
        SimConfig {
            coils: default_pattern(args.coils as usize),
            discrete_inputs: default_input_pattern(args.inputs as usize),
            holding_registers: default_register_pattern(args.registers as usize),
            input_registers: default_input_register_pattern(args.input_registers as usize),
            unit_id: args.unit,
            response_delay: Duration::from_millis(args.delay_ms),
        },
    )?;

    println!(
        "modbust-sim listening on {} ({} coils, {} discrete inputs, {} holding registers, {} input registers, unit {})",
        simulator.local_addr(),
        simulator.coil_count(),
        simulator.discrete_input_count(),
        simulator.holding_register_count(),
        simulator.input_register_count(),
        args.unit
            .map_or_else(|| "any".to_owned(), |unit| unit.to_string())
    );
    println!("press Ctrl+C to stop");

    loop {
        if args.animate_ms == 0 {
            thread::park();
            continue;
        }
        thread::sleep(Duration::from_millis(args.animate_ms));
        simulator.update_coils(|coils| coils.rotate_right(1));
        // Opposite direction, so the two tables visibly move independently.
        simulator.update_discrete_inputs(|inputs| inputs.rotate_left(1));
        // Counting registers are the easiest way to see polling work.
        simulator.update_holding_registers(|registers| {
            for register in registers {
                *register = register.wrapping_add(1);
            }
        });
        simulator.update_input_registers(|registers| {
            for register in registers {
                *register = register.wrapping_sub(1);
            }
        });
    }
}
