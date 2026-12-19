//! The Nexus Notebook: the right sidebar of the Nexus page that shows the
//! runbook folder and opens its documents
//! (`lib/widgets/interactive_runbook_sidebar*.dart`, commit eec7d17).

pub mod cell;
pub mod doc_tab;
pub mod editing;
pub mod files_tab;
pub mod md_view;
pub mod name_dialog;
pub mod progress;
pub mod running;
pub mod sidebar;
pub mod target_picker;

pub use sidebar::{RunbookEvent, RunbookSidebar};

#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod tests;
