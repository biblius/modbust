//! Async access to a [`Transport`].
//!
//! libmodbus is blocking, so every session runs its transport on a dedicated
//! worker thread and exchanges commands with it over channels. The returned
//! futures are executor agnostic: they can be awaited from tokio, from iced's
//! runtime or from anything else.

use crate::function::{Request, Response};
use crate::transport::{TcpParams, TcpTransport, Transport, TransportError};
use crate::{Error, Result};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// Outcome of a successful transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    /// Decoded MODBUS response.
    pub response: Response,
    /// Time from handing the request to the transport until the response was decoded.
    pub round_trip: Duration,
}

struct Command {
    unit_id: u8,
    request: Request,
    reply: oneshot::Sender<Result<Exchange, TransportError>>,
}

/// Handle to a connected slave. Cloning yields another handle to the same link.
///
/// The link is closed once every handle has been dropped, or right after a
/// transaction fails in a way that leaves the link unusable; further requests
/// then fail with [`Error::SessionClosed`].
#[derive(Clone)]
pub struct Session {
    commands: mpsc::UnboundedSender<Command>,
    endpoint: Arc<str>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("endpoint", &self.endpoint)
            .field("closed", &self.is_closed())
            .finish()
    }
}

impl Session {
    /// Connects to a MODBUS/TCP slave.
    pub async fn connect_tcp(params: TcpParams) -> Result<Self> {
        Self::open(move || TcpTransport::new(params)).await
    }

    /// Creates a transport on a new worker thread and connects it.
    pub async fn open<T, F>(factory: F) -> Result<Self>
    where
        T: Transport + 'static,
        F: FnOnce() -> Result<T, TransportError> + Send + 'static,
    {
        let (ready_tx, ready_rx) = oneshot::channel();
        let (commands, inbox) = mpsc::unbounded_channel();

        thread::Builder::new()
            .name("modbust-session".into())
            .spawn(move || {
                let connected = factory().and_then(|mut transport| {
                    transport.connect()?;
                    Ok(transport)
                });

                match connected {
                    Ok(mut transport) => {
                        if ready_tx.send(Ok(transport.endpoint())).is_ok() {
                            run(&mut transport, inbox);
                        }
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                    }
                }
            })
            .map_err(|error| TransportError::Os {
                code: error.raw_os_error().unwrap_or_default(),
                message: format!("failed to start session thread: {error}"),
            })?;

        let endpoint = ready_rx.await.map_err(|_| Error::SessionClosed)??;
        Ok(Self {
            commands,
            endpoint: endpoint.into(),
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn is_closed(&self) -> bool {
        self.commands.is_closed()
    }

    /// Sends `request` to the slave addressed by `unit_id` and waits for the answer.
    pub async fn execute(&self, unit_id: u8, request: impl Into<Request>) -> Result<Exchange> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(Command {
                unit_id,
                request: request.into(),
                reply,
            })
            .map_err(|_| Error::SessionClosed)?;
        Ok(response.await.map_err(|_| Error::SessionClosed)??)
    }
}

fn run(transport: &mut dyn Transport, mut inbox: mpsc::UnboundedReceiver<Command>) {
    while let Some(command) = inbox.blocking_recv() {
        let started = Instant::now();

        let result = command
            .request
            .execute(transport, command.unit_id)
            .map(|response| Exchange {
                response,
                round_trip: started.elapsed(),
            });

        if let Err(error) = &result {
            tracing::debug!(request = %command.request, %error, "transaction failed");
        }

        let link_lost = !transport.is_connected();

        if link_lost {
            // Before the reply, so that whoever gets the error already sees the
            // session as closed.
            inbox.close();
        }

        let _ = command.reply.send(result);

        if link_lost {
            break;
        }
    }

    transport.disconnect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::testing::FakeTransport;
    use crate::function::{
        ReadCoils, ReadDiscreteInputs, ReadHoldingRegisters, ReadInputRegisters, WriteSingleCoil,
    };

    fn coils() -> Vec<bool> {
        (0..64).map(|i| i % 2 == 0).collect()
    }

    #[tokio::test]
    async fn executes_requests() {
        let session = Session::open(|| Ok(FakeTransport::with_coils(coils())))
            .await
            .unwrap();
        assert_eq!(session.endpoint(), "fake");

        let exchange = session
            .execute(3, ReadCoils::new(10, 4).unwrap())
            .await
            .unwrap();
        assert!(matches!(exchange.response, Response::Coils(_)));
        let values = exchange.response.bits().unwrap();
        assert_eq!(values.start(), 10);
        assert_eq!(values.values(), &[true, false, true, false]);
    }

    #[tokio::test]
    async fn routes_each_function_to_its_table() {
        let session = Session::open(|| {
            let mut transport = FakeTransport::with_coils(vec![true; 16]);
            transport.discrete_inputs = vec![false; 16];
            transport.holding_registers = (0..16).map(|i| i * 3).collect();
            transport.input_registers = (0..16).map(|i| i * 5).collect();
            Ok(transport)
        })
        .await
        .unwrap();

        let coils = session
            .execute(1, ReadCoils::new(0, 4).unwrap())
            .await
            .unwrap();
        let inputs = session
            .execute(1, ReadDiscreteInputs::new(0, 4).unwrap())
            .await
            .unwrap();

        assert_eq!(coils.response.bits().unwrap().values(), [true; 4]);
        assert!(matches!(inputs.response, Response::DiscreteInputs(_)));
        assert_eq!(inputs.response.bits().unwrap().values(), [false; 4]);

        let registers = session
            .execute(1, ReadHoldingRegisters::new(2, 3).unwrap())
            .await
            .unwrap();
        assert!(matches!(registers.response, Response::HoldingRegisters(_)));
        assert_eq!(registers.response.registers().unwrap().values(), [6, 9, 12]);

        let input_registers = session
            .execute(1, ReadInputRegisters::new(2, 3).unwrap())
            .await
            .unwrap();
        assert!(matches!(
            input_registers.response,
            Response::InputRegisters(_)
        ));
        assert_eq!(
            input_registers.response.registers().unwrap().values(),
            [10, 15, 20]
        );
    }

    #[tokio::test]
    async fn writes_a_coil_through_the_worker() {
        let session = Session::open(|| Ok(FakeTransport::with_coils(vec![false; 8])))
            .await
            .unwrap();

        let exchange = session
            .execute(1, WriteSingleCoil::new(2, true))
            .await
            .unwrap();
        assert_eq!(
            exchange.response,
            Response::CoilWritten(WriteSingleCoil::new(2, true))
        );

        // The next read sees the write.
        let read = session
            .execute(1, ReadCoils::new(0, 4).unwrap())
            .await
            .unwrap();
        assert_eq!(
            read.response.bits().unwrap().values(),
            [false, false, true, false]
        );
    }

    #[tokio::test]
    async fn factory_errors_are_returned() {
        let result =
            Session::open(|| Err::<FakeTransport, _>(TransportError::InvalidParams("x".into())))
                .await;
        assert!(matches!(
            result,
            Err(Error::Transport(TransportError::InvalidParams(_)))
        ));
    }

    #[tokio::test]
    async fn closes_after_link_failure() {
        struct Dropping(FakeTransport);
        impl Transport for Dropping {
            fn endpoint(&self) -> String {
                self.0.endpoint()
            }
            fn connect(&mut self) -> Result<(), TransportError> {
                self.0.connect()
            }
            fn disconnect(&mut self) {
                self.0.disconnect()
            }
            fn is_connected(&self) -> bool {
                self.0.is_connected()
            }
            fn read_coils(&mut self, _: u8, _: u16, _: u16) -> Result<Vec<bool>, TransportError> {
                self.0.disconnect();
                Err(TransportError::ConnectionLost("reset".into()))
            }
            fn read_discrete_inputs(
                &mut self,
                _: u8,
                _: u16,
                _: u16,
            ) -> Result<Vec<bool>, TransportError> {
                self.read_coils(0, 0, 0)
            }
            fn read_holding_registers(
                &mut self,
                _: u8,
                _: u16,
                _: u16,
            ) -> Result<Vec<u16>, TransportError> {
                self.read_coils(0, 0, 0).map(|_| Vec::new())
            }
            fn read_input_registers(
                &mut self,
                _: u8,
                _: u16,
                _: u16,
            ) -> Result<Vec<u16>, TransportError> {
                self.read_coils(0, 0, 0).map(|_| Vec::new())
            }
            fn write_single_coil(&mut self, _: u8, _: u16, _: bool) -> Result<(), TransportError> {
                self.read_coils(0, 0, 0).map(|_| ())
            }
            fn write_single_register(
                &mut self,
                _: u8,
                _: u16,
                _: u16,
            ) -> Result<(), TransportError> {
                self.read_coils(0, 0, 0).map(|_| ())
            }
            fn write_and_read_registers(
                &mut self,
                _: u8,
                _: u16,
                _: &[u16],
                _: u16,
                _: u16,
            ) -> Result<Vec<u16>, TransportError> {
                self.read_coils(0, 0, 0).map(|_| Vec::new())
            }
            fn write_coils(&mut self, _: u8, _: u16, _: &[bool]) -> Result<(), TransportError> {
                self.read_coils(0, 0, 0).map(|_| ())
            }
            fn write_registers(&mut self, _: u8, _: u16, _: &[u16]) -> Result<(), TransportError> {
                self.read_coils(0, 0, 0).map(|_| ())
            }
        }

        let session = Session::open(|| Ok(Dropping(FakeTransport::with_coils(coils()))))
            .await
            .unwrap();
        let request = ReadCoils::new(0, 1).unwrap();

        let first = session.execute(1, request).await;
        assert!(matches!(
            first,
            Err(Error::Transport(TransportError::ConnectionLost(_)))
        ));
        assert!(session.is_closed(), "closed by the time the error arrives");

        let second = session.execute(1, request).await;
        assert!(matches!(second, Err(Error::SessionClosed)));
        assert!(session.is_closed());
    }
}
