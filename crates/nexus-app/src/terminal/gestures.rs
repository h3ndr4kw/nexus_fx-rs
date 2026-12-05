//! Mouse selection and clipboard keys (`ssh_tab_view.dart` `_handleKeyEvent`
//! and `packages/xterm` `gesture_handler.dart` / `terminal_view.dart`,
//! commit 313ba7f).

use nexus_core::terminal::input::{Mods, MouseButton, MouseKind};
use nexus_core::terminal::{GridPoint, SelectionRequest};

/// A left-button gesture over the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// `clicks` is 2 or more for a double click.
    Down { at: GridPoint, clicks: u8 },
    Drag(GridPoint),
    Up,
}

/// What a gesture does: a selection change and/or a click reported to the
/// program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct GestureEffect {
    pub select: Option<SelectionRequest>,
    pub report: Option<MouseKind>,
}

/// Turns left-button gestures into selections, as xterm's gesture handler:
/// a press clears the selection (`_onTapDown`), a drag selects characters
/// from where it started, a double click selects a word. Only clicks go to
/// a program that asked for mouse reports (`PointerInputs({tap})`); drags
/// and double clicks always select, whatever the program wants.
#[derive(Debug, Default)]
pub struct SelectionTracker {
    anchor: Option<GridPoint>,
    dragging: bool,
}

impl SelectionTracker {
    pub fn on(&mut self, g: Gesture, mouse_reporting: bool) -> GestureEffect {
        match g {
            Gesture::Down { at, clicks } if clicks >= 2 => {
                self.anchor = None;
                self.dragging = false;
                GestureEffect { select: Some(SelectionRequest::Word(at)), report: None }
            }
            Gesture::Down { at, .. } => {
                self.anchor = Some(at);
                self.dragging = false;
                GestureEffect {
                    select: Some(SelectionRequest::Clear),
                    report: mouse_reporting.then_some(MouseKind::Press(MouseButton::Left)),
                }
            }
            Gesture::Drag(head) => match self.anchor {
                Some(anchor) if self.dragging || head != anchor => {
                    self.dragging = true;
                    GestureEffect { select: Some(SelectionRequest::Range { anchor, head }), report: None }
                }
                _ => GestureEffect::default(),
            },
            Gesture::Up => {
                let tap = self.anchor.take().is_some() && !self.dragging;
                self.dragging = false;
                GestureEffect {
                    select: None,
                    report: (tap && mouse_reporting).then_some(MouseKind::Release(MouseButton::Left)),
                }
            }
        }
    }
}

/// A clipboard key the terminal takes before the program sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardKey {
    /// Ctrl+C with a selection.
    Copy,
    /// Ctrl+Shift+C: copies when there is a selection, never sent.
    CopyAlways,
    Paste,
    /// Alt+Insert: sends the selection as input.
    PasteSelection,
    SelectAll,
    /// Not a clipboard key (plain Ctrl+C goes to the program as ^C).
    None,
}

/// `_handleKeyEvent`'s clipboard rules, in its order.
pub fn clipboard_key(key: &str, mods: Mods, has_selection: bool) -> ClipboardKey {
    let ctrl = mods.ctrl || mods.meta;
    let (shift, alt) = (mods.shift, mods.alt);
    if ctrl && !shift && key == "c" {
        return if has_selection { ClipboardKey::Copy } else { ClipboardKey::None };
    }
    if ctrl && shift && key == "c" {
        return ClipboardKey::CopyAlways;
    }
    if alt && !ctrl && !shift && key == "insert" {
        return ClipboardKey::PasteSelection;
    }
    if (ctrl && key == "v") || (shift && key == "insert") {
        return ClipboardKey::Paste;
    }
    if ctrl && !shift && key == "a" {
        return ClipboardKey::SelectAll;
    }
    ClipboardKey::None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(ctrl: bool, shift: bool, alt: bool) -> Mods {
        Mods { ctrl, shift, alt, meta: false }
    }
    fn p(col: u16, row: u16) -> GridPoint {
        GridPoint { col, row }
    }

    #[test]
    fn ctrl_c_without_selection_is_not_copy() {
        assert_eq!(clipboard_key("c", m(true, false, false), false), ClipboardKey::None);
    }

    #[test]
    fn ctrl_c_with_selection_copies() {
        assert_eq!(clipboard_key("c", m(true, false, false), true), ClipboardKey::Copy);
    }

    #[test]
    fn ctrl_shift_c_is_always_taken() {
        assert_eq!(clipboard_key("c", m(true, true, false), false), ClipboardKey::CopyAlways);
        assert_eq!(clipboard_key("c", m(true, true, false), true), ClipboardKey::CopyAlways);
    }

    #[test]
    fn ctrl_v_and_ctrl_shift_v_paste() {
        assert_eq!(clipboard_key("v", m(true, false, false), false), ClipboardKey::Paste);
        assert_eq!(clipboard_key("v", m(true, true, false), false), ClipboardKey::Paste);
    }

    #[test]
    fn shift_insert_pastes() {
        assert_eq!(clipboard_key("insert", m(false, true, false), false), ClipboardKey::Paste);
        assert_eq!(clipboard_key("insert", m(true, true, false), false), ClipboardKey::Paste);
    }

    #[test]
    fn alt_insert_pastes_the_selection() {
        assert_eq!(clipboard_key("insert", m(false, false, true), true), ClipboardKey::PasteSelection);
        // Alt+Shift+Insert is Shift+Insert.
        assert_eq!(clipboard_key("insert", m(false, true, true), true), ClipboardKey::Paste);
        assert_eq!(clipboard_key("insert", m(false, false, false), true), ClipboardKey::None);
    }

    #[test]
    fn ctrl_a_selects_all_but_ctrl_shift_a_does_not() {
        assert_eq!(clipboard_key("a", m(true, false, false), false), ClipboardKey::SelectAll);
        assert_eq!(clipboard_key("a", m(true, true, false), false), ClipboardKey::None);
        assert_eq!(clipboard_key("a", m(false, false, false), false), ClipboardKey::None);
    }

    #[test]
    fn double_click_requests_word_selection() {
        let mut t = SelectionTracker::default();
        t.on(Gesture::Down { at: p(3, 1), clicks: 1 }, false);
        t.on(Gesture::Up, false);
        let e = t.on(Gesture::Down { at: p(3, 1), clicks: 2 }, false);
        assert_eq!(e.select, Some(SelectionRequest::Word(p(3, 1))));
        // A drag after a double click does not start a character selection.
        assert_eq!(t.on(Gesture::Drag(p(9, 1)), false).select, None);
    }

    #[test]
    fn press_clears_and_drag_selects_from_the_press() {
        let mut t = SelectionTracker::default();
        assert_eq!(t.on(Gesture::Down { at: p(2, 0), clicks: 1 }, false).select, Some(SelectionRequest::Clear));
        assert_eq!(t.on(Gesture::Drag(p(2, 0)), false).select, None, "no move yet");
        assert_eq!(
            t.on(Gesture::Drag(p(5, 2)), false).select,
            Some(SelectionRequest::Range { anchor: p(2, 0), head: p(5, 2) })
        );
        // Back on the anchor cell still selects it (the drag has started).
        assert_eq!(
            t.on(Gesture::Drag(p(2, 0)), false).select,
            Some(SelectionRequest::Range { anchor: p(2, 0), head: p(2, 0) })
        );
        assert_eq!(t.on(Gesture::Up, false), GestureEffect::default());
    }

    /// The brief asked for "selects only with Shift"; xterm at 313ba7f has
    /// no Shift rule: only taps are reported, drags always select.
    #[test]
    fn drag_while_app_reports_mouse_still_selects() {
        let mut t = SelectionTracker::default();
        let down = t.on(Gesture::Down { at: p(1, 1), clicks: 1 }, true);
        assert_eq!(down.report, Some(MouseKind::Press(MouseButton::Left)));
        assert_eq!(
            t.on(Gesture::Drag(p(4, 1)), true).select,
            Some(SelectionRequest::Range { anchor: p(1, 1), head: p(4, 1) })
        );
        assert_eq!(t.on(Gesture::Up, true).report, None, "a drag is not a tap");
    }

    #[test]
    fn click_is_reported_only_when_the_app_asks() {
        let mut t = SelectionTracker::default();
        t.on(Gesture::Down { at: p(1, 1), clicks: 1 }, true);
        assert_eq!(t.on(Gesture::Up, true).report, Some(MouseKind::Release(MouseButton::Left)));
        let down = t.on(Gesture::Down { at: p(1, 1), clicks: 1 }, false);
        assert_eq!(down.report, None);
        assert_eq!(t.on(Gesture::Up, false).report, None);
    }
}
