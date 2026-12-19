//! The fonts and sizes of a notebook (`lib/models/notebook_typography.dart`),
//! and where its pictures are (`lib/services/notebook_images.dart`).

use crate::settings::Settings;

/// A font the notebook can use for headings, text or script cells.
/// `SameAsTerminal` follows the Nexus terminal font setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotebookFont {
    SameAsTerminal,
    SegoeUi,
    Calibri,
    Arial,
    Georgia,
    CourierNew,
    Consolas,
    CascadiaMono,
    JetbrainsMono,
    FiraCodeNerdFontMono,
}

impl NotebookFont {
    pub const ALL: [NotebookFont; 10] = [
        NotebookFont::SameAsTerminal,
        NotebookFont::SegoeUi,
        NotebookFont::Calibri,
        NotebookFont::Arial,
        NotebookFont::Georgia,
        NotebookFont::CourierNew,
        NotebookFont::Consolas,
        NotebookFont::CascadiaMono,
        NotebookFont::JetbrainsMono,
        NotebookFont::FiraCodeNerdFontMono,
    ];

    /// The name the settings file stores (Dart's enum `name`).
    pub fn name(self) -> &'static str {
        match self {
            NotebookFont::SameAsTerminal => "sameAsTerminal",
            NotebookFont::SegoeUi => "segoeUi",
            NotebookFont::Calibri => "calibri",
            NotebookFont::Arial => "arial",
            NotebookFont::Georgia => "georgia",
            NotebookFont::CourierNew => "courierNew",
            NotebookFont::Consolas => "consolas",
            NotebookFont::CascadiaMono => "cascadiaMono",
            NotebookFont::JetbrainsMono => "jetbrainsMono",
            NotebookFont::FiraCodeNerdFontMono => "firaCodeNerdFontMono",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            NotebookFont::SameAsTerminal => "Same as Terminal",
            NotebookFont::SegoeUi => "Segoe UI",
            NotebookFont::Calibri => "Calibri",
            NotebookFont::Arial => "Arial",
            NotebookFont::Georgia => "Georgia",
            NotebookFont::CourierNew => "Courier New",
            NotebookFont::Consolas => "Consolas",
            NotebookFont::CascadiaMono => "Cascadia Mono",
            NotebookFont::JetbrainsMono => "JetBrains Mono",
            NotebookFont::FiraCodeNerdFontMono => "FiraCode Nerd Font Mono",
        }
    }

    /// `NotebookFontFamily.parse`: by stored name or by label, without regard to case.
    pub fn parse(value: &str) -> Option<NotebookFont> {
        let v = value.trim().to_lowercase();
        NotebookFont::ALL.into_iter().find(|f| f.name().to_lowercase() == v || f.label().to_lowercase() == v)
    }

    /// The family to draw with; `terminal` is the terminal's own.
    pub fn resolve(self, terminal: &str) -> String {
        match self {
            NotebookFont::SameAsTerminal => terminal.to_string(),
            other => other.label().to_string(),
        }
    }
}

pub const MIN_ZOOM: f64 = 0.6;
pub const MAX_ZOOM: f64 = 2.0;
pub const ZOOM_STEP: f64 = 0.1;

/// H1 to H6 size relative to H1.
pub const HEADING_SCALE: [f64; 6] = [1.0, 0.82, 0.7, 0.62, 0.56, 0.52];

/// `NotebookTypography.clampZoom`: one decimal, so repeated steps do not drift.
pub fn clamp_zoom(zoom: f64) -> f64 {
    ((zoom * 10.0).round() / 10.0).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Resolved notebook text styles: fonts and sizes from Settings, scaled by the zoom.
#[derive(Clone, Debug, PartialEq)]
pub struct NotebookTypography {
    pub heading_font: String,
    /// H1 size at 100% zoom; H2 to H6 are fractions of it.
    pub heading_size: f64,
    pub text_font: String,
    pub text_size: f64,
    pub text_line_height: f64,
    pub code_font: String,
    pub code_size: f64,
    pub zoom: f64,
}

impl NotebookTypography {
    /// `SettingsService.notebookTypography`. A stored font this app does not
    /// know falls back to its default, as the settings file may be edited.
    pub fn from_settings(settings: &Settings, terminal_font: &str) -> NotebookTypography {
        let font = |stored: &str, default: NotebookFont| NotebookFont::parse(stored).unwrap_or(default).resolve(terminal_font);
        NotebookTypography {
            heading_font: font(&settings.notebook_heading_font, NotebookFont::SegoeUi),
            heading_size: settings.notebook_heading_size,
            text_font: font(&settings.notebook_text_font, NotebookFont::SegoeUi),
            text_size: settings.notebook_text_size,
            text_line_height: settings.notebook_text_line_height,
            code_font: font(&settings.notebook_code_font, NotebookFont::SameAsTerminal),
            code_size: settings.notebook_code_size,
            zoom: settings.notebook_zoom,
        }
    }

    pub fn heading_font_size(&self, level: usize) -> f64 {
        self.heading_size * HEADING_SCALE[level.clamp(1, 6) - 1] * self.zoom
    }

    pub fn scaled_text_size(&self) -> f64 {
        self.text_size * self.zoom
    }

    pub fn scaled_code_size(&self) -> f64 {
        self.code_size * self.zoom
    }

    /// Bold for H1 to H3, semi-bold below (the weights 700 and 600).
    pub fn heading_weight(level: usize) -> u16 {
        if level <= 3 { 700 } else { 600 }
    }
}

/// `NotebookImages.isUrl`.
pub fn is_url(target: &str) -> bool {
    let t = target.to_lowercase();
    t.starts_with("http://") || t.starts_with("https://")
}

fn is_absolute(target: &str) -> bool {
    let b = target.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || target.starts_with('/') || target.starts_with('\\')
}

/// `NotebookImages.resolve`: what to load for a Markdown image target. URLs
/// and absolute paths as they are, a relative path joined to the notebook's
/// folder; `None` when the path is relative and there is no folder.
pub fn resolve_image(target: &str, notebook_dir: Option<&str>) -> Option<String> {
    if is_url(target) || is_absolute(target) {
        return Some(target.to_string());
    }
    let dir = notebook_dir?;
    let sep = std::path::MAIN_SEPARATOR;
    let relative = target.replace('/', &sep.to_string());
    Some(if dir.ends_with(sep) { format!("{dir}{relative}") } else { format!("{dir}{sep}{relative}") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_parse_by_name_or_label_and_resolve() {
        assert_eq!(NotebookFont::parse("segoeUi"), Some(NotebookFont::SegoeUi));
        assert_eq!(NotebookFont::parse(" Segoe UI "), Some(NotebookFont::SegoeUi));
        assert_eq!(NotebookFont::parse("firacodenerdfontmono"), Some(NotebookFont::FiraCodeNerdFontMono));
        assert_eq!(NotebookFont::parse("Comic"), None);
        assert_eq!(NotebookFont::SameAsTerminal.resolve("Cascadia Mono"), "Cascadia Mono");
        assert_eq!(NotebookFont::Georgia.resolve("Cascadia Mono"), "Georgia");
        for f in NotebookFont::ALL {
            assert_eq!(NotebookFont::parse(f.name()), Some(f));
        }
    }

    #[test]
    fn zoom_is_one_decimal_and_bounded() {
        assert_eq!(clamp_zoom(1.0 + 0.1 + 0.1), 1.2);
        assert_eq!(clamp_zoom(0.1), MIN_ZOOM);
        assert_eq!(clamp_zoom(9.0), MAX_ZOOM);
    }

    #[test]
    fn the_stored_settings_give_the_styles() {
        let s = Settings {
            notebook_code_font: "sameAsTerminal".into(),
            notebook_text_font: "nonsense".into(),
            notebook_zoom: 1.5,
            ..Settings::default()
        };
        let t = NotebookTypography::from_settings(&s, "Consolas");
        assert_eq!(t.heading_font, "Segoe UI");
        assert_eq!(t.text_font, "Segoe UI");
        assert_eq!(t.code_font, "Consolas");
        assert_eq!(t.heading_font_size(1), 20.0 * 1.5);
        assert_eq!(t.heading_font_size(2), 20.0 * 0.82 * 1.5);
        assert_eq!(t.heading_font_size(9), 20.0 * 0.52 * 1.5);
        assert_eq!(t.scaled_text_size(), 13.0 * 1.5);
        assert_eq!(NotebookTypography::heading_weight(3), 700);
        assert_eq!(NotebookTypography::heading_weight(4), 600);
    }

    #[test]
    fn image_targets_resolve_beside_the_notebook() {
        assert_eq!(resolve_image("https://x.io/a.png", None).as_deref(), Some("https://x.io/a.png"));
        assert_eq!(resolve_image(r"C:\pics\a.png", None).as_deref(), Some(r"C:\pics\a.png"));
        assert_eq!(resolve_image("/srv/a.png", Some("D:/nb")).as_deref(), Some("/srv/a.png"));
        assert_eq!(resolve_image("images/a.png", None), None);
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(resolve_image("images/a.png", Some("D:/nb")).unwrap(), format!("D:/nb{sep}images{sep}a.png"));
        assert!(is_url("HTTP://X") && !is_url("ftp://x"));
    }
}
