# Settings Screen Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the "not built yet" Settings page of the Rust app with the Settings screen of the Dart app (`eec7d17`), for every setting the Rust app already uses, plus the interface font and session export/import. UI zoom is not part of this plan.

**Architecture:** One gpui view, `SettingsPage`, reads the settings store when it draws and writes every change at once through `SettingsStore::update_blocking` off the UI thread; after a write it re-reads the store into its controls and calls `cx.refresh_windows()`, so the other views (which already read settings when they draw) follow. Things only the root can do (toasts, the app theme) go out as `SettingsEvent`s that `Root` subscribes to, the way `NexusEvent` works. `nexus-core` gains two settings keys, one `Workspace` operation and one pure function.

**Tech Stack:** Rust 1.99 (edition 2024), gpui-pre 0.3.10, gpui-component 0.8.1 (inputs), tokio, the existing widgets (`FuzzyDropdown`, `checkbox`, `text_field`, `dart_tooltip`, toasts).

**Spec:** `docs/superpowers/specs/2026-12-12-nexus-fx-rs-layar-settings-design.md` (Indonesian). It extends the two older specs in the same folder; their rules still apply.

## Global Constraints

- **Dart reference is commit `eec7d17`.** Read sources with `git -C C:\Dev\projects\nexus_fx show eec7d17:<path>` (`lib/screens/settings_screen.dart`, `lib/services/settings_service.dart`, `lib/services/local_pty.dart`). Never modify that repository.
- **Real user data is off limits.** No test, script or manual run may read or write `%USERPROFILE%\.nexus_fx`, `%USERPROFILE%\.nexus_fx-rs` or `<Documents>\NexusFX`. Tests use temp roots (`root_window`, `root_window_with`, `AppPaths::with_roots`). A run of the binary needs `USERPROFILE`, `HOME` and `NEXUS_DOCUMENTS_DIR` set to a fresh temp folder.
- A settings file that failed to load is never written (`SettingsError::ReadOnly`). All writes are atomic.
- No fake controls: the sections Runbooks, Notebook Typography, File Transfers, Keyboard Shortcuts, the tab beacon, the Zoom row and "Reduce motion" are not on the page.
- No animations.
- Texts are copied from the Dart source as they are, except the two the spec lists in 8.1 (the Logs sentence, the failed-save toast).
- Dart colours map to the Rust palette as: `textPrimary` = `primary_text()`, `textSecondary` = `text`, `textMuted` = `muted()`, `accentPrimary` = `primary`, `borderSubtle` and `inputBorderColor` = `input_border`, `surfaceColor` = `surface`, `statusSuccess` = `success`.
- Icons: Material Icons SVG files under `crates/nexus-app/assets/icons/`, byte copies from `google/material-design-icons` (`src/<category>/<name>/materialicons[outlined|round]/24px.svg`), registered in `assets.rs`. Fetching those public files is the only network use allowed; put nothing about this project in a request.
- **Do not run `cargo fmt` or `rustfmt`, and do not run `cargo clean`.** Pass `-j 2` to every cargo command and run one at a time. While working use `cargo test -p <crate> -j 2 <filter>`; before a commit run `cargo test --workspace -j 2` and `cargo clippy --workspace --all-targets -j 2 -- -D warnings`.
- Commit only your task's files (`git add <paths>`), on branch `parity-settings-screen`. Never push. End every commit message with `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`.
- Agents have no screen. Each app task appends its section to `docs/superpowers/plans/2026-12-12-settings-screen-visual-ledger.md`: what was built from which Dart lines, and what the owner must compare on screen.

## Review Focus

Inputs the spec implies, a user will meet, and no feature test covers by itself; each has a test in the task named.

1. **A `settings.yaml` that failed to load.** Every change on the page is refused: the toast `Settings were not saved: …` shows, the file keeps its bytes, and the control shows the stored value. (Task 3)
2. **Clicks on − and + faster than the writes.** Five clicks give five steps, never past a bound. (Task 4)
3. **A hand-edited value that the list does not hold** (terminal font size 17). The dropdown shows `17 pt`, and − and + step from 17. (Task 4)
4. **A sessions folder that cannot be used** (the path is a file), a cancelled picker, and a failed save. Nothing in the old or the new folder is moved, deleted or written; the sessions list turns read-only with its message, or stays as it was. (Task 7)
5. **An import file that is not a sessions export, an import while the sessions list is read-only, a cancelled dialog.** An error toast or nothing; the sessions are as before. (Task 8)

---

### Task 1: Settings keys `ui_zoom` and `interface_font`

**Files:**
- Modify: `crates/nexus-core/src/settings/model.rs`, `crates/nexus-core/src/settings/yaml.rs`, `crates/nexus-core/src/settings/mod.rs`
- Modify: `crates/nexus-core/tests/fixtures/settings_default.yaml`
- Test: the `tests` module of `yaml.rs`

**Interfaces:**
- Produces: `Settings::ui_zoom: f64` (default `1.0`), `Settings::interface_font: String` (default `"Courier"`); `pub const DEFAULT_INTERFACE_FONT: &str = "Courier"`; `pub fn clean_interface_font(typed: &str) -> String` (trim, drop every `"` and `\`, empty gives the default), all re-exported from `nexus_core::settings`.

- [ ] **Step 1: Write the failing tests** (replace `zoom_and_interface_font_are_kept_but_not_ours_yet`)
  - `zoom_and_interface_font_are_read_and_written_where_dart_writes_them`: parsing `ui_zoom: 1.3\ninterface_font: "Segoe UI"\n` gives `(1.3, "Segoe UI")` and no unknown block; `render_settings` of it contains `nexus_terminal_scroll_speed: 1.0\nui_zoom: 1.3\ninterface_font: "Segoe UI"\nnexus_terminal_theme_mode:`.
  - `the_defaults_carry_zoom_and_interface_font`: the default render contains `ui_zoom: 1.0\ninterface_font: "Courier"\n`, and still equals the fixture.
  - `a_zoom_out_of_range_and_an_empty_font_fall_back`: `ui_zoom: 3.0` and `ui_zoom: 0.4` give `1.0`, `ui_zoom: 0.5` gives `0.5`; `interface_font: "   "` gives `Courier`.
  - `the_interface_font_is_cleaned_as_dart_does`: `"  Segoe UI  "` → `Segoe UI`; `"\"Fira\\Code\""` → `FiraCode`; `""` and `"\"\""` → `Courier`. `Settings::clamp` applies the same cleaning and the zoom range.
- [ ] **Step 2: Run them, see them fail** — `cargo test -p nexus-core -j 2 --lib settings`
- [ ] **Step 3: Implement.** Model fields, defaults, `Debug`, `clamp`; `KNOWN_KEYS` gains both names after `nexus_terminal_scroll_speed`; parse `ui_zoom` with `num_into(…, 0.5, 2.0, …)` and `interface_font` as a trimmed non-empty scalar; write both lines after `nexus_terminal_scroll_speed` (`{:?}` for the number, `dq` for the name); add the two lines to the fixture.
- [ ] **Step 4: Run the tests, see them pass**
- [ ] **Step 5: Commit** — `feat(core): ui_zoom and interface_font are settings keys`

### Task 2: Reopen the session storage; the local shell note

**Files:**
- Modify: `crates/nexus-core/src/workspace.rs`, `crates/nexus-core/src/connection/local.rs`, `crates/nexus-core/src/paths.rs`
- Test: `crates/nexus-core/tests/workspace.rs`, the `tests` module of `local.rs`

**Interfaces:**
- Produces:
  - `impl Workspace { pub fn reopen_sessions(&self) }`: replaces the shared `SessionManager` (same `Arc`) with `open_sessions(paths, current settings, current import outcome)`. Never moves, deletes or writes a session file beyond what opening at the start does.
  - `pub fn default_local_shell() -> &'static str` (the `%SystemRoot%\…\powershell.exe` string).
  - `pub struct ShellNote { pub text: String, pub missing: bool }` and `pub fn local_shell_note(setting: &str, env: &dyn Fn(&str) -> Option<String>, exists: &dyn Fn(&str) -> bool) -> ShellNote` (Dart `_buildLocalShellRow`).
  - `impl AppPaths { pub fn documents(&self) -> &Path }`.

- [ ] **Step 1: Write the failing tests**
  - `local_shell_note`: `""` → `Using %SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe  (default)`, not missing; `cmd.exe` with `exists` always false → `New local tabs start cmd.exe`, not missing; `%TOOLS%\pwsh.exe` with `TOOLS=D:\t` existing → `New local tabs start D:\t\pwsh.exe`; `C:\nope\sh.exe` not existing → `Not found: C:\nope\sh.exe. New local tabs fall back to the default.`, missing; `%NOPE%\x.exe` → `Not found: %NOPE%\x.exe. …`, missing; surrounding spaces are ignored.
  - `reopening_reads_the_folder_the_settings_now_name`: a workspace on temp roots; a second folder holding one session written through its own `SessionManager`; set `sessions_folder` to it; `reopen_sessions()`; the manager from `ws.sessions()` taken before the call lists that session; the default folder's files (names and bytes) are as before.
  - `reopening_on_a_path_that_is_a_file_makes_the_list_read_only`: the manager has a load error, the file's bytes are unchanged.
  - `reopening_back_to_the_default_folder_lists_its_sessions_again`.
  - `reopening_while_the_first_import_is_failed_writes_no_seed` (set up as the existing failed-import tests in `tests/workspace.rs`): no file appears under the data root.
- [ ] **Step 2: Run them, see them fail** — `cargo test -p nexus-core -j 2 --test workspace reopening` and `--lib local_shell_note`
- [ ] **Step 3: Implement.** `reopen_sessions` reads the settings and the import outcome into locals first, opens, then takes the sessions lock only to assign.
- [ ] **Step 4: Run the tests, see them pass**
- [ ] **Step 5: Commit** — `feat(core): reopen the session storage; the local shell note`

### Task 3: The page, saving, dropdown rows and the startup checkbox

**Files:**
- Create: `crates/nexus-app/src/settings/mod.rs`, `crates/nexus-app/src/settings/page.rs`, `crates/nexus-app/src/settings/controls.rs`
- Modify: `crates/nexus-app/src/main.rs`, `crates/nexus-app/src/shell/root.rs`, `crates/nexus-app/src/host_key.rs` and `crates/nexus-app/src/nexus/view.rs` (test call sites of `Root::new`)
- Test: the `tests` module of `page.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces:
  - `pub enum SettingsEvent { Toast(SharedString, ToastKind, Duration), AppTheme(AppTheme) }`, `impl EventEmitter<SettingsEvent> for SettingsPage`.
  - `SettingsPage::new(workspace: Workspace, window: &mut Window, cx: &mut Context<Self>) -> Self`.
  - `pub(crate) fn save(&mut self, change: impl Fn(&mut Settings) + Send + 'static, cx: &mut Context<Self>)` and `save_then(change, after: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static, cx)` where the flag says whether the write succeeded. A refused write emits `Toast("Settings were not saved: <error>", ToastKind::Error, 4 s)`. Both end with `sync_from_store` and `cx.refresh_windows()`.
  - `pub(crate) fn sync_from_store(&mut self, cx: &mut Context<Self>)`: makes every control show the stored value.
  - `controls.rs`: `pub const LABEL_WIDTH: f32 = 140.0`, `pub const CONTROL_WIDTH: f32 = 280.0`, `pub fn section_title(title, p) -> impl IntoElement` (13 px bold in `primary`, a 1 px `input_border` line under it), `pub fn row_label(label, p) -> Div` (140 px wide, 12 px, `text`), `pub fn tab_width_label(width: &i64) -> String` (`Auto (fit label)` / `Fixed N px`), `pub fn tab_style_note(style: TabStyle) -> &'static str`.
  - `Root::new(workspace, title, window, cx)` (new `window` parameter); `settings_page: Entity<SettingsPage>`; Root shows the page's toasts and, on `SettingsEvent::AppTheme`, shows the app theme the page has written (`show_app_theme`; the page writes it itself, so that a refused write changes nothing); showing the page calls `sync_from_store`.
- Page so far: the title `Application & Terminal Settings` (16 px bold), 24 px padding, vertical scrolling; **Theme & Font** with App Theme, Terminal Theme, Terminal Font; **Session Tabs** with its two sentences, Tab Style and Tab Width; **Startup & Sessions** with the checkbox, whose label also toggles it. Debug selectors: `settings_page`, `settings_app_theme`, `settings_terminal_theme`, `settings_terminal_font`, `settings_nexus_tab_style`, `settings_nexus_tab_width`, `settings_show_sessions_at_startup`, `settings_show_sessions_at_startup_label`.

- [ ] **Step 1: Write the failing tests**
  - `the_page_replaces_the_placeholder`: after `toggle_settings`, `debug_bounds("settings_page")` and the seven control selectors exist.
  - `picking_a_tab_style_saves_it_and_explains_it`: the store and the file hold `classic`; `tab_style_note` gives the three Dart sentences.
  - `picking_a_tab_width_saves_it`, with `tab_width_label(&0) == "Auto (fit label)"` and `tab_width_label(&200) == "Fixed 200 px"`; the choices are `0, 140, 160, 180, 200, 240, 280`.
  - `picking_a_terminal_theme_recolours_and_saves`: the `Theme` global and the store hold the new mode.
  - `picking_an_app_theme_goes_through_the_root`: the `Theme` global and the store hold `Nord`.
  - `picking_a_terminal_font_saves_it`.
  - `a_pick_through_the_dropdown_itself`: click `settings_nexus_tab_style`, type `attached`, Enter → saved.
  - `the_startup_checkbox_and_its_label_toggle_and_save`.
  - `a_theme_picked_in_the_palette_shows_in_the_dropdown`.
  - `global_shortcuts_work_on_the_settings_page`: with the page shown, Ctrl+B still toggles the sidebar.
  - **Review Focus 1** `a_settings_file_that_failed_to_load_refuses_every_change`: `root_window_with` writes an unparsable `settings.yaml`; a tab style pick shows the toast `Settings were not saved: settings file failed to load and is kept untouched`; the file's bytes are unchanged; the dropdown still shows `Pill`.
- [ ] **Step 2: Run them, see them fail** — `cargo test -p nexus-app -j 2 settings::`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests, see them pass; run the workspace tests and clippy**
- [ ] **Step 5: Ledger section, commit** — `feat(app): the Settings page with its dropdown rows`

### Task 4: Stepper rows, the font size row and the status bar font size

**Files:**
- Modify: `crates/nexus-app/src/settings/controls.rs`, `crates/nexus-app/src/settings/page.rs`, `crates/nexus-app/src/widgets/fuzzy_dropdown.rs`
- Test: the `tests` modules of `controls.rs` and `page.rs`

**Interfaces:**
- Produces (in `controls.rs`):
  - `pub fn stepped(value: f64, delta: f64, min: f64, max: f64) -> f64` (clamped, rounded to two decimals), `pub fn can_step_down(value, min) -> bool` (`value > min + 0.001`), `pub fn can_step_up(value, max) -> bool` (`value < max - 0.001`), `pub fn percent(value: f64) -> String` (`"125%"`).
  - `pub const FONT_SIZES: [f64; 14]` (9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28, 32) and `pub fn font_size_choices(current: f64) -> Vec<f64>` (the list, plus `current` in its sorted place when absent).
  - `pub fn step_row(...)` (`_stepperRow`: label, icon button −, 52 px value, icon button +, optional hint; 8 px below) and `pub fn square_button(...)` (28 px, radius 4, `surface` fill, `input_border` border, 14 px icon in `text`).
  - `FuzzyDropdown::set_items(&mut self, items: Vec<T>, selected: Option<usize>, cx)`.
- Rows added to **Theme & Font**, in Dart's order: Terminal Font Size (dropdown, −, +, the preview box `nexus@terminal:~ $` in the chosen terminal font at the size clamped to 10..18, then `(N pt)`), Font Weight (100..900 by 100, hint `Bold text is N (nexus_terminal_font_weight_bold in settings.yaml).`), Line Height (0.8..2.0 by 0.05), Cell Width (0.8..1.5 by 0.05), Scroll Speed (0.25..4.0 by 0.25), all three shown as percent; last, Status Bar Font Size (10..18 by 0.5, shown as `N.N pt`).
- A step is applied to the value in the store at write time (inside the `change` closure).
- Debug selectors (Dart keys where it has them): `settings_font_size_dec`, `settings_font_size_inc`, `settings_font_weight_minus`/`_plus`, `settings_line_height_minus`/`_plus`, `settings_cell_width_minus`/`_plus`, `settings_scroll_speed_minus`/`_plus`, `settings_status_bar_font_size_dec`/`_inc`.

- [ ] **Step 1: Write the failing tests**
  - Pure: `stepped(1.2, 0.05, 0.8, 2.0) == 1.25`; twenty steps of 0.05 from 0.8 give exactly 1.8; `stepped(2.0, 0.05, 0.8, 2.0) == 2.0`; `stepped(100.0, -100.0, 100.0, 900.0) == 100.0`; `can_step_up(2.0, 2.0)` is false; `percent(1.25) == "125%"`, `percent(0.25) == "25%"`; `font_size_choices(13.0) == FONT_SIZES`; `font_size_choices(17.0)` has 17 between 16 and 18.
  - `a_click_on_plus_steps_the_line_height_and_the_row_shows_it`.
  - `the_font_weight_steps_by_a_hundred_and_names_the_bold_weight`.
  - **Review Focus 2** `quick_clicks_lose_no_step`: five clicks on `settings_scroll_speed_plus` with no parking between them → `1.0 + 5 × 0.25`; five clicks on minus from 0.5 stop at 0.25.
  - `a_bound_disables_its_button`: at 2.0 a click on the line height plus changes nothing.
  - `the_font_size_buttons_step_one_point_within_8_and_36`.
  - **Review Focus 3** `a_font_size_outside_the_list_is_shown_and_stepped_from`: with 17 stored the dropdown's items include 17 and it shows `17 pt`; plus gives 18 and the list is the plain one again.
  - `the_status_bar_font_size_steps_by_half_a_point`: 11.5 → 12.0, shown as `12.0 pt`; the Nexus status bar reads the new size.
- [ ] **Step 2: Run them, see them fail**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests, see them pass; workspace tests and clippy**
- [ ] **Step 5: Ledger section, commit** — `feat(app): terminal font and status bar steppers on the Settings page`

### Task 5: The interface font

**Files:**
- Modify: `crates/nexus-app/src/settings/page.rs`, `crates/nexus-app/src/shell/root.rs`
- Test: the `tests` modules of `page.rs` and `root.rs`

**Interfaces:**
- Consumes: Task 1 (`clean_interface_font`, `DEFAULT_INTERFACE_FONT`).
- Produces: `pub fn interface_font_family(setting: &str, installed: &[String]) -> Option<String>` (in `settings/controls.rs`): `None` for `Courier` and for a name that is not installed, else the installed spelling (compared without case). `Root` applies it to its top element and resolves it again only when the stored name changed.
- Row added after Scroll Speed: `Interface Font:` with a 280 px text field, hint `Installed font name, Enter to apply`, selector `settings_interface_font`. Enter and loss of focus save the cleaned text; a field without the focus shows the stored name.

- [ ] **Step 1: Write the failing tests**
  - Pure: `interface_font_family("Courier", &["Courier".into()]) == None`; `("segoe ui", &["Segoe UI".into()]) == Some("Segoe UI")`; `("Nope", …) == None`.
  - `enter_saves_the_typed_font_and_the_root_uses_it`: with the first name of `all_font_names()` (skip the root assertion when the list is empty).
  - `leaving_the_field_saves_too`.
  - `an_empty_name_goes_back_to_courier`, `quotes_and_backslashes_are_dropped`.
- [ ] **Step 2: Run them, see them fail**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests, see them pass; workspace tests and clippy**
- [ ] **Step 5: Ledger section, commit** — `feat(app): the interface font can be chosen and is used`

### Task 6: Local Terminal

**Files:**
- Modify: `crates/nexus-app/src/settings/controls.rs`, `crates/nexus-app/src/settings/page.rs`
- Test: the `tests` module of `page.rs`

**Interfaces:**
- Consumes: Task 2 (`local_shell_note`, `default_local_shell`).
- Produces (in `controls.rs`): `pub fn outlined_button(id, icon: Option<IconName>, label, on_click)` (Material `OutlinedButton.icon`: 32 px high, radius 6, 1 px border, `primary` text, 11 px label, 14 px icon), `pub fn text_button(id, label, on_click)` (Material `TextButton`: no border, `primary` text, 11 px).
- Section **Local Terminal**: `Local shell`; a monospace 12 px text field whose hint is the default shell (`settings_local_shell_field`); `Browse…` (`settings_local_shell_browse`, a file picker with the button text `Use This Shell`); `Use Default` (`settings_local_shell_reset`, only while the setting is not empty); the note line (in the error colour when the shell is missing); the line `Applies to local tabs opened after the change. %VARIABLES% are expanded.` Enter and loss of focus save the trimmed text.

- [ ] **Step 1: Write the failing tests**
  - `typing_a_shell_and_enter_saves_it_trimmed`, `leaving_the_shell_field_saves_too`.
  - `browse_fills_the_field_and_saves`: the prompt asks for files, not folders, with `Use This Shell`; `a_cancelled_browse_changes_nothing`.
  - `use_default_shows_only_for_a_set_shell_and_clears_it`.
  - `the_note_follows_the_setting`: default, a set shell, a missing path (flagged as missing).
- [ ] **Step 2: Run them, see them fail**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests, see them pass; workspace tests and clippy**
- [ ] **Step 5: Ledger section, commit** — `feat(app): the local shell on the Settings page`

### Task 7: Logs folder and sessions folder

**Files:**
- Modify: `crates/nexus-app/src/settings/controls.rs`, `crates/nexus-app/src/settings/page.rs`
- Test: the `tests` module of `page.rs`

**Interfaces:**
- Consumes: Task 2 (`Workspace::reopen_sessions`), Task 6 (buttons).
- Produces: `pub fn folder_row(...)` in `controls.rs` (`_buildFolderRow`: title 12 px, the folder in use below it in 11 px `muted()` with `  (default)` while the setting is empty, `Use Default` only when it is not, `Choose Folder…` with the folder-open icon).
- Section **Logs**: `Logs folder` (`settings_logs_folder_choose`, `settings_logs_folder_reset`), `Sessions folder` (`settings_sessions_folder_choose`, `settings_sessions_folder_reset`), then `Session logs (nexus/<date>/). Logs already written stay where they are.` The picker asks for one folder with the button text `Use This Folder`.
- A sessions folder change saves the setting and, only when that write succeeded, calls `reopen_sessions` (both off the UI thread).

- [ ] **Step 1: Write the failing tests**
  - `choosing_a_logs_folder_saves_it_and_use_default_clears_it`.
  - `choosing_a_sessions_folder_reopens_the_sessions_there`: the manager lists the other folder's session; the default folder's files are as before.
  - `use_default_goes_back_to_the_default_sessions_folder`.
  - **Review Focus 4** `a_sessions_folder_that_is_a_file_makes_the_list_read_only_and_writes_nothing`; `a_cancelled_folder_picker_changes_nothing`; `a_refused_save_does_not_reopen_the_sessions` (settings file that failed to load: toast, the manager lists what it listed).
- [ ] **Step 2: Run them, see them fail**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests, see them pass; workspace tests and clippy**
- [ ] **Step 5: Ledger section, commit** — `feat(app): logs and sessions folders on the Settings page`

### Task 8: Export and import of sessions

**Files:**
- Modify: `crates/nexus-app/src/settings/controls.rs`, `crates/nexus-app/src/settings/page.rs`, `crates/nexus-app/src/assets.rs`
- Create: `crates/nexus-app/assets/icons/file_upload_outlined.svg`, `crates/nexus-app/assets/icons/file_download_outlined.svg`
- Test: the `tests` module of `page.rs`

**Interfaces:**
- Consumes: Task 2 (`AppPaths::documents`), `SessionManager::export_to_file`, `SessionManager::import_from_file(path, true)`.
- Produces: `pub fn filled_button(id, icon, label, on_click)` in `controls.rs` (Material `ElevatedButton.icon`: `primary` fill, white text, radius 4), and `outlined_button` gains an accent variant (border in `primary`, radius 4).
- Section **Export / Import Sessions**: `Export Sessions to JSON` (`settings_export_sessions`; a save dialog starting in the Documents folder with the name `nexus_fx_sessions.json`; toast `Exported to <path>`), `Import Sessions from JSON` (`settings_import_sessions`; a file picker; toast `Imported sessions from <path>`). Both toasts are `ToastKind::Success` for 4 s; a failure shows the error's text as `ToastKind::Error`. The file work runs off the UI thread.

- [ ] **Step 1: Write the failing tests**
  - `export_writes_the_sessions_to_the_picked_file`: the dialog starts in Documents with the suggested name; the file parses back to the same sessions; the toast names the path.
  - `a_cancelled_export_writes_nothing_and_says_nothing`.
  - `import_adds_the_new_sessions_and_keeps_the_local_ones`.
  - **Review Focus 5** `importing_a_file_that_is_not_a_sessions_export_changes_nothing`, `importing_while_the_sessions_list_is_read_only_is_refused`, `a_cancelled_import_changes_nothing`.
  - `the_page_has_exactly_the_six_sections`: Theme & Font, Session Tabs, Local Terminal, Logs, Startup & Sessions, Export / Import Sessions, in that order.
- [ ] **Step 2: Run them, see them fail**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests, see them pass; workspace tests and clippy**
- [ ] **Step 5: Ledger section, commit** — `feat(app): export and import of sessions from the Settings page`

### Task 9: Documents, release build, smoke, final review

**Files:**
- Modify: `README.md`, `docs/superpowers/plans/2026-12-12-settings-screen-visual-ledger.md`, the two older specs (a pointer each to this work)

- [ ] **Step 1:** README: what the Settings page offers, and that Zoom, the shortcut list and the sections of unbuilt features are not there yet.
- [ ] **Step 2:** The visual ledger gets its closing section "For the owner: where to start".
- [ ] **Step 3:** `cargo test --workspace -j 2`, clippy, `cargo build --release -j 2`, then `target\release\nexus-app.exe --smoke` with `USERPROFILE`, `HOME` and `NEXUS_DOCUMENTS_DIR` on a fresh temp folder: exit 0 and `smoke ok`.
- [ ] **Step 4:** Commit — `docs: the Settings page; ledger, README and release check`
- [ ] **Step 5:** Whole-branch review, one fix wave, one scoped re-review.
