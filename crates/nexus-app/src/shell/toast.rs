//! Floating toasts, as Dart's `SnackBar(behavior: floating)` with
//! `successColor` / `errorColor` backgrounds.

use std::collections::VecDeque;
use std::time::Duration;

use gpui::{IntoElement, ParentElement, SharedString, Styled, div, px};

use crate::theme::palette::{AppPalette, Rgba8};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    /// `accentPrimary` background (the Sessions dialog's move message).
    Info,
}

/// Background and text colour. Material 3 floating SnackBar text is
/// `onInverseSurface`, which the Dart colour schemes leave at `surface`.
pub fn toast_colors(kind: ToastKind, p: &AppPalette) -> (Rgba8, Rgba8) {
    let bg = match kind {
        ToastKind::Success => p.success,
        ToastKind::Error => p.error,
        ToastKind::Info => p.primary,
    };
    (bg, p.surface)
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: SharedString,
    pub kind: ToastKind,
    pub duration: Duration,
}

/// One toast at a time; later ones wait, as `ScaffoldMessenger` queues them.
#[derive(Default)]
pub struct ToastQueue {
    queue: VecDeque<Toast>,
}

impl ToastQueue {
    /// Adds a toast; returns true when it is shown at once (nothing showing).
    pub fn push(&mut self, toast: Toast) -> bool {
        self.queue.push_back(toast);
        self.queue.len() == 1
    }

    pub fn current(&self) -> Option<&Toast> {
        self.queue.front()
    }

    /// Drops the shown toast; returns the next one to show, if any.
    pub fn pop(&mut self) -> Option<&Toast> {
        self.queue.pop_front();
        self.queue.front()
    }
}

/// The floating toast, bottom of the window: SnackBar M3 insets
/// (15, 5, 15, 10), radius 4, elevation 6, padding 16 x 14, body text 14.
pub fn render_toast(toast: &Toast, p: &AppPalette) -> impl IntoElement {
    let (bg, fg) = toast_colors(toast.kind, p);
    div()
        .absolute()
        .left(px(15.0))
        .right(px(15.0))
        .bottom(px(10.0))
        .px(px(16.0))
        .py(px(14.0))
        .rounded(px(4.0))
        .shadow_md()
        .bg(bg.hsla())
        .text_color(fg.hsla())
        .text_size(px(14.0))
        .child(toast.text.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::palette;
    use nexus_core::settings::AppTheme;

    #[test]
    fn toast_colours_follow_kind() {
        let p = palette(AppTheme::Antigravity);
        assert_eq!(toast_colors(ToastKind::Success, p), (p.success, p.surface));
        assert_eq!(toast_colors(ToastKind::Error, p), (p.error, p.surface));
    }

    #[test]
    fn toasts_queue_one_at_a_time() {
        let t = |s: &'static str| Toast { text: s.into(), kind: ToastKind::Success, duration: Duration::from_secs(1) };
        let mut q = ToastQueue::default();
        assert!(q.push(t("a")));
        assert!(!q.push(t("b")));
        assert_eq!(q.current().unwrap().text, "a");
        assert_eq!(q.pop().unwrap().text, "b");
        assert!(q.pop().is_none());
    }
}
