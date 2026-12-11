mod device;
mod read;
mod write;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context as _;
use modbust_core::function::FunctionCode;
use modbust_core::storage::DeviceStore;

use crate::cli::{Cli, Command};

pub async fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    let context = Context { db: cli.db };
    match cli.command {
        Command::Device(command) => device::run(&context, command).await,
        Command::ReadCoils(args) => read::read(&context, FunctionCode::ReadCoils, args).await,
        Command::ReadDiscreteInputs(args) => {
            read::read(&context, FunctionCode::ReadDiscreteInputs, args).await
        }
        Command::ReadHoldingRegisters(args) => {
            read::read(&context, FunctionCode::ReadHoldingRegisters, args).await
        }
        Command::ReadInputRegisters(args) => {
            read::read(&context, FunctionCode::ReadInputRegisters, args).await
        }
        Command::WriteSingleCoil(args) => write::write_coil(&context, args).await,
        Command::WriteSingleRegister(args) => write::write_register(&context, args).await,
        Command::WriteMultipleCoils(args) => write::write_coils(&context, args).await,
        Command::WriteMultipleRegisters(args) => write::write_registers(&context, args).await,
        Command::ReadWriteMultipleRegisters(args) => {
            write::read_write_registers(&context, args).await
        }
    }
}

pub struct Context {
    db: Option<PathBuf>,
}

impl Context {
    /// Opened on demand so ad-hoc queries never touch the database.
    pub async fn store(&self) -> anyhow::Result<DeviceStore> {
        let store = match &self.db {
            Some(path) => DeviceStore::open(path).await,
            None => DeviceStore::open_default().await,
        };
        store.context("could not open the device database")
    }
}
