use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::app_theme::{AppPalette, AppThemeType, NexusTerminalFontFamily};
use crate::theme::terminal_theme::{NexusTerminalThemeMode, TerminalPalette};

fn default_true() -> bool {
    true
}

fn default_font_size() -> f32 {
    14.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub app_theme: AppThemeType,
    #[serde(default)]
    pub terminal_theme_mode: NexusTerminalThemeMode,
    #[serde(default)]
    pub nexus_terminal_font_family: NexusTerminalFontFamily,
    #[serde(default = "default_font_size")]
    pub nexus_terminal_font_size: f32,
    #[serde(default = "default_true")]
    pub show_session_dialog_at_startup: bool,
    #[serde(default)]
    pub nexus_auto_close_tab_on_disconnect: bool,
    #[serde(default)]
    pub ssh_logging_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            app_theme: AppThemeType::Antigravity,
            terminal_theme_mode: NexusTerminalThemeMode::MatchAppTheme,
            nexus_terminal_font_family: NexusTerminalFontFamily::CourierNew,
            nexus_terminal_font_size: 14.0,
            show_session_dialog_at_startup: true,
            nexus_auto_close_tab_on_disconnect: false,
            ssh_logging_enabled: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SettingsService {
    settings: AppSettings,
    file_path: Option<PathBuf>,
}

impl Default for SettingsService {
    fn default() -> Self {
        Self::new_in_memory()
    }
}

impl SettingsService {
    pub fn new_in_memory() -> Self {
        Self {
            settings: AppSettings::default(),
            file_path: None,
        }
    }

    pub fn default_file_path() -> PathBuf {
        PathBuf::from("config").join("settings.yaml")
    }

    pub fn load_or_default(custom_path: Option<PathBuf>) -> Self {
        let path = custom_path.unwrap_or_else(Self::default_file_path);
        let settings = if path.exists() {
            fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_yaml::from_str::<AppSettings>(&s).ok())
                .unwrap_or_default()
        } else {
            AppSettings::default()
        };

        let svc = Self {
            settings,
            file_path: Some(path),
        };
        let _ = svc.save();
        svc
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.file_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        if let Ok(yaml) = serde_yaml::to_string(&self.settings) {
            fs::write(path, yaml)?;
        }
        Ok(())
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    pub fn active_palette(&self) -> AppPalette {
        self.settings.app_theme.palette()
    }

    pub fn active_terminal_palette(&self) -> TerminalPalette {
        self.settings
            .terminal_theme_mode
            .terminal_palette(self.active_palette())
    }

    pub fn set_app_theme(&mut self, theme: AppThemeType) {
        self.settings.app_theme = theme;
        let _ = self.save();
    }

    pub fn set_terminal_theme_mode(&mut self, mode: NexusTerminalThemeMode) {
        self.settings.terminal_theme_mode = mode;
        let _ = self.save();
    }

    pub fn set_terminal_font_family(&mut self, font: NexusTerminalFontFamily) {
        self.settings.nexus_terminal_font_family = font;
        let _ = self.save();
    }

    pub fn set_show_session_dialog_at_startup(&mut self, show: bool) {
        self.settings.show_session_dialog_at_startup = show;
        let _ = self.save();
    }

    pub fn set_ssh_logging_enabled(&mut self, enabled: bool) {
        self.settings.ssh_logging_enabled = enabled;
        let _ = self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_service_updates_theme_and_startup_toggle() {
        let mut svc = SettingsService::new_in_memory();
        assert!(svc.settings().show_session_dialog_at_startup);
        assert_eq!(svc.settings().app_theme, AppThemeType::Antigravity);
        assert_eq!(
            svc.settings().terminal_theme_mode,
            NexusTerminalThemeMode::MatchAppTheme
        );

        svc.set_app_theme(AppThemeType::TokyoNight);
        svc.set_terminal_theme_mode(NexusTerminalThemeMode::SolarizedLight);
        svc.set_show_session_dialog_at_startup(false);
        svc.set_ssh_logging_enabled(true);

        assert_eq!(svc.active_palette().id, "tokyo_night");
        assert_eq!(svc.active_terminal_palette().background, 0xFDF6E3);
        assert!(!svc.settings().show_session_dialog_at_startup);
        assert!(svc.settings().ssh_logging_enabled);
    }
}
