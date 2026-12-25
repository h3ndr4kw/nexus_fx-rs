//! What the palette lists and how a query filters it
//! (`command_palette.dart` `_buildAllCommands`, `_updateFilteredItems`).

use nexus_core::groups::Group;
use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::{SessionProfile, SessionProtocol};
use nexus_core::settings::AppTheme;

use crate::assets::IconName;
use crate::theme::palette::palette;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteEntry {
    /// Connect a saved session. `local` picks the LOCAL or SSH badge.
    Session { id: String, label: String, subtitle: String, local: bool },
    ShowKeyboardShortcuts,
    OpenSessionsManager,
    ToggleSplitView,
    SetTheme(AppTheme),
}

/// The name Dart's palette shows for a theme (`AppTheme._palettes` `name`).
pub fn theme_name(theme: AppTheme) -> &'static str {
    match theme {
        AppTheme::Dark2026 => "Dark 2026",
        AppTheme::Light2026 => "Light 2026",
        AppTheme::LightModern => "Light Modern",
        AppTheme::DarkModern => "Dark Modern",
        AppTheme::Antigravity => "Dark Mode Antigravity",
        AppTheme::CatppuccinMocha => "Catppuccin Mocha",
        AppTheme::CatppuccinMacchiato => "Catppuccin Macchiato",
        AppTheme::VscodeDark => "VS Code Dark+",
        AppTheme::JetbrainsDarcula => "JetBrains Darcula",
        AppTheme::TokyoNight => "Tokyo Night",
        AppTheme::TokyoNightStorm => "Tokyo Night Storm",
        AppTheme::Nord => "Nord",
        AppTheme::OneDarkPro => "One Dark Pro",
        AppTheme::Dracula => "Dracula",
        AppTheme::MonokaiPro => "Monokai Pro",
        AppTheme::GruvboxDark => "Gruvbox Dark",
        AppTheme::ZedOneDark => "Zed One Dark",
        AppTheme::ZedOneLight => "Zed One Light",
        AppTheme::Herdr => "Herdr",
        AppTheme::Light => "Light (White)",
    }
}

impl PaletteEntry {
    pub fn label(&self) -> String {
        match self {
            PaletteEntry::Session { label, .. } => label.clone(),
            PaletteEntry::ShowKeyboardShortcuts => "Show Keyboard Shortcuts".into(),
            PaletteEntry::OpenSessionsManager => "Open Sessions Manager".into(),
            PaletteEntry::ToggleSplitView => "Toggle Split View".into(),
            PaletteEntry::SetTheme(t) => format!("Set Theme: {}", theme_name(*t)),
        }
    }

    pub fn subtitle(&self) -> String {
        match self {
            PaletteEntry::Session { subtitle, .. } => subtitle.clone(),
            PaletteEntry::ShowKeyboardShortcuts => "All shortcuts for navigation, terminals, sessions and explorer (F1)".into(),
            PaletteEntry::OpenSessionsManager => "Manage sessions, folders, and connection properties".into(),
            PaletteEntry::ToggleSplitView => "Toggle dual terminal panes (Left & Right)".into(),
            PaletteEntry::SetTheme(t) => {
                if palette(*t).is_light {
                    "Switch to a light application color theme".into()
                } else {
                    "Switch application color theme".into()
                }
            }
        }
    }

    pub fn icon(&self) -> IconName {
        match self {
            PaletteEntry::Session { local: true, .. } => IconName::Terminal,
            PaletteEntry::Session { local: false, .. } => IconName::CloudQueue,
            PaletteEntry::ShowKeyboardShortcuts => IconName::KeyboardOutlined,
            PaletteEntry::OpenSessionsManager => IconName::FolderSpecialOutlined,
            PaletteEntry::ToggleSplitView => IconName::VerticalSplitOutlined,
            PaletteEntry::SetTheme(t) if palette(*t).is_light => IconName::LightModeOutlined,
            PaletteEntry::SetTheme(_) => IconName::PaletteOutlined,
        }
    }

    /// The `LOCAL` / `SSH` badge of a session row.
    pub fn badge(&self) -> Option<&'static str> {
        match self {
            PaletteEntry::Session { local: true, .. } => Some("LOCAL"),
            PaletteEntry::Session { local: false, .. } => Some("SSH"),
            _ => None,
        }
    }
}

/// One entry per saved session, in stored order. The label is the session
/// name; the subtitle `Local System Shell` or `Connect SSH to host:port`.
pub fn session_entries(sessions: &[SessionProfile]) -> Vec<PaletteEntry> {
    sessions
        .iter()
        .map(|s| {
            let local = s.protocol == SessionProtocol::Local;
            PaletteEntry::Session {
                id: s.id.clone(),
                label: s.name.clone(),
                subtitle: if local { "Local System Shell".into() } else { format!("Connect SSH to {}:{}", s.host, s.port) },
                local,
            }
        })
        .collect()
}

/// Every entry Dart lists for the Stage 1 commands, in Dart order: sessions,
/// then (unless `sessions_only`) the commands and one `Set Theme` per theme.
fn all_entries(sessions: &[SessionProfile], sessions_only: bool) -> Vec<PaletteEntry> {
    let mut list = session_entries(sessions);
    if !sessions_only {
        list.push(PaletteEntry::ShowKeyboardShortcuts);
        list.push(PaletteEntry::OpenSessionsManager);
        list.push(PaletteEntry::ToggleSplitView);
        list.extend(AppTheme::ALL.iter().copied().map(PaletteEntry::SetTheme));
    }
    list
}

/// The entries the palette shows (`sessions_only` is quick connect). The
/// subtitle of a session ends with the groups it is in, so their names find
/// it too (owner, 2026-12-25).
pub fn palette_entries(sessions: &SessionManager, groups: &[&Group], sessions_only: bool) -> Vec<PaletteEntry> {
    let mut entries = all_entries(sessions.sessions(), sessions_only);
    for entry in &mut entries {
        if let PaletteEntry::Session { id, subtitle, .. } = entry {
            let names: Vec<&str> = groups.iter().filter(|g| g.sessions.contains(id)).map(|g| g.name.as_str()).collect();
            if !names.is_empty() {
                subtitle.push_str(&format!("  ·  {}", names.join(", ")));
            }
        }
    }
    entries
}

/// Indexes into `entries` of those matching `query`: a blank query matches
/// all; otherwise a case-insensitive substring of the label or the subtitle,
/// in list order.
pub fn filter(entries: &[PaletteEntry], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| q.is_empty() || e.label().to_lowercase().contains(&q) || e.subtitle().to_lowercase().contains(&q))
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn profile(id: &str, name: &str, host: &str, local: bool) -> SessionProfile {
        let now = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
        let mut s = SessionProfile::new(id.into(), name.into(), now);
        s.host = host.into();
        if local {
            s.protocol = SessionProtocol::Local;
        }
        s
    }

    // command_palette_test.dart `buildSessions`.
    fn sessions() -> Vec<SessionProfile> {
        vec![
            profile("local", "LOCAL", "", true),
            profile("debian", "Debian", "192.168.100.130", false),
            profile("behind-jump", "BehindJump", "10.0.0.9", false),
            profile("web-off", "WebOff", "10.0.0.10", false),
        ]
    }

    fn labels(entries: &[PaletteEntry], picked: &[usize]) -> Vec<String> {
        picked.iter().map(|&i| entries[i].label()).collect()
    }

    #[test]
    fn sessions_show_subtitles_and_badges() {
        let entries = session_entries(&sessions());
        assert_eq!(entries[0].label(), "LOCAL");
        assert_eq!(entries[0].subtitle(), "Local System Shell");
        assert_eq!(entries[0].badge(), Some("LOCAL"));
        assert_eq!(entries[1].label(), "Debian");
        assert_eq!(entries[1].subtitle(), "Connect SSH to 192.168.100.130:22");
        assert_eq!(entries[1].badge(), Some("SSH"));
        assert_eq!(entries.iter().filter(|e| e.badge() == Some("SSH")).count(), 3);
    }

    #[test]
    fn sessions_only_leaves_the_commands_out() {
        let entries = all_entries(&sessions(), true);
        assert_eq!(entries.len(), 4);
        assert!(entries.iter().all(|e| matches!(e, PaletteEntry::Session { .. })));
    }

    #[test]
    fn the_full_palette_lists_sessions_then_commands_then_one_theme_each() {
        let entries = all_entries(&sessions(), false);
        assert_eq!(entries.len(), 4 + 3 + 20);
        assert_eq!(entries[4], PaletteEntry::ShowKeyboardShortcuts);
        assert_eq!(entries[4].label(), "Show Keyboard Shortcuts");
        assert_eq!(entries[4].subtitle(), "All shortcuts for navigation, terminals, sessions and explorer (F1)");
        assert_eq!(entries[4].icon(), IconName::KeyboardOutlined);
        assert_eq!(entries[5], PaletteEntry::OpenSessionsManager);
        assert_eq!(entries[6], PaletteEntry::ToggleSplitView);
        assert_eq!(entries[7], PaletteEntry::SetTheme(AppTheme::Dark2026));
        assert_eq!(entries[7].label(), "Set Theme: Dark 2026");
        assert_eq!(entries[8].label(), "Set Theme: Dark Mode Antigravity");
        assert_eq!(entries[9].label(), "Set Theme: Light (White)");
        assert_eq!(entries[10].label(), "Set Theme: Light 2026");
        assert_eq!(entries[11].label(), "Set Theme: Light Modern");
        assert_eq!(entries[12].label(), "Set Theme: Zed One Light", "after Light Modern");
        assert_eq!(entries[13].label(), "Set Theme: Dark Modern");
        assert_eq!(entries[22].label(), "Set Theme: Zed One Dark", "after One Dark Pro");
        assert_eq!(entries[25].label(), "Set Theme: Gruvbox Dark");
    }

    #[test]
    fn a_blank_query_matches_everything() {
        let entries = all_entries(&sessions(), false);
        assert_eq!(filter(&entries, "").len(), entries.len());
        assert_eq!(filter(&entries, "   ").len(), entries.len());
    }

    #[test]
    fn filtering_is_a_case_insensitive_substring_of_label_or_subtitle() {
        let entries = all_entries(&sessions(), false);
        assert_eq!(labels(&entries, &filter(&entries, "debian")), ["Debian"]);
        assert_eq!(labels(&entries, &filter(&entries, "  DEBIAN ")), ["Debian"]);
        // Subtitle match: the host.
        assert_eq!(labels(&entries, &filter(&entries, "10.0.0.9")), ["BehindJump"]);
        // Both a label and a subtitle match, list order kept.
        assert_eq!(labels(&entries, &filter(&entries, "ssh to 10.0.0.")), ["BehindJump", "WebOff"]);
        assert_eq!(labels(&entries, &filter(&entries, "split")), ["Toggle Split View"]);
        assert!(filter(&entries, "no such command").is_empty());
    }

    #[test]
    fn a_session_is_found_by_the_groups_it_is_in() {
        let d = tempfile::tempdir().unwrap();
        let mut manager = SessionManager::open_storage(d.path().join("Sessions"), d.path().join("sessions.json"));
        for s in sessions().into_iter().skip(1) {
            manager.create_session(s).unwrap();
        }
        let group = |name: &str, ids: &[&str]| Group::new(name.into(), name.into(), ids.iter().map(|s| s.to_string()).collect());
        let (work, lab) = (group("kerja", &["debian"]), group("lab", &["debian", "web-off"]));
        let entries = palette_entries(&manager, &[&work, &lab], true);
        assert_eq!(labels(&entries, &filter(&entries, "KERJA")), ["Debian"]);
        assert_eq!(labels(&entries, &filter(&entries, "lab")), ["Debian", "WebOff"]);
        let subtitle = |name: &str| entries.iter().find(|e| e.label() == name).unwrap().subtitle();
        assert_eq!(subtitle("Debian"), "Connect SSH to 192.168.100.130:22  ·  kerja, lab");
        assert_eq!(subtitle("BehindJump"), "Connect SSH to 10.0.0.9:22", "in no group");
    }

    #[test]
    fn theme_entries_filter_by_name_and_by_light_subtitle() {
        let entries = all_entries(&[], false);
        assert_eq!(labels(&entries, &filter(&entries, "tokyo")), ["Set Theme: Tokyo Night", "Set Theme: Tokyo Night Storm"]);
        assert_eq!(labels(&entries, &filter(&entries, "light application")), ["Set Theme: Light (White)", "Set Theme: Light 2026", "Set Theme: Light Modern", "Set Theme: Zed One Light"]);
        assert_eq!(filter(&entries, "set theme").len(), 20);
        assert_eq!(labels(&entries, &filter(&entries, "zed")), ["Set Theme: Zed One Light", "Set Theme: Zed One Dark"]);
        assert_eq!(entries[2].icon(), IconName::VerticalSplitOutlined);
    }

    #[test]
    fn every_theme_has_a_distinct_name() {
        let mut names: Vec<_> = AppTheme::ALL.iter().map(|t| theme_name(*t)).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 20);
    }
}
