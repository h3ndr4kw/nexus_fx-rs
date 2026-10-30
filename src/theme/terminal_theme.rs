use serde::{Deserialize, Serialize};

use crate::theme::app_theme::AppPalette;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum NexusTerminalThemeMode {
    #[default]
    MatchAppTheme,
    Light,
    SolarizedLight,
}

impl NexusTerminalThemeMode {
    pub const ALL: &'static [NexusTerminalThemeMode] = &[
        Self::MatchAppTheme,
        Self::Light,
        Self::SolarizedLight,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            Self::MatchAppTheme => "match_app_theme",
            Self::Light => "light",
            Self::SolarizedLight => "solarized_light",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::MatchAppTheme => "Match App Theme (Dark)",
            Self::Light => "Light Terminal",
            Self::SolarizedLight => "Solarized Light",
        }
    }

    pub fn terminal_palette(&self, app_palette: AppPalette) -> TerminalPalette {
        match self {
            Self::MatchAppTheme => TerminalPalette {
                mode: *self,
                background: app_palette.background,
                foreground: app_palette.text_primary,
                cursor: app_palette.primary_color,
                selection_bg: app_palette.surface_color,
                ansi_16: [
                    0x1E1F29, // 0: Black
                    app_palette.error_color,
                    app_palette.success_color,
                    app_palette.warning_color,
                    app_palette.primary_color,
                    app_palette.title_color,
                    0x56B6C2, // 6: Cyan
                    app_palette.text_color,
                    app_palette.text_muted,
                    0xFF6E6E, // 9: Bright Red
                    0xA9DC76, // 10: Bright Green
                    app_palette.accent_color,
                    0x7AA2F7, // 12: Bright Blue
                    0xCBA6F7, // 13: Bright Magenta
                    0x7DCFFF, // 14: Bright Cyan
                    0xFFFFFF, // 15: Bright White
                ],
            },
            Self::Light => TerminalPalette {
                mode: *self,
                background: 0xFAFAFA,
                foreground: 0x1F2328,
                cursor: 0x0969DA,
                selection_bg: 0xDDF4FF,
                ansi_16: [
                    0x24292F, // 0: Black
                    0xCF222E, // 1: Red
                    0x116329, // 2: Green
                    0x9A6700, // 3: Yellow
                    0x0969DA, // 4: Blue
                    0x8250DF, // 5: Magenta
                    0x1B7C83, // 6: Cyan
                    0x6E7781, // 7: White
                    0x57606A, // 8: Bright Black
                    0xA40E26, // 9: Bright Red
                    0x1A7F37, // 10: Bright Green
                    0xBF8700, // 11: Bright Yellow
                    0x218BFF, // 12: Bright Blue
                    0xA475F9, // 13: Bright Magenta
                    0x3192AA, // 14: Bright Cyan
                    0x1F2328, // 15: Bright White (dark text on light bg)
                ],
            },
            Self::SolarizedLight => TerminalPalette {
                mode: *self,
                background: 0xFDF6E3,
                foreground: 0x586E75,
                cursor: 0x268BD2,
                selection_bg: 0xEEE8D5,
                ansi_16: [
                    0x073642, // 0: base02
                    0xDC322F, // 1: red
                    0x859900, // 2: green
                    0xB58900, // 3: yellow
                    0x268BD2, // 4: blue
                    0xD33682, // 5: magenta
                    0x2AA198, // 6: cyan
                    0xEEE8D5, // 7: base2
                    0x002B36, // 8: base03
                    0xCB4B16, // 9: orange
                    0x586E75, // 10: base01
                    0x657B83, // 11: base00
                    0x839496, // 12: base0
                    0x6C71C4, // 13: violet
                    0x93A1A1, // 14: base1
                    0xFDF6E3, // 15: base3
                ],
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalPalette {
    pub mode: NexusTerminalThemeMode,
    pub background: u32,
    pub foreground: u32,
    pub cursor: u32,
    pub selection_bg: u32,
    pub ansi_16: [u32; 16],
}

impl TerminalPalette {
    pub fn resolve_vt_color(&self, color: vt100::Color, is_foreground: bool) -> u32 {
        match color {
            vt100::Color::Default => {
                if is_foreground {
                    self.foreground
                } else {
                    self.background
                }
            }
            vt100::Color::Idx(idx) => self.resolve_indexed_color(idx),
            vt100::Color::Rgb(r, g, b) => ((r as u32) << 16) | ((g as u32) << 8) | (b as u32),
        }
    }

    pub fn resolve_indexed_color(&self, idx: u8) -> u32 {
        match idx {
            0..=15 => self.ansi_16[idx as usize],
            16..=231 => {
                let n = idx - 16;
                let r_idx = n / 36;
                let g_idx = (n % 36) / 6;
                let b_idx = n % 6;
                let levels = [0u32, 95, 135, 175, 215, 255];
                let r = levels[r_idx as usize];
                let g = levels[g_idx as usize];
                let b = levels[b_idx as usize];
                (r << 16) | (g << 8) | b
            }
            232..=255 => {
                let gray = 8 + (idx as u32 - 232) * 10;
                (gray << 16) | (gray << 8) | gray
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::app_theme::AppThemeType;

    #[test]
    fn terminal_theme_modes_resolve_distinct_palettes() {
        let app_palette = AppThemeType::Antigravity.palette();
        let dark = NexusTerminalThemeMode::MatchAppTheme.terminal_palette(app_palette);
        let light = NexusTerminalThemeMode::Light.terminal_palette(app_palette);
        let solarized = NexusTerminalThemeMode::SolarizedLight.terminal_palette(app_palette);

        assert_eq!(dark.background, 0x1D1E25);
        assert_eq!(light.background, 0xFAFAFA);
        assert_eq!(solarized.background, 0xFDF6E3);
        assert_eq!(solarized.foreground, 0x586E75);
    }

    #[test]
    fn resolve_vt_color_handles_default_ansi16_cube_grayscale_and_rgb() {
        let app_palette = AppThemeType::Antigravity.palette();
        let pal = NexusTerminalThemeMode::MatchAppTheme.terminal_palette(app_palette);

        assert_eq!(
            pal.resolve_vt_color(vt100::Color::Default, true),
            pal.foreground
        );
        assert_eq!(
            pal.resolve_vt_color(vt100::Color::Default, false),
            pal.background
        );
        assert_eq!(
            pal.resolve_vt_color(vt100::Color::Idx(2), true),
            app_palette.success_color
        );
        // 6x6x6 cube index 196 = pure red (r=5 -> 255, g=0, b=0)
        assert_eq!(pal.resolve_vt_color(vt100::Color::Idx(196), true), 0xFF0000);
        // Grayscale index 232 = 0x080808
        assert_eq!(pal.resolve_vt_color(vt100::Color::Idx(232), true), 0x080808);
        // 24-bit RGB
        assert_eq!(
            pal.resolve_vt_color(vt100::Color::Rgb(0x12, 0x34, 0x56), true),
            0x123456
        );
    }
}
