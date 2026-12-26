//! Reading and writing the Dart `settings.yaml` format.

use serde_yaml::Value;
use std::fmt::Write;

use super::model::*;
use super::SettingsError;

/// Keys the Dart app writes, plus keys its loader reads but `_saveSettings`
/// never writes (credentials, a legacy flag). None of them is "unknown".
const KNOWN_KEYS: &[&str] = &[
    "nexus_only_when_active",
    "nexus_auto_close_tab_on_disconnect",
    "nexus_auto_session_logging",
    "nexus_cascade_exit",
    "nexus_runbook_show_send_progress",
    "nexus_runbook_auto_close",
    "nexus_runbook_auto_close_delay",
    "show_nodes_tab",
    "nexus_pulse_style",
    "nexus_pulse_color",
    "nexus_tab_style",
    "nexus_tab_width",
    "floating_command_width",
    "right_sidebar_width",
    "left_sidebar_width",
    "app_theme",
    "app_font_size",
    "border_animation_duration",
    "remember_me",
    "remembered_username",
    "tools_page_view",
    "gilan_dashboard",
    "nodes_page_view",
    "auto_check_updates",
    "auto_download_updates",
    "transfer_notifications",
    "agent_sounds",
    "agents_by_group",
    "reduce_motion",
    "show_session_dialog_at_startup",
    "update_remote_path",
    "runbook_folder",
    "local_shell",
    "logs_folder",
    "sessions_folder",
    "file_explorer_density",
    "file_explorer_font_family",
    "file_explorer_icon_theme",
    "file_explorer_status_bar",
    "file_explorer_archive_format",
    "file_explorer_sort_key",
    "file_explorer_sort_descending",
    "file_explorer_pins",
    "file_explorer_places_width",
    "nexus_terminal_font_family",
    "nexus_terminal_font_size",
    "status_bar_font_size",
    "nexus_terminal_line_height",
    "nexus_terminal_font_weight",
    "nexus_terminal_font_weight_bold",
    "nexus_terminal_cell_width",
    "nexus_terminal_scroll_speed",
    "ui_zoom",
    "interface_font",
    "nexus_terminal_theme_mode",
    "notebook_heading_font",
    "notebook_heading_size",
    "notebook_text_font",
    "notebook_text_size",
    "notebook_text_line_height",
    "notebook_code_font",
    "notebook_code_size",
    "notebook_max_width",
    "notebook_zoom",
    "notebook_render_markdown",
    "pinned_tools",
    // read by Dart, never written: dropped on save
    "remembered_password",
    "nexus_runbook_show_progress",
];

/// Dart `value.toString()` for a scalar; None for null, maps and lists.
fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn get<'a>(map: &'a serde_yaml::Mapping, key: &str) -> Option<&'a Value> {
    map.get(key).filter(|v| !v.is_null())
}

fn text(map: &serde_yaml::Mapping, key: &str) -> Option<String> {
    get(map, key).and_then(scalar)
}

/// Dart `yaml[key] == true`.
fn flag(map: &serde_yaml::Mapping, key: &str, out: &mut bool) {
    if let Some(v) = get(map, key) {
        *out = v.as_bool() == Some(true);
    }
}

fn number(map: &serde_yaml::Mapping, key: &str, lo: f64, hi: f64) -> Option<f64> {
    let n: f64 = text(map, key)?.trim().parse().ok()?;
    (n >= lo && n <= hi).then_some(n)
}

fn num_into(map: &serde_yaml::Mapping, key: &str, lo: f64, hi: f64, out: &mut f64) {
    if let Some(n) = number(map, key, lo, hi) {
        *out = n;
    }
}

/// As `choice_into`, for a value Dart compares with the name as it is
/// written (after a trim).
fn exact_into(map: &serde_yaml::Mapping, key: &str, c: &Choices, out: &mut String) {
    if let Some(value) = text(map, key)
        && let Some(name) = c.names.iter().find(|n| **n == value.trim())
    {
        *out = name.to_string();
    }
}

fn choice_into(map: &serde_yaml::Mapping, key: &str, c: &Choices, out: &mut String) {
    if let Some(name) = text(map, key).and_then(|v| choose(c, &v)) {
        *out = name.to_string();
    }
}

fn enum_into<T: Copy>(
    map: &serde_yaml::Mapping,
    key: &str,
    all: &[T],
    matches: impl Fn(T, &str) -> bool,
    out: &mut T,
) {
    if let Some(v) = text(map, key)
        && let Some(found) = all.iter().find(|e| matches(**e, &v))
    {
        *out = *found;
    }
}

fn path_into(map: &serde_yaml::Mapping, key: &str, out: &mut String) {
    if let Some(v) = text(map, key) {
        *out = v.trim().to_string();
    }
}

fn dedup(items: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for i in items {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

/// Parse the Dart settings file. Each key is read leniently: a missing,
/// malformed or out-of-range value keeps the default.
pub fn parse_settings(text_in: &str) -> Result<Settings, SettingsError> {
    let doc: Value =
        serde_yaml::from_str(text_in).map_err(|e| SettingsError::Parse(e.to_string()))?;
    let mut s = Settings { unknown_blocks: unknown_blocks(text_in), ..Default::default() };
    let Value::Mapping(m) = &doc else {
        return Ok(s);
    };

    flag(m, "nexus_only_when_active", &mut s.nexus_only_when_active);
    flag(m, "nexus_auto_close_tab_on_disconnect", &mut s.nexus_auto_close_tab_on_disconnect);
    flag(m, "nexus_auto_session_logging", &mut s.nexus_auto_session_logging);
    flag(m, "nexus_cascade_exit", &mut s.nexus_cascade_exit);
    flag(m, "nexus_runbook_show_send_progress", &mut s.nexus_runbook_show_send_progress);
    flag(m, "nexus_runbook_auto_close", &mut s.nexus_runbook_auto_close);
    if let Some(d) = text(m, "nexus_runbook_auto_close_delay").and_then(|v| v.trim().parse::<i64>().ok())
        && (1..=30).contains(&d)
    {
        s.nexus_runbook_auto_close_delay = d;
    }
    flag(m, "show_nodes_tab", &mut s.show_nodes_tab);
    num_into(m, "floating_command_width", 20.0, 100.0, &mut s.floating_command_width);
    num_into(m, "right_sidebar_width", 320.0, 1200.0, &mut s.right_sidebar_width);
    num_into(m, "left_sidebar_width", 50.0, 480.0, &mut s.left_sidebar_width);
    choice_into(m, "tools_page_view", &TOOLS_VIEW, &mut s.tools_page_view);

    if let Some(Value::Mapping(g)) = get(m, "gilan_dashboard") {
        if let Some(v) = text(g, "url") {
            s.gilan_dashboard_url = v;
        }
        if let Some(v) = text(g, "username") {
            s.gilan_dashboard_username = v;
        }
        // gilan_dashboard.password is read by Dart but never written: dropped.
    }

    enum_into(m, "app_theme", AppTheme::ALL, |t, v| {
        let v = v.trim().to_lowercase().replace('-', "_");
        t.dart_name().to_lowercase() == v || t.yaml_name() == v
    }, &mut s.app_theme);
    choice_into(m, "app_font_size", &APP_FONT_SIZE, &mut s.app_font_size);
    choice_into(m, "nexus_pulse_style", &PULSE_STYLE, &mut s.nexus_pulse_style);
    enum_into(m, "nexus_tab_style", TabStyle::ALL, |t, v| t.dart_name() == v.trim().to_lowercase(), &mut s.nexus_tab_style);
    if let Some(w) = text(m, "nexus_tab_width").and_then(|v| v.trim().parse::<i64>().ok())
        && (w == 0 || TAB_WIDTH_CHOICES.contains(&w))
    {
        s.nexus_tab_width = w;
    }
    choice_into(m, "nexus_pulse_color", &PULSE_COLOR, &mut s.nexus_pulse_color);
    num_into(m, "border_animation_duration", 1.0, 30.0, &mut s.border_animation_duration);

    flag(m, "remember_me", &mut s.remember_me);
    if s.remember_me {
        if let Some(v) = text(m, "remembered_username") {
            s.remembered_username = v;
        }
        // remembered_password is read by Dart but never written: dropped.
    } else {
        s.remembered_username = String::new();
    }

    if let Some(v) = get(m, "nodes_page_view") {
        if let Value::Mapping(n) = v {
            if let Some(Value::Sequence(items)) = get(n, "enabled")
                && !items.is_empty()
            {
                let parsed: Vec<String> = items
                    .iter()
                    .filter_map(|i| scalar(i).and_then(|t| choose(&NODE_VIEW, &t)))
                    .map(String::from)
                    .collect();
                if !parsed.is_empty() {
                    s.nodes_page_view_enabled = dedup(parsed);
                }
            }
            if let Some(cur) = text(n, "current") {
                match choose(&NODE_VIEW, &cur) {
                    Some(mode) if s.nodes_page_view_enabled.iter().any(|e| e == mode) => {
                        s.nodes_page_view_current = mode.to_string();
                    }
                    _ => {
                        if let Some(first) = s.nodes_page_view_enabled.first() {
                            s.nodes_page_view_current = first.clone();
                        }
                    }
                }
            }
        } else if let Some(mode) = scalar(v).and_then(|t| choose(&NODE_VIEW, &t)) {
            s.nodes_page_view_current = mode.to_string();
            s.nodes_page_view_enabled = vec![mode.to_string()];
        }
    }

    flag(m, "auto_check_updates", &mut s.auto_check_updates);
    flag(m, "auto_download_updates", &mut s.auto_download_updates);
    flag(m, "transfer_notifications", &mut s.transfer_notifications);
    flag(m, "agent_sounds", &mut s.agent_sounds);
    flag(m, "agents_by_group", &mut s.agents_by_group);
    flag(m, "reduce_motion", &mut s.reduce_motion);
    flag(m, "show_session_dialog_at_startup", &mut s.show_session_dialog_at_startup);
    if let Some(v) = text(m, "update_remote_path") {
        let v = v.trim();
        if !v.is_empty() {
            s.update_remote_path = v.to_string();
        }
    }
    path_into(m, "runbook_folder", &mut s.runbook_folder);
    path_into(m, "local_shell", &mut s.local_shell);
    path_into(m, "logs_folder", &mut s.logs_folder);
    path_into(m, "sessions_folder", &mut s.sessions_folder);

    choice_into(m, "file_explorer_density", &FE_DENSITY, &mut s.file_explorer_density);
    choice_into(m, "file_explorer_font_family", &FE_FONT, &mut s.file_explorer_font_family);
    choice_into(m, "file_explorer_icon_theme", &FE_ICONS, &mut s.file_explorer_icon_theme);
    choice_into(m, "file_explorer_status_bar", &FE_STATUS, &mut s.file_explorer_status_bar);
    // These two Dart reads by the exact name (`tarGz`, `size`).
    exact_into(m, "file_explorer_archive_format", &FE_ARCHIVE, &mut s.file_explorer_archive_format);
    exact_into(m, "file_explorer_sort_key", &FE_SORT, &mut s.file_explorer_sort_key);
    if let Some(v) = text(m, "file_explorer_sort_descending") {
        s.file_explorer_sort_descending = v.trim() == "true";
    }
    if let Some(Value::Sequence(items)) = get(m, "file_explorer_pins") {
        let paths = items.iter().filter_map(scalar).map(|path| path.trim().to_string());
        s.file_explorer_pins = dedup(paths.filter(|path| !path.is_empty()).collect());
    }
    num_into(m, "file_explorer_places_width", PLACES_WIDTH_MIN, PLACES_WIDTH_MAX, &mut s.file_explorer_places_width);

    enum_into(m, "nexus_terminal_font_family", TerminalFontFamily::ALL, |f, v| {
        let v = v.trim().to_lowercase();
        let mono = if f == TerminalFontFamily::Monospace { "monospace".to_string() } else { f.label().to_lowercase() };
        f.dart_name().to_lowercase() == v || f.label().to_lowercase() == v || mono == v
    }, &mut s.nexus_terminal_font_family);
    num_into(m, "status_bar_font_size", STATUS_BAR_FONT_SIZE_MIN, STATUS_BAR_FONT_SIZE_MAX, &mut s.status_bar_font_size);
    num_into(m, "nexus_terminal_font_size", 8.0, 36.0, &mut s.nexus_terminal_font_size);
    num_into(m, "nexus_terminal_line_height", 0.8, 2.0, &mut s.nexus_terminal_line_height);
    // Dart reads the weights as numbers in range and rounds them.
    for (key, out) in [
        ("nexus_terminal_font_weight", &mut s.nexus_terminal_font_weight),
        ("nexus_terminal_font_weight_bold", &mut s.nexus_terminal_font_weight_bold),
    ] {
        if let Some(n) = number(m, key, 100.0, 900.0) {
            *out = n.round() as i64;
        }
    }
    num_into(m, "nexus_terminal_cell_width", 0.8, 1.5, &mut s.nexus_terminal_cell_width);
    num_into(m, "nexus_terminal_scroll_speed", 0.25, 4.0, &mut s.nexus_terminal_scroll_speed);
    num_into(m, "ui_zoom", UI_ZOOM_MIN, UI_ZOOM_MAX, &mut s.ui_zoom);
    // Dart: any non-empty text, trimmed.
    if let Some(font) = text(m, "interface_font").filter(|f| !f.trim().is_empty()) {
        s.interface_font = clean_interface_font(&font);
    }

    choice_into(m, "notebook_heading_font", &NOTEBOOK_FONT, &mut s.notebook_heading_font);
    num_into(m, "notebook_heading_size", 8.0, 48.0, &mut s.notebook_heading_size);
    choice_into(m, "notebook_text_font", &NOTEBOOK_FONT, &mut s.notebook_text_font);
    num_into(m, "notebook_text_size", 8.0, 36.0, &mut s.notebook_text_size);
    num_into(m, "notebook_text_line_height", 1.0, 2.5, &mut s.notebook_text_line_height);
    choice_into(m, "notebook_code_font", &NOTEBOOK_FONT, &mut s.notebook_code_font);
    num_into(m, "notebook_code_size", 8.0, 36.0, &mut s.notebook_code_size);
    num_into(m, "notebook_max_width", 0.0, 4000.0, &mut s.notebook_max_width);
    if let Some(z) = number(m, "notebook_zoom", ZOOM_MIN, ZOOM_MAX) {
        s.notebook_zoom = clamp_zoom(z);
    }
    flag(m, "notebook_render_markdown", &mut s.notebook_render_markdown);

    enum_into(m, "nexus_terminal_theme_mode", TerminalThemeMode::ALL, |t, v| {
        let norm = |x: &str| x.trim().to_lowercase().replace(['_', ' '], "");
        let v = norm(v);
        norm(t.dart_name()) == v || norm(t.label()) == v
    }, &mut s.nexus_terminal_theme_mode);

    if let Some(Value::Sequence(items)) = get(m, "pinned_tools") {
        s.pinned_tools = dedup(items.iter().map(|i| scalar(i).unwrap_or_default()).collect());
    }
    Ok(s)
}

/// Top-level blocks whose key the Dart app does not know, verbatim.
fn unknown_blocks(text: &str) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    let mut in_unknown = false;
    let mut pending_blank = String::new();
    for line in text.lines() {
        let first = line.chars().next();
        match first {
            None => {
                if in_unknown {
                    pending_blank.push('\n');
                }
            }
            Some(c) if c == ' ' || c == '\t' || c == '-' => {
                if in_unknown {
                    let b = blocks.last_mut().expect("block open");
                    b.push_str(&pending_blank);
                    pending_blank.clear();
                    b.push_str(line);
                    b.push('\n');
                }
            }
            Some('#') => {
                in_unknown = false;
                pending_blank.clear();
            }
            Some(_) => {
                pending_blank.clear();
                in_unknown = false;
                if line.starts_with("---") || line.starts_with("...") {
                    continue;
                }
                if let Some((key, _)) = line.split_once(':') {
                    let key = key.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !KNOWN_KEYS.contains(&key) {
                        in_unknown = true;
                        blocks.push(format!("{line}\n"));
                    }
                }
            }
        }
    }
    blocks
}

/// True for characters that cannot appear raw in a YAML scalar: C0 and C1
/// controls (tab excepted, it is legal), DEL, and the Unicode line and
/// paragraph separators.
fn needs_escape(c: char) -> bool {
    c != '\t' && (c.is_control() || c == '\u{2028}' || c == '\u{2029}')
}

fn dq(v: &str) -> String {
    let mut out = String::from("\"");
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if needs_escape(c) => {
                let n = c as u32;
                if n <= 0xFF {
                    out.push_str(&format!("\\x{n:02X}"));
                } else {
                    out.push_str(&format!("\\u{n:04X}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Dart's single-quoted form for paths. A single-quoted scalar cannot carry
/// control characters (there is no escape), so a value that has one is
/// written double-quoted instead, which keeps it exact; normal paths stay
/// single-quoted like Dart writes them.
fn sq(v: &str) -> String {
    if v.chars().any(needs_escape) {
        return dq(v);
    }
    format!("'{}'", v.replace('\'', "''"))
}

/// Write the settings exactly as Dart's `_saveSettings` does, then the unknown blocks.
pub fn render_settings(s: &Settings) -> String {
    let mut o = String::from("# Smart-E HE Application Settings\n");
    macro_rules! line {
        ($($arg:tt)*) => {{ let _ = writeln!(o, $($arg)*); }};
    }
    line!("nexus_only_when_active: {}", s.nexus_only_when_active);
    line!("nexus_auto_close_tab_on_disconnect: {}", s.nexus_auto_close_tab_on_disconnect);
    line!("nexus_auto_session_logging: {}", s.nexus_auto_session_logging);
    line!("nexus_cascade_exit: {}", s.nexus_cascade_exit);
    line!("nexus_runbook_show_send_progress: {}", s.nexus_runbook_show_send_progress);
    line!("nexus_runbook_auto_close: {}", s.nexus_runbook_auto_close);
    line!("nexus_runbook_auto_close_delay: {}", s.nexus_runbook_auto_close_delay);
    line!("show_nodes_tab: {}", s.show_nodes_tab);
    line!("nexus_pulse_style: {}", dq(&s.nexus_pulse_style));
    line!("nexus_pulse_color: {}", dq(&s.nexus_pulse_color));
    line!("nexus_tab_style: {}", dq(s.nexus_tab_style.dart_name()));
    line!("nexus_tab_width: {}", s.nexus_tab_width);
    line!("floating_command_width: {}", s.floating_command_width.round() as i64);
    line!("right_sidebar_width: {}", s.right_sidebar_width.round() as i64);
    line!("left_sidebar_width: {}", s.left_sidebar_width.round() as i64);
    line!("app_theme: {}", dq(&s.app_theme.yaml_name()));
    line!("app_font_size: {}", dq(&s.app_font_size));
    line!("border_animation_duration: {:?}", s.border_animation_duration);
    line!("remember_me: {}", s.remember_me);
    line!("remembered_username: {}", dq(&s.remembered_username));
    line!("tools_page_view: {}", dq(&s.tools_page_view));
    line!("gilan_dashboard:");
    line!("  url: {}", dq(&s.gilan_dashboard_url));
    line!("  username: {}", dq(&s.gilan_dashboard_username));
    line!("nodes_page_view:");
    line!("  current: {}", dq(&s.nodes_page_view_current));
    line!("  enabled:");
    for m in &s.nodes_page_view_enabled {
        line!("    - {}", dq(m));
    }
    line!("auto_check_updates: {}", s.auto_check_updates);
    line!("auto_download_updates: {}", s.auto_download_updates);
    line!("transfer_notifications: {}", s.transfer_notifications);
    // Not keys of Dart: a file without a change stays as Dart writes it.
    if !s.agent_sounds {
        line!("agent_sounds: false");
    }
    if s.agents_by_group {
        line!("agents_by_group: true");
    }
    line!("reduce_motion: {}", s.reduce_motion);
    line!("show_session_dialog_at_startup: {}", s.show_session_dialog_at_startup);
    line!("update_remote_path: {}", dq(&s.update_remote_path));
    line!("runbook_folder: {}", sq(&s.runbook_folder));
    line!("local_shell: {}", sq(&s.local_shell));
    line!("logs_folder: {}", sq(&s.logs_folder));
    line!("sessions_folder: {}", sq(&s.sessions_folder));
    line!("file_explorer_density: {}", dq(&s.file_explorer_density));
    line!("file_explorer_font_family: {}", dq(&s.file_explorer_font_family));
    line!("file_explorer_icon_theme: {}", dq(&s.file_explorer_icon_theme));
    line!("file_explorer_status_bar: {}", dq(&s.file_explorer_status_bar));
    line!("file_explorer_archive_format: {}", dq(&s.file_explorer_archive_format));
    line!("file_explorer_sort_key: {}", dq(&s.file_explorer_sort_key));
    line!("file_explorer_sort_descending: {}", s.file_explorer_sort_descending);
    if !s.file_explorer_pins.is_empty() {
        line!("file_explorer_pins:");
        for path in &s.file_explorer_pins {
            line!("  - {}", sq(path));
        }
    }
    if s.file_explorer_places_width != PLACES_WIDTH_DEFAULT {
        line!("file_explorer_places_width: {}", s.file_explorer_places_width.round() as i64);
    }
    line!("nexus_terminal_font_family: {}", dq(s.nexus_terminal_font_family.dart_name()));
    line!("nexus_terminal_font_size: {:?}", s.nexus_terminal_font_size);
    line!("status_bar_font_size: {:?}", s.status_bar_font_size);
    line!("nexus_terminal_line_height: {:?}", s.nexus_terminal_line_height);
    line!("nexus_terminal_font_weight: {}", s.nexus_terminal_font_weight);
    line!("nexus_terminal_font_weight_bold: {}", s.nexus_terminal_font_weight_bold);
    line!("nexus_terminal_cell_width: {:?}", s.nexus_terminal_cell_width);
    line!("nexus_terminal_scroll_speed: {:?}", s.nexus_terminal_scroll_speed);
    line!("ui_zoom: {:?}", s.ui_zoom);
    line!("interface_font: {}", dq(&s.interface_font));
    line!("nexus_terminal_theme_mode: {}", dq(s.nexus_terminal_theme_mode.dart_name()));
    line!("notebook_heading_font: {}", dq(&s.notebook_heading_font));
    line!("notebook_heading_size: {:?}", s.notebook_heading_size);
    line!("notebook_text_font: {}", dq(&s.notebook_text_font));
    line!("notebook_text_size: {:?}", s.notebook_text_size);
    line!("notebook_text_line_height: {:?}", s.notebook_text_line_height);
    line!("notebook_code_font: {}", dq(&s.notebook_code_font));
    line!("notebook_code_size: {:?}", s.notebook_code_size);
    line!("notebook_max_width: {:?}", s.notebook_max_width);
    line!("notebook_zoom: {:?}", s.notebook_zoom);
    line!("notebook_render_markdown: {}", s.notebook_render_markdown);
    line!("pinned_tools:");
    for t in &s.pinned_tools {
        line!("  - {}", dq(t));
    }
    for b in &s.unknown_blocks {
        o.push_str(b);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = include_str!("../../tests/fixtures/settings_default.yaml");

    #[test]
    fn defaults_render_exactly_as_dart_writes_them() {
        // Dart starts with Pill tabs; this port with Attached (owner's choice).
        let dart = Settings { nexus_tab_style: TabStyle::Pill, ..Default::default() };
        assert_eq!(render_settings(&dart), DEFAULT);
    }

    /// Dart does not know the key, so a file without a change has none.
    #[test]
    fn the_agents_sounds_are_written_only_when_off() {
        assert!(parse_settings("").unwrap().agent_sounds);
        assert!(!render_settings(&Settings::default()).contains("agent_sounds"));
        let off = render_settings(&Settings { agent_sounds: false, ..Default::default() });
        assert_eq!(off.matches("agent_sounds: false\n").count(), 1, "{off}");
        let read = parse_settings(&off).unwrap();
        assert!(!read.agent_sounds && read.unknown_blocks.is_empty());
        assert!(!render_settings(&Settings { agent_sounds: true, ..read }).contains("agent_sounds"));
    }

    /// As the sounds: Dart does not know this key either.
    #[test]
    fn the_order_of_the_agents_is_written_only_when_by_group() {
        assert!(!parse_settings("").unwrap().agents_by_group);
        assert!(!render_settings(&Settings::default()).contains("agents_by_group"));
        let on = render_settings(&Settings { agents_by_group: true, ..Default::default() });
        assert_eq!(on.matches("agents_by_group: true\n").count(), 1, "{on}");
        let read = parse_settings(&on).unwrap();
        assert!(read.agents_by_group && read.unknown_blocks.is_empty());
    }

    /// As the sounds: neither is a key of Dart.
    #[test]
    fn the_places_of_the_explorer_are_written_only_when_changed() {
        let text = render_settings(&Settings::default());
        assert!(!text.contains("file_explorer_pins") && !text.contains("file_explorer_places_width"), "{text}");
        let pins = vec![r"D:\Work".to_string(), r"C:\it's here".to_string()];
        let set = Settings { file_explorer_pins: pins.clone(), file_explorer_places_width: 260.4, ..Default::default() };
        let text = render_settings(&set);
        assert!(text.contains("file_explorer_pins:\n  - 'D:\\Work'\n  - 'C:\\it''s here'\n"), "{text}");
        assert!(text.contains("file_explorer_places_width: 260\n"), "{text}");
        let read = parse_settings(&text).unwrap();
        assert_eq!((read.file_explorer_pins, read.file_explorer_places_width), (pins, 260.0));
        assert!(read.unknown_blocks.is_empty(), "{:?}", read.unknown_blocks);
    }

    #[test]
    fn pins_and_a_width_that_make_no_sense_are_left_out() {
        let read = |text: &str| {
            let s = parse_settings(text).unwrap();
            (s.file_explorer_pins, s.file_explorer_places_width)
        };
        assert_eq!(read("file_explorer_pins: D:/Work\nfile_explorer_places_width: 5000\n"), (vec![], 230.0));
        assert_eq!(read("file_explorer_pins:\nfile_explorer_places_width: wide\n"), (vec![], 230.0));
        let list = "file_explorer_pins:\n  - D:/Work\n  - ' '\n  -\n  - [a, b]\n  - D:/Work\n  - ' E:/x '\n";
        assert_eq!(read(list).0, ["D:/Work", "E:/x"]);
        // Set by the app, out of range all the same.
        let mut s = Settings { file_explorer_places_width: 9000.0, ..Default::default() };
        s.clamp();
        assert_eq!(s.file_explorer_places_width, 350.0);
    }

    #[test]
    fn tab_width_accepts_zero_and_the_listed_values_only() {
        for (v, want) in [("0", 0), ("140", 140), ("280", 280), ("150", 200), ("-1", 200), ("abc", 200)] {
            let s = parse_settings(&format!("nexus_tab_width: {v}\n")).unwrap();
            assert_eq!(s.nexus_tab_width, want, "{v}");
        }
        assert!(render_settings(&Settings { nexus_tab_width: 0, ..Default::default() }).contains("nexus_tab_width: 0\n"));
    }

    #[test]
    fn status_bar_font_size_outside_10_to_18_keeps_the_default() {
        for (v, want) in [("10.0", 10.0), ("18", 18.0), ("12.5", 12.5), ("9.9", 11.5), ("18.5", 11.5), ("abc", 11.5)] {
            let s = parse_settings(&format!("status_bar_font_size: {v}\n")).unwrap();
            assert_eq!(s.status_bar_font_size, want, "{v}");
        }
    }

    #[test]
    fn terminal_font_weights_accept_100_to_900_only() {
        for (v, want) in [("100", 100), ("900", 900), ("500", 500), ("450.4", 450), ("99", 400), ("5000", 400), ("bold", 400)] {
            let s = parse_settings(&format!("nexus_terminal_font_weight: {v}\n")).unwrap();
            assert_eq!(s.nexus_terminal_font_weight, want, "{v}");
        }
        for (v, want) in [("100", 100), ("800", 800), ("901", 700), ("x", 700)] {
            let s = parse_settings(&format!("nexus_terminal_font_weight_bold: {v}\n")).unwrap();
            assert_eq!(s.nexus_terminal_font_weight_bold, want, "{v}");
        }
    }

    #[test]
    fn cell_width_and_scroll_speed_outside_their_ranges_keep_the_default() {
        for (v, want) in [("0.8", 0.8), ("1.5", 1.5), ("1.2", 1.2), ("0.79", 1.0), ("1.51", 1.0), ("wide", 1.0)] {
            let s = parse_settings(&format!("nexus_terminal_cell_width: {v}\n")).unwrap();
            assert_eq!(s.nexus_terminal_cell_width, want, "{v}");
        }
        for (v, want) in [("0.25", 0.25), ("4", 4.0), ("1.5", 1.5), ("0.2", 1.0), ("4.1", 1.0), ("fast", 1.0)] {
            let s = parse_settings(&format!("nexus_terminal_scroll_speed: {v}\n")).unwrap();
            assert_eq!(s.nexus_terminal_scroll_speed, want, "{v}");
        }
    }

    #[test]
    fn the_terminal_font_settings_survive_a_restart() {
        let s = Settings {
            nexus_terminal_font_weight: 500,
            nexus_terminal_font_weight_bold: 800,
            nexus_terminal_cell_width: 1.2,
            nexus_terminal_scroll_speed: 1.5,
            ..Default::default()
        };
        let out = render_settings(&s);
        assert!(
            out.contains(
                "nexus_terminal_line_height: 1.25\nnexus_terminal_font_weight: 500\n\
                 nexus_terminal_font_weight_bold: 800\nnexus_terminal_cell_width: 1.2\n\
                 nexus_terminal_scroll_speed: 1.5\nui_zoom: 1.0\ninterface_font: \"Courier\"\n\
                 nexus_terminal_theme_mode:"
            ),
            "{out}"
        );
        let back = parse_settings(&out).unwrap();
        assert_eq!(back, s);
        assert!(back.unknown_blocks.is_empty());
    }

    #[test]
    fn zoom_and_interface_font_are_read_and_written_where_dart_writes_them() {
        // Dart writes them between the scroll speed and the theme mode.
        let text = DEFAULT.replace(
            "ui_zoom: 1.0\ninterface_font: \"Courier\"\n",
            "ui_zoom: 1.3\ninterface_font: \"Segoe UI\"\n",
        );
        assert_ne!(text, DEFAULT);
        let s = parse_settings(&text).unwrap();
        assert_eq!((s.ui_zoom, s.interface_font.as_str()), (1.3, "Segoe UI"));
        assert!(s.unknown_blocks.is_empty(), "{:?}", s.unknown_blocks);
        let out = render_settings(&s);
        assert!(
            out.contains(
                "nexus_terminal_scroll_speed: 1.0\nui_zoom: 1.3\ninterface_font: \"Segoe UI\"\n\
                 nexus_terminal_theme_mode:"
            ),
            "{out}"
        );
        // A file Dart wrote comes back line for line.
        assert_eq!(out, text);
    }

    #[test]
    fn the_defaults_carry_zoom_and_interface_font() {
        let d = Settings::default();
        assert_eq!((d.ui_zoom, d.interface_font.as_str()), (1.0, "Courier"));
        assert_eq!(DEFAULT_INTERFACE_FONT, "Courier");
        assert!(render_settings(&d).contains("ui_zoom: 1.0\ninterface_font: \"Courier\"\n"));
        // A file from before the two keys existed gets the defaults.
        let s = parse_settings("app_theme: \"nord\"\n").unwrap();
        assert_eq!((s.ui_zoom, s.interface_font.as_str()), (1.0, "Courier"));
    }

    #[test]
    fn a_zoom_out_of_range_and_an_empty_font_fall_back() {
        for (text, want) in [("3.0", 1.0), ("0.4", 1.0), ("0.5", 0.5), ("2.0", 2.0), ("abc", 1.0)] {
            assert_eq!(parse_settings(&format!("ui_zoom: {text}\n")).unwrap().ui_zoom, want, "{text}");
        }
        assert_eq!(parse_settings("interface_font: \"   \"\n").unwrap().interface_font, "Courier");
        assert_eq!(parse_settings("interface_font: \"  Consolas \"\n").unwrap().interface_font, "Consolas");
        // What a change leaves in the store is clamped and cleaned as well.
        let mut s = Settings { ui_zoom: 9.0, interface_font: " \"Fira\\Code\" ".into(), ..Default::default() };
        s.clamp();
        assert_eq!((s.ui_zoom, s.interface_font.as_str()), (2.0, "FiraCode"));
        let mut s = Settings { ui_zoom: f64::NAN, interface_font: "  ".into(), ..Default::default() };
        s.clamp();
        assert_eq!((s.ui_zoom, s.interface_font.as_str()), (0.5, "Courier"));
    }

    // Dart reads both through `toString()`: a quoted number is a zoom, and a
    // bare number is a font name.
    #[test]
    fn a_quoted_zoom_and_a_bare_number_as_font_are_read_as_dart_reads_them() {
        assert_eq!(parse_settings("ui_zoom: \"1.3\"\n").unwrap().ui_zoom, 1.3);
        assert_eq!(parse_settings("ui_zoom: 1\n").unwrap().ui_zoom, 1.0);
        assert_eq!(parse_settings("interface_font: 12\n").unwrap().interface_font, "12");
        // Dart keeps a quote or a backslash it read and then writes a line
        // that no longer parses; here they go when the file is read.
        assert_eq!(parse_settings("interface_font: 'A\"B\\C'\n").unwrap().interface_font, "ABC");
    }

    // `setInterfaceFont`
    #[test]
    fn the_interface_font_is_cleaned_as_dart_does() {
        // Dart trims first and so keeps the inner spaces until its next
        // load trims them; here they go at once.
        assert_eq!(clean_interface_font(" \" Fira \" "), "Fira");
        assert_eq!(clean_interface_font("  Segoe UI  "), "Segoe UI");
        assert_eq!(clean_interface_font("\"Fira\\Code\""), "FiraCode");
        assert_eq!(clean_interface_font(""), "Courier");
        assert_eq!(clean_interface_font("\"\""), "Courier");
        assert_eq!(clean_interface_font("Courier"), "Courier");
    }

    #[test]
    fn sessions_folder_round_trips_with_quotes_and_backslashes() {
        let s = Settings { sessions_folder: r"C:\Team's\Sessions".into(), ..Default::default() };
        let out = render_settings(&s);
        assert!(out.contains("sessions_folder: 'C:\\Team''s\\Sessions'\n"), "{out}");
        assert_eq!(parse_settings(&out).unwrap().sessions_folder, r"C:\Team's\Sessions");
    }

    #[test]
    fn new_keys_are_known_and_not_kept_as_unknown_blocks() {
        let s = parse_settings("nexus_tab_width: 0\nsessions_folder: 'x'\nstatus_bar_font_size: 12.0\n").unwrap();
        assert!(s.unknown_blocks.is_empty());
    }

    #[test]
    fn a_file_without_the_new_keys_gets_their_defaults() {
        let s = parse_settings("app_theme: \"antigravity\"\nnexus_terminal_theme_mode: \"antigravityDark\"\n").unwrap();
        assert_eq!(s.app_theme, AppTheme::Antigravity);
        assert_eq!(s.nexus_terminal_theme_mode, TerminalThemeMode::AntigravityDark);
        assert_eq!((s.nexus_tab_width, s.sessions_folder.as_str(), s.status_bar_font_size), (200, "", 11.5));
        let d = Settings::default();
        assert_eq!(d.app_theme, AppTheme::Dark2026);
        assert_eq!(d.nexus_terminal_theme_mode, TerminalThemeMode::FollowAppTheme);
        assert_eq!(parse_settings("").unwrap().app_theme, AppTheme::Dark2026);
    }

    #[test]
    fn the_four_new_themes_use_their_yaml_names() {
        for (t, name) in [
            (AppTheme::Dark2026, "dark2026"),
            (AppTheme::Light2026, "light2026"),
            (AppTheme::LightModern, "light_modern"),
            (AppTheme::DarkModern, "dark_modern"),
        ] {
            let out = render_settings(&Settings { app_theme: t, ..Default::default() });
            assert!(out.contains(&format!("app_theme: \"{name}\"\n")), "{name}");
            assert_eq!(parse_settings(&out).unwrap().app_theme, t);
            let camel = parse_settings(&format!("app_theme: {}\n", t.dart_name())).unwrap();
            assert_eq!(camel.app_theme, t);
        }
    }

    #[test]
    fn a_dart_file_round_trips_byte_for_byte() {
        assert_eq!(render_settings(&parse_settings(DEFAULT).unwrap()), DEFAULT);
    }

    #[test]
    fn themes_are_snake_case_and_other_enums_camel_case() {
        let s = Settings {
            app_theme: AppTheme::TokyoNightStorm,
            nexus_terminal_theme_mode: TerminalThemeMode::FollowAppTheme,
            ..Default::default()
        };
        let out = render_settings(&s);
        assert!(out.contains("app_theme: \"tokyo_night_storm\"\n"));
        assert!(out.contains("nexus_terminal_theme_mode: \"followAppTheme\"\n"));
    }

    #[test]
    fn theme_reader_accepts_camel_case_and_hyphens() {
        for v in ["tokyo_night_storm", "tokyoNightStorm", "tokyo-night-storm"] {
            let s = parse_settings(&format!("app_theme: \"{v}\"\n")).unwrap();
            assert_eq!(s.app_theme, AppTheme::TokyoNightStorm);
        }
    }

    #[test]
    fn out_of_range_and_unknown_values_keep_the_default() {
        let s = parse_settings(
            "nexus_terminal_font_size: 99.0\nnexus_tab_style: \"bogus\"\nleft_sidebar_width: 9999\n",
        )
        .unwrap();
        assert_eq!(s.nexus_terminal_font_size, 14.0);
        assert_eq!(s.nexus_tab_style, TabStyle::Attached);
        assert_eq!(s.left_sidebar_width, 170.0);
    }

    #[test]
    fn tabs_are_attached_unless_the_file_says_otherwise() {
        assert_eq!(Settings::default().nexus_tab_style, TabStyle::Attached);
        assert_eq!(parse_settings("").unwrap().nexus_tab_style, TabStyle::Attached);
        assert_eq!(parse_settings("nexus_tab_style: \"pill\"\n").unwrap().nexus_tab_style, TabStyle::Pill);
    }

    #[test]
    fn the_zed_theme_round_trips_by_its_yaml_name() {
        let out = render_settings(&Settings { app_theme: AppTheme::ZedOneDark, ..Default::default() });
        assert!(out.contains("app_theme: \"zed_one_dark\"\n"), "{out}");
        assert_eq!(parse_settings(&out).unwrap().app_theme, AppTheme::ZedOneDark);
        let out = render_settings(&Settings { app_theme: AppTheme::ZedOneLight, ..Default::default() });
        assert!(out.contains("app_theme: \"zed_one_light\"\n"), "{out}");
        assert_eq!(parse_settings(&out).unwrap().app_theme, AppTheme::ZedOneLight);
    }

    #[test]
    fn single_quoted_paths_escape_quotes_and_keep_backslashes() {
        let s = Settings { logs_folder: r"D:\it's\logs".into(), ..Default::default() };
        let out = render_settings(&s);
        assert!(out.contains("logs_folder: 'D:\\it''s\\logs'\n"));
        assert_eq!(parse_settings(&out).unwrap().logs_folder, r"D:\it's\logs");
    }

    #[test]
    fn control_characters_round_trip_in_double_quoted_values() {
        let nasty = "a\u{1}b\u{1b}[31mc\u{7f}d\u{0}e\u{85}f\u{2028}g\u{2029}h\u{8}\u{c}\"\\'";
        let s = Settings {
            remembered_username: nasty.into(),
            gilan_dashboard_url: nasty.into(),
            ..Default::default()
        };
        let out = render_settings(&s);
        for c in out.chars().filter(|c| *c != '\n') {
            assert!(!c.is_control() && c != '\u{2028}' && c != '\u{2029}', "raw control char {c:?} in\n{out}");
        }
        let back = parse_settings(&out).expect("the rendered file must parse");
        assert_eq!(back.remembered_username, nasty);
        assert_eq!(back.gilan_dashboard_url, nasty);
    }

    #[test]
    fn control_characters_in_single_quoted_path_fields_fall_back_to_double_quotes() {
        let nasty = "D:\\it's\u{1}\u{1b}\u{7f}logs";
        let s = Settings {
            logs_folder: nasty.into(),
            runbook_folder: nasty.into(),
            local_shell: nasty.into(),
            ..Default::default()
        };
        let out = render_settings(&s);
        assert!(!out.contains("logs_folder: '"), "{out}");
        for c in out.chars().filter(|c| *c != '\n') {
            assert!(!c.is_control(), "raw control char {c:?} in\n{out}");
        }
        let back = parse_settings(&out).expect("the rendered file must parse");
        assert_eq!((back.logs_folder.as_str(), back.runbook_folder.as_str()), (nasty, nasty));
        assert_eq!(back.local_shell, nasty);
        // A normal path keeps Dart's single quotes.
        let s = Settings { logs_folder: r"D:\logs".into(), ..Default::default() };
        assert!(render_settings(&s).contains("logs_folder: 'D:\\logs'\n"));
    }

    #[test]
    fn unknown_top_level_blocks_survive_a_round_trip() {
        let text = format!("{DEFAULT}future_key: 7\nfuture_map:\n  a: 1\n");
        let s = parse_settings(&text).unwrap();
        assert_eq!(s.unknown_blocks, vec!["future_key: 7\n", "future_map:\n  a: 1\n"]);
        assert!(render_settings(&s).ends_with("future_key: 7\nfuture_map:\n  a: 1\n"));
    }

    #[test]
    fn known_but_unwritten_keys_are_dropped_not_kept_as_unknown() {
        let text = format!("{DEFAULT}remembered_password: \"x\"\nnexus_runbook_show_progress: true\n");
        let s = parse_settings(&text).unwrap();
        assert!(s.unknown_blocks.is_empty());
        assert_eq!(render_settings(&s), DEFAULT);
    }

    #[test]
    fn missing_keys_take_defaults_and_empty_text_is_defaults() {
        assert_eq!(parse_settings("").unwrap(), Settings::default());
        let s = parse_settings("show_nodes_tab: true\n").unwrap();
        assert!(s.show_nodes_tab);
        assert_eq!(s.notebook_zoom, 1.0);
    }

    #[test]
    fn legacy_scalar_nodes_page_view_and_remember_me_off() {
        let s = parse_settings("nodes_page_view: tree\nremember_me: false\n").unwrap();
        assert_eq!(s.nodes_page_view_current, "tree");
        assert_eq!(s.nodes_page_view_enabled, vec!["tree"]);
        assert_eq!(s.remembered_username, "");
    }

    #[test]
    fn invalid_yaml_is_a_parse_error() {
        assert!(parse_settings(":\n  - [").is_err());
    }

    #[test]
    fn a_crlf_file_parses_and_rerenders_as_lf_with_unknown_blocks() {
        let text = format!("{DEFAULT}future_key: 7\nfuture_map:\n  a: 1\n").replace('\n', "\r\n");
        let mut s = parse_settings(&text).unwrap();
        s.left_sidebar_width = 200.0;
        assert_eq!(s.remembered_username, "admin");
        assert_eq!(s.nodes_page_view_enabled, vec!["cards", "tree", "table", "map"]);
        assert_eq!(s.unknown_blocks, vec!["future_key: 7\n", "future_map:\n  a: 1\n"]);
        let out = render_settings(&s);
        assert!(!out.contains('\r'));
        assert!(out.ends_with("future_key: 7\nfuture_map:\n  a: 1\n"));
        assert!(out.contains("left_sidebar_width: 200\n"));
    }
}
