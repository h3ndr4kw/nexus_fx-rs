# NexusFX Rust (`nexus_fx-rs`) — Phase 1 Design Specification

**Date:** 2026-10-30
**Target Project Directory:** `c:\Dev\projects\nexus_fx-rs`
**Reference Flutter Project:** `c:\Dev\projects\nexus_fx`
**UI Stack:** Rust (`edition = "2024"`) + `gpui` (`gpui-pre = "=0.3.10"`) + `gpui-component = "0.8.1"`

---

## 1. Overview & Phased Roadmap

**NexusFX (`nexus_fx-rs`)** is the native Rust + GPUI desktop port of the Flutter `nexus_fx` application — a general-purpose **SSH & Local Terminal Workspace, SFTP File Explorer, and Interactive Notebook** with an **Xshell-style Session Manager**.

To keep each milestone well-scoped, testable, and verifiable, the full port is divided into four sequential sub-projects (phases):

1. **Phase 1 (This Spec) — Core Foundation, App Shell, Theme Engine, `FuzzySearchableDropdown`, & Xshell Session Manager:**
   - Custom frameless desktop window (`WindowCaptionButtons`), collapsible left sidebar (`Sessions`, `Nexus`, `File Explorer`, `Settings`), and 12 built-in color palettes (`AppTheme`).
   - Mandatory reusable `FuzzySearchableDropdown<T>` widget powered by `nucleo-matcher` with highlighted character matches and full keyboard navigation.
   - 100% JSON/YAML data compatibility with `nexus_fx` (Flutter), including XOR `0x5A` + Base64 credential obfuscation in `sessions.json`.
   - Full Xshell-style Session Manager (`SessionsView` in both Main Tab and Startup Modal Dialog modes) + `SessionPropertiesModal` + `SettingsView`.
   - Active workspace routing into `Nexus` and `File Explorer` workspace views (showing connected session tabs and resolved SSH/Jump Host routes, ready for Phase 2 and Phase 4 engines).
2. **Phase 2 — Terminal Engine & Nexus Workspace (`Nexus` Tab):**
   - `alacritty_terminal` VT100/ANSI state machine + custom GPUI terminal grid renderer, `portable-pty` local shell (Windows ConPTY / Unix PTY), and `russh` SSH + Jump Host multiplexed/dedicated channels, Split View, and Broadcast Bar.
3. **Phase 3 — Nexus Interactive Notebook (Right Sidebar):**
   - Runbook/Playbook parser, file tree sidebar, `ScriptCellWidget`, and multi-target execution with progress dialog.
4. **Phase 4 — Dual-Pane File Explorer (Local & SFTP):**
   - Dual-pane local & `russh-sftp` file browser (including SFTP over Jump Host), per-column filtering, file transfer dialogs, archive tools, and built-in file editor/viewer.

---

## 2. Crate Dependencies & Module Architecture

### 2.1 `Cargo.toml` Dependencies (Phase 1)
- `gpui = { package = "gpui-pre", version = "=0.3.10", default-features = false, features = ["font-kit", "windows-manifest"] }`
- `gpui-component = "0.8.1"`
- `gpui-kit-assets = "0.8.1"`
- `nucleo-matcher = "0.3"` — High-performance fuzzy matching with match indices for `FuzzySearchableDropdown`.
- `serde = { version = "1.0", features = ["derive"] }`
- `serde_json = "1.0"`
- `serde_yaml = "0.9"`
- `base64 = "0.22"` — For `_Obfuscator` compatibility with Flutter `nexus_fx`.
- `chrono = { version = "0.4", features = ["serde"] }`
- `uuid = { version = "1.10", features = ["v4", "serde"] }`
- `dirs = "6.0"`
- `rfd = "0.15"` — Native OS file open/save dialogs for JSON export/import and private key selection.
- `anyhow = "1.0"`
- `thiserror = "2.0"`

### 2.2 Directory & Module Layout
```text
c:\Dev\projects\nexus_fx-rs\
├── Cargo.toml
├── config/
│   └── settings.yaml                # Persistent application & terminal settings
└── src/
    ├── main.rs                      # GPUI Application bootstrap, window setup (1280x780), global stores
    ├── lib.rs                       # Library root exporting domain & UI modules for unit testing
    ├── theme/
    │   └── app_theme.rs             # AppThemeType (12 palettes), AppPalette, NexusTerminalFontFamily
    ├── models/
    │   ├── mod.rs
    │   ├── session_models.rs        # SessionFolder, SessionProfile, SessionProtocol, AuthMethod, JumpHostMode, Obfuscator
    │   ├── ssh_tunnel_models.rs     # TunnelMode (Multiplexed, Dedicated)
    │   └── file_explorer_models.rs  # ExplorerNodeTarget (Local vs SSH Session with resolved Jump Route)
    ├── services/
    │   ├── mod.rs
    │   ├── session_manager.rs       # Pure Rust SessionManager: CRUD, Cut/Copy/Paste, deep-clone, Jump Host resolver + cycle detection
    │   └── settings_service.rs      # SettingsService: YAML/JSON persistence, theme & startup preferences
    ├── state/
    │   ├── mod.rs
    │   ├── session_store.rs         # GPUI Entity<SessionStore> wrapping SessionManager + EventEmitter
    │   └── settings_store.rs        # GPUI Entity<SettingsStore> wrapping SettingsService + theme sync
    └── ui/
        ├── mod.rs
        ├── main_workspace.rs        # TitleBar + WindowCaptionButtons, Collapsible Sidebar, Active Tab Router, Modal Host
        ├── sessions_view.rs         # SessionsView (Main Tab mode & Startup Modal Dialog mode)
        ├── session_properties_modal.rs # Xshell-style "Properties of Session" modal dialog
        ├── nexus_workspace_view.rs  # Nexus tab shell managing active left/right connected session tabs & route inspection
        ├── file_explorer_placeholder_view.rs # Dual-pane target selector bar (Left/Right FuzzySearchableDropdown) + pane shell
        ├── settings_view.rs         # Settings screen (App Color Theme, Terminal Font, Startup Dialog toggle, Export/Import JSON)
        └── widgets/
            ├── mod.rs
            ├── fuzzy_searchable_dropdown.rs # Mandatory FuzzySearchableDropdown<T> component
            └── window_caption_buttons.rs    # Minimize, Maximize/Restore, Close buttons for frameless window
```

---

## 3. Data Models & 100% Flutter Compatibility (`src/models/`)

### 3.1 Password Obfuscation (`Obfuscator`)
To guarantee that `sessions.json` files exported or saved by Flutter `nexus_fx` work seamlessly in `nexus_fx-rs` (and vice versa):
- **Key:** `0x5A` (`u8`)
- **`encode(raw: &str) -> String`:**
  - Returns `""` if `raw.is_empty()`.
  - Maps each UTF-8 byte `b` to `b ^ 0x5A`, then encodes the byte vector with standard Base64 (`base64::engine::general_purpose::STANDARD`).
- **`decode(encoded: &str) -> String`:**
  - Returns `""` if `encoded.is_empty()`.
  - Decodes Base64 bytes, maps each byte `b` to `b ^ 0x5A`, and converts back to UTF-8 `String`. If Base64 or UTF-8 decoding fails, returns `encoded` unchanged as a fallback.

### 3.2 `SessionFolder` & `SessionProfile` JSON Schema
Both structs serialize and deserialize using `camelCase` keys matching `nexus_fx`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionProtocol {
    Ssh,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthMethod {
    Password,
    PrivateKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JumpHostMode {
    Direct,
    ExistingSession,
    CustomJumpHost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TunnelMode {
    Multiplexed,
    Dedicated,
}
```

- **`SessionFolder` fields:** `id: String`, `parent_id: Option<String>`, `name: String`, `description: String`, `modified_at: DateTime<Utc>`.
- **`SessionProfile` fields:**
  - Core: `id: String`, `parent_id: Option<String>`, `name: String`, `protocol: SessionProtocol`
  - Connection: `host: String`, `port: u16` (default `22`), `fallback_host: Option<String>`, `description: String`, `auto_reconnect: bool`, `reconnect_interval_sec: u32` (default `10`), `reconnect_limit_min: u32` (default `30`)
  - Authentication: `username: String`, `auth_method: AuthMethod`, `password: String` (serialized via `Obfuscator::encode` / deserialized via `Obfuscator::decode`), `private_key_path: Option<String>`, `private_key_passphrase: Option<String>` (obfuscated in JSON), `login_script: String`
  - SSH Tunneling: `jump_host_mode: JumpHostMode`, `jump_session_id: Option<String>`, `custom_jump_host: Option<String>`, `custom_jump_port: u16` (default `22`), `custom_jump_fallback_host: Option<String>`, `custom_jump_username: Option<String>`, `custom_jump_password: Option<String>` (obfuscated in JSON), `tunnel_mode: TunnelMode`
  - Terminal & Appearance: `custom_theme_name: Option<String>`, `custom_font_size: Option<f32>`, `scrollback_lines: u32` (default `5000`)
  - Logging: `enable_session_logging: bool`, `modified_at: DateTime<Utc>`

When `sessions.json` does not exist on first launch, `SessionManager` seeds a default `LOCAL` session (`id: "sess_local_default"`, `name: "LOCAL"`, `protocol: SessionProtocol::Local`, `description: "Local system shell"`).

---

## 4. Domain Services (`src/services/`)

### 4.1 `SessionManager` (`src/services/session_manager.rs`)
1. **Hierarchy & Breadcrumbs:**
   - `get_child_folders(parent_id: Option<&str>) -> Vec<SessionFolder>` (sorted case-insensitively by `name`).
   - `get_child_sessions(parent_id: Option<&str>) -> Vec<SessionProfile>` (sorted case-insensitively by `name`).
   - `get_breadcrumb_path(folder_id: Option<&str>) -> Vec<SessionFolder>` with cycle protection (`HashSet<String>`).
   - `get_full_path_label(session: &SessionProfile) -> String` (e.g., `"TSEL_PS / Core / OAM_NODE_1"`).
2. **CRUD & Dependency Protection:**
   - Creating, updating, and deleting folders and sessions.
   - Recursive folder deletion removes all nested child folders and sessions.
   - Deleting a session that is referenced by other sessions via `jump_session_id` resets those dependent sessions to `JumpHostMode::Direct` (`jump_session_id = None`).
   - `find_dependent_sessions(session_id: &str) -> Vec<SessionProfile>` allows the UI to warn the user before deleting a Jump Host session.
3. **Clipboard Operations (`Cut`, `Copy`, `Paste / Duplicate`):**
   - Cutting and pasting moves the session or folder to `target_folder_id` (preventing moving a folder into itself or its own descendants).
   - Copying and pasting a session creates a clone with a new UUID; if pasted into a folder that already has a session with the same name, appends `" - Copy"` or `" (2)"`, `" (3)"`, etc.
   - Copying and pasting a folder deep-clones the folder and all nested subfolders and sessions with newly generated UUIDs.
4. **Jump Host Route Resolution & Circular Reference Detection:**
   - `resolve_ssh_route(session: &SessionProfile) -> Result<ResolvedSshRoute, CircularJumpHostError>`:
     - `JumpHostMode::Direct` $\rightarrow$ returns route with no jump host.
     - `JumpHostMode::CustomJumpHost` $\rightarrow$ populates jump host parameters from `custom_jump_*` fields.
     - `JumpHostMode::ExistingSession` $\rightarrow$ walks `jump_session_id` chain while tracking `visited_ids: HashSet<String>`. If a cycle is detected (`visited_ids.contains(next_id)`), returns `Err(CircularJumpHostError)`.
5. **Search & Filtering:**
   - `search(query: &str, current_folder_id: Option<&str>)`: When `query` is empty, returns children of `current_folder_id`. When `query` is non-empty, performs fuzzy/substring filtering across all folders (`name`, `description`) and sessions (`name`, `host`, `username`, `description`).

---

## 5. UI Components & Views (`src/ui/`)

### 5.1 Mandatory `FuzzySearchableDropdown<T>` (`src/ui/widgets/fuzzy_searchable_dropdown.rs`)
Every selection dropdown in the application uses `FuzzySearchableDropdown<T>`:
- **Props / Configuration:**
  - `items: Vec<T>`
  - `selected_item: Option<T>`
  - `item_label: Arc<dyn Fn(&T) -> String>`
  - `placeholder: SharedString`
  - `on_select: Arc<dyn Fn(&T, &mut Window, &mut App)>`
- **Behavior:**
  - Clicking the trigger button opens an overlay panel containing a search text input and a scrollable list of matching options.
  - Typing in the search input runs `nucleo_matcher::Matcher` against each item's label, sorting or filtering matches and capturing the matched character indices.
  - Each option row renders its label with matched characters highlighted in `AppPalette::primary_color` and bold font weight.
  - Keyboard shortcuts: `Down` / `Up` arrows move the active highlight index, `Enter` selects the highlighted option and closes the dropdown, `Escape` closes the dropdown and restores focus.

### 5.2 `MainWorkspace` (`src/ui/main_workspace.rs`)
- **Top Custom Title Bar (38px height):**
  - Sidebar collapse/expand toggle button, bolt icon + `"NexusFX"` title, draggable window region, and `WindowCaptionButtons` (Minimize, Maximize/Restore, Close).
- **Left Sidebar (170px width when expanded):**
  - Navigation items: `Sessions`, `Nexus`, `File Explorer`, and `Settings` at the bottom.
- **Startup Modal Check:**
  - On initialization, if `settings_store.read(cx).show_session_dialog_at_startup()` is `true`, opens the Startup `SessionsView` modal overlay.
- **Modal Overlay Host:**
  - Renders active modal dialogs (`Startup Sessions Dialog`, `SessionPropertiesModal`, `New Folder Dialog`, `Delete Confirmation Dialog`) above the workspace with backdrop dimming.

### 5.3 `SessionsView` (`src/ui/sessions_view.rs`)
Supports both `is_dialog_mode = false` (Main Tab) and `is_dialog_mode = true` (Startup Modal Dialog):
- **Action Toolbar:**
  - `+ New Session`, `+ New Folder`, `Cut`, `Copy`, `Paste`, `Delete`, `Properties`, `Connect`, and a real-time Search Input box.
- **Breadcrumb Bar:**
  - Clickable path segments (`All Sessions > Folder A > Subfolder B`), `Up Folder` button, and `Refresh` button.
- **Sessions & Folders Table:**
  - Columns: `Name`, `Host`, `User Name`, `Protocol`, `Port`, `Route / Jump Host`, `Description`, `Modified`.
  - Single-click selects a row; double-clicking a folder enters it; double-clicking a session connects it and switches to the `Nexus` tab.
  - Row action buttons / context menu: `Connect`, `Connect Split (Right)`, `Open SFTP`, `Duplicate`, `Cut`, `Copy`, `Properties`, `Delete`.
- **Dialog Footer (when `is_dialog_mode == true`):**
  - Checkbox `[x] Show this dialog box at startup` + `Connect` and `Close` buttons.

### 5.4 `SessionPropertiesModal` (`src/ui/session_properties_modal.rs`)
Modeled after Xshell's "Properties of Session":
- **Left Category Tree (180px width):**
  - `Connection`
    - `Authentication`
    - `SSH`
      - `Tunneling`
  - `Terminal`
    - `Appearance`
  - `Logging`
- **Center Configuration Form:**
  - **Connection:** `Name`, `Protocol` (`FuzzySearchableDropdown`: `SSH`, `LOCAL`), `Host`, `Port` (`22`), `Fallback Host`, `Description`, `Auto Reconnect` checkbox, `Interval (sec)`, `Limit (min)`.
  - **Authentication:** `User Name`, `Authentication Method` (`FuzzySearchableDropdown`: `Password`, `Public Key / PEM File`), `Password` (with show/hide toggle), `Private Key File` (with `Browse...` button via `rfd`), `Passphrase`, `Login Script`.
  - **SSH -> Tunneling:** `Connection Mode` (`FuzzySearchableDropdown`: `Direct Connection`, `Via Existing SSH Session`, `Via Custom Jump Host`), conditional `Jump Host Session` (`FuzzySearchableDropdown`) or Custom Jump Host fields, and `Tunnel Multiplexing Mode` (`FuzzySearchableDropdown`: `Multiplexed`, `Dedicated`).
  - **Terminal -> Appearance:** `Color Scheme` (`FuzzySearchableDropdown`), `Font Size` (`FuzzySearchableDropdown`), `Scrollback Buffer Lines`.
  - **Logging:** `[ ] Enable automatic session logging on connect`.
- **Bottom / Right Action Buttons:**
  - Validation banner for any errors (empty host for SSH, invalid port, or circular jump host reference).
  - `OK` (Save & Close), `Connect` (Save, Close & Open in Nexus), `Cancel`.

---

## 6. Testing & Verification Strategy

1. **Automated Unit Tests (`cargo test`):**
   - `models::session_models::tests`: Verify `Obfuscator::encode` and `Obfuscator::decode` round-trip and exact compatibility with Flutter `nexus_fx` test vectors; verify JSON serialization/deserialization of `SessionFolder` and `SessionProfile`.
   - `services::session_manager::tests`:
     - Folder and session CRUD, sorting, and breadcrumb path generation.
     - Cut/Copy/Paste for both sessions (including duplicate naming `" - Copy"` and `" (2)"`) and folders (deep-cloning nested hierarchies).
     - `resolve_ssh_route` for `Direct`, `CustomJumpHost`, and `ExistingSession`, plus cycle detection (`CircularJumpHostError`) for self-references and multi-hop loops (`A -> B -> A`).
     - Deleting a Jump Host session resets dependent sessions to `Direct`.
   - `ui::widgets::fuzzy_searchable_dropdown::tests`:
     - Verify `nucleo-matcher` fuzzy filtering, score ordering, and character match indices for UI highlighting.
2. **Build & Runtime Verification:**
   - `cargo check` and `cargo test` pass with zero errors.
   - Launching `cargo run` opens the frameless `NexusFX` GPUI desktop window with the `Dark Mode Antigravity` theme, Startup Sessions Dialog, working `FuzzySearchableDropdown` components across Settings, File Explorer target bar, and Session Properties, and full session CRUD persisted to `sessions.json`.
