//! Copies and moves between this computer and nodes, in the background.

pub mod control;
pub(crate) mod engine;
pub mod manager;
pub mod notify;

pub use engine::PART;
pub use manager::{
    ConflictChoice, LINGER, MAX_RUNNING, TransferConflict, TransferEvent, TransferRequest, TransferSnapshot, TransferStatus, unique_name,
};
