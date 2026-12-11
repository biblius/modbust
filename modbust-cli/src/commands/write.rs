use std::process::ExitCode;

use modbust_core::function::Request;
use modbust_core::session::Session;

use super::Context;
use super::read::{print_exchange, resolve};
use crate::cli::{
    ReadWriteRegistersArgs, WriteCoilArgs, WriteCoilsArgs, WriteRegisterArgs, WriteRegistersArgs,
};

/// Sets one coil and reports what the slave confirmed. A write is sent exactly
/// once and never polled, so a rejected or lost request is an error.
pub async fn write_coil(context: &Context, args: WriteCoilArgs) -> anyhow::Result<ExitCode> {
    let request = Request::write_coil(args.address, args.state);
    let target = resolve(context, args.target).await?;

    let session = Session::connect_tcp(target.connection.clone()).await?;
    let exchange = session.execute(target.unit_id, request.clone()).await?;
    print_exchange(&target, &request, &exchange, None);
    Ok(ExitCode::SUCCESS)
}

/// Sets one holding register and reports the value the slave confirmed.
pub async fn write_register(
    context: &Context,
    args: WriteRegisterArgs,
) -> anyhow::Result<ExitCode> {
    let request = Request::write_register(args.address, args.value);
    let target = resolve(context, args.target).await?;

    let session = Session::connect_tcp(target.connection.clone()).await?;
    let exchange = session.execute(target.unit_id, request.clone()).await?;
    print_exchange(&target, &request, &exchange, None);
    Ok(ExitCode::SUCCESS)
}

/// Sets consecutive coils and reports the block the slave confirmed.
pub async fn write_coils(context: &Context, args: WriteCoilsArgs) -> anyhow::Result<ExitCode> {
    let request = Request::write_coils(args.address, args.states)?;
    let target = resolve(context, args.target).await?;

    let session = Session::connect_tcp(target.connection.clone()).await?;
    let exchange = session.execute(target.unit_id, request.clone()).await?;
    print_exchange(&target, &request, &exchange, None);
    Ok(ExitCode::SUCCESS)
}

/// Sets consecutive holding registers, then reads some back in the same
/// request. Like every write it is sent once and never polled.
pub async fn read_write_registers(
    context: &Context,
    args: ReadWriteRegistersArgs,
) -> anyhow::Result<ExitCode> {
    let request =
        Request::read_write_registers(args.address, args.count, args.write_address, args.values)?;
    let target = resolve(context, args.target).await?;

    let session = Session::connect_tcp(target.connection.clone()).await?;
    let exchange = session.execute(target.unit_id, request.clone()).await?;
    print_exchange(&target, &request, &exchange, None);
    Ok(ExitCode::SUCCESS)
}

/// Sets consecutive holding registers and reports the block the slave confirmed.
pub async fn write_registers(
    context: &Context,
    args: WriteRegistersArgs,
) -> anyhow::Result<ExitCode> {
    let request = Request::write_registers(args.address, args.values)?;
    let target = resolve(context, args.target).await?;

    let session = Session::connect_tcp(target.connection.clone()).await?;
    let exchange = session.execute(target.unit_id, request.clone()).await?;
    print_exchange(&target, &request, &exchange, None);
    Ok(ExitCode::SUCCESS)
}
