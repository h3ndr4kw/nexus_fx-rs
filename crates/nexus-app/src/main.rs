//! NexusFX desktop app. In Stage 1A this is a bare terminal window: the
//! LOCAL session from `nexus-core`, painted with gpui. The real UI (title
//! bar, sidebar, sessions, tabs) is Stage 1B.

mod key_map;
mod terminal_element;
mod theme;

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext, Bounds, Context, FocusHandle, Font, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, ScrollDelta, ScrollEvent, Styled, Task, Window,
    WindowBounds, WindowOptions, div, px, size,
};
use nexus_core::known_hosts::RejectAll;
use nexus_core::paths::AppPaths;
use nexus_core::settings::TerminalFontFamily;
use nexus_core::terminal::actor::TerminalHandle;
use nexus_core::terminal::input::Mods;
use nexus_core::terminal::{GridPoint, TerminalColors, TextScope};
use nexus_core::workspace::{SessionId, Workspace, WorkspaceConfig, WorkspaceEvent};

use key_map::key_input_from_keystroke;
use terminal_element::{TerminalMetrics, grid_size, measure_cell, terminal_element};

/// Space between the window edge and the terminal grid, as in the Dart view.
const PADDING: f32 = 8.0;
/// Lines scrolled per wheel notch.
const WHEEL_LINES: f32 = 3.0;
/// The seeded local session (`SessionManager` creates it on first run).
const LOCAL_SESSION: &str = "sess_local_default";
const SMOKE_MARKER: &str = "nexus-smoke-ok";

static EXIT_CODE: AtomicI32 = AtomicI32::new(0);

struct TerminalView {
    workspace: Workspace,
    id: SessionId,
    terminal: TerminalHandle,
    focus: FocusHandle,
    colors: TerminalColors,
    font: Font,
    font_size: f32,
    line_height: f32,
    metrics: Option<TerminalMetrics>,
    grid: (u16, u16),
    /// Fractional wheel movement not yet turned into whole lines.
    wheel_rest: f32,
    _events: Task<()>,
}

/// The font family for the terminal setting, falling back to a monospace
/// face that Windows ships when the chosen one is not installed.
fn terminal_font_family(choice: TerminalFontFamily, installed: &[String]) -> String {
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

impl TerminalView {
    fn new(workspace: Workspace, id: SessionId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let terminal = workspace.terminal(id).expect("the session was just opened");
        let colors = workspace.terminal_colors();
        let (family_choice, font_size, line_height) = {
            let settings = workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            let s = settings.get();
            (s.nexus_terminal_font_family, s.nexus_terminal_font_size as f32, s.nexus_terminal_line_height as f32)
        };
        let family = terminal_font_family(family_choice, &window.text_system().all_font_names());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        // Redraw when this session publishes a frame; quit when it closes.
        let mut events = workspace.subscribe();
        let events_task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let redraw = match event {
                    WorkspaceEvent::FrameReady { id: e } | WorkspaceEvent::StateChanged { id: e, .. } => e == id,
                    WorkspaceEvent::Closed { id: e } if e == id => {
                        let _ = cx.update(|cx| cx.quit());
                        break;
                    }
                    _ => false,
                };
                if redraw && this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });

        TerminalView {
            workspace,
            id,
            terminal,
            focus,
            colors,
            font: gpui::font(family),
            font_size,
            line_height,
            metrics: None,
            grid: (0, 0),
            wheel_rest: 0.0,
            _events: events_task,
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = &k.modifiers;
        // Paste: Ctrl+V, Ctrl+Shift+V and Shift+Insert, as in the Dart view.
        let paste = (m.control && k.key == "v") || (m.shift && !m.control && k.key == "insert");
        if paste {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.terminal.paste(text);
            }
            return;
        }
        if let Some(input) = key_input_from_keystroke(k) {
            self.terminal.key(input);
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window) {
        let Some(m) = self.metrics else { return };
        // gpui reports positive y for scrolling up; the terminal wants negative.
        let lines = match event.delta {
            ScrollDelta::Lines(d) => -d.y * WHEEL_LINES,
            ScrollDelta::Pixels(d) => -f32::from(d.y) / f32::from(m.cell_height),
        } + self.wheel_rest;
        let whole = lines.trunc();
        self.wheel_rest = lines - whole;
        if whole == 0.0 {
            return;
        }
        let at = GridPoint {
            col: ((f32::from(event.position.x) - PADDING) / f32::from(m.cell_width)).max(0.0) as u16,
            row: ((f32::from(event.position.y) - PADDING) / f32::from(m.cell_height)).max(0.0) as u16,
        };
        let mods = Mods {
            ctrl: event.modifiers.control,
            alt: event.modifiers.alt,
            shift: event.modifiers.shift,
            meta: event.modifiers.platform,
        };
        self.terminal.wheel(whole as i32, at, mods);
        window.refresh();
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = *self.metrics.get_or_insert_with(|| {
            measure_cell(window, &self.font.family, self.font_size, self.line_height)
        });
        let grid = grid_size(window.viewport_size(), px(PADDING), &metrics);
        if grid != self.grid {
            self.grid = grid;
            self.workspace.resize(
                self.id,
                grid.0,
                grid.1,
                f32::from(metrics.cell_width).round() as u32,
                f32::from(metrics.cell_height) as u32,
            );
        }
        let frame = self.terminal.frame();
        let focused = self.focus.is_focused(window);
        let bg = self.colors.background;
        div()
            .size_full()
            .bg(gpui::rgb((u32::from(bg.0) << 16) | (u32::from(bg.1) << 8) | u32::from(bg.2)))
            .p(px(PADDING))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| this.on_key(event, cx)))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, _cx| this.on_scroll(event, window)))
            .child(terminal_element(
                frame,
                self.colors.clone(),
                metrics,
                focused,
                self.font.clone(),
                px(self.font_size),
            ))
    }
}

/// `--smoke`: type a command, wait for its output, report and quit.
fn run_smoke(workspace: Workspace, id: SessionId, cx: &mut App) {
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<bool>();
    std::thread::spawn(move || {
        // The echo would match the typed command too; split the marker.
        let (head, tail) = SMOKE_MARKER.split_at(6);
        workspace.send_bytes(&[id], format!("echo {head}\"\"{tail}\r").as_bytes());
        let runtime = workspace.runtime();
        let started = Instant::now();
        let found = loop {
            let text = runtime.block_on(workspace.read_text(id, TextScope::Screen)).unwrap_or_default();
            if text.lines().any(|l| l.trim() == SMOKE_MARKER) {
                break true;
            }
            if started.elapsed() > Duration::from_secs(20) {
                eprintln!("smoke: timed out; screen was:\n{text}");
                break false;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let _ = done_tx.send(found);
    });
    cx.spawn(async move |cx| {
        let found = done_rx.await.unwrap_or(false);
        if found {
            println!("smoke ok");
        } else {
            EXIT_CODE.store(1, Ordering::SeqCst);
        }
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}

fn main() {
    let smoke = std::env::args().any(|a| a == "--smoke");
    let workspace = Workspace::start(WorkspaceConfig {
        paths: AppPaths::from_env(),
        prompter: Arc::new(RejectAll),
        runtime: None,
    });
    let id = match workspace.open_session(LOCAL_SESSION, (100, 30)) {
        Ok(id) => id,
        Err(e) => {
            // A corrupt sessions.json leaves no profile to open; the load
            // error is the real cause.
            let load_error = workspace.sessions().lock().unwrap_or_else(|p| p.into_inner()).load_error().map(str::to_owned);
            match load_error {
                Some(cause) => eprintln!("could not load the session profiles: {cause}"),
                None => eprintln!("could not open the local session: {e}"),
            }
            std::process::exit(1);
        }
    };

    let app_workspace = workspace.clone();
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(780.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions { title: Some("NexusFX".into()), ..Default::default() }),
            ..Default::default()
        };
        let view_workspace = app_workspace.clone();
        if let Err(e) = cx.open_window(options, move |window, cx| {
            cx.new(|cx| TerminalView::new(view_workspace, id, window, cx))
        }) {
            eprintln!("could not open the window: {e}");
            EXIT_CODE.store(1, Ordering::SeqCst);
            cx.quit();
            return;
        }
        if smoke {
            run_smoke(app_workspace.clone(), id, cx);
        }
    });

    workspace.runtime().block_on(workspace.close_session_and_flush(id));
    std::process::exit(EXIT_CODE.load(Ordering::SeqCst));
}
