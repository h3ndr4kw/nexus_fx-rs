//! Session groups in the app: the Terminal sidebar section, the group dialog
//! and the menu entries (2026-12-21 session groups design, stage B).

pub mod model;
pub mod picks;
pub mod dialog;
pub mod search;
pub mod sidebar;

use std::time::Duration;

use gpui::{App, SharedString, Window};
use nexus_core::groups::GroupsError;

use crate::shell::root::Root;
use crate::shell::toast::ToastKind;

/// Shows a group change that failed as an error toast on the root.
pub fn report(err: &GroupsError, window: &mut Window, cx: &mut App) {
    if let Some(Some(root)) = window.root::<Root>() {
        let text: SharedString = err.to_string().into();
        root.update(cx, |root, cx| root.show_toast(text, ToastKind::Error, Duration::from_secs(4), cx));
    }
}
