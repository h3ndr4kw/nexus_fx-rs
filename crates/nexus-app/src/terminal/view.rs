//! One tab's terminal (`ssh_tab_view.dart` and `packages/xterm`
//! `terminal_view.dart`, commit 313ba7f): sizes its session to the grid
//! that fits, sends keys, scrolls with the wheel, zooms per tab.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, FocusHandle, Font, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Render,
    ScrollDelta, ScrollEvent, Size, Styled, Task, Window, canvas, div, prelude::FluentBuilder, px,
};
use nexus_core::settings::TerminalFontFamily;
use nexus_core::terminal::actor::TerminalHandle;
use nexus_core::terminal::frame::Scrollbar;
use nexus_core::terminal::input::Mods;
use nexus_core::terminal::{GridPoint, TerminalColors};
use nexus_core::workspace::{SessionId, Workspace, WorkspaceEvent};

use crate::terminal::element::{TerminalMetrics, measure_cell, terminal_element};
use crate::terminal::key_map::key_input_from_keystroke;
use crate::theme::Theme;

/// `TerminalView(padding: EdgeInsets.fromLTRB(8, 8, 8, 8 + bottomInset))`;
/// the bottom inset is 0 on the Nexus page.
pub const PADDING: f32 = 8.0;
/// `RawScrollbar(thickness: 8.0, radius: Radius.circular(4.0))`.
pub const SCROLLBAR_WIDTH: f32 = 8.0;
const SCROLLBAR_RADIUS: f32 = 4.0;
/// `RawScrollbar`'s default `minThumbLength`.
const SCROLLBAR_MIN_THUMB: f32 = 18.0;
/// `_zoomIn` / `_zoomOut`: one point per step, clamped to 8-36.
pub const FONT_SIZE_MIN: f64 = 8.0;
pub const FONT_SIZE_MAX: f64 = 36.0;
const ZOOM_STEP: f64 = 1.0;
/// The line-height setting's range.
const LINE_HEIGHT_MIN: f64 = 0.8;
const LINE_HEIGHT_MAX: f64 = 2.0;
/// Flutter on Windows scrolls 20 logical pixels per wheel line
/// (`kScrollOffsetMultiplier`); xterm turns that offset into whole rows.
pub const WHEEL_PX_PER_LINE: f32 = 20.0;

/// Columns and rows that fit in `bounds` inside `padding` on every side, or
/// `None` when less than one whole cell fits either way (the session then
/// keeps its last size).
pub fn grid_size(bounds: Size<Pixels>, padding: Pixels, metrics: &TerminalMetrics) -> Option<(u16, u16)> {
    let fit = |avail: Pixels, cell: Pixels| -> u16 {
        let avail = (f32::from(avail) - 2.0 * f32::from(padding)).max(0.0);
        let cell = f32::from(cell).max(1.0);
        (avail / cell).floor().min(u16::MAX as f32) as u16
    };
    let grid = (fit(bounds.width, metrics.cell_width), fit(bounds.height, metrics.cell_height));
    (grid.0 >= 1 && grid.1 >= 1).then_some(grid)
}

/// Font size after `steps` zoom steps (negative zooms out), clamped as
/// `_zoomIn` / `_zoomOut` do.
pub fn zoom_font_size(size: f64, steps: i32) -> f64 {
    clamp_font_size(size + ZOOM_STEP * steps as f64)
}

pub fn clamp_font_size(size: f64) -> f64 {
    size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX)
}

pub fn clamp_line_height(h: f64) -> f64 {
    h.clamp(LINE_HEIGHT_MIN, LINE_HEIGHT_MAX)
}

/// What the terminal does with a key the global router let through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    ZoomIn,
    ZoomOut,
    Paste,
    /// Taken by the view, never sent (`_handleKeyEvent` returns handled).
    Swallow,
    Send,
}

/// `_SshTabViewState._handleKeyEvent` minus copy, find, select-all and the
/// session-stopped prompt (later tasks). Ctrl+0 never reaches here: the
/// global handler takes it for the sidebar first.
pub fn terminal_key_action(key: &str, mods: Mods) -> KeyAction {
    let ctrl = mods.ctrl || mods.meta;
    let (shift, alt) = (mods.shift, mods.alt);
    if ctrl && !alt && matches!(key, "tab" | "t" | "w" | "q" | "pagedown" | "pageup") {
        return KeyAction::Swallow;
    }
    if alt && !ctrl && matches!(key, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9") {
        return KeyAction::Swallow;
    }
    if alt && !ctrl && !shift && matches!(key, "l" | "h") {
        return KeyAction::Swallow;
    }
    // Ctrl+Shift+C copies (Task 20) and is never sent; Ctrl+Shift+Space
    // toggles the command pane.
    if ctrl && shift && matches!(key, "c" | "space") {
        return KeyAction::Swallow;
    }
    if (ctrl && key == "v") || (shift && !ctrl && !alt && key == "insert") {
        return KeyAction::Paste;
    }
    // Zoom in: Ctrl+Shift+(= or +), Ctrl+(numpad)+. Zoom out: Ctrl(+Shift)+-.
    if ctrl && ((shift && key == "=") || key == "+") {
        return KeyAction::ZoomIn;
    }
    if ctrl && matches!(key, "-" | "_") {
        return KeyAction::ZoomOut;
    }
    KeyAction::Send
}

/// Whole rows for `delta_px` of wheel movement plus the carried `rest_px`,
/// and the new rest. Negative scrolls up.
pub fn wheel_rows(rest_px: f32, delta_px: f32, row_height: f32) -> (i32, f32) {
    let total = rest_px + delta_px;
    let rows = (total / row_height.max(1.0)).trunc();
    (rows as i32, total - rows * row_height.max(1.0))
}

/// Top and height of the scrollbar thumb in a track `track` px high, or
/// `None` when everything fits.
pub fn scrollbar_thumb(sb: &Scrollbar, track: f32) -> Option<(f32, f32)> {
    if sb.total_rows <= sb.viewport_rows || sb.total_rows == 0 {
        return None;
    }
    let height = (track * sb.viewport_rows as f32 / sb.total_rows as f32).max(SCROLLBAR_MIN_THUMB).min(track);
    let max_offset = (sb.total_rows - sb.viewport_rows) as f32;
    let top = (track - height) * (sb.offset as f32).min(max_offset) / max_offset;
    Some((top, height))
}

/// The font family for the terminal setting, falling back to a monospace
/// face Windows ships when the chosen one is not installed (Stage 1A
/// ruling: Cascadia Mono, then Consolas; "monospace" is Consolas).
pub fn terminal_font_family(choice: TerminalFontFamily, installed: &[String]) -> String {
    let wanted = match choice {
        TerminalFontFamily::Monospace => "Consolas",
        other => other.label(),
    };
    for family in [wanted, "Cascadia Mono", "Consolas"] {
        if installed.iter().any(|f| f.eq_ignore_ascii_case(family)) {
            return family.to_string();
        }
    }
    "Consolas".to_string()
}

/// Settings the view draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FontSettings {
    family: TerminalFontFamily,
    size: f64,
    line_height: f64,
}

pub struct TerminalView {
    workspace: Workspace,
    id: SessionId,
    terminal: TerminalHandle,
    focus: FocusHandle,
    colors: TerminalColors,
    /// The settings last seen; a change resets the per-tab zoom
    /// (`_onSettingsChanged`).
    settings: FontSettings,
    font: Font,
    /// This tab's font size (`_fontSize`): the setting until zoomed.
    font_size: f64,
    metrics: Option<(f64, TerminalMetrics)>,
    /// The grid last sent to the session; shared with the paint pass that
    /// measures the real bounds.
    grid: Rc<Cell<Option<(u16, u16)>>>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    wheel_rest: f32,
    active: bool,
    _events: Task<()>,
}

impl TerminalView {
    pub fn new(workspace: Workspace, id: SessionId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let terminal = workspace.terminal(id).expect("the tab's session is open");
        let settings = read_font_settings(&workspace);
        let family = terminal_font_family(settings.family, &window.text_system().all_font_names());
        let colors = cx.global::<Theme>().terminal_colors();
        terminal.set_colors(colors.clone());

        let mut events = workspace.subscribe();
        let task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let redraw = match event {
                    WorkspaceEvent::FrameReady { id: e } | WorkspaceEvent::StateChanged { id: e, .. } => e == id,
                    WorkspaceEvent::Closed { id: e } if e == id => break,
                    _ => false,
                };
                if redraw && this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        // FollowAppTheme: a theme or terminal-mode change recolours every
        // open terminal (handoff 11).
        cx.observe_global::<Theme>(|this: &mut Self, cx| {
            let colors = cx.global::<Theme>().terminal_colors();
            if colors != this.colors {
                this.terminal.set_colors(colors.clone());
                this.colors = colors;
                cx.notify();
            }
        })
        .detach();

        TerminalView {
            workspace,
            id,
            terminal,
            focus: cx.focus_handle(),
            colors,
            settings,
            font: gpui::font(family),
            font_size: clamp_font_size(settings.size),
            metrics: None,
            grid: Rc::new(Cell::new(None)),
            bounds: Rc::new(Cell::new(Bounds::default())),
            wheel_rest: 0.0,
            active: true,
            _events: task,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Only the tab its pane shows is a foreground terminal; a hidden one
    /// keeps reading output but publishes no frames.
    pub fn set_active(&mut self, active: bool) {
        if active != self.active {
            self.active = active;
            self.terminal.set_visible(active);
        }
    }

    #[cfg(test)]
    pub fn is_active(&self) -> bool {
        self.active
    }

    #[cfg(test)]
    pub fn font_size(&self) -> f64 {
        self.font_size
    }

    pub fn zoom(&mut self, steps: i32, cx: &mut Context<Self>) {
        let next = zoom_font_size(self.font_size, steps);
        if next != self.font_size {
            self.font_size = next;
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = &k.modifiers;
        let mods = Mods { ctrl: m.control, alt: m.alt, shift: m.shift, meta: m.platform };
        match terminal_key_action(&k.key, mods) {
            KeyAction::ZoomIn => self.zoom(1, cx),
            KeyAction::ZoomOut => self.zoom(-1, cx),
            KeyAction::Swallow => {}
            KeyAction::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.terminal.paste(text);
                }
            }
            KeyAction::Send => {
                if let Some(input) = key_input_from_keystroke(k) {
                    self.terminal.key(input);
                }
            }
        }
        cx.stop_propagation();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, m)) = self.metrics else { return };
        let row_h = f32::from(m.cell_height);
        // gpui reports positive y for scrolling up; Flutter's dy is the
        // opposite, and the terminal wants negative for up.
        let dy_px = match event.delta {
            ScrollDelta::Lines(d) => -d.y * WHEEL_PX_PER_LINE,
            ScrollDelta::Pixels(d) => -f32::from(d.y),
        };
        let mo = event.modifiers;
        if (mo.control || mo.platform) && mo.shift {
            // `_handlePointerSignal`: Ctrl+Shift+wheel zooms one step per event.
            if dy_px < 0.0 {
                self.zoom(1, cx);
            } else if dy_px > 0.0 {
                self.zoom(-1, cx);
            }
            return;
        }
        let (rows, rest) = wheel_rows(self.wheel_rest, dy_px, row_h);
        self.wheel_rest = rest;
        if rows == 0 {
            return;
        }
        let origin = self.bounds.get().origin;
        let at = GridPoint {
            col: ((f32::from(event.position.x - origin.x) - PADDING) / f32::from(m.cell_width)).max(0.0) as u16,
            row: ((f32::from(event.position.y - origin.y) - PADDING) / row_h).max(0.0) as u16,
        };
        let mods = Mods { ctrl: mo.control, alt: mo.alt, shift: mo.shift, meta: mo.platform };
        self.terminal.wheel(rows, at, mods);
        window.refresh();
    }

    fn metrics(&mut self, window: &mut Window) -> TerminalMetrics {
        match self.metrics {
            Some((size, m)) if size == self.font_size => m,
            _ => {
                let lh = clamp_line_height(self.settings.line_height) as f32;
                let m = measure_cell(window, &self.font.family, self.font_size as f32, lh);
                self.metrics = Some((self.font_size, m));
                m
            }
        }
    }

    fn sync_settings(&mut self, window: &mut Window) {
        let now = read_font_settings(&self.workspace);
        if now != self.settings {
            if now.family != self.settings.family {
                self.font = gpui::font(terminal_font_family(now.family, &window.text_system().all_font_names()));
            }
            self.settings = now;
            self.font_size = clamp_font_size(now.size);
            self.metrics = None;
        }
    }
}

fn read_font_settings(workspace: &Workspace) -> FontSettings {
    let settings = workspace.settings();
    let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
    let s = settings.get();
    FontSettings {
        family: s.nexus_terminal_font_family,
        size: s.nexus_terminal_font_size,
        line_height: s.nexus_terminal_line_height,
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_settings(window);
        let metrics = self.metrics(window);
        let frame = self.terminal.frame();
        let focused = self.focus.is_focused(window);
        let thumb_color = cx.global::<Theme>().palette().input_border.with_alpha(0.8).hsla();
        let bg = self.colors.background;

        // The real bounds are known at paint; resize the session there.
        let (grid, bounds_cell) = (self.grid.clone(), self.bounds.clone());
        let (workspace, id) = (self.workspace.clone(), self.id);
        let sizer = canvas(
            move |bounds, _, _| {
                bounds_cell.set(bounds);
                if let Some(next) = grid_size(bounds.size, px(PADDING), &metrics)
                    && grid.get() != Some(next)
                {
                    grid.set(Some(next));
                    workspace.resize(
                        id,
                        next.0,
                        next.1,
                        f32::from(metrics.cell_width).round() as u32,
                        f32::from(metrics.cell_height) as u32,
                    );
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        let thumb = scrollbar_thumb(&frame.scrollbar, f32::from(self.bounds.get().size.height));
        div()
            .id(("terminal-view", self.id.0))
            .relative()
            .size_full()
            .bg(gpui::rgb((u32::from(bg.0) << 16) | (u32::from(bg.1) << 8) | u32::from(bg.2)))
            .track_focus(&self.focus)
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.on_key(e, cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, window, cx| this.on_scroll(e, window, cx)))
            .child(sizer)
            .child(div().size_full().p(px(PADDING)).child(terminal_element(
                frame,
                self.colors.clone(),
                metrics,
                focused,
                self.font.clone(),
                px(self.font_size as f32),
            )))
            // `thumbVisibility: _isFocused`.
            .when_some(thumb.filter(|_| focused), |d, (top, height)| {
                d.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(px(top))
                        .w(px(SCROLLBAR_WIDTH))
                        .h(px(height))
                        .rounded(px(SCROLLBAR_RADIUS))
                        .bg(thumb_color),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    const M: TerminalMetrics = TerminalMetrics { cell_width: px(8.0), cell_height: px(18.0) };

    #[test]
    fn grid_size_is_none_below_one_cell() {
        assert_eq!(grid_size(size(px(0.0), px(0.0)), px(PADDING), &M), None);
        // 16 px of padding plus 7.9 px: no whole column.
        assert_eq!(grid_size(size(px(23.9), px(500.0)), px(PADDING), &M), None);
        assert_eq!(grid_size(size(px(500.0), px(33.9)), px(PADDING), &M), None);
        assert_eq!(grid_size(size(px(24.0), px(34.0)), px(PADDING), &M), Some((1, 1)));
    }

    #[test]
    fn grid_size_counts_whole_cells() {
        assert_eq!(grid_size(size(px(816.0), px(376.0)), px(PADDING), &M), Some((100, 20)));
        assert_eq!(grid_size(size(px(823.9), px(393.9)), px(PADDING), &M), Some((100, 20)), "partial cells drop");
    }

    #[test]
    fn zoom_steps_and_clamps_like_dart() {
        // `_zoomIn` / `_zoomOut`: +/- 1 pt, clamp(8, 36).
        assert_eq!(zoom_font_size(14.0, 1), 15.0);
        assert_eq!(zoom_font_size(14.0, -1), 13.0);
        assert_eq!(zoom_font_size(36.0, 1), 36.0);
        assert_eq!(zoom_font_size(8.0, -1), 8.0);
        assert_eq!(zoom_font_size(35.5, 1), 36.0);
    }

    #[test]
    fn font_size_clamps_to_8_36() {
        assert_eq!(clamp_font_size(4.0), 8.0);
        assert_eq!(clamp_font_size(99.0), 36.0);
        assert_eq!(clamp_font_size(14.0), 14.0);
        assert_eq!(clamp_line_height(0.1), 0.8);
        assert_eq!(clamp_line_height(3.0), 2.0);
    }

    fn mods(ctrl: bool, shift: bool, alt: bool) -> Mods {
        Mods { ctrl, shift, alt, meta: false }
    }

    #[test]
    fn terminal_keys_follow_dart() {
        assert_eq!(terminal_key_action("=", mods(true, true, false)), KeyAction::ZoomIn);
        assert_eq!(terminal_key_action("+", mods(true, false, false)), KeyAction::ZoomIn);
        // Plain Ctrl+= is not a zoom key in Dart; it goes to the program.
        assert_eq!(terminal_key_action("=", mods(true, false, false)), KeyAction::Send);
        assert_eq!(terminal_key_action("-", mods(true, false, false)), KeyAction::ZoomOut);
        assert_eq!(terminal_key_action("-", mods(true, true, false)), KeyAction::ZoomOut);
        assert_eq!(terminal_key_action("v", mods(true, false, false)), KeyAction::Paste);
        assert_eq!(terminal_key_action("insert", mods(false, true, false)), KeyAction::Paste);
        for (k, m) in [
            ("tab", mods(true, false, false)),
            ("w", mods(true, false, false)),
            ("pageup", mods(true, true, false)),
            ("5", mods(false, false, true)),
            ("h", mods(false, false, true)),
            ("l", mods(false, false, true)),
            ("space", mods(true, true, false)),
        ] {
            assert_eq!(terminal_key_action(k, m), KeyAction::Swallow, "{k}");
        }
        for (k, m) in [("c", mods(true, false, false)), ("a", mods(false, false, false)), ("x", mods(false, false, true))] {
            assert_eq!(terminal_key_action(k, m), KeyAction::Send, "{k}");
        }
    }

    #[test]
    fn wheel_rows_carry_the_remainder() {
        // One notch is 3 lines = 60 px; at 18 px rows that is 3 rows, 6 px left.
        assert_eq!(wheel_rows(0.0, 60.0, 18.0), (3, 6.0));
        assert_eq!(wheel_rows(6.0, 12.0, 18.0), (1, 0.0));
        assert_eq!(wheel_rows(0.0, -60.0, 18.0), (-3, -6.0));
    }

    #[test]
    fn scrollbar_thumb_tracks_the_offset() {
        let sb = |total, vp, offset| Scrollbar { total_rows: total, viewport_rows: vp, offset };
        assert_eq!(scrollbar_thumb(&sb(20, 20, 0), 400.0), None);
        assert_eq!(scrollbar_thumb(&sb(100, 25, 75), 400.0), Some((300.0, 100.0)));
        assert_eq!(scrollbar_thumb(&sb(100, 25, 0), 400.0), Some((0.0, 100.0)));
        // Very long scrollback: the thumb keeps its minimum length.
        assert_eq!(scrollbar_thumb(&sb(100_000, 20, 0), 400.0).unwrap().1, 18.0);
    }

    #[test]
    fn missing_fonts_fall_back_to_windows_monospace() {
        let installed = vec!["Consolas".to_string(), "Cascadia Mono".to_string()];
        assert_eq!(terminal_font_family(TerminalFontFamily::JetbrainsMono, &installed), "Cascadia Mono");
        assert_eq!(terminal_font_family(TerminalFontFamily::Monospace, &installed), "Consolas");
    }
}
