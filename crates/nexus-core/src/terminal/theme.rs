//! Terminal colour sets, copied from the Dart app
//! (`lib/theme/terminal_theme_helper.dart` and the vendored xterm
//! `TerminalThemes`).

use super::frame::Rgb;
use crate::settings::TerminalThemeMode;

#[derive(Clone, Debug, PartialEq)]
pub struct TerminalColors {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    /// Opacity of the selection tint over the cell background.
    pub selection_alpha: f32,
    /// The find's matches and the current one, painted translucent.
    pub search_hit: Rgb,
    pub search_current: Rgb,
    /// black, red, green, yellow, blue, magenta, cyan, white, then the bright set.
    pub ansi: [Rgb; 16],
}

const fn hex(v: u32) -> Rgb {
    Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Dart stores colours as ARGB; the alpha byte becomes an opacity.
fn alpha(argb: u32) -> f32 {
    ((argb >> 24) & 0xFF) as f32 / 255.0
}

/// Shared by xterm's `defaultTheme` and `whiteOnBlack`.
const XTERM_ANSI: [Rgb; 16] = [
    hex(0x000000),
    hex(0xCD3131),
    hex(0x0DBC79),
    hex(0xE5E510),
    hex(0x2472C8),
    hex(0xBC3FBC),
    hex(0x11A8CD),
    hex(0xE5E5E5),
    hex(0x666666),
    hex(0xF14C4C),
    hex(0x23D18B),
    hex(0xF5F543),
    hex(0x3B8EEA),
    hex(0xD670D6),
    hex(0x29B8DB),
    hex(0xFFFFFF),
];

/// The fixed colour set for `mode`, or `None` for `FollowAppTheme`, whose
/// colours come from the app palette (built by the UI layer).
pub fn builtin_colors(mode: TerminalThemeMode) -> Option<TerminalColors> {
    match mode {
        TerminalThemeMode::AntigravityDark => Some(TerminalColors {
            foreground: hex(0xE2E5EB),
            background: hex(0x0D0E12),
            cursor: hex(0x60A5FA),
            selection: hex(0x60A5FA),
            selection_alpha: alpha(0x4760A5FA),
            search_hit: hex(0x38BDF8),
            search_current: hex(0x60A5FA),
            ansi: [
                hex(0x16181E),
                hex(0xF87171),
                hex(0x34D399),
                hex(0xFBBF24),
                hex(0x60A5FA),
                hex(0xC084FC),
                hex(0x38BDF8),
                hex(0xE2E5EB),
                hex(0x5C6370),
                hex(0xFB7185),
                hex(0x4ADE80),
                hex(0xFDE047),
                hex(0x93C5FD),
                hex(0xE879F9),
                hex(0x67E8F9),
                hex(0xFFFFFF),
            ],
        }),
        TerminalThemeMode::ClassicDark => Some(TerminalColors {
            foreground: hex(0xCCCCCC),
            background: hex(0x1E1E1E),
            cursor: hex(0xAEAFAD),
            selection: hex(0xAEAFAD),
            selection_alpha: alpha(0xAAAEAFAD),
            search_hit: hex(0xFFFF2B),
            search_current: hex(0x31FF26),
            ansi: XTERM_ANSI,
        }),
        TerminalThemeMode::HighContrast => Some(TerminalColors {
            foreground: hex(0xFFFFFF),
            background: hex(0x000000),
            cursor: hex(0xAEAFAD),
            selection: hex(0xAEAFAD),
            selection_alpha: alpha(0xFFAEAFAD),
            search_hit: hex(0xFFFF2B),
            search_current: hex(0x31FF26),
            ansi: XTERM_ANSI,
        }),
        TerminalThemeMode::MatrixGreen => Some(TerminalColors {
            foreground: hex(0x20C20E),
            background: hex(0x070B08),
            cursor: hex(0x00FF66),
            selection: hex(0x00FF66),
            selection_alpha: alpha(0x5500FF66),
            search_hit: hex(0x00E676),
            search_current: hex(0x76FF03),
            ansi: [
                hex(0x000000),
                hex(0xFF4444),
                hex(0x20C20E),
                hex(0xD4E157),
                hex(0x00E5FF),
                hex(0x00FF66),
                hex(0x26A69A),
                hex(0xA5D6A7),
                hex(0x2E7D32),
                hex(0xFF5252),
                hex(0x69F0AE),
                hex(0xEEFF41),
                hex(0x40C4FF),
                hex(0xB9F6CA),
                hex(0x64FFDA),
                hex(0xE8F5E9),
            ],
        }),
        TerminalThemeMode::FollowAppTheme => None,
    }
}
