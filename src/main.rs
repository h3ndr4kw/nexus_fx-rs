use nexus_fx_rs::state::session_store::SessionStore;
use nexus_fx_rs::state::settings_store::SettingsStore;
use nexus_fx_rs::ui::main_workspace::MainWorkspaceState;

#[cfg(feature = "gui")]
fn main() {
    use gpui::{
        px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds,
        WindowOptions,
    };
    use nexus_fx_rs::ui::main_workspace::gpui_workspace::MainWorkspace;

    Application::new().run(|cx: &mut App| {
        let session_store = SessionStore::load_default();
        let settings_store = SettingsStore::load_default();
        let workspace_state = MainWorkspaceState::new(session_store, settings_store);

        let bounds = Bounds::centered(None, size(px(1280.0), px(780.0)), cx);
        let window_options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("NexusFX".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            ..Default::default()
        };

        let _ = cx.open_window(window_options, |_window, cx| {
            cx.new(|_cx| MainWorkspace::new(workspace_state))
        });
    });
}

#[cfg(not(feature = "gui"))]
fn main() {
    let session_store = SessionStore::load_default();
    let settings_store = SettingsStore::load_default();
    let _state = MainWorkspaceState::new(session_store, settings_store);
    println!("NexusFX headless mode initialized.");
}
