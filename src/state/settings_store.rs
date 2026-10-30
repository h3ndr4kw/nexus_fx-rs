use crate::services::settings_service::{AppSettings, SettingsService};
use crate::theme::app_theme::{AppPalette, AppThemeType, NexusTerminalFontFamily};

#[derive(Debug, Clone)]
pub enum SettingsStoreEvent {
    Changed,
}

pub struct SettingsStore {
    inner: SettingsService,
}

impl Default for SettingsStore {
    fn default() -> Self {
        Self::new_in_memory()
    }
}

impl SettingsStore {
    pub fn new(inner: SettingsService) -> Self {
        Self { inner }
    }

    pub fn new_in_memory() -> Self {
        Self {
            inner: SettingsService::new_in_memory(),
        }
    }

    pub fn load_default() -> Self {
        Self {
            inner: SettingsService::load_or_default(None),
        }
    }

    pub fn service(&self) -> &SettingsService {
        &self.inner
    }

    pub fn settings(&self) -> &AppSettings {
        self.inner.settings()
    }

    pub fn active_palette(&self) -> AppPalette {
        self.inner.active_palette()
    }

    pub fn app_theme(&self) -> AppThemeType {
        self.inner.settings().app_theme
    }

    pub fn terminal_font_family(&self) -> NexusTerminalFontFamily {
        self.inner.settings().nexus_terminal_font_family
    }

    pub fn show_session_dialog_at_startup(&self) -> bool {
        self.inner.settings().show_session_dialog_at_startup
    }

    pub fn set_app_theme(&mut self, theme: AppThemeType) {
        self.inner.set_app_theme(theme);
    }

    pub fn set_terminal_font_family(&mut self, font: NexusTerminalFontFamily) {
        self.inner.set_terminal_font_family(font);
    }

    pub fn set_show_session_dialog_at_startup(&mut self, show: bool) {
        self.inner.set_show_session_dialog_at_startup(show);
    }
}

#[cfg(feature = "gui")]
impl gpui::EventEmitter<SettingsStoreEvent> for SettingsStore {}
