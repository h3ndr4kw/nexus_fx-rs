//! One tab's terminal (`ssh_tab_view.dart` and `packages/xterm`
//! `terminal_view.dart`, commit 313ba7f): sizes its session to the grid
//! that fits, sends keys, scrolls with the wheel, zooms per tab.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use std::time::Duration;

use gpui::{
    App, Bounds, ClickEvent, ClipboardItem, Context, EventEmitter, FocusHandle, Font, InteractiveElement, IntoElement,
    KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, ScrollDelta, ScrollEvent, SharedString, Size, StatefulInteractiveElement, Styled, Task, Window, canvas,
    div, prelude::FluentBuilder, px, svg,
};
use nexus_core::connection::ConnectionStatus;
use nexus_core::connection::end::SessionEnd;
use nexus_core::settings::TerminalFontFamily;
use nexus_core::terminal::actor::TerminalHandle;
use nexus_core::terminal::frame::{Frame, Scrollbar};
use nexus_core::terminal::input::{Mods, MouseButton as TermButton, MouseInput, MouseKind};
use nexus_core::terminal::{GridPoint, Scroll, SelectionRequest, TerminalColors};
use nexus_core::workspace::{SessionId, Workspace, WorkspaceEvent};

use crate::terminal::find::FindBar;
use crate::assets::IconName;
use crate::shell::root::Root;
use crate::shell::toast::ToastKind;
use crate::terminal::element::{TerminalMetrics, measure_cell, terminal_element};
use crate::terminal::end_overlay::{EndChoice, EndKeyAction, default_choice, end_key, render_end_overlay};
use crate::terminal::gestures::{ClipboardKey, Gesture, GestureEffect, SelectionTracker, clipboard_key};
use crate::terminal::key_map::key_input_from_keystroke;
use crate::theme::Theme;
use crate::theme::palette::Rgba8;
use crate::widgets::menu::{MenuItem, show_popup_menu};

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
    /// Opens the find bar.
    Find,
    ZoomIn,
    ZoomOut,
    /// Back to the font size setting (`_zoomReset`).
    ZoomReset,
    /// Taken by the view, never sent (`_handleKeyEvent` returns handled).
    Swallow,
    Send,
}

/// `_SshTabViewState._handleKeyEvent` minus the clipboard keys
/// ([`clipboard_key`], checked first) and the session-stopped prompt. Plain Ctrl+0 never reaches here:
/// the global handler takes it for the sidebar first (main_screen.dart
/// 312-314 only when Shift and Alt are up), so Ctrl+Shift+0 and Ctrl+Alt+0
/// reset the zoom.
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
    // Ctrl+Shift+Space toggles the command pane.
    if ctrl && shift && key == "space" {
        return KeyAction::Swallow;
    }
    // Ctrl+F / Ctrl+Shift+F: find in the buffer; not sent to the shell.
    if ctrl && !alt && key == "f" {
        return KeyAction::Find;
    }
    if ctrl && matches!(key, "0" | ")") {
        return KeyAction::ZoomReset;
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

/// Dart `_weight`: the setting cut down to a hundred, 100 to 900.
pub fn terminal_font_weight(setting: i64) -> gpui::FontWeight {
    gpui::FontWeight(((setting / 100).clamp(1, 9) * 100) as f32)
}

/// Wheel movement with the "Scroll Speed" setting: Dart's scroll handler
/// applies it only while a program owns the screen; the scrollback scrolls
/// as before.
pub fn wheel_delta(delta_px: f32, speed: f32, alt_screen: bool) -> f32 {
    if alt_screen { delta_px * speed } else { delta_px }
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

/// Scroll offset (rows from the top) after dragging the thumb `dy` px from
/// where it was grabbed at `start_offset`.
pub fn thumb_drag_offset(sb: &Scrollbar, track: f32, start_offset: usize, dy: f32) -> usize {
    let Some((_, height)) = scrollbar_thumb(sb, track) else {
        return 0;
    };
    let max_offset = sb.total_rows - sb.viewport_rows;
    let travel = (track - height).max(1.0);
    let next = start_offset as f32 + dy * max_offset as f32 / travel;
    (next.round().max(0.0) as usize).min(max_offset)
}

/// Rows a click on the track at `y` scrolls: Flutter's
/// `handleTrackTapDown` pages towards the click by
/// `ScrollIncrementType.page` (0.8 of the viewport). Negative is up.
pub fn track_click_rows(sb: &Scrollbar, track: f32, y: f32) -> i32 {
    let Some((top, _)) = scrollbar_thumb(sb, track) else {
        return 0;
    };
    let page = ((sb.viewport_rows as f32 * 0.8).trunc() as i32).max(1);
    if y > top { page } else { -page }
}

/// The font family for the terminal setting, falling back to a monospace
/// face Windows ships when the chosen one is not installed (Stage 1A
/// ruling: Cascadia Mono, then Consolas; "monospace" is Consolas), or one
/// that Linux ships.
pub fn terminal_font_family(choice: TerminalFontFamily, installed: &[String]) -> String {
    let wanted = match choice {
        TerminalFontFamily::Monospace => "Consolas",
        other => other.label(),
    };
    for family in [wanted, "Cascadia Mono", "Consolas", "DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono"] {
        if installed.iter().any(|f| f.eq_ignore_ascii_case(family)) {
            return family.to_string();
        }
    }
    "Consolas".to_string()
}

/// Where a tab is in its connection's life (`ssh_tab_view.dart`
/// `_isConnecting` / `_error` / `_endInfo` / `_loginError`, commit b9040a3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabPhase {
    Connecting,
    Connected,
    /// Dropped before it ever connected: the red bar with Retry and Close Tab.
    FailedBanner(String),
    /// The overlay covers the terminal: the session ended after connecting
    /// (`end`), or a connect failed (`error`, shown in the red box).
    Ended { end: Option<SessionEnd>, error: Option<String> },
}

/// The `connectionState` and `connectFailure` listeners: a failed connect is
/// the overlay with its error; an end after the tab was ever connected is
/// the overlay with how it ended; a drop before that is the banner
/// "Disconnected from <host>". With `nexus_auto_close_tab_on_disconnect`
/// the core closes the session itself and the page drops the tab on `Closed`.
pub fn next_phase(phase: &TabPhase, status: &ConnectionStatus, was_connected: bool, host: &str) -> TabPhase {
    match status {
        ConnectionStatus::Connecting => TabPhase::Connecting,
        ConnectionStatus::Connected { .. } => TabPhase::Connected,
        ConnectionStatus::Failed { message } => TabPhase::Ended { end: None, error: Some(message.clone()) },
        // The failed connect's own end: its error stays.
        ConnectionStatus::Stopped { .. } if matches!(phase, TabPhase::Ended { error: Some(_), .. }) => phase.clone(),
        ConnectionStatus::Stopped { end } if was_connected => TabPhase::Ended { end: Some(end.clone()), error: None },
        ConnectionStatus::Stopped { .. } if matches!(phase, TabPhase::Ended { .. }) => phase.clone(),
        ConnectionStatus::Stopped { .. } => TabPhase::FailedBanner(format!("Disconnected from {host}")),
    }
}

/// `_onLogFailure`'s two snack bar texts.
pub fn log_failed_text(label: &str, error: &str, disk_full: bool) -> String {
    if disk_full {
        format!("Disk full: session log for {label} stopped. The session is still running.")
    } else {
        format!("Session log stopped: {error}")
    }
}

/// What a terminal asks its page to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    /// The menu's Fullscreen or Exit Fullscreen.
    ToggleFullscreen,
    /// `widget.onClose`: Close Tab on the banner or on the session-end overlay.
    CloseTab,
    /// The session's log started, moved or stopped: what shows it (the
    /// status bar's badge) is drawn again.
    LogChanged,
}

/// What a file action of the terminal's menu reports (`_reportFileResult`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileNotice {
    Saved(PathBuf),
    SaveFailed(String),
    AlreadyLogging(PathBuf),
    LogChanged(PathBuf),
    LogChangeFailed(String),
    LogStopped(PathBuf),
    LogStopFailed(String),
    LogPathCopied(PathBuf),
}

/// The line written above the prompt: green with a check mark, or red with
/// a cross for a failure.
pub fn notice_text(notice: &FileNotice) -> String {
    let (ok, text) = match notice {
        FileNotice::Saved(path) => (true, format!("Terminal output saved to {}", path.display())),
        FileNotice::SaveFailed(e) => (false, format!("Failed to save terminal output: {e}")),
        FileNotice::AlreadyLogging(path) => (true, format!("Already logging to {}", path.display())),
        FileNotice::LogChanged(path) => (true, format!("Session log now goes to {}", path.display())),
        FileNotice::LogChangeFailed(e) => (false, format!("Failed to change the log file: {e}")),
        FileNotice::LogStopped(path) => (true, format!("Session logging stopped. Log kept at {}", path.display())),
        FileNotice::LogStopFailed(e) => (false, format!("Failed to stop logging: {e}")),
        FileNotice::LogPathCopied(path) => (true, format!("Log path copied: {}", path.display())),
    };
    if ok { format!("\x1b[32m\u{2714} {text}") } else { format!("\x1b[31m\u{2716} {text}") }
}

/// The menu's log item: it changes the log file, or starts one.
pub fn log_menu_label(logging: bool) -> &'static str {
    if logging { "Change Log File..." } else { "Start Logging to File..." }
}

/// The file rows of the terminal's menu, in Dart's order: Stop Logging and
/// Copy Session Log Path only while the session is logged.
pub fn file_menu_labels(logging: bool) -> Vec<&'static str> {
    let mut labels = vec!["Save Output to File..."];
    if logging {
        labels.push("Copy Session Log Path");
    }
    labels.push(log_menu_label(logging));
    if logging {
        labels.push("Stop Logging");
    }
    labels
}

/// Settings the view draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FontSettings {
    family: TerminalFontFamily,
    size: f64,
    line_height: f64,
    weight: i64,
    bold_weight: i64,
    cell_width: f64,
    scroll_speed: f64,
}

/// The terminal's font at its normal weight.
fn terminal_font(settings: &FontSettings, window: &Window) -> Font {
    let mut font = gpui::font(terminal_font_family(settings.family, &window.text_system().all_font_names()));
    font.weight = terminal_font_weight(settings.weight);
    font
}

pub struct TerminalView {
    workspace: Workspace,
    /// The find bar, while it is open.
    pub(super) find: Option<FindBar>,
    /// Whether this one fills the screen; `None` on a page without session
    /// fullscreen, where the menu has no entry for it.
    fullscreen: Option<bool>,
    id: SessionId,
    pub(super) terminal: TerminalHandle,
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
    /// Thumb drag in progress: pointer y where it started and the offset then.
    drag: Option<(f32, usize)>,
    selection: SelectionTracker,
    active: bool,
    phase: TabPhase,
    /// A log change or stop is under way; a second one waits for it.
    log_busy: bool,
    /// The overlay button Enter runs (`_endChoice`).
    end_choice: EndChoice,
    /// `_wasEverConnected`.
    was_connected: bool,
    /// `connection.currentHost`, for the banner.
    host: String,
    _events: Task<()>,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl TerminalView {
    pub fn new(workspace: Workspace, id: SessionId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let terminal = workspace.terminal(id).expect("the tab's session is open");
        // Subscribed before the state is read: a session that ends in
        // between is then seen at least once, by the read or by its event.
        let mut events = workspace.subscribe();
        let status = workspace.status(id);
        let workspace_for_host = workspace.clone();
        let settings = read_font_settings(&workspace);
        let font = terminal_font(&settings, window);
        let colors = cx.global::<Theme>().terminal_colors();
        terminal.set_colors(colors.clone());

        let task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let alive = match event {
                    WorkspaceEvent::FrameReady { id: e } if e == id => this.update(cx, |_, cx| cx.notify()),
                    WorkspaceEvent::StateChanged { id: e, status } if e == id => {
                        this.update(cx, |view, cx| view.on_status(&status, cx))
                    }
                    WorkspaceEvent::Closed { id: e } if e == id => break,
                    _ => Ok(()),
                };
                if alive.is_err() {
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
            fullscreen: None,
            find: None,
            id,
            terminal,
            focus: cx.focus_handle(),
            colors,
            settings,
            font,
            font_size: clamp_font_size(settings.size),
            metrics: None,
            grid: Rc::new(Cell::new(None)),
            bounds: Rc::new(Cell::new(Bounds::default())),
            wheel_rest: 0.0,
            drag: None,
            selection: SelectionTracker::default(),
            active: true,
            phase: TabPhase::Connecting,
            log_busy: false,
            end_choice: EndChoice::Restart,
            // The view is made when its tab is first shown; the session may
            // have connected, and ended, before that.
            was_connected: workspace_for_host.ever_connected(id),
            host: session_host(&workspace_for_host, id),
            _events: task,
        }
        .with_status(status)
    }

    /// The status at the time the view is made (events only carry changes).
    fn with_status(mut self, status: Option<ConnectionStatus>) -> Self {
        if let Some(status) = status {
            self.apply_status(&status);
        }
        self
    }

    fn apply_status(&mut self, status: &ConnectionStatus) {
        if matches!(status, ConnectionStatus::Connected { .. }) {
            self.was_connected = true;
        }
        let next = next_phase(&self.phase, status, self.was_connected, &self.host);
        // A new overlay starts on its default button.
        if let TabPhase::Ended { error, .. } = &next
            && next != self.phase
        {
            self.end_choice = default_choice(error.is_some());
        }
        self.phase = next;
    }

    fn on_status(&mut self, status: &ConnectionStatus, cx: &mut Context<Self>) {
        self.apply_status(status);
        cx.notify();
    }

    #[cfg(test)]
    pub fn phase(&self) -> &TabPhase {
        &self.phase
    }

    #[cfg(test)]
    pub fn end_choice(&self) -> EndChoice {
        self.end_choice
    }

    /// The pointer came onto an overlay button.
    pub(crate) fn choose_end(&mut self, choice: EndChoice, cx: &mut Context<Self>) {
        if self.end_choice != choice {
            self.end_choice = choice;
            cx.notify();
        }
    }

    /// An overlay button was clicked, or Enter ran the chosen one.
    pub(crate) fn run_end_choice(&mut self, choice: EndChoice, cx: &mut Context<Self>) {
        match choice {
            EndChoice::Restart => self.restart(cx),
            EndChoice::CloseTab => cx.emit(TerminalEvent::CloseTab),
        }
    }

    /// `_restartSession` (R, Retry): the core writes the `[SYS]` line and
    /// reports Connecting; a session that is not stopped is left alone.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if self.workspace.restart_session(self.id).is_ok() {
            self.phase = TabPhase::Connecting;
            cx.notify();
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

    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        let next = clamp_font_size(self.settings.size);
        if next != self.font_size {
            self.font_size = next;
            cx.notify();
        }
    }

    fn track_height(&self) -> f32 {
        f32::from(self.bounds.get().size.height)
    }

    /// Mouse down on the scrollbar track: grab the thumb or page.
    fn on_track_down(&mut self, e: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        let sb = self.terminal.frame().scrollbar;
        let track = self.track_height();
        let y = f32::from(e.position.y - self.bounds.get().origin.y);
        let Some((top, height)) = scrollbar_thumb(&sb, track) else {
            return;
        };
        if (top..=top + height).contains(&y) {
            self.drag = Some((f32::from(e.position.y), sb.offset));
        } else {
            self.terminal.scroll(Scroll::Lines(track_click_rows(&sb, track, y)));
            window.refresh();
        }
    }

    fn on_drag_move(&mut self, e: &MouseMoveEvent, window: &mut Window) {
        let Some((start_y, start_offset)) = self.drag else {
            if e.pressed_button == Some(MouseButton::Left)
                && let Some(at) = self.grid_point(e.position)
            {
                let effect = self.selection.on(Gesture::Drag(at), self.terminal.frame().mouse_reporting);
                self.apply(effect, at, e.modifiers, window);
            }
            return;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let sb = self.terminal.frame().scrollbar;
        let row = thumb_drag_offset(&sb, self.track_height(), start_offset, f32::from(e.position.y) - start_y);
        self.terminal.scroll(Scroll::ToRow(row));
        window.refresh();
    }

    /// The cell under `pos`, clamped to the grid.
    fn grid_point(&self, pos: Point<Pixels>) -> Option<GridPoint> {
        let (_, m) = self.metrics?;
        let (cols, rows) = self.grid.get()?;
        let origin = self.bounds.get().origin;
        let cell = |p: Pixels, o: Pixels, size: Pixels, n: u16| {
            ((f32::from(p - o) - PADDING) / f32::from(size).max(1.0)).floor().clamp(0.0, f32::from(n - 1)) as u16
        };
        Some(GridPoint {
            col: cell(pos.x, origin.x, m.cell_width, cols),
            row: cell(pos.y, origin.y, m.cell_height, rows),
        })
    }

    /// Carries out a gesture's selection change and mouse report.
    fn apply(&mut self, effect: GestureEffect, at: GridPoint, m: Modifiers, window: &mut Window) {
        if let Some(request) = effect.select {
            self.set_selection(request);
        }
        if let Some(kind) = effect.report {
            self.terminal.mouse(MouseInput { kind, at, mods: mods_of(m) });
        }
        if effect != GestureEffect::default() {
            window.refresh();
        }
    }

    fn set_selection(&mut self, request: SelectionRequest) {
        self.terminal.select(request);
    }

    /// `_controller.selection != null`, read live from the published frame
    /// so a selection the engine dropped (erase, alt screen, resize) counts
    /// as gone.
    pub fn has_selection(&self) -> bool {
        frame_has_selection(&self.terminal.frame())
    }

    fn on_left_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(at) = self.grid_point(e.position) else {
            return;
        };
        let clicks = e.click_count.min(u8::MAX as usize) as u8;
        let effect = self.selection.on(Gesture::Down { at, clicks }, self.terminal.frame().mouse_reporting);
        self.apply(effect, at, e.modifiers, window);
    }

    fn on_left_up(&mut self, e: &MouseUpEvent, window: &mut Window) {
        self.drag = None;
        let effect = self.selection.on(Gesture::Up, self.terminal.frame().mouse_reporting);
        match self.grid_point(e.position) {
            Some(at) => self.apply(effect, at, e.modifiers, window),
            // No grid yet: nothing to report a release at.
            None => {
                self.apply(GestureEffect { report: None, ..effect }, GridPoint { col: 0, row: 0 }, e.modifiers, window)
            }
        }
    }

    /// Right button: a program tracking the mouse gets the click; otherwise
    /// the context menu opens (`onSecondaryTapDown`).
    fn on_right_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.terminal.frame().mouse_reporting {
            if let Some(at) = self.grid_point(e.position) {
                let kind = MouseKind::Press(TermButton::Right);
                self.terminal.mouse(MouseInput { kind, at, mods: mods_of(e.modifiers) });
            }
            return;
        }
        self.context_menu(e.position, window, cx);
    }

    fn on_right_up(&mut self, e: &MouseUpEvent) {
        if self.terminal.frame().mouse_reporting
            && let Some(at) = self.grid_point(e.position)
        {
            let kind = MouseKind::Release(TermButton::Right);
            self.terminal.mouse(MouseInput { kind, at, mods: mods_of(e.modifiers) });
        }
    }

    /// `_copySelection`: the selected text to the clipboard (selection kept).
    fn copy_selection(&self, cx: &mut Context<Self>) {
        let terminal = self.terminal.clone();
        cx.spawn(async move |_, cx| {
            if let Some(text) = terminal.selection_text().await.filter(|t| !t.is_empty()) {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    /// `_pasteFromClipboard`: false when the clipboard has no text.
    pub(crate) fn paste_clipboard(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()).filter(|t| !t.is_empty()) else {
            return false;
        };
        self.terminal.paste(text);
        self.set_selection(SelectionRequest::Clear);
        self.terminal.scroll(Scroll::Bottom);
        true
    }

    /// `_pasteSelection`: the selection sent as input; the clipboard is
    /// left alone.
    fn paste_selection(&mut self, cx: &mut Context<Self>) {
        let terminal = self.terminal.clone();
        cx.spawn(async move |this, cx| {
            if let Some(text) = terminal.selection_text().await.filter(|t| !t.is_empty()) {
                let _ = this.update(cx, |this, cx| {
                    this.terminal.paste(text);
                    this.set_selection(SelectionRequest::Clear);
                    this.terminal.scroll(Scroll::Bottom);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn clear_buffer(&mut self, cx: &mut Context<Self>) {
        self.terminal.clear();
        self.set_selection(SelectionRequest::Clear);
        cx.notify();
    }

    /// `_reportFileResult`: the result of a file action, above the prompt.
    fn report(workspace: &Workspace, id: SessionId, notice: FileNotice) {
        workspace.write_notice(id, &notice_text(&notice));
    }

    /// `_safeHostName`: the tab's label, else its host.
    fn file_label(&self) -> String {
        self.workspace.session_label(self.id).filter(|label| !label.trim().is_empty()).unwrap_or_else(|| self.host.clone())
    }

    /// `_saveTerminalOutputToFile`: the whole buffer, scrollback included,
    /// to a file the user picks. The text is read before the dialog opens,
    /// so output arriving while it is open is left out. A cancelled dialog
    /// writes and reports nothing.
    pub(crate) fn save_output(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let (workspace, id) = (self.workspace.clone(), self.id);
        let name = nexus_core::session_log::suggested_output_name(&self.file_label(), chrono::Local::now().naive_local());
        cx.spawn(async move |_, cx| {
            let Some(text) = workspace.read_text(id, nexus_core::terminal::TextScope::ScreenAndScrollback).await else {
                return;
            };
            let directory = workspace.output_dialog_dir();
            let picked = cx.update(|cx| cx.prompt_for_new_path(&directory, Some(&name)));
            let notice = match picked.await {
                Ok(Ok(Some(path))) => match workspace.save_text(path, text).await {
                    Ok(path) => FileNotice::Saved(path),
                    Err(e) => FileNotice::SaveFailed(e.to_string()),
                },
                Ok(Err(e)) => FileNotice::SaveFailed(e.to_string()),
                // Cancelled: nothing is written or reported.
                _ => return,
            };
            Self::report(&workspace, id, notice);
        })
        .detach();
    }

    /// `_changeLogFile`: the session's log goes to a file the user picks,
    /// from now on; this also starts a log for a session that has none. The
    /// dialog starts at the current log's folder and name when there is one.
    fn change_log_file(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.log_busy {
            return;
        }
        let (workspace, id) = (self.workspace.clone(), self.id);
        let current = workspace.log_path(id);
        let directory = current
            .as_ref()
            .and_then(|path| path.parent())
            .filter(|dir| dir.is_dir())
            .map(|dir| dir.to_path_buf())
            .unwrap_or_else(|| workspace.output_dialog_dir());
        let name = current
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| nexus_core::session_log::suggested_log_name(&self.file_label(), chrono::Local::now().naive_local()));
        self.log_busy = true;
        cx.spawn(async move |this, cx| {
            let picked = cx.update(|cx| cx.prompt_for_new_path(&directory, Some(&name)));
            let notice = match picked.await {
                Ok(Ok(Some(path))) => {
                    let path = nexus_core::workspace::with_log_extension(path);
                    Some(match workspace.change_log_file(id, path.clone()).await {
                        Ok(true) => FileNotice::LogChanged(path),
                        Ok(false) => FileNotice::AlreadyLogging(path),
                        Err(e) => FileNotice::LogChangeFailed(e.to_string()),
                    })
                }
                Ok(Err(e)) => Some(FileNotice::LogChangeFailed(e.to_string())),
                // Cancelled: the log stays where it is and nothing is reported.
                _ => None,
            };
            if let Some(notice) = notice {
                Self::report(&workspace, id, notice);
            }
            let _ = this.update(cx, |this, cx| {
                this.log_busy = false;
                cx.emit(TerminalEvent::LogChanged);
            });
        })
        .detach();
    }

    /// `_stopLogging`: the log file is closed and kept.
    fn stop_logging(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.log_busy {
            return;
        }
        let (workspace, id) = (self.workspace.clone(), self.id);
        self.log_busy = true;
        cx.spawn(async move |this, cx| {
            match workspace.stop_logging(id).await {
                Ok(Some(path)) => Self::report(&workspace, id, FileNotice::LogStopped(path)),
                Ok(None) => {}
                Err(e) => Self::report(&workspace, id, FileNotice::LogStopFailed(e.to_string())),
            }
            let _ = this.update(cx, |this, cx| {
                this.log_busy = false;
                cx.emit(TerminalEvent::LogChanged);
            });
        })
        .detach();
    }

    /// The menu's Copy Session Log Path: the clipboard, and a line saying so.
    fn copy_log_path(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.workspace.log_path(self.id) {
            cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
            Self::report(&self.workspace, self.id, FileNotice::LogPathCopied(path));
        }
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = Some(on);
    }

    /// `_showContextMenu`.
    fn context_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let has_selection = self.has_selection();
        let run = |f: fn(&mut TerminalView, &mut Window, &mut Context<TerminalView>)| {
            let this = this.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |view, cx| f(view, window, cx));
            }) as Rc<dyn Fn(&mut Window, &mut App)>
        };
        let action = |label: &str, icon: IconName, shortcut: Option<&'static str>, on_click| MenuItem::Action {
            label: SharedString::from(label.to_string()),
            icon: Some(icon.file_path()),
            shortcut,
            enabled: true,
            danger: false,
            on_click,
        };
        type CopyCallback = Rc<dyn Fn(&mut Window, &mut App)>;
        let copy: CopyCallback = if has_selection {
            run(|v, _, cx| v.copy_selection(cx))
        } else {
            Rc::new(|window: &mut Window, cx: &mut App| {
                toast("No text selected to copy".into(), ToastKind::Info, 1, window, cx)
            })
        };
        let mut items = vec![
            action("Copy", IconName::Copy, Some("Ctrl+C"), copy),
            action(
                "Paste",
                IconName::Paste,
                Some("Ctrl+V"),
                run(|v, window, cx| {
                    if !v.paste_clipboard(cx) {
                        toast("Clipboard is empty".into(), ToastKind::Info, 1, window, cx);
                    }
                }),
            ),
            action(
                "Paste the selection",
                IconName::ContentPasteGo,
                Some("Alt+Insert"),
                run(|v, _, cx| v.paste_selection(cx)),
            ),
            MenuItem::Divider,
            action("Find...", IconName::Search, Some("Ctrl+F"), run(|v, window, cx| v.open_find(window, cx))),
            action(
                "Select All",
                IconName::SelectAll,
                Some("Ctrl+A"),
                run(|v, _, cx| {
                    v.set_selection(SelectionRequest::All);
                    cx.notify();
                }),
            ),
            action("Clear Buffer", IconName::ClearAll, None, run(|v, _, cx| v.clear_buffer(cx))),
        ];
        let logging = self.workspace.log_path(self.id).is_some();
        for label in file_menu_labels(logging) {
            type Handler = fn(&mut TerminalView, &mut Window, &mut Context<TerminalView>);
            let (icon, handler) = match label {
                "Save Output to File..." => (IconName::SaveAlt, Self::save_output as Handler),
                "Copy Session Log Path" => (IconName::DescriptionOutlined, Self::copy_log_path as Handler),
                "Stop Logging" => (IconName::StopCircleOutlined, Self::stop_logging as Handler),
                _ => (IconName::DriveFileMoveOutlined, Self::change_log_file as Handler),
            };
            items.push(action(label, icon, None, run(handler)));
        }
        if let Some(full) = self.fullscreen {
            let (label, icon) = if full { ("Exit Fullscreen", IconName::FullscreenExit) } else { ("Fullscreen", IconName::Fullscreen) };
            items.push(action(label, icon, Some("Ctrl+Shift+Enter"), run(|_, _, cx| cx.emit(TerminalEvent::ToggleFullscreen))));
        }
        items.extend([
            MenuItem::Divider,
            action("Zoom In", IconName::ZoomIn, Some("Ctrl++"), run(|v, _, cx| v.zoom(1, cx))),
            action("Zoom Out", IconName::ZoomOut, Some("Ctrl+-"), run(|v, _, cx| v.zoom(-1, cx))),
            action("Reset Zoom", IconName::RestartAlt, Some("Ctrl+0"), run(|v, _, cx| v.reset_zoom(cx))),
        ]);
        window.defer(cx, move |window, cx| show_popup_menu(window, cx, position, items));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let mods = mods_of(k.modifiers);
        cx.stop_propagation();
        if self.find.is_some() && k.key == "escape" && !k.modifiers.control && !k.modifiers.alt && !k.modifiers.shift {
            return self.close_find(window, cx);
        }
        if matches!(self.phase, TabPhase::Ended { .. }) {
            match end_key(&k.key, mods, self.end_choice) {
                Some(EndKeyAction::Run(choice)) => return self.run_end_choice(choice, cx),
                Some(EndKeyAction::Select(choice)) => return self.choose_end(choice, cx),
                None => {}
            }
        }
        let has_selection = self.has_selection();
        match clipboard_key(&k.key, mods, has_selection) {
            ClipboardKey::Copy | ClipboardKey::CopyAlways => {
                if has_selection {
                    self.copy_selection(cx);
                }
                return;
            }
            ClipboardKey::Paste => {
                self.paste_clipboard(cx);
                window.refresh();
                return;
            }
            ClipboardKey::PasteSelection => return self.paste_selection(cx),
            ClipboardKey::SelectAll => {
                self.set_selection(SelectionRequest::All);
                window.refresh();
                return;
            }
            ClipboardKey::None => {}
        }
        match terminal_key_action(&k.key, mods) {
            KeyAction::ZoomIn => self.zoom(1, cx),
            KeyAction::ZoomOut => self.zoom(-1, cx),
            KeyAction::ZoomReset => self.reset_zoom(cx),
            KeyAction::Swallow => {}
            KeyAction::Find => self.open_find(window, cx),
            // The connection is gone: nothing more is sent to it.
            KeyAction::Send if matches!(self.phase, TabPhase::Ended { .. }) => {}
            KeyAction::Send => {
                if let Some(input) = key_input_from_keystroke(k) {
                    self.terminal.key(input);
                }
            }
        }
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
        let dy_px = wheel_delta(dy_px, self.settings.scroll_speed as f32, self.terminal.frame().alt_screen);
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
        self.terminal.wheel(rows, at, mods_of(mo));
        window.refresh();
    }

    fn metrics(&mut self, window: &mut Window) -> TerminalMetrics {
        match self.metrics {
            Some((size, m)) if size == self.font_size => m,
            _ => {
                let lh = clamp_line_height(self.settings.line_height) as f32;
                let cell_width = self.settings.cell_width.clamp(0.8, 1.5) as f32;
                let m = measure_cell(window, &self.font, self.font_size as f32, lh, cell_width);
                self.metrics = Some((self.font_size, m));
                m
            }
        }
    }

    fn sync_settings(&mut self, window: &mut Window) {
        let now = read_font_settings(&self.workspace);
        if now != self.settings {
            if now.family != self.settings.family || now.weight != self.settings.weight {
                self.font = terminal_font(&now, window);
            }
            self.settings = now;
            self.font_size = clamp_font_size(now.size);
            self.metrics = None;
        }
    }
}

/// Whether any row of `frame` shows a selection.
pub fn frame_has_selection(frame: &Frame) -> bool {
    frame.lines.iter().any(|l| l.selection.is_some())
}

#[cfg(test)]
impl TerminalView {
    pub fn terminal(&self) -> &TerminalHandle {
        &self.terminal
    }

    /// The window position of the middle of the terminal area.
    pub fn center(&self) -> Point<Pixels> {
        self.bounds.get().center()
    }
}

fn mods_of(m: Modifiers) -> Mods {
    Mods { ctrl: m.control, alt: m.alt, shift: m.shift, meta: m.platform }
}

/// A toast on the window's root (`ScaffoldMessenger.showSnackBar`).
fn toast(text: SharedString, kind: ToastKind, secs: u64, window: &mut Window, cx: &mut App) {
    if let Some(Some(root)) = window.root::<Root>() {
        root.update(cx, |root, cx| root.show_toast(text, kind, Duration::from_secs(secs), cx));
    }
}

/// The host of the tab's profile; when the profile is gone (deleted, or
/// another sessions folder was opened), of the one the session was started
/// with.
fn session_host(workspace: &Workspace, id: SessionId) -> String {
    let Some(info) = workspace.open_sessions().into_iter().find(|s| s.id == id) else {
        // One of the File Explorer's terminals: no profile, only where it was started.
        return workspace.started_host(id).unwrap_or_default();
    };
    let now = {
        let sessions = workspace.sessions();
        let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.session(&info.profile_id).map(|p| p.host.clone())
    };
    now.or_else(|| workspace.started_host(id)).unwrap_or_default()
}

fn read_font_settings(workspace: &Workspace) -> FontSettings {
    let settings = workspace.settings();
    let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
    let s = settings.get();
    FontSettings {
        family: s.nexus_terminal_font_family,
        size: s.nexus_terminal_font_size,
        line_height: s.nexus_terminal_line_height,
        weight: s.nexus_terminal_font_weight,
        bold_weight: s.nexus_terminal_font_weight_bold,
        cell_width: s.nexus_terminal_cell_width,
        scroll_speed: s.nexus_terminal_scroll_speed,
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_settings(window);
        let metrics = self.metrics(window);
        let frame = self.terminal.frame();
        let focused = self.focus.is_focused(window);
        self.settle_find_focus(window, cx);
        self.follow_output(frame.output, cx);
        let current = self.current_match();
        let find_bar = self.find_bar(cx);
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
                        f32::from(metrics.cell_height).round() as u32,
                    );
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        let thumb = scrollbar_thumb(&frame.scrollbar, f32::from(self.bounds.get().size.height));
        let banner = match &self.phase {
            TabPhase::FailedBanner(text) => Some(self.failed_banner(text.clone(), cx)),
            _ => None,
        };
        let overlay = match self.phase.clone() {
            TabPhase::Ended { end, error } => {
                Some(render_end_overlay(self.id.0, end.as_ref(), error.as_deref(), self.end_choice, cx))
            }
            _ => None,
        };
        // No cursor under the overlay (`alwaysShowCursor: !_overlayVisible`);
        // the core hides it on the screen too.
        let frame = if overlay.is_some() && frame.cursor.is_some() {
            let mut hidden = (*frame).clone();
            hidden.cursor = None;
            std::sync::Arc::new(hidden)
        } else {
            frame
        };
        // The bar is beside the terminal, not in it: its keys are not the shell's.
        let terminal = div()
            .id(("terminal-view", self.id.0))
            .relative()
            .size_full()
            .bg(gpui::rgb((u32::from(bg.0) << 16) | (u32::from(bg.1) << 8) | u32::from(bg.2)))
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e, window, cx| this.on_left_down(e, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e, window, cx| this.on_right_down(e, window, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_key(e, window, cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, window, cx| this.on_scroll(e, window, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, _| this.on_drag_move(e, window)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e, window, _| this.on_left_up(e, window)))
            .on_mouse_up(MouseButton::Right, cx.listener(|this, e, _, _| this.on_right_up(e)))
            .child(sizer)
            .child(div().size_full().p(px(PADDING)).child(terminal_element(
                frame,
                self.colors.clone(),
                metrics,
                focused,
                self.font.clone(),
                terminal_font_weight(self.settings.bold_weight),
                px(self.font_size as f32),
                current,
            )))
            // `thumbVisibility: _isFocused`.
            // `interactive: true`: the track takes drags and page clicks.
            .when_some(thumb.filter(|_| focused), |d, (top, height)| {
                d.child(
                    div()
                        .id(("terminal-scrollbar", self.id.0))
                        .absolute()
                        .right_0()
                        .top_0()
                        .bottom_0()
                        .w(px(SCROLLBAR_WIDTH))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, e, window, cx| this.on_track_down(e, window, cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px(top))
                                .w(px(SCROLLBAR_WIDTH))
                                .h(px(height))
                                .rounded(px(SCROLLBAR_RADIUS))
                                .bg(thumb_color),
                        ),
                )
            })
            .children(banner)
            .children(overlay);
        div().relative().size_full().child(terminal).children(find_bar)
    }
}

impl TerminalView {
    /// The `_error` bar: `errorColor` at 0.9, 6/16 padding, an
    /// `error_outline` icon, the message in white 12 px monospace, then
    /// Retry and Close Tab (white on white 0.2, 12/4 padding, 12 px).
    fn failed_banner(&self, text: String, cx: &mut Context<Self>) -> gpui::AnyElement {
        let error = cx.global::<Theme>().palette().error;
        let button = |id: &'static str, label: &'static str| {
            div()
                .id((id, self.id.0))
                .flex_shrink_0()
                .px(px(12.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(Rgba8::WHITE.with_alpha(0.2).hsla())
                .text_color(Rgba8::WHITE.hsla())
                .text_size(px(12.0))
                .cursor_pointer()
                .child(label)
        };
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .py(px(6.0))
            .px(px(16.0))
            .bg(error.with_alpha(0.9).hsla())
            .child(svg().path(IconName::ErrorOutline.path()).size(px(16.0)).text_color(Rgba8::WHITE.hsla()))
            .child(div().w(px(8.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(Rgba8::WHITE.hsla())
                    .text_size(px(12.0))
                    .font_family(crate::theme::MESSAGE_MONO)
                    .child(text),
            )
            .child(
                button("terminal-retry", "Retry")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.restart(cx))),
            )
            .child(div().w(px(8.0)))
            .child(
                button("terminal-close-tab", "Close Tab")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(TerminalEvent::CloseTab))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    const M: TerminalMetrics = TerminalMetrics { cell_width: px(8.0), cell_height: px(18.0) };

    fn connected() -> ConnectionStatus {
        ConnectionStatus::Connected { used_fallback: false, via: None }
    }

    fn ended(end: Option<SessionEnd>, error: Option<&str>) -> TabPhase {
        TabPhase::Ended { end, error: error.map(str::to_owned) }
    }

    // `_onConnectFailure`: the overlay with the error, before or after a
    // first connection.
    #[test]
    fn a_failed_connect_is_the_overlay_with_its_error() {
        let failed = ConnectionStatus::Failed { message: "Connection to h:22 timed out after 10 s".into() };
        let expected = ended(None, Some("Connection to h:22 timed out after 10 s"));
        assert_eq!(next_phase(&TabPhase::Connecting, &failed, false, "web01"), expected);
        assert_eq!(next_phase(&TabPhase::Connecting, &failed, true, "web01"), expected);
        assert_eq!(next_phase(&TabPhase::Connecting, &connected(), false, "web01"), TabPhase::Connected);
    }

    #[test]
    fn disconnect_before_connect_shows_disconnected_banner() {
        let stopped = ConnectionStatus::Stopped { end: SessionEnd::connection_lost(None) };
        assert_eq!(
            next_phase(&TabPhase::Connecting, &stopped, false, "web01"),
            TabPhase::FailedBanner("Disconnected from web01".into())
        );
    }

    #[test]
    fn an_end_after_a_connection_is_the_overlay_with_how_it_ended() {
        let end = SessionEnd::exited(0);
        let stopped = ConnectionStatus::Stopped { end: end.clone() };
        assert_eq!(next_phase(&TabPhase::Connected, &stopped, true, "h"), ended(Some(end), None));
        let lost = SessionEnd::connection_lost(Some("Broken pipe"));
        let stopped = ConnectionStatus::Stopped { end: lost.clone() };
        assert_eq!(next_phase(&TabPhase::Connected, &stopped, true, "h"), ended(Some(lost), None));
    }

    #[test]
    fn a_stop_after_a_failed_connect_keeps_the_error() {
        // The connect failed and the connection then reports its end, also
        // when the tab had been connected before (a failed restart).
        let error = ended(None, Some("Connection refused"));
        let stopped = ConnectionStatus::Stopped { end: SessionEnd::connection_lost(None) };
        assert_eq!(next_phase(&error, &stopped, false, "h"), error);
        assert_eq!(next_phase(&error, &stopped, true, "h"), error);
    }

    #[test]
    fn restart_from_the_overlay_goes_connecting() {
        let over = ended(Some(SessionEnd::exited(0)), None);
        assert_eq!(next_phase(&over, &ConnectionStatus::Connecting, true, "h"), TabPhase::Connecting);
        let banner = TabPhase::FailedBanner("x".into());
        assert_eq!(next_phase(&banner, &ConnectionStatus::Connecting, false, "h"), TabPhase::Connecting);
    }

    #[test]
    fn notice_texts_match_dart() {
        let p = || PathBuf::from("D:/logs/a.log");
        let green = |text: &str| format!("\x1b[32m\u{2714} {text}");
        let red = |text: &str| format!("\x1b[31m\u{2716} {text}");
        assert_eq!(notice_text(&FileNotice::Saved(p())), green("Terminal output saved to D:/logs/a.log"));
        assert_eq!(notice_text(&FileNotice::SaveFailed("denied".into())), red("Failed to save terminal output: denied"));
        assert_eq!(notice_text(&FileNotice::AlreadyLogging(p())), green("Already logging to D:/logs/a.log"));
        assert_eq!(notice_text(&FileNotice::LogChanged(p())), green("Session log now goes to D:/logs/a.log"));
        assert_eq!(notice_text(&FileNotice::LogChangeFailed("denied".into())), red("Failed to change the log file: denied"));
        assert_eq!(notice_text(&FileNotice::LogStopped(p())), green("Session logging stopped. Log kept at D:/logs/a.log"));
        assert_eq!(notice_text(&FileNotice::LogStopFailed("denied".into())), red("Failed to stop logging: denied"));
        assert_eq!(notice_text(&FileNotice::LogPathCopied(p())), green("Log path copied: D:/logs/a.log"));
    }

    #[test]
    fn the_menu_offers_start_logging_without_a_log_and_change_plus_stop_with_one() {
        assert_eq!(log_menu_label(false), "Start Logging to File...");
        assert_eq!(log_menu_label(true), "Change Log File...");
        assert_eq!(file_menu_labels(false), ["Save Output to File...", "Start Logging to File..."]);
        assert_eq!(
            file_menu_labels(true),
            ["Save Output to File...", "Copy Session Log Path", "Change Log File...", "Stop Logging"]
        );
    }

    #[test]
    fn log_failure_toasts_use_darts_two_texts() {
        assert_eq!(
            log_failed_text("web01", "No space left on device", true),
            "Disk full: session log for web01 stopped. The session is still running."
        );
        assert_eq!(log_failed_text("web01", "Access is denied", false), "Session log stopped: Access is denied");
    }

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
        // Ctrl+Shift+0 / Ctrl+Alt+0 reset (plain Ctrl+0 is taken globally).
        assert_eq!(terminal_key_action("0", mods(true, true, false)), KeyAction::ZoomReset);
        assert_eq!(terminal_key_action(")", mods(true, true, false)), KeyAction::ZoomReset);
        assert_eq!(terminal_key_action("0", mods(true, false, true)), KeyAction::ZoomReset);
        for (k, m) in [
            ("tab", mods(true, false, false)),
            ("w", mods(true, false, false)),
            ("pageup", mods(true, true, false)),
            ("5", mods(false, false, true)),
            ("h", mods(false, false, true)),
            ("l", mods(false, false, true)),
            ("space", mods(true, true, false)),
            // Find has no bar yet; the keystroke is still not sent (Dart ~440).
            ("f", mods(true, false, false)),
            ("f", mods(true, true, false)),
        ] {
            assert!(matches!(terminal_key_action(k, m), KeyAction::Swallow | KeyAction::Find), "{k}");
        }
        for (k, m) in
            [("c", mods(true, false, false)), ("a", mods(false, false, false)), ("x", mods(false, false, true))]
        {
            assert_eq!(terminal_key_action(k, m), KeyAction::Send, "{k}");
        }
    }

    #[test]
    fn selection_is_read_from_the_frame() {
        use nexus_core::terminal::frame::Row;
        let mut frame = Frame { lines: vec![Row::default(), Row::default()], ..Default::default() };
        assert!(!frame_has_selection(&frame));
        frame.lines[1].selection = Some((0, 4));
        assert!(frame_has_selection(&frame));
    }

    #[test]
    fn a_font_weight_is_cut_down_to_a_hundred() {
        // Dart `_weight`: FontWeight.values[(value ~/ 100 - 1).clamp(0, 8)].
        for (setting, weight) in [(400, 400.0), (450, 400.0), (500, 500.0), (100, 100.0), (900, 900.0), (50, 100.0), (5000, 900.0), (-3, 100.0)] {
            assert_eq!(terminal_font_weight(setting), gpui::FontWeight(weight), "{setting}");
        }
    }

    #[test]
    fn the_scroll_speed_applies_only_on_the_alternate_screen() {
        assert_eq!(wheel_delta(60.0, 1.5, true), 90.0);
        assert_eq!(wheel_delta(-60.0, 0.25, true), -15.0);
        // The scrollback scrolls as before.
        assert_eq!(wheel_delta(60.0, 1.5, false), 60.0);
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
    fn thumb_drag_maps_to_the_offset() {
        let sb = Scrollbar { total_rows: 100, viewport_rows: 25, offset: 0 };
        // Track 400, thumb 100: 300 px of travel for 75 rows.
        assert_eq!(thumb_drag_offset(&sb, 400.0, 0, 150.0), 38);
        assert_eq!(thumb_drag_offset(&sb, 400.0, 0, 300.0), 75);
        assert_eq!(thumb_drag_offset(&sb, 400.0, 0, 9999.0), 75, "clamped at the bottom");
        assert_eq!(thumb_drag_offset(&sb, 400.0, 40, -9999.0), 0, "clamped at the top");
        assert_eq!(thumb_drag_offset(&sb, 400.0, 40, 4.0), 41);
    }

    #[test]
    fn track_clicks_page_towards_the_click() {
        let sb = Scrollbar { total_rows: 100, viewport_rows: 25, offset: 0 };
        // Thumb at 0..100; 0.8 x 25 rows = 20.
        assert_eq!(track_click_rows(&sb, 400.0, 300.0), 20);
        let sb = Scrollbar { offset: 75, ..sb };
        assert_eq!(track_click_rows(&sb, 400.0, 50.0), -20);
        assert_eq!(track_click_rows(&Scrollbar { total_rows: 10, viewport_rows: 10, offset: 0 }, 400.0, 50.0), 0);
    }

    #[test]
    fn missing_fonts_fall_back_to_windows_monospace() {
        let installed = vec!["Consolas".to_string(), "Cascadia Mono".to_string()];
        assert_eq!(terminal_font_family(TerminalFontFamily::JetbrainsMono, &installed), "Cascadia Mono");
        assert_eq!(terminal_font_family(TerminalFontFamily::Monospace, &installed), "Consolas");
    }

    #[test]
    fn without_the_windows_fonts_a_linux_monospace_is_used() {
        let installed = vec!["DejaVu Sans".to_string(), "Liberation Mono".to_string(), "DejaVu Sans Mono".to_string()];
        assert_eq!(terminal_font_family(TerminalFontFamily::JetbrainsMono, &installed), "DejaVu Sans Mono");
        assert_eq!(terminal_font_family(TerminalFontFamily::Monospace, &installed), "DejaVu Sans Mono");
        assert_eq!(terminal_font_family(TerminalFontFamily::Monospace, &installed[..2]), "Liberation Mono");
    }
}
