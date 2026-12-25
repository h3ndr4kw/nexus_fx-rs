//! NexusFX desktop app: the gpui shell on `nexus-core` (Stage 1B).
// A release build is a window app: no console window opens beside it. Debug
// builds keep the console for their log lines.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod assets;
mod explorer;
mod groups;
mod host_key;
mod nexus;
mod palette;
mod properties;
mod runbook;
mod sessions;
mod settings;
mod shell;
mod shortcuts;
mod shortcuts_help;
mod terminal;
mod theme;
mod widgets;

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

/// `--smoke`: the LOCAL session was opened as a tab (`tab`, None when that
/// failed); type a command, wait for its output, report and quit.
fn run_smoke(workspace: Workspace, tab: Option<SessionId>, cx: &mut App) {
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<bool>();
    std::thread::spawn(move || {
        let found = smoke_check(&workspace, tab);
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

fn smoke_check(workspace: &Workspace, tab: Option<SessionId>) -> bool {
    let Some(id) = tab else {
        // Sessions that cannot be loaded leave no profile to open; the load
        // error is the real cause.
        let sessions = workspace.sessions();
        let load_error = sessions.lock().unwrap_or_else(|p| p.into_inner()).load_error().map(str::to_owned);
        match load_error {
            Some(cause) => eprintln!("smoke: could not load the session profiles: {cause}"),
            None => eprintln!("smoke: could not open the local session as a tab"),
        }
        return false;
    };
    if !workspace.open_sessions().iter().any(|s| s.id == id) {
        eprintln!("smoke: the tab's session is not open");
        return false;
    }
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
        // Before the window is made: it begins at this zoom.
        shell::zoom::apply(s.ui_zoom);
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
            // Ties the window to its desktop entry, for the icon in the
            // taskbar (`installer/nexus-fx-rs.desktop`).
            app_id: cfg!(target_os = "linux").then(|| "nexus-fx-rs".to_string()),
            ..Default::default()
        };
        let root_workspace = app_workspace.clone();
        let smoke_tab = std::rc::Rc::new(std::cell::Cell::new(None));
        let smoke_tab_in = smoke_tab.clone();
        let opened = cx.open_window(options, move |window, cx| {
            let root = cx.new(|cx| {
                let mut root = Root::new(root_workspace, SharedString::from(APP_TITLE), window, cx);
                root.attach_host_key_prompts(host_key_prompts, cx);
                root
            });
            let focus = root.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
            // `--smoke` asks nothing and opens no dialog.
            if !smoke {
                root.update(cx, |root, cx| root.on_startup(sessions_at_startup, window, cx));
            }
            if smoke {
                // A real tab on the Nexus page, as Connect opens one.
                smoke_tab_in.set(root.update(cx, |root, cx| root.connect_profile(LOCAL_SESSION, cx)));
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
            run_smoke(app_workspace.clone(), smoke_tab.get(), cx);
        }
    });

    // The window is gone: the session logs get a moment, then the process
    // leaves (`_quitNow`).
    shell::root::flush_for_exit(&workspace);
    std::process::exit(EXIT_CODE.load(Ordering::SeqCst));
}

#[cfg(all(test, windows))]
mod icon_tests {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{IMAGE_ICON, LR_DEFAULTSIZE, LoadImageW};
    use windows::core::PCWSTR;

    /// gpui gives every window the exe's icon resource 1 (`load_icon`).
    #[test]
    fn the_exe_carries_the_app_icon() {
        let module = unsafe { GetModuleHandleW(None) }.unwrap();
        let icon = unsafe { LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) };
        assert!(icon.is_ok(), "no icon resource 1: {icon:?}");
    }
}
