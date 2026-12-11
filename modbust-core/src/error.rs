use crate::function::RequestError;
use crate::storage::StorageError;
use crate::transport::TransportError;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Top level error for consumers that do not care which layer failed.
///
/// Every variant is cheaply cloneable so frontends can pass errors around in
/// UI messages.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Transport(#[from] TransportError),

    #[error(transparent)]
    Request(#[from] RequestError),

    #[error(transparent)]
    Storage(#[from] StorageError),

    #[error("the MODBUS session has been closed")]
    SessionClosed,
}
