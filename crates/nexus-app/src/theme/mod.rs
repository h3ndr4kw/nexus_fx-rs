//! App theme: the Dart palettes and the global that selects one.

// Later tasks paint with the rest of the derived colours and contrast
// helpers; until then not every one is used outside the tests.
#[allow(dead_code)]
pub mod palette;

use nexus_core::settings::{AppTheme, TerminalThemeMode};
use nexus_core::terminal::theme::{TerminalColors, builtin_colors};

use palette::AppPalette;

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
    #[allow(dead_code)] // used by the terminal view (Task 19)
    pub fn terminal_colors(&self) -> TerminalColors {
        builtin_colors(self.terminal_mode)
            .unwrap_or_else(|| palette::follow_app_terminal_colors(self.palette()))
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
}
