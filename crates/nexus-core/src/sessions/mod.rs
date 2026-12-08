pub mod manager;
pub mod model;
pub mod nxsh;
pub mod vault;

/// Errors shared by the session model and the session manager.
#[derive(Debug, thiserror::Error)]
pub enum SessionsError {
    #[error("sessions.json could not be parsed: {0}")]
    Parse(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("sessions are read-only")]
    ReadOnly,
    #[error("circular jump host: {0}")]
    CircularJumpHost(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid move: {0}")]
    InvalidMove(String),
}
