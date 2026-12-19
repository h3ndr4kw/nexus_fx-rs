//! Terminal emulation. `ghostty` is the only module that names ghostty-vt
//! types; everything else talks to the `TerminalEngine` trait and plain data.

pub mod actor;
pub mod engine;
pub mod frame;
mod ghostty;
pub mod input;
pub mod search;
pub mod theme;

pub use engine::{Scroll, SelectionRequest, TerminalEngine, TextScope, new_engine};
pub use frame::{Cursor, Frame, GridPoint, Rgb, Row, Run, RunStyle, Scrollbar};
pub use input::{Key, KeyInput, Mods, MouseButton, MouseInput, MouseKind};
pub use theme::{TerminalColors, builtin_colors};
