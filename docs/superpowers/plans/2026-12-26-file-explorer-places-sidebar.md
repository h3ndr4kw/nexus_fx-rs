# File Explorer Places Sidebar Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** With one pane on this computer, the File Explorer shows a sidebar with Home, Favorites, and the drives with how full they are.

**Architecture:** `nexus-core` answers what the places are and how full a drive is (blocking calls). `nexus-app/explorer/places.rs` keeps the answers, asks for them on threads of their own, and decides what is lit; `places_view.rs` draws. Pins and the width are two new settings.

**Tech Stack:** Rust 2024, gpui (`gpui-pre` 0.3.10), Win32 through raw `extern` as in `files/local.rs`, the `dirs` crate.

**Spec:** `docs/superpowers/specs/2026-12-26-nexus-fx-rs-sidebar-file-explorer-design.md`

## Global Constraints

- Shown only when the tab has one pane and that pane is on this computer.
- Width 200 to 350, default 230. The bar is `warning`, and `error` from 90% used.
- A setting Dart does not know is written only when it differs from its default.
- Texts of the UI are English; the font is the page's (`ExplorerPage::text`).
- Icons are Material Icons (Apache-2.0); nothing of Arke is copied.
- No call that can block (drive, known folder) on the UI thread.
- Text on every ground ≥ 4.5:1 and bars ≥ 3:1 in every theme.

## Review Focus

1. A network drive that does not answer: the page and the other drives go on, and it is asked once. (Task 3)
2. A pinned folder that is gone: its row stays, the click shows the pane's error, and another click tries again. (Task 4)
3. A path written another way (`c:/users/me/`) still lights its place, and `C:\Users2` does not light `C:\Users`. (Task 3)
4. The right pane active, then `Ctrl+D`: what is seen is what the keys act on. (Task 2)
5. `settings.yaml` by hand: pins that are not a list, are empty or come twice, and a width out of range. (Task 1)

---

### Task 1: What the places are, and the two settings

**Files:** Create `crates/nexus-core/src/files/places.rs`; modify `files/mod.rs`, `files/prefs.rs`, `settings/model.rs`, `settings/yaml.rs`.

**Interfaces (produces):**
- `enum UserFolder { Desktop, Downloads, Documents, Pictures, Music, Videos }`, `UserFolder::name() -> &'static str`
- `user_folders() -> Vec<(UserFolder, String)>`: those that exist, in that order (`dirs` crate)
- `cloud_folders(env: impl Fn(&str) -> Option<String>) -> Vec<String>`: `OneDriveConsumer`, `OneDriveCommercial`, `OneDrive`, existing, each once
- `struct DriveSpace { total: u64, free: u64 }`, `used(self) -> f32` in 0..=1
- `struct DriveInfo { label: String, space: Option<DriveSpace> }` (`Default`), `drive_info(LocalDrive) -> DriveInfo` (blocks; no dialog for an empty drive; a CD/DVD drive is not read)
- `drive_title(LocalDrive, &DriveInfo) -> String`
- `Settings::file_explorer_pins: Vec<String>`, `Settings::file_explorer_places_width: f64`; `PLACES_WIDTH_{MIN,MAX,DEFAULT}` in `files::prefs`

- [ ] Failing tests: `a_drive_is_as_full_as_what_is_not_free`, `a_drive_is_called_by_its_label_and_its_letter`, `a_cloud_folder_comes_once_and_only_when_it_is_there`, `the_drive_of_the_system_has_space` (windows), and in `yaml.rs` `the_places_of_the_explorer_are_written_only_when_changed`, `pins_and_a_width_that_make_no_sense_are_left_out`.
- [ ] Run `cargo test -p nexus-core --lib places` and `… settings`; they fail. Implement. They pass. Commit.

### Task 2: One pane is the active one

**Files:** Modify `explorer/view.rs` (`panes`), `explorer/sizes.rs` (`want_sizes`), `explorer/tests.rs`.

- [ ] Failing test `one_pane_is_the_active_one`: `ctrl-l ctrl-d`: `fe-pane-right` is drawn as wide as `fe-panes`, `fe-pane-left` is not; `tab` shows the left one.
- [ ] Implement: the single slot is `tab.active`; a pane is covered when `!tab.dual && side != tab.active`. Passes. Commit.

### Task 3: The page knows its places

**Files:** Create `explorer/places.rs`; modify `explorer/mod.rs`, `explorer/page.rs`.

**Interfaces (produces):**
- `trait PlacesSource: Send + Sync { fn drives(&self) -> Vec<LocalDrive>; fn drive_info(&self, LocalDrive) -> DriveInfo; fn folders(&self) -> Vec<(UserFolder, String)>; fn clouds(&self) -> Vec<String> }`, `struct SystemPlaces`
- `enum PlaceId { Home, Folder(UserFolder), Pin(usize), Cloud(usize), Drive(char) }`
- `struct Places` in `ExplorerPage::places`: `folders`, `clouds`, `drives`, `info: HashMap<char, DriveInfo>`, `asking: HashSet<char>`, `source`, `width: Option<f32>`, `drag`, `scroll`
- `lit(home, places, pins, path) -> Option<PlaceId>`: first exact match, else the drive that holds `path`
- `ExplorerPage::places_side() -> Option<Side>`, `want_places(cx)` (called in `render`), `open_place(path, window, cx)`, `pins() -> Vec<String>`, `set_pin(path, on, cx)`

Each question runs on a `std::thread` and answers through a `tokio::sync::oneshot`: a drive that hangs holds nobody else.

- [ ] Failing tests: units `the_place_that_is_open_is_lit_else_its_drive`; page tests `the_sidebar_needs_one_pane_on_this_computer`, `a_drive_that_does_not_answer_holds_nobody_up`. Implement. Pass. Commit.

### Task 4: The sidebar on screen

**Files:** Create `explorer/places_view.rs`, five icons; modify `assets.rs`, `explorer/look.rs`, `explorer/view.rs`, `explorer/page.rs` (menu of a row), `explorer/tests.rs`.

**Interfaces:** `Look::place_lit`, `Look::track`, `Look::bar(&AppPalette, used: f32) -> Rgba8`; `ExplorerPage::places_bar(&self, side, p, cx) -> AnyElement`. Selectors: `fe-places`, `fe-place-home`, `fe-place-desktop` …, `fe-place-pin-0`, `fe-place-cloud-0`, `fe-place-drive-C`, `fe-place-bar-C`, `fe-places-handle`.

- [ ] Failing tests: `the_places_are_readable_in_every_theme` (look.rs); page tests `a_place_opens_in_the_pane`, `the_bar_of_a_drive_is_as_long_as_it_is_full`, `a_folder_is_pinned_and_let_go`, `a_pinned_folder_that_is_gone_can_be_tried_again`, `the_sidebar_is_as_wide_as_it_was_dragged`. Implement. Pass. Commit.

### Task 5: Seen, documented, reviewed

- [ ] README (File Explorer table: `Sidebar`, `Panes`, `Menus`), `docs/superpowers/plans/2026-12-26-file-explorer-places-sidebar-visual-ledger.md`.
- [ ] Run the app, look at the page in a dark and a light theme, against the owner's picture.
- [ ] `cargo test --workspace`, `cargo clippy --workspace --all-targets`; one fresh reviewer over the branch; fix; push the branch; draft PR.
