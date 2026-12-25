//! NexusFX core: data, terminal, connections and the headless workspace.
//! This crate must never depend on gpui or any other UI crate.

pub mod agents;
pub mod broadcast;
pub mod connection;
pub mod fsio;
pub mod groups;
pub mod known_hosts;
pub mod paths;
pub mod redact;
pub mod runbook;
pub mod session_log;
pub mod sessions;
pub mod settings;
pub mod snippets;
pub mod terminal;
pub mod workspace;
pub mod files;
