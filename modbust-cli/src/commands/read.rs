use std::process::ExitCode;
use std::time::Duration;

use modbust_core::device::DEFAULT_UNIT_ID;
use modbust_core::function::{FunctionCode, Request, Response};
use modbust_core::session::{Exchange, Session};
use modbust_core::transport::TcpParams;
use tokio::time::MissedTickBehavior;

use super::Context;
use super::device::{apply_overrides, find};
use crate::cli::{ReadArgs, TargetArgs};
use crate::output::{self, Shown};

/// Resolved destination of a request.
pub struct Target {
    pub connection: TcpParams,
    pub unit_id: u8,
}

pub(super) async fn resolve(context: &Context, target: TargetArgs) -> anyhow::Result<Target> {
    let (mut connection, mut unit_id) = match &target.device {
        Some(name) => {
            let device = find(&context.store().await?, name).await?;
            (device.connection, device.unit_id)
        }
        None => (TcpParams::default(), DEFAULT_UNIT_ID),
    };
    apply_overrides(&mut connection, &mut unit_id, target.connection);
    connection.validate()?;
    Ok(Target {
        connection,
        unit_id,
    })
}

pub async fn read(
    context: &Context,
    function: FunctionCode,
    args: ReadArgs,
) -> anyhow::Result<ExitCode> {
    let request = Request::read(function, args.address, args.count)?;
    let target = resolve(context, args.target).await?;

    match args.poll_ms {
        None => {
            let session = Session::connect_tcp(target.connection.clone()).await?;
            let exchange = session.execute(target.unit_id, request.clone()).await?;
            print_exchange(&target, &request, &exchange, None);
            Ok(ExitCode::SUCCESS)
        }
        Some(interval) => {
            poll(
                &target,
                &request,
                Duration::from_millis(interval),
                args.times,
            )
            .await
        }
    }
}

/// Repeats `request` until interrupted, reconnecting whenever the link drops.
async fn poll(
    target: &Target,
    request: &Request,
    interval: Duration,
    times: Option<u64>,
) -> anyhow::Result<ExitCode> {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let mut session: Option<Session> = None;
    let mut sent = 0u64;
    let mut failed = 0u64;

    let interrupted = loop {
        if times.is_some_and(|times| sent >= times) {
            break false;
        }
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break true,
            _ = ticker.tick() => {}
        }
        sent += 1;

        let outcome = async {
            let live = match session.take().filter(|session| !session.is_closed()) {
                Some(live) => live,
                None => Session::connect_tcp(target.connection.clone()).await?,
            };
            let result = live.execute(target.unit_id, request.clone()).await;
            session = Some(live);
            result
        }
        .await;

        // Show only the latest poll; the previous result is wiped first.
        output::clear_screen();
        match outcome {
            Ok(exchange) => print_exchange(target, request, &exchange, Some(sent)),
            Err(error) => {
                failed += 1;
                output::poll_error(&target.connection, target.unit_id, sent, &error);
            }
        }
    };

    eprintln!(
        "{sent} request(s), {failed} failed{}",
        if interrupted { " (interrupted)" } else { "" }
    );
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

pub(super) fn print_exchange(
    target: &Target,
    request: &Request,
    exchange: &Exchange,
    sequence: Option<u64>,
) {
    let shown = Shown {
        connection: &target.connection,
        unit_id: target.unit_id,
        request,
        round_trip: exchange.round_trip,
        sequence,
    };
    match &exchange.response {
        Response::Coils(values) | Response::DiscreteInputs(values) => output::bits(&shown, values),
        Response::HoldingRegisters(values) | Response::InputRegisters(values) => {
            output::registers(&shown, values)
        }
        Response::CoilWritten(write) => output::coil_written(&shown, write),
        Response::RegisterWritten(write) => output::register_written(&shown, write),
        Response::CoilsWritten(write) => output::coils_written(&shown, write),
        Response::RegistersExchanged(exchanged) => output::registers_exchanged(&shown, exchanged),
        Response::RegistersWritten(write) => output::registers_written(&shown, write),
    }
}
