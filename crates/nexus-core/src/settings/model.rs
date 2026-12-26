//! The settings model. Defaults and ranges come from the Dart `SettingsService`.

macro_rules! dart_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $dart:literal, $label:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            /// The Dart enum `name`.
            pub fn dart_name(self) -> &'static str {
                match self { $($name::$variant => $dart),+ }
            }
            /// The human label the Dart enum shows (also accepted by the Dart loader).
            pub fn label(self) -> &'static str {
                match self { $($name::$variant => $label),+ }
            }
        }
    };
}

dart_enum!(AppTheme {
    Dark2026 => "dark2026", "",
    Antigravity => "antigravity", "",
    Light => "light", "",
    Light2026 => "light2026", "",
    LightModern => "lightModern", "",
    ZedOneLight => "zedOneLight", "",
    DarkModern => "darkModern", "",
    CatppuccinMocha => "catppuccinMocha", "",
    CatppuccinMacchiato => "catppuccinMacchiato", "",
    VscodeDark => "vscodeDark", "",
    JetbrainsDarcula => "jetbrainsDarcula", "",
    TokyoNight => "tokyoNight", "",
    TokyoNightStorm => "tokyoNightStorm", "",
    Nord => "nord", "",
    OneDarkPro => "oneDarkPro", "",
    ZedOneDark => "zedOneDark", "",
    Dracula => "dracula", "",
    MonokaiPro => "monokaiPro", "",
    GruvboxDark => "gruvboxDark", "",
    Herdr => "herdr", "",
});

dart_enum!(TerminalThemeMode {
    AntigravityDark => "antigravityDark", "Antigravity Dark",
    FollowAppTheme => "followAppTheme", "Follow App Theme",
    ClassicDark => "classicDark", "Classic Dark",
    HighContrast => "highContrast", "High Contrast",
    MatrixGreen => "matrixGreen", "Matrix Green",
});

dart_enum!(TerminalFontFamily {
    CourierNew => "courierNew", "Courier New",
    Consolas => "consolas", "Consolas",
    CascadiaMono => "cascadiaMono", "Cascadia Mono",
    JetbrainsMono => "jetbrainsMono", "JetBrains Mono",
    FiraCodeNerdFontMono => "firaCodeNerdFontMono", "FiraCode Nerd Font Mono",
    LucidaConsole => "lucidaConsole", "Lucida Console",
    Monospace => "monospace", "System Monospace",
});

dart_enum!(TabStyle {
    Pill => "pill", "Pill",
    Classic => "classic", "Classic",
    Attached => "attached", "Attached",
});

impl AppTheme {
    /// camelCase to snake_case, as `_themeToYamlString` writes it.
    pub fn yaml_name(self) -> String {
        let mut out = String::new();
        for c in self.dart_name().chars() {
            if c.is_ascii_uppercase() {
                out.push('_');
                out.push(c.to_ascii_lowercase());
            } else {
                out.push(c);
            }
        }
        out
    }
}

/// Dart enum names (and labels, where the Dart loader also accepts them) for
/// the enum-valued keys that `Settings` keeps as strings.
pub(crate) struct Choices {
    pub names: &'static [&'static str],
    pub labels: &'static [&'static str],
}

pub(crate) const PULSE_STYLE: Choices = Choices {
    names: &["neonSonarWave", "breathingGlowCore", "telemetryHeartbeat", "classicRadar"],
    labels: &["Neon Sonar Wave", "Breathing Glow Core", "Telemetry Heartbeat", "Classic Radar"],
};
pub(crate) const PULSE_COLOR: Choices = Choices {
    names: &["emerald", "ruby", "sapphire", "amethyst", "diamond", "amber"],
    labels: &[
        "Emerald (Cyber Green)",
        "Ruby (Crimson Rose)",
        "Sapphire (Electric Azure)",
        "Amethyst (Neon Violet)",
        "Diamond (Frost White)",
        "Amber (Solar Gold)",
    ],
};
pub(crate) const APP_FONT_SIZE: Choices =
    Choices { names: &["small", "medium", "large", "extraLarge"], labels: &[] };
pub(crate) const TOOLS_VIEW: Choices = Choices { names: &["list", "grid"], labels: &[] };
pub(crate) const NODE_VIEW: Choices = Choices { names: &["cards", "tree", "table", "map"], labels: &[] };
pub(crate) const FE_DENSITY: Choices = Choices { names: &["compact", "standard", "large"], labels: &[] };
pub(crate) const FE_FONT: Choices = Choices { names: &["monospace", "sansSerif"], labels: &[] };
pub(crate) const FE_ICONS: Choices = Choices { names: &["smart", "classic"], labels: &[] };
pub(crate) const FE_STATUS: Choices = Choices { names: &["detailed", "minimal"], labels: &[] };
pub(crate) const FE_ARCHIVE: Choices = Choices { names: &["tarGz", "zip"], labels: &[] };
pub(crate) const FE_SORT: Choices = Choices { names: &["name", "size", "modified"], labels: &[] };
pub(crate) const NOTEBOOK_FONT: Choices = Choices {
    names: &[
        "sameAsTerminal",
        "segoeUi",
        "calibri",
        "arial",
        "georgia",
        "courierNew",
        "consolas",
        "cascadiaMono",
        "jetbrainsMono",
        "firaCodeNerdFontMono",
    ],
    labels: &[
        "Same as Terminal",
        "Segoe UI",
        "Calibri",
        "Arial",
        "Georgia",
        "Courier New",
        "Consolas",
        "Cascadia Mono",
        "JetBrains Mono",
        "FiraCode Nerd Font Mono",
    ],
};

/// Case-insensitive lookup by name or label; returns the canonical Dart name.
pub(crate) fn choose(c: &Choices, value: &str) -> Option<&'static str> {
    let v = value.trim().to_lowercase();
    for (i, n) in c.names.iter().enumerate() {
        if n.to_lowercase() == v || c.labels.get(i).is_some_and(|l| l.to_lowercase() == v) {
            return Some(n);
        }
    }
    None
}

/// Fixed tab widths offered in Settings > Session Tabs (0 = Auto).
pub const TAB_WIDTH_CHOICES: [i64; 6] = [140, 160, 180, 200, 240, 280];
pub const DEFAULT_TAB_WIDTH: i64 = 200;

pub const STATUS_BAR_FONT_SIZE_DEFAULT: f64 = 11.5;
pub const STATUS_BAR_FONT_SIZE_MIN: f64 = 10.0;
pub const STATUS_BAR_FONT_SIZE_MAX: f64 = 18.0;

/// The width of the File Explorer's sidebar.
pub const PLACES_WIDTH_DEFAULT: f64 = 230.0;
pub const PLACES_WIDTH_MIN: f64 = 200.0;
pub const PLACES_WIDTH_MAX: f64 = 350.0;

/// `interface_font` when the user picked none (Dart `defaultInterfaceFont`).
pub const DEFAULT_INTERFACE_FONT: &str = "Courier";
/// The range of `ui_zoom`.
pub const UI_ZOOM_MIN: f64 = 0.5;
pub const UI_ZOOM_MAX: f64 = 2.0;

/// Dart `setInterfaceFont`: the name as it is stored. Quotes and
/// backslashes go, because Dart writes the name between quotes as it is; an
/// empty name is the default. Dart trims before it drops them and trims
/// again at its next load; here the name is trimmed after, which is where
/// Dart ends up. A name read from the file is cleaned the same way.
pub fn clean_interface_font(typed: &str) -> String {
    let name: String = typed.chars().filter(|c| !matches!(c, '"' | '\\')).collect();
    let name = name.trim();
    if name.is_empty() { DEFAULT_INTERFACE_FONT.to_string() } else { name.to_string() }
}

pub const ZOOM_MIN: f64 = 0.6;
pub const ZOOM_MAX: f64 = 2.0;

/// Every key `_saveSettings` writes, in snake_case and in the same order.
/// Nested YAML keys are flat fields.
#[derive(Clone, PartialEq)]
pub struct Settings {
    pub nexus_only_when_active: bool,
    pub nexus_auto_close_tab_on_disconnect: bool,
    pub nexus_auto_session_logging: bool,
    pub nexus_cascade_exit: bool,
    pub nexus_runbook_show_send_progress: bool,
    pub nexus_runbook_auto_close: bool,
    pub nexus_runbook_auto_close_delay: i64,
    pub show_nodes_tab: bool,
    pub nexus_pulse_style: String,
    pub nexus_pulse_color: String,
    pub nexus_tab_style: TabStyle,
    /// Width of every tab in px; 0 sizes each tab to its label.
    pub nexus_tab_width: i64,
    pub floating_command_width: f64,
    pub right_sidebar_width: f64,
    pub left_sidebar_width: f64,
    pub app_theme: AppTheme,
    pub app_font_size: String,
    pub border_animation_duration: f64,
    pub remember_me: bool,
    pub remembered_username: String,
    pub tools_page_view: String,
    pub gilan_dashboard_url: String,
    pub gilan_dashboard_username: String,
    pub nodes_page_view_current: String,
    pub nodes_page_view_enabled: Vec<String>,
    pub auto_check_updates: bool,
    pub auto_download_updates: bool,
    pub transfer_notifications: bool,
    /// The sounds of the agents in the tabs. Not in Dart.
    pub agent_sounds: bool,
    /// The Agents panel lists by group instead of by state. Not in Dart.
    pub agents_by_group: bool,
    pub reduce_motion: bool,
    pub show_session_dialog_at_startup: bool,
    pub update_remote_path: String,
    pub runbook_folder: String,
    pub local_shell: String,
    pub logs_folder: String,
    pub sessions_folder: String,
    pub file_explorer_density: String,
    pub file_explorer_font_family: String,
    pub file_explorer_icon_theme: String,
    pub file_explorer_status_bar: String,
    pub file_explorer_archive_format: String,
    pub file_explorer_sort_key: String,
    pub file_explorer_sort_descending: bool,
    /// The folders of this computer pinned to the File Explorer's sidebar.
    /// Not in Dart.
    pub file_explorer_pins: Vec<String>,
    /// How wide that sidebar is. Not in Dart.
    pub file_explorer_places_width: f64,
    pub nexus_terminal_font_family: TerminalFontFamily,
    pub nexus_terminal_font_size: f64,
    pub status_bar_font_size: f64,
    pub nexus_terminal_line_height: f64,
    /// 100 to 900; the terminal draws with the hundred at or below it.
    pub nexus_terminal_font_weight: i64,
    /// Weight of bold terminal text; Dart only sets it in settings.yaml.
    pub nexus_terminal_font_weight_bold: i64,
    /// Multiplier on the font's own cell width, 0.8 to 1.5.
    pub nexus_terminal_cell_width: f64,
    /// Multiplier on wheel movement while a program owns the screen, 0.25 to 4.
    pub nexus_terminal_scroll_speed: f64,
    /// Scale of the whole interface, 0.5 to 2. Read and written so the file
    /// keeps Dart's lines; the interface does not use it yet.
    pub ui_zoom: f64,
    /// The font of the interface outside the terminals: an installed font's
    /// name. `Courier` is the default.
    pub interface_font: String,
    pub nexus_terminal_theme_mode: TerminalThemeMode,
    pub notebook_heading_font: String,
    pub notebook_heading_size: f64,
    pub notebook_text_font: String,
    pub notebook_text_size: f64,
    pub notebook_text_line_height: f64,
    pub notebook_code_font: String,
    pub notebook_code_size: f64,
    pub notebook_max_width: f64,
    pub notebook_zoom: f64,
    pub notebook_render_markdown: bool,
    pub pinned_tools: Vec<String>,
    /// Top-level blocks whose key the Dart app does not know, verbatim, written after the known keys.
    pub unknown_blocks: Vec<String>,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("nexus_only_when_active", &self.nexus_only_when_active)
            .field("nexus_auto_close_tab_on_disconnect", &self.nexus_auto_close_tab_on_disconnect)
            .field("nexus_auto_session_logging", &self.nexus_auto_session_logging)
            .field("nexus_cascade_exit", &self.nexus_cascade_exit)
            .field("nexus_runbook_show_send_progress", &self.nexus_runbook_show_send_progress)
            .field("nexus_runbook_auto_close", &self.nexus_runbook_auto_close)
            .field("nexus_runbook_auto_close_delay", &self.nexus_runbook_auto_close_delay)
            .field("show_nodes_tab", &self.show_nodes_tab)
            .field("nexus_pulse_style", &self.nexus_pulse_style)
            .field("nexus_pulse_color", &self.nexus_pulse_color)
            .field("nexus_tab_style", &self.nexus_tab_style)
            .field("nexus_tab_width", &self.nexus_tab_width)
            .field("floating_command_width", &self.floating_command_width)
            .field("right_sidebar_width", &self.right_sidebar_width)
            .field("left_sidebar_width", &self.left_sidebar_width)
            .field("app_theme", &self.app_theme)
            .field("app_font_size", &self.app_font_size)
            .field("border_animation_duration", &self.border_animation_duration)
            .field("remember_me", &self.remember_me)
            .field("remembered_username", &self.remembered_username)
            .field("tools_page_view", &self.tools_page_view)
            .field("gilan_dashboard_url", &self.gilan_dashboard_url)
            .field("gilan_dashboard_username", &self.gilan_dashboard_username)
            .field("nodes_page_view_current", &self.nodes_page_view_current)
            .field("nodes_page_view_enabled", &self.nodes_page_view_enabled)
            .field("auto_check_updates", &self.auto_check_updates)
            .field("auto_download_updates", &self.auto_download_updates)
            .field("transfer_notifications", &self.transfer_notifications)
            .field("agent_sounds", &self.agent_sounds)
            .field("agents_by_group", &self.agents_by_group)
            .field("reduce_motion", &self.reduce_motion)
            .field("show_session_dialog_at_startup", &self.show_session_dialog_at_startup)
            .field("update_remote_path", &self.update_remote_path)
            .field("runbook_folder", &self.runbook_folder)
            .field("local_shell", &self.local_shell)
            .field("logs_folder", &self.logs_folder)
            .field("sessions_folder", &self.sessions_folder)
            .field("file_explorer_density", &self.file_explorer_density)
            .field("file_explorer_font_family", &self.file_explorer_font_family)
            .field("file_explorer_icon_theme", &self.file_explorer_icon_theme)
            .field("file_explorer_status_bar", &self.file_explorer_status_bar)
            .field("file_explorer_archive_format", &self.file_explorer_archive_format)
            .field("file_explorer_sort_key", &self.file_explorer_sort_key)
            .field("file_explorer_sort_descending", &self.file_explorer_sort_descending)
            .field("file_explorer_pins", &self.file_explorer_pins)
            .field("file_explorer_places_width", &self.file_explorer_places_width)
            .field("nexus_terminal_font_family", &self.nexus_terminal_font_family)
            .field("nexus_terminal_font_size", &self.nexus_terminal_font_size)
            .field("status_bar_font_size", &self.status_bar_font_size)
            .field("nexus_terminal_line_height", &self.nexus_terminal_line_height)
            .field("nexus_terminal_font_weight", &self.nexus_terminal_font_weight)
            .field("nexus_terminal_font_weight_bold", &self.nexus_terminal_font_weight_bold)
            .field("nexus_terminal_cell_width", &self.nexus_terminal_cell_width)
            .field("nexus_terminal_scroll_speed", &self.nexus_terminal_scroll_speed)
            .field("ui_zoom", &self.ui_zoom)
            .field("interface_font", &self.interface_font)
            .field("nexus_terminal_theme_mode", &self.nexus_terminal_theme_mode)
            .field("notebook_heading_font", &self.notebook_heading_font)
            .field("notebook_heading_size", &self.notebook_heading_size)
            .field("notebook_text_font", &self.notebook_text_font)
            .field("notebook_text_size", &self.notebook_text_size)
            .field("notebook_text_line_height", &self.notebook_text_line_height)
            .field("notebook_code_font", &self.notebook_code_font)
            .field("notebook_code_size", &self.notebook_code_size)
            .field("notebook_max_width", &self.notebook_max_width)
            .field("notebook_zoom", &self.notebook_zoom)
            .field("notebook_render_markdown", &self.notebook_render_markdown)
            .field("pinned_tools", &self.pinned_tools)
            .field("unknown_blocks", &format_args!("<{} block(s) redacted>", self.unknown_blocks.len()))
            .finish()
    }
}

impl Default for Settings {
    fn default() -> Self {
        let s = |v: &str| v.to_string();
        Settings {
            nexus_only_when_active: false,
            nexus_auto_close_tab_on_disconnect: false,
            nexus_auto_session_logging: true,
            nexus_cascade_exit: false,
            nexus_runbook_show_send_progress: false,
            nexus_runbook_auto_close: true,
            nexus_runbook_auto_close_delay: 1,
            show_nodes_tab: false,
            nexus_pulse_style: s("neonSonarWave"),
            nexus_pulse_color: s("emerald"),
            // Dart starts with Pill; the owner chose Attached (2026-12-21).
            nexus_tab_style: TabStyle::Attached,
            nexus_tab_width: DEFAULT_TAB_WIDTH,
            floating_command_width: 50.0,
            right_sidebar_width: 440.0,
            left_sidebar_width: 170.0,
            app_theme: AppTheme::Dark2026,
            app_font_size: s("medium"),
            border_animation_duration: 8.0,
            remember_me: true,
            remembered_username: s("admin"),
            tools_page_view: s("grid"),
            gilan_dashboard_url: String::new(),
            gilan_dashboard_username: String::new(),
            nodes_page_view_current: s("cards"),
            nodes_page_view_enabled: ["cards", "tree", "table", "map"].map(s).to_vec(),
            auto_check_updates: true,
            auto_download_updates: false,
            transfer_notifications: true,
            agent_sounds: true,
            agents_by_group: false,
            reduce_motion: false,
            show_session_dialog_at_startup: true,
            update_remote_path: String::new(),
            runbook_folder: String::new(),
            local_shell: String::new(),
            logs_folder: String::new(),
            sessions_folder: String::new(),
            file_explorer_density: s("standard"),
            file_explorer_font_family: s("monospace"),
            file_explorer_icon_theme: s("smart"),
            file_explorer_status_bar: s("detailed"),
            file_explorer_archive_format: s("tarGz"),
            file_explorer_sort_key: s("name"),
            file_explorer_sort_descending: false,
            file_explorer_pins: Vec::new(),
            file_explorer_places_width: PLACES_WIDTH_DEFAULT,
            nexus_terminal_font_family: TerminalFontFamily::JetbrainsMono,
            nexus_terminal_font_size: 14.0,
            status_bar_font_size: STATUS_BAR_FONT_SIZE_DEFAULT,
            nexus_terminal_line_height: 1.25,
            nexus_terminal_font_weight: 400,
            nexus_terminal_font_weight_bold: 700,
            nexus_terminal_cell_width: 1.0,
            nexus_terminal_scroll_speed: 1.0,
            ui_zoom: 1.0,
            interface_font: s(DEFAULT_INTERFACE_FONT),
            nexus_terminal_theme_mode: TerminalThemeMode::FollowAppTheme,
            notebook_heading_font: s("segoeUi"),
            notebook_heading_size: 20.0,
            notebook_text_font: s("segoeUi"),
            notebook_text_size: 13.0,
            notebook_text_line_height: 1.5,
            notebook_code_font: s("sameAsTerminal"),
            notebook_code_size: 13.0,
            notebook_max_width: 0.0,
            notebook_zoom: 1.0,
            notebook_render_markdown: true,
            pinned_tools: vec![s("cluster_deployment")],
            unknown_blocks: Vec::new(),
        }
    }
}

/// Dart `clampZoom`: round to one decimal, then clamp.
pub(crate) fn clamp_zoom(zoom: f64) -> f64 {
    ((zoom * 10.0).round() / 10.0).clamp(ZOOM_MIN, ZOOM_MAX)
}

impl Settings {
    /// Clamp every ranged value to the range the Dart loader accepts.
    pub(crate) fn clamp(&mut self) {
        fn c(v: &mut f64, lo: f64, hi: f64) {
            *v = if v.is_nan() { lo } else { v.clamp(lo, hi) };
        }
        self.nexus_runbook_auto_close_delay = self.nexus_runbook_auto_close_delay.clamp(1, 30);
        c(&mut self.floating_command_width, 20.0, 100.0);
        c(&mut self.right_sidebar_width, 320.0, 1200.0);
        c(&mut self.left_sidebar_width, 50.0, 480.0);
        c(&mut self.file_explorer_places_width, PLACES_WIDTH_MIN, PLACES_WIDTH_MAX);
        c(&mut self.border_animation_duration, 1.0, 30.0);
        c(&mut self.nexus_terminal_font_size, 8.0, 36.0);
        c(&mut self.status_bar_font_size, STATUS_BAR_FONT_SIZE_MIN, STATUS_BAR_FONT_SIZE_MAX);
        c(&mut self.nexus_terminal_line_height, 0.8, 2.0);
        self.nexus_terminal_font_weight = self.nexus_terminal_font_weight.clamp(100, 900);
        self.nexus_terminal_font_weight_bold = self.nexus_terminal_font_weight_bold.clamp(100, 900);
        c(&mut self.nexus_terminal_cell_width, 0.8, 1.5);
        c(&mut self.nexus_terminal_scroll_speed, 0.25, 4.0);
        c(&mut self.ui_zoom, UI_ZOOM_MIN, UI_ZOOM_MAX);
        self.interface_font = clean_interface_font(&self.interface_font);
        c(&mut self.notebook_heading_size, 8.0, 48.0);
        c(&mut self.notebook_text_size, 8.0, 36.0);
        c(&mut self.notebook_text_line_height, 1.0, 2.5);
        c(&mut self.notebook_code_size, 8.0, 36.0);
        c(&mut self.notebook_max_width, 0.0, 4000.0);
        c(&mut self.notebook_zoom, ZOOM_MIN, ZOOM_MAX);
        self.notebook_zoom = clamp_zoom(self.notebook_zoom);
    }
}
