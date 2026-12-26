//! The File Explorer page, part 1: browsing this computer and SSH nodes
//! in one or two panes.

pub mod clipboard;
pub mod dialogs;
pub mod drop;
pub mod archive;
pub mod cli;
pub mod compare;
pub mod compare_view;
pub mod open;
pub mod viewer;
pub mod icons;
pub mod look;
pub mod model;
pub mod ops;
pub mod page;
pub mod picker;
mod places;
mod places_view;
pub mod reveal;
mod sizes;
pub mod transfer;
pub mod view;

#[cfg(test)]
mod tests;
