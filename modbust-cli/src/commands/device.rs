use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context as _, bail};
use modbust_core::device::{Device, DeviceDraft};
use modbust_core::storage::DeviceStore;
use modbust_core::transport::TcpParams;

use super::Context;
use crate::cli::{ConnectionOverrides, DeviceCommand};
use crate::output;

pub async fn run(context: &Context, command: DeviceCommand) -> anyhow::Result<ExitCode> {
    let store = context.store().await?;

    match command {
        DeviceCommand::List => {
            let devices = store.list().await?;
            output::devices(&devices);
        }
        DeviceCommand::Show { name } => {
            let device = find(&store, &name).await?;
            output::device(&device);
        }
        DeviceCommand::Add {
            name,
            host,
            port,
            unit,
            timeout_ms,
        } => {
            let connection =
                TcpParams::new(host, port).with_response_timeout(Duration::from_millis(timeout_ms));
            let device = store
                .create(DeviceDraft::new(name, connection).with_unit_id(unit))
                .await?;
            output::saved(&device, "Saved");
        }
        DeviceCommand::Edit {
            name,
            rename,
            connection,
        } => {
            if rename.is_none() && connection.is_empty() {
                bail!("nothing to change; pass --rename or a connection option");
            }
            let device = find(&store, &name).await?;
            let mut draft = device.draft();
            if let Some(rename) = rename {
                draft.name = rename;
            }
            apply_overrides(&mut draft.connection, &mut draft.unit_id, connection);
            let device = store.update(device.id, draft).await?;
            output::saved(&device, "Updated");
        }
        DeviceCommand::Remove { name } => {
            let device = find(&store, &name).await?;
            store.delete(device.id).await?;
            output::removed(&device);
        }
    }

    Ok(ExitCode::SUCCESS)
}

pub async fn find(store: &DeviceStore, name: &str) -> anyhow::Result<Device> {
    store
        .find_by_name(name)
        .await?
        .with_context(|| format!("no saved device named {name:?}"))
}

pub fn apply_overrides(
    connection: &mut TcpParams,
    unit_id: &mut u8,
    overrides: ConnectionOverrides,
) {
    if let Some(host) = overrides.host {
        connection.host = host;
    }
    if let Some(port) = overrides.port {
        connection.port = port;
    }
    if let Some(timeout_ms) = overrides.timeout_ms {
        connection.response_timeout = Duration::from_millis(timeout_ms);
    }
    if let Some(unit) = overrides.unit {
        *unit_id = unit;
    }
}
