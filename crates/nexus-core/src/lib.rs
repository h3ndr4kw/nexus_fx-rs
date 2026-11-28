//! NexusFX core: data, terminal, connections and the headless workspace.
//! This crate must never depend on gpui or any other UI crate.

pub mod fsio;
pub mod paths;
pub mod runbook;
pub mod sessions;
pub mod settings;
pub mod terminal;
// pub mod files; (enabled in Task 5: files::models needs the session model)
