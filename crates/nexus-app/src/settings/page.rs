//! The Settings page (`settings_screen.dart`, commit eec7d17). A change is
//! written at once, and a control shows what the file holds: a write that
//! was refused is told in a toast and the control goes back.

use std::time::Duration;

use gpui::{
    App, AppContext, ClickEvent, Context, Entity, EventEmitter, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div, px,
};
use nexus_core::settings::{AppTheme, Settings, SettingsStore, TAB_WIDTH_CHOICES, TabStyle, TerminalFontFamily, TerminalThemeMode};
use nexus_core::workspace::Workspace;

use crate::palette::items::theme_name;
use crate::settings::controls::{control_row, note, section_title, space, tab_style_note, tab_width_label};
use crate::shell::toast::ToastKind;
use crate::theme::Theme;
use crate::widgets::field::checkbox;
use crate::widgets::fuzzy_dropdown::FuzzyDropdown;

/// What the page asks of the root.
pub enum SettingsEvent {
    Toast(SharedString, ToastKind, Duration),
    /// The app theme was saved: the window takes it.
    AppTheme(AppTheme),
}

/// The Tab Width choices (`[0, ...kTabWidthChoices]`); 0 fits each label.
fn tab_widths() -> Vec<i64> {
    std::iter::once(0).chain(TAB_WIDTH_CHOICES).collect()
}

/// A dropdown whose pick goes to `pick` on the page.
fn dropdown<T: Clone + PartialEq + 'static>(
    items: &[T],
    label: fn(&T) -> String,
    selected: &T,
    this: &WeakEntity<SettingsPage>,
    pick: fn(&mut SettingsPage, T, &mut Context<SettingsPage>),
    cx: &mut App,
) -> Entity<FuzzyDropdown<T>> {
    let this = this.clone();
    let at = items.iter().position(|item| item == selected);
    cx.new(|_| {
        FuzzyDropdown::new(items.to_vec(), label, at, move |item, _, cx| {
            let item = item.clone();
            let _ = this.update(cx, |page, cx| pick(page, item, cx));
        })
    })
}

/// Makes `dropdown` show `value`.
fn select<T: Clone + PartialEq + 'static>(dropdown: &Entity<FuzzyDropdown<T>>, items: &[T], value: &T, cx: &mut App) {
    let at = items.iter().position(|item| item == value);
    dropdown.update(cx, |d, cx| d.set_selected(at, cx));
}

pub struct SettingsPage {
    workspace: Workspace,
    /// What the settings file holds, as of the last `sync_from_store`.
    stored: Settings,
    app_theme: Entity<FuzzyDropdown<AppTheme>>,
    terminal_theme: Entity<FuzzyDropdown<TerminalThemeMode>>,
    terminal_font: Entity<FuzzyDropdown<TerminalFontFamily>>,
    tab_style: Entity<FuzzyDropdown<TabStyle>>,
    tab_width: Entity<FuzzyDropdown<i64>>,
    /// The theme can change elsewhere (the palette, a retried import).
    _theme: Subscription,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(workspace: Workspace, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stored = workspace.settings().lock().unwrap_or_else(|e| e.into_inner()).get().clone();
        let app = cx.global::<Theme>().app;
        let this = cx.weak_entity();
        let theme = cx.observe_global::<Theme>(|page, cx| page.sync_from_store(cx));
        SettingsPage {
            app_theme: dropdown(AppTheme::ALL, |t| theme_name(*t).to_string(), &app, &this, Self::pick_app_theme, cx),
            terminal_theme: dropdown(
                TerminalThemeMode::ALL,
                |m| m.label().to_string(),
                &stored.nexus_terminal_theme_mode,
                &this,
                Self::pick_terminal_theme,
                cx,
            ),
            terminal_font: dropdown(
                TerminalFontFamily::ALL,
                |f| f.label().to_string(),
                &stored.nexus_terminal_font_family,
                &this,
                Self::pick_terminal_font,
                cx,
            ),
            tab_style: dropdown(TabStyle::ALL, |s| s.label().to_string(), &stored.nexus_tab_style, &this, Self::pick_tab_style, cx),
            tab_width: dropdown(&tab_widths(), tab_width_label, &stored.nexus_tab_width, &this, Self::pick_tab_width, cx),
            workspace,
            stored,
            _theme: theme,
        }
    }

    /// Writes `change` to the settings file off the UI thread.
    pub(crate) fn save(&mut self, change: impl Fn(&mut Settings) + Send + 'static, cx: &mut Context<Self>) {
        self.save_then(change, |_, _, _| {}, cx);
    }

    /// As [`Self::save`]; `after` hears whether the write succeeded. A
    /// refused write is told in a toast. Either way every control then
    /// shows what the file holds, and every window is drawn again: tabs,
    /// terminals and the status bar read the settings as they draw.
    pub(crate) fn save_then(
        &mut self,
        change: impl Fn(&mut Settings) + Send + 'static,
        after: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let store = self.workspace.settings();
        cx.spawn(async move |this, cx| {
            let written = cx.background_executor().spawn(async move { SettingsStore::update_blocking(&store, change) }).await;
            let _ = this.update(cx, |page, cx| {
                let saved = written.is_ok();
                if let Err(error) = written {
                    cx.emit(SettingsEvent::Toast(
                        format!("Settings were not saved: {error}").into(),
                        ToastKind::Error,
                        Duration::from_secs(4),
                    ));
                }
                after(page, saved, cx);
                page.sync_from_store(cx);
                cx.refresh_windows();
            });
        })
        .detach();
    }

    /// Makes every control show the stored value. The app theme is the one
    /// on screen: the palette shows a theme before it is written.
    pub(crate) fn sync_from_store(&mut self, cx: &mut Context<Self>) {
        self.stored = self.workspace.settings().lock().unwrap_or_else(|e| e.into_inner()).get().clone();
        let s = &self.stored;
        let app = cx.global::<Theme>().app;
        select(&self.app_theme, AppTheme::ALL, &app, cx);
        select(&self.terminal_theme, TerminalThemeMode::ALL, &s.nexus_terminal_theme_mode, cx);
        select(&self.terminal_font, TerminalFontFamily::ALL, &s.nexus_terminal_font_family, cx);
        select(&self.tab_style, TabStyle::ALL, &s.nexus_tab_style, cx);
        select(&self.tab_width, &tab_widths(), &s.nexus_tab_width, cx);
        cx.notify();
    }

    /// `setAppTheme`. The root owns the theme of the window; it takes the
    /// new one once it is written.
    pub(crate) fn pick_app_theme(&mut self, theme: AppTheme, cx: &mut Context<Self>) {
        self.save_then(
            move |s| s.app_theme = theme,
            move |_, saved, cx| {
                if saved {
                    cx.emit(SettingsEvent::AppTheme(theme));
                }
            },
            cx,
        );
    }

    /// `setNexusTerminalThemeMode`: the terminals watch the theme and
    /// recolour.
    pub(crate) fn pick_terminal_theme(&mut self, mode: TerminalThemeMode, cx: &mut Context<Self>) {
        self.save_then(
            move |s| s.nexus_terminal_theme_mode = mode,
            move |_, saved, cx| {
                if saved {
                    let app = cx.global::<Theme>().app;
                    cx.set_global(Theme { app, terminal_mode: mode });
                }
            },
            cx,
        );
    }

    pub(crate) fn pick_terminal_font(&mut self, font: TerminalFontFamily, cx: &mut Context<Self>) {
        self.save(move |s| s.nexus_terminal_font_family = font, cx);
    }

    pub(crate) fn pick_tab_style(&mut self, style: TabStyle, cx: &mut Context<Self>) {
        self.save(move |s| s.nexus_tab_style = style, cx);
    }

    pub(crate) fn pick_tab_width(&mut self, width: i64, cx: &mut Context<Self>) {
        self.save(move |s| s.nexus_tab_width = width, cx);
    }

    /// The other value than the file holds when the write happens, so that
    /// two clicks faster than a write are two toggles.
    pub(crate) fn toggle_show_sessions_at_startup(&mut self, cx: &mut Context<Self>) {
        self.save(|s| s.show_session_dialog_at_startup = !s.show_session_dialog_at_startup, cx);
    }

    /// `CheckboxListTile` (dense, leading box): the whole line toggles.
    fn render_startup_tile(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        let checked = self.stored.show_session_dialog_at_startup;
        let this = cx.weak_entity();
        let box_this = this.clone();
        div()
            .id("settings-startup-tile")
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                let _ = this.update(cx, |page, cx| page.toggle_show_sessions_at_startup(cx));
            })
            .child(div().debug_selector(|| "settings_show_sessions_at_startup".to_string()).child(
                checkbox("settings-startup-box", checked).on_change(move |_, _, cx| {
                    // The line around the box must not toggle a second time.
                    cx.stop_propagation();
                    let _ = box_this.update(cx, |page, cx| page.toggle_show_sessions_at_startup(cx));
                }),
            ))
            .child(
                div()
                    .debug_selector(|| "settings_show_sessions_at_startup_label".to_string())
                    .ml(px(16.0))
                    .flex_1()
                    .text_size(px(12.0))
                    .text_color(p.primary_text().hsla())
                    .child("Show Sessions Manager dialog at startup"),
            )
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let content = div()
            .p(px(24.0))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.primary_text().hsla())
                    .child("Application & Terminal Settings"),
            )
            .child(space(16.0))
            .child(section_title("Theme & Font", p))
            .child(space(12.0))
            .child(control_row("App Theme:", "settings_app_theme", self.app_theme.clone(), p))
            .child(space(12.0))
            .child(control_row("Terminal Theme:", "settings_terminal_theme", self.terminal_theme.clone(), p))
            .child(space(12.0))
            .child(control_row("Terminal Font:", "settings_terminal_font", self.terminal_font.clone(), p))
            .child(space(24.0))
            .child(section_title("Session Tabs", p))
            .child(space(8.0))
            .child(note("Berlaku untuk semua tab: Nexus, File Explorer, dan Nexus Notebook.", p))
            .child(space(2.0))
            .child(note(tab_style_note(self.stored.nexus_tab_style), p))
            .child(space(14.0))
            .child(control_row("Tab Style:", "settings_nexus_tab_style", self.tab_style.clone(), p))
            .child(space(10.0))
            .child(control_row("Tab Width:", "settings_nexus_tab_width", self.tab_width.clone(), p))
            .child(space(24.0))
            .child(section_title("Startup & Sessions", p))
            .child(self.render_startup_tile(cx))
            .child(space(24.0));
        // `SingleChildScrollView`.
        div()
            .debug_selector(|| "settings_page".to_string())
            .id("settings-page")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::items::PaletteEntry;
    use crate::shell::root::Root;
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window_with};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nexus_core::paths::AppPaths;

    const SELECTORS: [&str; 8] = [
        "settings_page",
        "settings_app_theme",
        "settings_terminal_theme",
        "settings_terminal_font",
        "settings_nexus_tab_style",
        "settings_nexus_tab_width",
        "settings_show_sessions_at_startup",
        "settings_show_sessions_at_startup_label",
    ];

    /// A window with the Settings page shown.
    fn shown(cx: &mut TestAppContext) -> (Entity<Root>, Entity<SettingsPage>, &mut VisualTestContext) {
        shown_with(cx, |_| {})
    }

    fn shown_with(
        cx: &mut TestAppContext,
        prepare: impl FnOnce(&AppPaths),
    ) -> (Entity<Root>, Entity<SettingsPage>, &mut VisualTestContext) {
        let (root, cx) = root_window_with(cx, prepare);
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        let page = root.read_with(cx, |r, _| r.settings_page().clone());
        (root, page, cx)
    }

    fn stored(root: &Entity<Root>, cx: &mut VisualTestContext) -> Settings {
        root.read_with(cx, |r, _| r.workspace().settings().lock().unwrap().get().clone())
    }

    fn settings_file(root: &Entity<Root>, cx: &mut VisualTestContext) -> std::path::PathBuf {
        root.read_with(cx, |r, _| r.workspace().paths().settings_file())
    }

    fn file(root: &Entity<Root>, cx: &mut VisualTestContext) -> String {
        std::fs::read_to_string(settings_file(root, cx)).unwrap_or_default()
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn toast(root: &Entity<Root>, cx: &mut VisualTestContext) -> Option<String> {
        root.read_with(cx, |r, _| r.toast_text().map(|t| t.to_string()))
    }

    /// What each dropdown shows, in the order of the page.
    fn shown_labels(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> [Option<String>; 5] {
        page.read_with(cx, |p, cx| {
            [
                p.app_theme.read(cx).current_label(),
                p.terminal_theme.read(cx).current_label(),
                p.terminal_font.read(cx).current_label(),
                p.tab_style.read(cx).current_label(),
                p.tab_width.read(cx).current_label(),
            ]
        })
    }

    fn label(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    #[gpui::test]
    fn the_page_replaces_the_placeholder(cx: &mut TestAppContext) {
        let (root, cx) = root_window_with(cx, |_| {});
        cx.run_until_parked();
        // Another page is up: nothing of this one is drawn.
        assert!(cx.debug_bounds("settings_page").is_none());

        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        for selector in SELECTORS {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
        for section in ["settings_section:Theme & Font", "settings_section:Session Tabs", "settings_section:Startup & Sessions"] {
            assert!(cx.debug_bounds(section).is_some(), "{section}");
        }

        // A label of 140 px and a control of 280 px, 24 px from the edge.
        let page = cx.debug_bounds("settings_page").unwrap();
        let mut last_bottom = page.top();
        for selector in &SELECTORS[1..6] {
            let control = cx.debug_bounds(selector).unwrap();
            assert_eq!(control.size.width, px(280.0), "{selector}");
            assert_eq!(control.left() - page.left(), px(24.0 + 140.0), "{selector}");
            assert!(control.top() >= last_bottom, "{selector} is under the row before it");
            last_bottom = control.bottom();
        }
        // The line under a section title runs across the page.
        let section = cx.debug_bounds("settings_section:Theme & Font").unwrap();
        assert_eq!(section.size.width, page.size.width - px(48.0));
        let tile = cx.debug_bounds("settings_show_sessions_at_startup").unwrap();
        assert!(tile.top() >= last_bottom);
        assert_eq!(tile.left() - page.left(), px(24.0));
    }

    #[gpui::test]
    fn the_dropdowns_show_what_is_stored(cx: &mut TestAppContext) {
        let (_root, page, cx) = shown(cx);
        // The window of the tests is on Dracula; the rest are the defaults.
        assert_eq!(
            shown_labels(&page, cx),
            [label("Dracula"), label("Follow App Theme"), label("JetBrains Mono"), label("Pill"), label("Fixed 200 px")]
        );
        assert_eq!(tab_widths(), [0, 140, 160, 180, 200, 240, 280]);
    }

    #[gpui::test]
    fn picking_a_tab_style_saves_it_and_explains_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_tab_style(TabStyle::Classic, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_tab_style, TabStyle::Classic);
        assert!(file(&root, cx).contains("nexus_tab_style: \"classic\"\n"), "{}", file(&root, cx));
        assert_eq!(shown_labels(&page, cx)[3], label("Classic"));
        // The sentence under the title is the one of the stored style.
        assert_eq!(page.read_with(cx, |p, _| p.stored.nexus_tab_style), TabStyle::Classic);
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn picking_a_tab_width_saves_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_tab_width(160, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_tab_width, 160);
        assert!(file(&root, cx).contains("nexus_tab_width: 160\n"));
        assert_eq!(shown_labels(&page, cx)[4], label("Fixed 160 px"));

        page.update(cx, |p, cx| p.pick_tab_width(0, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_tab_width, 0);
        assert_eq!(shown_labels(&page, cx)[4], label("Auto (fit label)"));
    }

    #[gpui::test]
    fn picking_a_terminal_theme_recolours_and_saves(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_terminal_theme(TerminalThemeMode::MatrixGreen, cx));
        cx.run_until_parked();
        let (app, mode) = cx.update(|_, cx| (cx.global::<Theme>().app, cx.global::<Theme>().terminal_mode));
        assert_eq!((app, mode), (AppTheme::Dracula, TerminalThemeMode::MatrixGreen));
        assert_eq!(stored(&root, cx).nexus_terminal_theme_mode, TerminalThemeMode::MatrixGreen);
        assert!(file(&root, cx).contains("nexus_terminal_theme_mode: \"matrixGreen\"\n"));
        assert_eq!(shown_labels(&page, cx)[1], label("Matrix Green"));
    }

    #[gpui::test]
    fn picking_an_app_theme_goes_through_the_root(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_app_theme(AppTheme::Nord, cx));
        cx.run_until_parked();
        let (app, mode) = cx.update(|_, cx| (cx.global::<Theme>().app, cx.global::<Theme>().terminal_mode));
        assert_eq!((app, mode), (AppTheme::Nord, TerminalThemeMode::FollowAppTheme));
        assert_eq!(stored(&root, cx).app_theme, AppTheme::Nord);
        assert!(file(&root, cx).contains("app_theme: \"nord\"\n"));
        assert_eq!(shown_labels(&page, cx)[0], label("Nord"));
    }

    #[gpui::test]
    fn picking_a_terminal_font_saves_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_terminal_font(TerminalFontFamily::Consolas, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_terminal_font_family, TerminalFontFamily::Consolas);
        assert!(file(&root, cx).contains("nexus_terminal_font_family: \"consolas\"\n"), "{}", file(&root, cx));
        assert_eq!(shown_labels(&page, cx)[2], label("Consolas"));
    }

    #[gpui::test]
    fn a_pick_through_the_dropdown_itself(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        click("settings_nexus_tab_style", cx);
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_input("attached");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(stored(&root, cx).nexus_tab_style, TabStyle::Attached);
        assert_eq!(shown_labels(&page, cx)[3], label("Attached"));

        // Escape closes a list and picks nothing.
        for selector in &SELECTORS[1..6] {
            click(selector, cx);
            assert_eq!(modal_count(&root, cx), 1, "{selector}");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert_eq!(modal_count(&root, cx), 0, "{selector}");
        }
        // Each box opens its own list: a name only that list holds.
        for (selector, typed) in [
            ("settings_app_theme", "gruvbox"),
            ("settings_terminal_theme", "matrix"),
            ("settings_terminal_font", "consolas"),
            ("settings_nexus_tab_width", "240"),
        ] {
            click(selector, cx);
            cx.simulate_input(typed);
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            assert_eq!(modal_count(&root, cx), 0, "{selector}");
        }
        let s = stored(&root, cx);
        assert_eq!(
            (s.app_theme, s.nexus_terminal_theme_mode, s.nexus_terminal_font_family, s.nexus_tab_width, s.nexus_tab_style),
            (AppTheme::GruvboxDark, TerminalThemeMode::MatrixGreen, TerminalFontFamily::Consolas, 240, TabStyle::Attached)
        );
        assert_eq!(cx.update(|_, cx| cx.global::<Theme>().app), AppTheme::GruvboxDark);
        assert_eq!(
            shown_labels(&page, cx),
            [label("Gruvbox Dark"), label("Matrix Green"), label("Consolas"), label("Attached"), label("Fixed 240 px")]
        );
    }

    #[gpui::test]
    fn the_startup_checkbox_and_its_label_toggle_and_save(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert!(stored(&root, cx).show_session_dialog_at_startup);

        click("settings_show_sessions_at_startup", cx);
        assert!(!stored(&root, cx).show_session_dialog_at_startup);
        assert!(file(&root, cx).contains("show_session_dialog_at_startup: false\n"));
        assert!(!page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup));

        click("settings_show_sessions_at_startup_label", cx);
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        assert!(file(&root, cx).contains("show_session_dialog_at_startup: true\n"));

        click("settings_show_sessions_at_startup_label", cx);
        assert!(!stored(&root, cx).show_session_dialog_at_startup);

        // Space on the box, which the click focused: pressed and let go.
        click("settings_show_sessions_at_startup", cx);
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        press_and_release(cx, "space");
        assert!(!stored(&root, cx).show_session_dialog_at_startup);
        press_and_release(cx, "space");
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        // The shortcuts of the window still work from there.
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_some());

        // Two toggles asked for before the first write has ended are two.
        page.update(cx, |p, cx| {
            p.toggle_show_sessions_at_startup(cx);
            p.toggle_show_sessions_at_startup(cx);
        });
        cx.run_until_parked();
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        page.update(cx, |p, cx| p.toggle_show_sessions_at_startup(cx));
        cx.run_until_parked();
        assert!(!stored(&root, cx).show_session_dialog_at_startup);
    }

    #[gpui::test]
    fn a_theme_picked_in_the_palette_shows_in_the_dropdown(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        root.update_in(cx, |r, window, cx| r.run_palette_entry(PaletteEntry::SetTheme(AppTheme::Nord), window, cx));
        cx.run_until_parked();
        assert_eq!(shown_labels(&page, cx)[0], label("Nord"));
        assert_eq!(stored(&root, cx).app_theme, AppTheme::Nord);
    }

    #[gpui::test]
    fn showing_the_page_reads_the_store_again(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        // Changed while the page is away, by something that is not the page.
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        SettingsStore::update_blocking(&store, |s| {
            s.nexus_tab_style = TabStyle::Attached;
            s.show_session_dialog_at_startup = false;
        })
        .unwrap();
        assert_eq!(shown_labels(&page, cx)[3], label("Pill"));

        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        assert_eq!(shown_labels(&page, cx)[3], label("Attached"));
        assert!(!page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup));

        // The same through Alt+3 and Alt+4 (`ShowPage`, `ToggleSettings`).
        cx.simulate_keystrokes("alt-2");
        SettingsStore::update_blocking(&store, |s| s.nexus_tab_width = 240).unwrap();
        cx.simulate_keystrokes("alt-4");
        cx.run_until_parked();
        assert_eq!(shown_labels(&page, cx)[4], label("Fixed 240 px"));
    }

    #[gpui::test]
    fn global_shortcuts_work_on_the_settings_page(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        assert!(cx.debug_bounds("sidebar").is_none());
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_some());

        // Also after a list was open and after a click on the page.
        click("settings_nexus_tab_style", cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
        click("settings_show_sessions_at_startup_label", cx);
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_none());
        // Alt+4 leaves the page again.
        cx.simulate_keystrokes("alt-4");
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings_page").is_none());
    }

    // Review Focus 1.
    #[gpui::test]
    fn a_settings_file_that_failed_to_load_refuses_every_change(cx: &mut TestAppContext) {
        const BROKEN: &[u8] = b":\n  - [";
        const REFUSED: &str = "Settings were not saved: settings file failed to load and is kept untouched";
        let (root, page, cx) = shown_with(cx, |paths| {
            std::fs::create_dir_all(paths.settings_file().parent().unwrap()).unwrap();
            std::fs::write(paths.settings_file(), BROKEN).unwrap();
        });
        let path = settings_file(&root, cx);
        let before = shown_labels(&page, cx);
        assert_eq!(before[3], label("Pill"));

        // Through the list itself, which shows its pick before it is saved.
        click("settings_nexus_tab_style", cx);
        cx.simulate_input("classic");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(toast(&root, cx).as_deref(), Some(REFUSED));
        assert_eq!(std::fs::read(&path).unwrap(), BROKEN);
        assert_eq!(shown_labels(&page, cx), before);

        // The app theme stays the one on screen, the terminals keep their
        // colours, and the box stays ticked.
        page.update(cx, |p, cx| {
            p.pick_app_theme(AppTheme::Nord, cx);
            p.pick_terminal_theme(TerminalThemeMode::MatrixGreen, cx);
            p.pick_terminal_font(TerminalFontFamily::Consolas, cx);
            p.pick_tab_width(280, cx);
        });
        click("settings_show_sessions_at_startup", cx);
        click("settings_show_sessions_at_startup_label", cx);
        cx.run_until_parked();
        let (app, mode) = cx.update(|_, cx| (cx.global::<Theme>().app, cx.global::<Theme>().terminal_mode));
        assert_eq!((app, mode), (AppTheme::Dracula, TerminalThemeMode::FollowAppTheme));
        assert_eq!(shown_labels(&page, cx), before);
        assert!(page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup));
        assert_eq!(std::fs::read(&path).unwrap(), BROKEN);
        assert_eq!(stored(&root, cx), Settings::default());
    }
}
