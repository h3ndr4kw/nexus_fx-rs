//! NexusFX desktop app. In Stage 1A this is only a release-build proof.

use nexus_core::settings::TerminalThemeMode;
use nexus_core::terminal::{TextScope, builtin_colors, new_engine};

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, Render, SharedString, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};

struct ProbeView {
    text: SharedString,
}

impl Render for ProbeView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p(px(8.0)).child(self.text.clone())
    }
}

fn main() {
    let smoke = std::env::args().any(|a| a == "--smoke");
    let text = engine_first_line();
    if smoke {
        println!("engine: {text}");
    }

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(780.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("NexusFX".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, |_window, cx| {
            cx.new(|_cx| ProbeView {
                text: text.clone().into(),
            })
        });
        if smoke {
            println!("window opened: {}", opened.is_ok());
            if opened.is_err() {
                std::process::exit(1);
            }
            cx.quit();
        }
    });
}

/// Writes a fixed string through the terminal engine and returns the first
/// screen line, proving the engine links and runs in this binary.
fn engine_first_line() -> String {
    let colors = builtin_colors(TerminalThemeMode::AntigravityDark).expect("built-in theme");
    let mut engine = new_engine(80, 24, 1000, &colors);
    engine.write(b"ghostty-vt ok");
    engine
        .text(TextScope::Screen)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}
