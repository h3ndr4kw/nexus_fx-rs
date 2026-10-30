# NexusFX Rust (Phase 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build Phase 1 of `nexus_fx-rs` in Rust + GPUI: the frameless application shell, 12-palette theme system, mandatory `FuzzySearchableDropdown`, 100% Flutter-compatible `SessionManager` & `SettingsService`, Xshell-style `SessionsView` (tab & startup dialog), and `SessionPropertiesModal`.

**Architecture:** Pure Rust domain models (`src/models/`) and services (`src/services/`) handle session hierarchy, clipboard deep-cloning, Jump Host route resolution with cycle detection, and Flutter-compatible JSON/YAML persistence (`0x5A` XOR + Base64 obfuscation). Thin GPUI reactive entity stores (`Entity<SessionStore>`, `Entity<SettingsStore>`) wrap these services and drive modular GPUI views (`MainWorkspace`, `SessionsView`, `SessionPropertiesModal`, `SettingsView`, and `FuzzySearchableDropdown<T>`).

**Tech Stack:** Rust (`edition = "2024"`), `gpui` (`gpui-pre = "=0.3.10"`), `gpui-component = "0.8.1"`, `nucleo-matcher = "0.3"`, `serde`, `serde_json`, `serde_yaml`, `base64 = "0.22"`, `chrono = "0.4"`, `uuid = "1.10"`, `rfd = "0.15"`.

**Spec:** `docs/superpowers/specs/2026-10-30-nexus-fx-rs-phase1-design.md`

## Global Constraints

- Rust edition `"2024"`, `gpui = { package = "gpui-pre", version = "=0.3.10", default-features = false, features = ["font-kit", "windows-manifest"] }`, `gpui-component = "0.8.1"`.
- Every selection dropdown in the UI MUST use `FuzzySearchableDropdown<T>` (`src/ui/widgets/fuzzy_searchable_dropdown.rs`).
- `sessions.json` serialization MUST use `#[serde(rename_all = "camelCase")]` and obfuscate `password`, `private_key_passphrase`, and `custom_jump_password` with XOR key `0x5A` + standard Base64 (`Obfuscator`).
- Default seed session when `sessions.json` is missing: `id = "sess_local_default"`, `parent_id = None`, `name = "LOCAL"`, `protocol = SessionProtocol::Local`, `description = "Local system shell"`.

## Review Focus

- **Corrupted or plain-text password in imported `sessions.json`:** `Obfuscator::decode` must gracefully fall back to returning the original string when input is not valid Base64 or valid UTF-8 after XOR, rather than failing JSON deserialization.
- **Pasting a cut/copied folder into itself or one of its own descendants:** `SessionManager::paste` must reject moving a folder into `Some(folder.id)` or any descendant folder ID, returning an error instead of creating an orphaned cycle in the folder tree.
- **Multi-hop circular Jump Host chain (`A -> B -> C -> A`):** `SessionManager::resolve_ssh_route` must walk the entire `jump_session_id` chain and return `Err(CircularJumpHostError)` whenever any `jump_session_id` repeats in `visited_ids`.
- **Repeated session duplication in the same folder:** Pasting the same copied session multiple times into the same folder must increment the name (`"S1 - Copy"`, `"S1 (2)"`, `"S1 (3)"`) without colliding with existing sibling names.
- **Deleting a session used as a Jump Host by another session:** `SessionManager::delete_session` must reset any dependent session's `jump_host_mode` to `JumpHostMode::Direct` and `jump_session_id` to `None` so dependent sessions never hold dangling IDs.

---

### Task 1: Crate Setup, Theme Engine, and Data Models (`Obfuscator`, `SessionProfile`, `SessionFolder`)

**Files:**
- Modify: `Cargo.toml`
- Create: `src/lib.rs`
- Create: `src/theme/mod.rs`
- Create: `src/theme/app_theme.rs`
- Create: `src/models/mod.rs`
- Create: `src/models/ssh_tunnel_models.rs`
- Create: `src/models/session_models.rs`
- Create: `src/models/file_explorer_models.rs`

**Interfaces:**
- Consumes: External crates (`serde`, `serde_json`, `base64`, `chrono`, `uuid`)
- Produces:
  - `crate::theme::app_theme::{AppThemeType, AppPalette, NexusTerminalFontFamily}`
  - `crate::models::ssh_tunnel_models::TunnelMode`
  - `crate::models::session_models::{Obfuscator, SessionProtocol, AuthMethod, JumpHostMode, SessionFolder, SessionProfile, SessionsFilePayload}`
  - `crate::models::file_explorer_models::ExplorerNodeTarget`

- [ ] **Step 1: Write the failing unit tests for `Obfuscator`, JSON `camelCase` serialization, and `AppThemeType` palettes**

In `src/models/session_models.rs` and `src/theme/app_theme.rs`, add tests verifying:
```rust
#[test]
fn obfuscator_matches_flutter_xor_5a_base64_and_gracefully_handles_invalid_input() {
    let encoded = Obfuscator::encode("Secret123!");
    assert_eq!(encoded, "CT85KDs+a2hrfA==");
    assert_eq!(Obfuscator::decode(&encoded), "Secret123!");
    assert_eq!(Obfuscator::decode("not-valid-base64!!!"), "not-valid-base64!!!");
    assert_eq!(Obfuscator::encode(""), "");
}

#[test]
fn session_profile_serializes_with_camel_case_and_obfuscated_passwords() {
    let mut profile = SessionProfile::new_ssh("OAM_1", "10.0.0.1", 22, "admin");
    profile.password = "Secret123!".to_string();
    let json = serde_json::to_value(&profile).unwrap();
    assert_eq!(json["password"], "CT85KDs+a2hrfA==");
    assert_eq!(json["jumpHostMode"], "direct");
    let decoded: SessionProfile = serde_json::from_value(json).unwrap();
    assert_eq!(decoded.password, "Secret123!");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib models`
Expected: FAIL (modules and types not yet defined)

- [ ] **Step 3: Configure `Cargo.toml` and implement `src/theme/app_theme.rs` and `src/models/*`**

Add Phase 1 dependencies to `Cargo.toml`. Implement the 12 `AppThemeType` variants and RGB hex palettes from the spec (`antigravity` default `background = 0x1D1E25`, `surface_color = 0x252630`, `primary_color = 0x5AB9EA`, etc.). Implement `Obfuscator`, `SessionFolder`, `SessionProfile` (with custom serde serialize/deserialize helpers for obfuscated fields `password`, `private_key_passphrase`, and `custom_jump_password`), `TunnelMode`, and `ExplorerNodeTarget`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock src/lib.rs src/theme src/models
git commit -m "feat(models): add theme palettes, session models, and Flutter-compatible obfuscator"
```

---

### Task 2: Pure Domain Services (`SessionManager` & `SettingsService`)

**Files:**
- Create: `src/services/mod.rs`
- Create: `src/services/session_manager.rs`
- Create: `src/services/settings_service.rs`
- Modify: `src/lib.rs`

**Interfaces:**
- Consumes: `crate::models::session_models::*`, `crate::theme::app_theme::*`
- Produces:
  - `crate::services::session_manager::{SessionManager, ResolvedSshRoute, CircularJumpHostError, SessionManagerError}`
  - `crate::services::settings_service::{SettingsService, AppSettings}`

- [ ] **Step 1: Write the failing unit tests for `SessionManager` and `SettingsService`**

In `src/services/session_manager.rs` and `src/services/settings_service.rs`, write tests covering:
```rust
#[test]
fn resolve_ssh_route_detects_direct_and_multi_hop_cycles() {
    let mut mgr = SessionManager::new_in_memory();
    let mut s_a = SessionProfile::new_ssh("NodeA", "10.0.0.1", 22, "root");
    let mut s_b = SessionProfile::new_ssh("NodeB", "10.0.0.2", 22, "root");
    let mut s_c = SessionProfile::new_ssh("NodeC", "10.0.0.3", 22, "root");
    s_a.jump_host_mode = JumpHostMode::ExistingSession;
    s_a.jump_session_id = Some(s_b.id.clone());
    s_b.jump_host_mode = JumpHostMode::ExistingSession;
    s_b.jump_session_id = Some(s_c.id.clone());
    s_c.jump_host_mode = JumpHostMode::ExistingSession;
    s_c.jump_session_id = Some(s_a.id.clone());
    mgr.create_session(s_a.clone());
    mgr.create_session(s_b);
    mgr.create_session(s_c);

    assert!(matches!(mgr.resolve_ssh_route(&s_a), Err(CircularJumpHostError(_))));
}

#[test]
fn copy_paste_session_increments_duplicate_names_and_rejects_folder_self_paste() {
    let mut mgr = SessionManager::new_in_memory();
    let f_parent = mgr.create_folder("Parent", None, "");
    let f_child = mgr.create_folder("Child", Some(f_parent.id.clone()), "");
    mgr.cut_folder(&f_parent.id);
    assert!(mgr.paste(Some(f_child.id.clone())).is_err());

    let sess = mgr.create_session(SessionProfile::new_ssh("DOCKER", "10.1.1.1", 22, "ubuntu"));
    mgr.copy_session(&sess.id);
    mgr.paste(None).unwrap();
    mgr.paste(None).unwrap();
    let names: Vec<String> = mgr.get_child_sessions(None).into_iter().map(|s| s.name).collect();
    assert!(names.contains(&"DOCKER - Copy".to_string()));
    assert!(names.contains(&"DOCKER (2)".to_string()));
}

#[test]
fn deleting_jump_host_session_resets_dependent_sessions_to_direct() {
    let mut mgr = SessionManager::new_in_memory();
    let jump = mgr.create_session(SessionProfile::new_ssh("JUMP", "10.0.0.1", 22, "root"));
    let mut target = SessionProfile::new_ssh("TARGET", "192.168.1.10", 22, "admin");
    target.jump_host_mode = JumpHostMode::ExistingSession;
    target.jump_session_id = Some(jump.id.clone());
    let target = mgr.create_session(target);
    assert_eq!(mgr.find_dependent_sessions(&jump.id).len(), 1);
    mgr.delete_session(&jump.id);
    let updated = mgr.get_session(&target.id).unwrap();
    assert_eq!(updated.jump_host_mode, JumpHostMode::Direct);
    assert_eq!(updated.jump_session_id, None);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib services`
Expected: FAIL (services module not yet implemented)

- [ ] **Step 3: Implement `SessionManager` and `SettingsService`**

Implement `SessionManager` in `src/services/session_manager.rs` with:
- Default `LOCAL` session seeding (`id = "sess_local_default"`), JSON load/save/export/import.
- Folder & session CRUD, recursive folder delete, dependent Jump Host reset on delete.
- Clipboard (`cut_session`, `copy_session`, `cut_folder`, `copy_folder`, `paste`) with cycle guard on folder move, deep-clone on folder copy, and duplicate naming (`" - Copy"`, `" (2)"`, `" (3)"`).
- `resolve_ssh_route(&self, session: &SessionProfile) -> Result<ResolvedSshRoute, CircularJumpHostError>` and `validate_session(&self, session: &SessionProfile) -> Result<(), SessionManagerError>`.
Implement `SettingsService` in `src/services/settings_service.rs` reading/writing `config/settings.yaml`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib services`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/lib.rs src/services
git commit -m "feat(services): implement SessionManager and SettingsService with full unit tests"
```

---

### Task 3: Mandatory `FuzzySearchableDropdown<T>` Widget & GPUI Reactive Stores

**Files:**
- Create: `src/state/mod.rs`
- Create: `src/state/session_store.rs`
- Create: `src/state/settings_store.rs`
- Create: `src/ui/mod.rs`
- Create: `src/ui/widgets/mod.rs`
- Create: `src/ui/widgets/fuzzy_searchable_dropdown.rs`
- Create: `src/ui/widgets/window_caption_buttons.rs`
- Modify: `src/lib.rs`

**Interfaces:**
- Consumes: `SessionManager`, `SettingsService`, `nucleo_matcher`, `gpui`, `gpui_component`
- Produces:
  - `crate::state::session_store::SessionStore` (`Entity<SessionStore>`)
  - `crate::state::settings_store::SettingsStore` (`Entity<SettingsStore>`)
  - `crate::ui::widgets::fuzzy_searchable_dropdown::{FuzzySearchableDropdown, FuzzyMatchItem, fuzzy_filter_items}`
  - `crate::ui::widgets::window_caption_buttons::WindowCaptionButtons`

- [ ] **Step 1: Write the failing unit tests for `fuzzy_filter_items`**

In `src/ui/widgets/fuzzy_searchable_dropdown.rs`, add tests for the `nucleo-matcher` filtering and character highlight indices:
```rust
#[test]
fn fuzzy_filter_ranks_matches_and_captures_highlight_indices() {
    let items = vec!["Local Filesystem", "TSEL_PS / OAM_NODE_01", "TSEL_PS / FE_JAKARTA"];
    let results = fuzzy_filter_items(&items, "oam01", |s| s.to_string());
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].label, "TSEL_PS / OAM_NODE_01");
    assert!(!results[0].matched_indices.is_empty());
}

#[test]
fn fuzzy_filter_empty_query_returns_all_items_unmodified() {
    let items = vec!["Alpha", "Beta", "Gamma"];
    let results = fuzzy_filter_items(&items, "", |s| s.to_string());
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|r| r.matched_indices.is_empty()));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib fuzzy_searchable_dropdown`
Expected: FAIL

- [ ] **Step 3: Implement `SessionStore`, `SettingsStore`, `FuzzySearchableDropdown<T>`, and `WindowCaptionButtons`**

Implement `fuzzy_filter_items` using `nucleo_matcher::{Matcher, Config, Utf32Str}` and build the interactive GPUI `FuzzySearchableDropdown<T>` component (`Render` implementation with trigger button, search input box, highlighted character spans in `AppPalette::primary_color`, keyboard `Up`/`Down`/`Enter`/`Escape` navigation). Implement `WindowCaptionButtons` and the GPUI reactive wrappers `SessionStore` and `SettingsStore`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/lib.rs src/state src/ui/mod.rs src/ui/widgets
git commit -m "feat(ui): add FuzzySearchableDropdown with nucleo-matcher and GPUI reactive stores"
```

---

### Task 4: Xshell-Style `SessionsView` and `SessionPropertiesModal`

**Files:**
- Create: `src/ui/sessions_view.rs`
- Create: `src/ui/session_properties_modal.rs`
- Modify: `src/ui/mod.rs`

**Interfaces:**
- Consumes: `SessionStore`, `SettingsStore`, `FuzzySearchableDropdown<T>`, `SessionProfile`, `SessionFolder`
- Produces:
  - `crate::ui::sessions_view::{SessionsView, SessionsViewEvent}`
  - `crate::ui::session_properties_modal::{SessionPropertiesModal, SessionPropertiesEvent, PropertyCategory}`

- [ ] **Step 1: Write unit tests for `SessionsView` table row projection and `SessionPropertiesModal` form validation**

In `src/ui/sessions_view.rs` and `src/ui/session_properties_modal.rs`, add tests verifying:
```rust
#[test]
fn build_visible_rows_combines_folders_and_sessions_and_formats_route_column() {
    let mut mgr = SessionManager::new_in_memory();
    let jump = mgr.create_session(SessionProfile::new_ssh("JUMP_OAM", "10.0.0.1", 22, "root"));
    let mut target = SessionProfile::new_ssh("FE_01", "192.168.1.5", 22, "admin");
    target.jump_host_mode = JumpHostMode::ExistingSession;
    target.jump_session_id = Some(jump.id.clone());
    mgr.create_session(target);

    let rows = build_session_table_rows(&mgr, None, "");
    let fe_row = rows.iter().find(|r| r.name == "FE_01").unwrap();
    assert_eq!(fe_row.route_label, "Via: JUMP_OAM");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib ui::sessions`
Expected: FAIL

- [ ] **Step 3: Implement `SessionsView` and `SessionPropertiesModal`**

Implement `SessionsView` supporting both tab mode and startup modal dialog mode:
- Top action toolbar (`New Session`, `New Folder`, `Cut`, `Copy`, `Paste`, `Delete`, `Properties`, `Connect`, real-time search input).
- Folder breadcrumb bar (`All Sessions > ...` clickable segments + `Up Folder` + `Refresh`).
- Session/folder table (`Name`, `Host`, `User Name`, `Protocol`, `Port`, `Route / Jump Host`, `Description`, `Modified`), row selection, double-click folder navigation / session connect, and action buttons.
- Startup dialog footer (`[x] Show this dialog box at startup`, `Connect`, `Close`).
Implement `SessionPropertiesModal` with the Xshell left category tree (`Connection`, `Authentication`, `SSH -> Tunneling`, `Terminal -> Appearance`, `Logging`), `FuzzySearchableDropdown` for all dropdown fields (`Protocol`, `AuthMethod`, `JumpHostMode`, `Jump Host Session`, `TunnelMode`, `Color Scheme`, `Font Size`), `rfd` file picker for private key path, inline validation banner, and `OK` / `Connect` / `Cancel` actions.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/ui/mod.rs src/ui/sessions_view.rs src/ui/session_properties_modal.rs
git commit -m "feat(ui): implement Xshell-style SessionsView and SessionPropertiesModal"
```

---

### Task 5: `MainWorkspace`, `SettingsView`, `NexusWorkspaceView`, `FileExplorerPlaceholderView`, and Binary Entrypoint

**Files:**
- Create: `src/ui/main_workspace.rs`
- Create: `src/ui/settings_view.rs`
- Create: `src/ui/nexus_workspace_view.rs`
- Create: `src/ui/file_explorer_placeholder_view.rs`
- Modify: `src/ui/mod.rs`
- Modify: `src/main.rs`

**Interfaces:**
- Consumes: `SessionStore`, `SettingsStore`, `SessionsView`, `SessionPropertiesModal`, `FuzzySearchableDropdown`, `WindowCaptionButtons`
- Produces:
  - `crate::ui::main_workspace::{MainWorkspace, AppTab}`
  - `crate::ui::settings_view::SettingsView`
  - `crate::ui::nexus_workspace_view::NexusWorkspaceView`
  - `crate::ui::file_explorer_placeholder_view::FileExplorerPlaceholderView`
  - Binary entrypoint `src/main.rs`

- [ ] **Step 1: Write unit tests for workspace tab routing and active session connection list management**

In `src/ui/nexus_workspace_view.rs`, add tests verifying:
```rust
#[test]
fn connecting_session_to_left_or_right_pane_resolves_route_and_activates_split() {
    let mut mgr = SessionManager::new_in_memory();
    let sess = mgr.create_session(SessionProfile::new_ssh("CORE_1", "10.10.1.1", 22, "admin"));
    let mut state = NexusPaneState::default();
    state.open_session(&mgr, &sess, false).unwrap();
    assert_eq!(state.left_tabs.len(), 1);
    assert!(!state.is_split_view);

    state.open_session(&mgr, &sess, true).unwrap();
    assert_eq!(state.right_tabs.len(), 1);
    assert!(state.is_split_view);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib nexus_workspace_view`
Expected: FAIL

- [ ] **Step 3: Implement `MainWorkspace`, `SettingsView`, `NexusWorkspaceView`, `FileExplorerPlaceholderView`, and `src/main.rs`**

Implement:
- `SettingsView` with `FuzzySearchableDropdown<AppThemeType>` (live-switching the active palette across the app), `FuzzySearchableDropdown<NexusTerminalFontFamily>`, startup dialog checkbox, and `Export Sessions to JSON` / `Import Sessions from JSON` buttons wired to `rfd`.
- `FileExplorerPlaceholderView` with top target selector bar using two `FuzzySearchableDropdown<ExplorerNodeTarget>` instances (`Left Target` and `Right Target`) populated from `Local Filesystem` + all saved `SSH` sessions.
- `NexusWorkspaceView` displaying opened left/right session tabs, split-view toggle, session route inspector (showing resolved host, port, auth method, and Jump Host chain), and a toolbar button to open the Sessions Modal Dialog.
- `MainWorkspace` combining the custom 38px frameless title bar, collapsible 170px left sidebar (`Sessions`, `Nexus`, `File Explorer`, `Settings`), active tab view, and modal overlay host (automatically showing the Startup Sessions Dialog if `show_session_dialog_at_startup` is enabled).
- `src/main.rs` initializing GPUI (`Application::new()`), `gpui_component::init(cx)`, loading `SettingsStore` and `SessionStore`, and opening the 1280x780 window.

- [ ] **Step 4: Run all tests and build the binary**

Run: `cargo test && cargo build`
Expected: PASS with 0 errors

- [ ] **Step 5: Commit**

```bash
git add src/ui src/main.rs
git commit -m "feat(app): wire MainWorkspace, SettingsView, Nexus/FileExplorer shells, and GPUI entrypoint"
```
