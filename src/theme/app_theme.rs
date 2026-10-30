use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AppThemeType {
    #[default]
    Antigravity,
    CatppuccinMocha,
    CatppuccinMacchiato,
    VscodeDark,
    JetbrainsDarcula,
    TokyoNight,
    TokyoNightStorm,
    Nord,
    OneDarkPro,
    Dracula,
    MonokaiPro,
    GruvboxDark,
}

impl AppThemeType {
    pub const ALL: &'static [AppThemeType] = &[
        AppThemeType::Antigravity,
        AppThemeType::CatppuccinMocha,
        AppThemeType::CatppuccinMacchiato,
        AppThemeType::VscodeDark,
        AppThemeType::JetbrainsDarcula,
        AppThemeType::TokyoNight,
        AppThemeType::TokyoNightStorm,
        AppThemeType::Nord,
        AppThemeType::OneDarkPro,
        AppThemeType::Dracula,
        AppThemeType::MonokaiPro,
        AppThemeType::GruvboxDark,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::CatppuccinMocha => "catppuccin_mocha",
            Self::CatppuccinMacchiato => "catppuccin_macchiato",
            Self::VscodeDark => "vscode_dark",
            Self::JetbrainsDarcula => "jetbrains_darcula",
            Self::TokyoNight => "tokyo_night",
            Self::TokyoNightStorm => "tokyo_night_storm",
            Self::Nord => "nord",
            Self::OneDarkPro => "one_dark_pro",
            Self::Dracula => "dracula",
            Self::MonokaiPro => "monokai_pro",
            Self::GruvboxDark => "gruvbox_dark",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Antigravity => "Dark Mode Antigravity",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinMacchiato => "Catppuccin Macchiato",
            Self::VscodeDark => "VS Code Dark+",
            Self::JetbrainsDarcula => "JetBrains Darcula",
            Self::TokyoNight => "Tokyo Night",
            Self::TokyoNightStorm => "Tokyo Night Storm",
            Self::Nord => "Nord",
            Self::OneDarkPro => "One Dark Pro",
            Self::Dracula => "Dracula",
            Self::MonokaiPro => "Monokai Pro",
            Self::GruvboxDark => "Gruvbox Dark",
        }
    }

    pub fn from_id_or_name(raw: &str) -> Self {
        let normalized = raw.trim().to_ascii_lowercase();
        for variant in Self::ALL {
            if variant.id() == normalized
                || variant.label().to_ascii_lowercase() == normalized
                || format!("{:?}", variant).to_ascii_lowercase() == normalized
            {
                return *variant;
            }
        }
        Self::Antigravity
    }

    pub fn palette(&self) -> AppPalette {
        match self {
            Self::Antigravity => AppPalette {
                id: "antigravity",
                name: "Dark Mode Antigravity",
                background: 0x1D1E25,
                surface_color: 0x252630,
                surface_secondary: 0x20212B,
                primary_color: 0x5AB9EA,
                accent_color: 0xE5C07B,
                text_primary: 0xE6E6E6,
                text_color: 0xB0B3B8,
                text_muted: 0x787B86,
                title_color: 0x4A6572,
                input_border_color: 0x383A45,
                error_color: 0xE06C75,
                success_color: 0x98C379,
                warning_color: 0xE5C07B,
            },
            Self::CatppuccinMocha => AppPalette {
                id: "catppuccin_mocha",
                name: "Catppuccin Mocha",
                background: 0x1E1E2E,
                surface_color: 0x2A2B3D,
                surface_secondary: 0x181825,
                primary_color: 0x89B4FA,
                accent_color: 0xF9E2AF,
                text_primary: 0xCDD6F4,
                text_color: 0xBAC2DE,
                text_muted: 0x6C7086,
                title_color: 0xCBA6F7,
                input_border_color: 0x45475A,
                error_color: 0xF38BA8,
                success_color: 0xA6E3A1,
                warning_color: 0xFAB387,
            },
            Self::CatppuccinMacchiato => AppPalette {
                id: "catppuccin_macchiato",
                name: "Catppuccin Macchiato",
                background: 0x24273A,
                surface_color: 0x303446,
                surface_secondary: 0x1E2030,
                primary_color: 0x8AADF4,
                accent_color: 0xEED49F,
                text_primary: 0xCAD3F5,
                text_color: 0xB8C0E0,
                text_muted: 0x6E738D,
                title_color: 0xC6A0F6,
                input_border_color: 0x494D64,
                error_color: 0xED8796,
                success_color: 0xA6DA95,
                warning_color: 0xF5A97F,
            },
            Self::VscodeDark => AppPalette {
                id: "vscode_dark",
                name: "VS Code Dark+",
                background: 0x1E1E1E,
                surface_color: 0x252526,
                surface_secondary: 0x181818,
                primary_color: 0x007ACC,
                accent_color: 0xDCDCAA,
                text_primary: 0xE6E6E6,
                text_color: 0xCCCCCC,
                text_muted: 0x808080,
                title_color: 0x4EC9B0,
                input_border_color: 0x3C3C3C,
                error_color: 0xF14C4C,
                success_color: 0x89D185,
                warning_color: 0xCCA700,
            },
            Self::JetbrainsDarcula => AppPalette {
                id: "jetbrains_darcula",
                name: "JetBrains Darcula",
                background: 0x2B2B2B,
                surface_color: 0x313335,
                surface_secondary: 0x242627,
                primary_color: 0x589DF6,
                accent_color: 0xFFC66D,
                text_primary: 0xD0D6DC,
                text_color: 0xA9B7C6,
                text_muted: 0x787D82,
                title_color: 0x6897BB,
                input_border_color: 0x4B4B4B,
                error_color: 0xBC3F3C,
                success_color: 0x629755,
                warning_color: 0xBBB529,
            },
            Self::TokyoNight => AppPalette {
                id: "tokyo_night",
                name: "Tokyo Night",
                background: 0x1A1B26,
                surface_color: 0x24283B,
                surface_secondary: 0x16161E,
                primary_color: 0x7AA2F7,
                accent_color: 0xE0AF68,
                text_primary: 0xC0CAF5,
                text_color: 0xA9B1D6,
                text_muted: 0x565F89,
                title_color: 0x7DCFFF,
                input_border_color: 0x383E5A,
                error_color: 0xF7768E,
                success_color: 0x9ECE6A,
                warning_color: 0xFF9E64,
            },
            Self::TokyoNightStorm => AppPalette {
                id: "tokyo_night_storm",
                name: "Tokyo Night Storm",
                background: 0x24283B,
                surface_color: 0x2E334D,
                surface_secondary: 0x1F2335,
                primary_color: 0x7AA2F7,
                accent_color: 0xE0AF68,
                text_primary: 0xC0CAF5,
                text_color: 0xA9B1D6,
                text_muted: 0x565F89,
                title_color: 0x7DCFFF,
                input_border_color: 0x414868,
                error_color: 0xF7768E,
                success_color: 0x9ECE6A,
                warning_color: 0xFF9E64,
            },
            Self::Nord => AppPalette {
                id: "nord",
                name: "Nord",
                background: 0x2E3440,
                surface_color: 0x3B4252,
                surface_secondary: 0x272C36,
                primary_color: 0x88C0D0,
                accent_color: 0xEBCB8B,
                text_primary: 0xECEFF4,
                text_color: 0xD8DEE9,
                text_muted: 0x7B88A1,
                title_color: 0x81A1C1,
                input_border_color: 0x4C566A,
                error_color: 0xBF616A,
                success_color: 0xA3BE8C,
                warning_color: 0xD08770,
            },
            Self::OneDarkPro => AppPalette {
                id: "one_dark_pro",
                name: "One Dark Pro",
                background: 0x282C34,
                surface_color: 0x21252B,
                surface_secondary: 0x1B1F23,
                primary_color: 0x61AFEF,
                accent_color: 0xE5C07B,
                text_primary: 0xDCDFE4,
                text_color: 0xABB2BF,
                text_muted: 0x5C6370,
                title_color: 0xC678DD,
                input_border_color: 0x3E4451,
                error_color: 0xE06C75,
                success_color: 0x98C379,
                warning_color: 0xD19A66,
            },
            Self::Dracula => AppPalette {
                id: "dracula",
                name: "Dracula",
                background: 0x282A36,
                surface_color: 0x343746,
                surface_secondary: 0x21222C,
                primary_color: 0xBD93F9,
                accent_color: 0xF1FA8C,
                text_primary: 0xF8F8F2,
                text_color: 0xE2E2DC,
                text_muted: 0x6272A4,
                title_color: 0x8BE9FD,
                input_border_color: 0x44475A,
                error_color: 0xFF5555,
                success_color: 0x50FA7B,
                warning_color: 0xFFB86C,
            },
            Self::MonokaiPro => AppPalette {
                id: "monokai_pro",
                name: "Monokai Pro",
                background: 0x2D2A2E,
                surface_color: 0x3A373B,
                surface_secondary: 0x221F22,
                primary_color: 0xFFD866,
                accent_color: 0xFC9867,
                text_primary: 0xFCFCFA,
                text_color: 0xE1E1DF,
                text_muted: 0x727072,
                title_color: 0x78DCE8,
                input_border_color: 0x49464E,
                error_color: 0xFF6188,
                success_color: 0xA9DC76,
                warning_color: 0xFFD866,
            },
            Self::GruvboxDark => AppPalette {
                id: "gruvbox_dark",
                name: "Gruvbox Dark",
                background: 0x282828,
                surface_color: 0x32302F,
                surface_secondary: 0x1D2021,
                primary_color: 0x83A598,
                accent_color: 0xFABD2F,
                text_primary: 0xEBDBB2,
                text_color: 0xD5C4A1,
                text_muted: 0x928374,
                title_color: 0x8EC07C,
                input_border_color: 0x504945,
                error_color: 0xFB4934,
                success_color: 0xB8BB26,
                warning_color: 0xFE8019,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppPalette {
    pub id: &'static str,
    pub name: &'static str,
    pub background: u32,
    pub surface_color: u32,
    pub surface_secondary: u32,
    pub primary_color: u32,
    pub accent_color: u32,
    pub text_primary: u32,
    pub text_color: u32,
    pub text_muted: u32,
    pub title_color: u32,
    pub input_border_color: u32,
    pub error_color: u32,
    pub success_color: u32,
    pub warning_color: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum NexusTerminalFontFamily {
    #[default]
    CourierNew,
    Consolas,
    CascadiaMono,
    JetbrainsMono,
    LucidaConsole,
    Monospace,
}

impl NexusTerminalFontFamily {
    pub const ALL: &'static [NexusTerminalFontFamily] = &[
        Self::CourierNew,
        Self::Consolas,
        Self::CascadiaMono,
        Self::JetbrainsMono,
        Self::LucidaConsole,
        Self::Monospace,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::CourierNew => "Courier New",
            Self::Consolas => "Consolas",
            Self::CascadiaMono => "Cascadia Mono",
            Self::JetbrainsMono => "JetBrains Mono",
            Self::LucidaConsole => "Lucida Console",
            Self::Monospace => "System Monospace",
        }
    }

    pub fn font_family(&self) -> &'static str {
        match self {
            Self::CourierNew => "Courier New",
            Self::Consolas => "Consolas",
            Self::CascadiaMono => "Cascadia Mono",
            Self::JetbrainsMono => "JetBrains Mono",
            Self::LucidaConsole => "Lucida Console",
            Self::Monospace => "monospace",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_twelve_theme_palettes_resolve_correctly() {
        assert_eq!(AppThemeType::ALL.len(), 12);
        let default_palette = AppThemeType::Antigravity.palette();
        assert_eq!(default_palette.background, 0x1D1E25);
        assert_eq!(default_palette.surface_color, 0x252630);
        assert_eq!(default_palette.primary_color, 0x5AB9EA);
        assert_eq!(
            AppThemeType::from_id_or_name("catppuccin_mocha"),
            AppThemeType::CatppuccinMocha
        );
    }
}
