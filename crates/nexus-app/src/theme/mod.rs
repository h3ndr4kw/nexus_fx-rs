//! App theme: the Dart palettes and the global that selects one.

// Later tasks paint with the rest of the derived colours and contrast
// helpers; until then not every one is used outside the tests.
#[allow(dead_code)]
pub mod palette;

use gpui::{App, SharedString};
use nexus_core::settings::{AppTheme, DEFAULT_INTERFACE_FONT, TerminalThemeMode};
use nexus_core::terminal::theme::{TerminalColors, builtin_colors};

use palette::AppPalette;

/// What Dart's `'Courier'` and `'monospace'` are drawn in. gpui draws a name
/// that is not installed in a proportional font, so other systems name their
/// own: Liberation Mono has the widths of Courier New.
#[cfg(target_os = "windows")]
pub const MONO: &str = "Courier New";
#[cfg(not(target_os = "windows"))]
pub const MONO: &str = "Liberation Mono";
/// The monospace font of messages and keys.
#[cfg(target_os = "windows")]
pub const MESSAGE_MONO: &str = "Consolas";
#[cfg(not(target_os = "windows"))]
pub const MESSAGE_MONO: &str = "DejaVu Sans Mono";

/// The active app theme and terminal theme mode, as a gpui global.
pub struct Theme {
    pub app: AppTheme,
    pub terminal_mode: TerminalThemeMode,
}

impl gpui::Global for Theme {}

impl Theme {
    pub fn palette(&self) -> &'static AppPalette {
        palette::palette(self.app)
    }

    /// Fixed colour sets for the built-in modes; `FollowAppTheme` derives
    /// them from the active palette.
    pub fn terminal_colors(&self) -> TerminalColors {
        builtin_colors(self.terminal_mode)
            .unwrap_or_else(|| palette::follow_app_terminal_colors(self.palette()))
    }
}

/// The `interface_font` setting names no font: `Courier` is the default
/// and means the font the interface has without a setting.
fn is_default_interface_font(setting: &str) -> bool {
    setting.trim().eq_ignore_ascii_case(DEFAULT_INTERFACE_FONT)
}

/// The font the interface is drawn in for the `interface_font` setting:
/// the installed font of that name, in its installed spelling. `None` for
/// the default and for a name that is not installed: the interface then
/// keeps the font it has.
pub fn interface_font_family(setting: &str, installed: &[String]) -> Option<String> {
    let name = setting.trim();
    if is_default_interface_font(name) {
        return None;
    }
    installed.iter().find(|family| family.eq_ignore_ascii_case(name)).cloned()
}

/// The font of the interface, as a gpui global: the `interface_font`
/// setting the root last drew with, and the installed font it names.
/// Everything under the root inherits that font; what is drawn outside the
/// root's tree (tooltips) asks here.
#[derive(Default)]
pub struct InterfaceFont {
    setting: String,
    family: Option<SharedString>,
}

impl gpui::Global for InterfaceFont {}

impl InterfaceFont {
    /// `installed` lists the fonts of the PC. It is asked only for a
    /// setting that can name one: listing them is slow.
    fn for_setting(setting: &str, installed: impl FnOnce() -> Vec<String>) -> Self {
        let listed = if is_default_interface_font(setting) { Vec::new() } else { installed() };
        InterfaceFont { setting: setting.to_string(), family: interface_font_family(setting, &listed).map(SharedString::from) }
    }

    /// The font for `setting`, looked up only when the setting is another
    /// than at the last call. The root calls this as it draws.
    pub fn resolve(setting: &str, installed: impl FnOnce() -> Vec<String>, cx: &mut App) -> Option<SharedString> {
        if cx.try_global::<Self>().is_none_or(|font| font.setting != setting) {
            cx.set_global(Self::for_setting(setting, installed));
        }
        Self::family(cx)
    }

    /// The installed font the settings name, if any.
    pub fn family(cx: &App) -> Option<SharedString> {
        cx.try_global::<Self>().and_then(|font| font.family.clone())
    }

    #[cfg(test)]
    pub fn setting(cx: &App) -> String {
        cx.try_global::<Self>().map(|font| font.setting.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::Rgba8;

    #[test]
    fn terminal_colors_follow_mode() {
        let t = Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme };
        assert_eq!(t.terminal_colors().foreground, t.palette().title.rgb_triple());
        let t = Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::MatrixGreen };
        assert_eq!(t.terminal_colors(), builtin_colors(TerminalThemeMode::MatrixGreen).unwrap());
    }

    #[test]
    fn hsla_of_opaque_white() {
        let h = Rgba8::WHITE.hsla();
        assert!((h.l - 1.0).abs() < 1e-6 && (h.a - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_interface_font_is_an_installed_one_or_none() {
        let installed = ["Courier".to_string(), "Segoe UI".to_string(), "Tahoma".to_string()];
        // `Courier` is the default: the interface keeps the font it has.
        assert_eq!(interface_font_family("Courier", &installed), None);
        assert_eq!(interface_font_family("courier", &installed), None);
        // The installed spelling, whatever the case typed.
        assert_eq!(interface_font_family("segoe ui", &installed).as_deref(), Some("Segoe UI"));
        assert_eq!(interface_font_family("  Tahoma ", &installed).as_deref(), Some("Tahoma"));
        assert_eq!(interface_font_family("Nope", &installed), None);
        assert_eq!(interface_font_family("", &installed), None);
        assert_eq!(interface_font_family("Tahoma", &[]), None);
    }

    #[test]
    fn the_fonts_are_listed_only_for_a_name_that_can_be_one() {
        use std::cell::Cell;
        let asked = Cell::new(0);
        let installed = || {
            asked.set(asked.get() + 1);
            vec!["Segoe UI".to_string(), "Tahoma".to_string()]
        };
        let family = |font: &InterfaceFont| font.family.as_ref().map(|f| f.to_string());
        // The default names no font, and nothing is listed for it.
        let font = InterfaceFont::for_setting("Courier", installed);
        assert_eq!((font.setting.as_str(), family(&font), asked.get()), ("Courier", None, 0));
        let font = InterfaceFont::for_setting("tahoma", installed);
        assert_eq!((font.setting.as_str(), family(&font), asked.get()), ("tahoma", Some("Tahoma".to_string()), 1));
        let font = InterfaceFont::for_setting("Nope", installed);
        assert_eq!((font.setting.as_str(), family(&font), asked.get()), ("Nope", None, 2));
    }

    #[gpui::test]
    fn the_fonts_are_listed_once_for_a_setting(cx: &mut gpui::TestAppContext) {
        use std::cell::Cell;
        let asked = Cell::new(0);
        let installed = || {
            asked.set(asked.get() + 1);
            vec!["Tahoma".to_string()]
        };
        cx.update(|cx| {
            assert_eq!(InterfaceFont::family(cx), None);
            for _ in 0..3 {
                assert_eq!(InterfaceFont::resolve("tahoma", installed, cx).map(|f| f.to_string()), Some("Tahoma".to_string()));
            }
            assert_eq!(asked.get(), 1);
            assert_eq!(InterfaceFont::resolve("Nope", installed, cx), None);
            assert_eq!(InterfaceFont::resolve("Nope", installed, cx), None);
            assert_eq!((asked.get(), InterfaceFont::setting(cx)), (2, "Nope".to_string()));
        });
    }
}
