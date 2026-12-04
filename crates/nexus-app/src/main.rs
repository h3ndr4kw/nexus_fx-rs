//! NexusFX desktop app: the gpui shell on `nexus-core` (Stage 1B).

mod assets;
mod host_key;
mod nexus;
mod palette;
mod properties;
mod sessions;
mod shell;
mod shortcuts;
mod theme;
mod widgets;

// The Stage 1A terminal painter and key mapping. Unused until the terminal
// view moves into the Nexus page (Task 19); kept compiling until then.
#[allow(dead_code)]
mod key_map;
#[allow(dead_code)]
mod terminal_element;

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Bounds, SharedString, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use nexus_core::paths::AppPaths;
use nexus_core::terminal::TextScope;
use nexus_core::workspace::{SessionId, Workspace, WorkspaceConfig};

use host_key::UiPrompter;
use shell::root::Root;
use theme::Theme;

const APP_TITLE: &str = "NexusFX";
/// The seeded local session (`SessionManager` creates it on first run).
const LOCAL_SESSION: &str = "sess_local_default";
const SMOKE_MARKER: &str = "nexus-smoke-ok";

static EXIT_CODE: AtomicI32 = AtomicI32::new(0);

/// `--smoke`: open the LOCAL session (no tab yet: tabs arrive in Task 18),
/// type a command, wait for its output, report and quit.
fn run_smoke(workspace: Workspace, cx: &mut App) {
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<bool>();
    std::thread::spawn(move || {
        let found = smoke_check(&workspace);
        let _ = done_tx.send(found);
    });
    cx.spawn(async move |cx| {
        if done_rx.await.unwrap_or(false) {
            println!("smoke ok");
        } else {
            EXIT_CODE.store(1, Ordering::SeqCst);
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn smoke_check(workspace: &Workspace) -> bool {
    let id: SessionId = match workspace.open_session(LOCAL_SESSION, (100, 30)) {
        Ok(id) => id,
        Err(e) => {
            // A corrupt sessions.json leaves no profile to open; the load
            // error is the real cause.
            let sessions = workspace.sessions();
            let load_error = sessions.lock().unwrap_or_else(|p| p.into_inner()).load_error().map(str::to_owned);
            match load_error {
                Some(cause) => eprintln!("smoke: could not load the session profiles: {cause}"),
                None => eprintln!("smoke: could not open the local session: {e}"),
            }
            return false;
        }
    };
    // The echo would match the typed command too; split the marker.
    let (head, tail) = SMOKE_MARKER.split_at(6);
    workspace.send_bytes(&[id], format!("echo {head}\"\"{tail}\r").as_bytes());
    let runtime = workspace.runtime();
    let started = Instant::now();
    loop {
        let text = runtime.block_on(workspace.read_text(id, TextScope::Screen)).unwrap_or_default();
        if text.lines().any(|l| l.trim() == SMOKE_MARKER) {
            return true;
        }
        if started.elapsed() > Duration::from_secs(20) {
            eprintln!("smoke: timed out; screen was:\n{text}");
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn main() {
    let smoke = std::env::args().any(|a| a == "--smoke");
    // Made before the window: prompts arriving earlier wait in its channel
    // until `Root` drains it.
    let (prompter, host_key_prompts) = UiPrompter::new();
    let workspace = Workspace::start(WorkspaceConfig {
        paths: AppPaths::from_env(),
        prompter: Arc::new(prompter),
        runtime: None,
    });
    let (app_theme, terminal_mode, sessions_at_startup) = {
        let settings = workspace.settings();
        let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
        let s = settings.get();
        (s.app_theme, s.nexus_terminal_theme_mode, s.show_session_dialog_at_startup)
    };

    let app_workspace = workspace.clone();
    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        cx.set_global(Theme { app: app_theme, terminal_mode });
        widgets::field::sync_component_theme(cx);
        // Closing the window (button, Alt+F4) ends the app.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // main.dart: 1280 x 780, minimum 800 x 500, centred, no native title bar.
        let bounds = Bounds::centered(None, size(px(1280.0), px(780.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(800.0), px(500.0))),
            titlebar: Some(TitlebarOptions {
                title: Some(APP_TITLE.into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let root_workspace = app_workspace.clone();
        let opened = cx.open_window(options, move |window, cx| {
            let root = cx.new(|cx| {
                let mut root = Root::new(root_workspace, SharedString::from(APP_TITLE), cx);
                root.attach_host_key_prompts(host_key_prompts, cx);
                root
            });
            let focus = root.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
            if sessions_at_startup && !smoke {
                root.update(cx, |root, cx| root.on_startup_sessions_dialog(window, cx));
            }
            root
        });
        if let Err(e) = opened {
            eprintln!("could not open the window: {e}");
            EXIT_CODE.store(1, Ordering::SeqCst);
            cx.quit();
            return;
        }
        if smoke {
            run_smoke(app_workspace.clone(), cx);
        }
    });

    workspace.runtime().block_on(workspace.close_all_and_flush());
    std::process::exit(EXIT_CODE.load(Ordering::SeqCst));
}
