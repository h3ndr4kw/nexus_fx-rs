//! NexusFX desktop app. In Stage 1A this is only a release-build proof.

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
    let text = match nexus_core::terminal::probe() {
        Ok(t) => t.trim_end().to_string(),
        Err(e) => {
            eprintln!("probe failed: {e}");
            std::process::exit(1);
        }
    };
    if smoke {
        println!("probe: {text}");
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
