# Stage 1A: nexus-core Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn `nexus_fx-rs` into a two-crate workspace whose UI-free crate, `nexus-core`, can load Dart-format data, connect SSH and local shell sessions, and drive a ghostty-vt terminal, proven by a headless example and a bare terminal window.

**Architecture:** `crates/nexus-core` has no gpui dependency and owns data, terminal, connection and the headless `Workspace` API. `crates/nexus-app` is the gpui binary; in this plan it is only a release-build proof and a bare terminal window. Each terminal runs on its own thread because ghostty-vt handles are `!Send`.

**Tech Stack:** Rust 1.99 (edition 2024), ghostty-vt 0.9.0, russh 0.65, portable-pty 0.9, tokio, serde, gpui-pre 0.3.10.

**Spec:** `docs/superpowers/specs/2026-11-28-nexus-fx-rs-parity-architecture-and-stage1-design.md` (written in Indonesian). Read it before starting any task.

**Scope:** This plan covers the core half of Stage 1 (spec sections 5.1 to 5.4, 5.6, 6, 7.4 and the terminal engine of 7.3). The UI half (spec 7.1, 7.2, the rest of 7.3) is Plan 1B, written after this plan is executed so it can build on the real core interfaces.

## Global Constraints

- Target `x86_64-pc-windows-msvc` only. Windows 10/11 x64.
- `gpui-pre = "=0.3.10"`. `ghostty-vt = "0.9.0"`. `russh = "0.65"` with `default-features = false, features = ["flate2", "ring", "rsa"]`.
- `nexus-core` must not depend on gpui or any UI crate.
- No ghostty-vt type appears in any public item outside `nexus_core::terminal::ghostty`.
- The reference is the Dart app at `C:\Dev\projects\nexus_fx`, commit `313ba7f`. Where a number, string or rule in this plan disagrees with that source, the Dart source is right: fix the plan's value in your test and say so in the commit message.
- App data root is `%USERPROFILE%\.nexus_fx-rs`. The Dart folder `%USERPROFILE%\.nexus_fx` is only ever read.
- Never write a data file while loading it. Every write goes to a temp file in the same folder, then a rename. A file that failed to parse is never overwritten.
- Tests never touch the real `%USERPROFILE%` or Documents folders: every path comes from `AppPaths::with_roots` on a temp directory.
- Old Rust code removed by this plan stays readable at commit `a1af8ca` (`git show a1af8ca:<path>`).

## Review Focus

Inputs the spec implies and a user will hit; each has a test in the task named.

1. A truncated or hand-edited `sessions.json`: the app reports the error and the file on disk stays byte-identical (Task 6).
2. A corrupt `enc:v1:` credential: that field loads as empty, the rest of the session loads, and the ciphertext is never returned as the password (Task 5).
3. Output split mid-character or mid-escape-sequence across network reads: the screen shows the same text as an unsplit write (Task 8).
4. A remote that floods output (`cat` of a huge file): pending bytes stay bounded and a key press is still delivered (Task 9).
5. A window minimised or dragged to nothing, giving a zero-sized terminal: sizes clamp to 1x1 and nothing panics (Tasks 8 and 10).

---

### Task 1: Workspace skeleton and release-build proof

**Files:**
- Create: `.cargo/config.toml`, `crates/nexus-core/Cargo.toml`, `crates/nexus-core/src/lib.rs`, `crates/nexus-core/src/terminal/mod.rs`, `crates/nexus-app/Cargo.toml`, `crates/nexus-app/src/main.rs`
- Modify: `Cargo.toml` (becomes the workspace root), `Cargo.lock` (regenerated)
- Move: `src/models/playbook_models.rs` → `crates/nexus-core/src/runbook/models.rs`; `src/services/playbook_parser.rs` → `crates/nexus-core/src/runbook/parser.rs`; `src/models/file_explorer_models.rs` → `crates/nexus-core/src/files/models.rs`; `src/services/file_explorer_service.rs` → `crates/nexus-core/src/files/service.rs`
- Delete: everything else under `src/`, and `config/settings.yaml`

**Interfaces:**
- Consumes: nothing.
- Produces: `nexus_core::terminal::probe() -> Result<String, String>` (temporary; removed in Task 8). Package names `nexus-core` and `nexus-app`; binary `nexus-app.exe`.

- [ ] **Step 1: Write `.cargo/config.toml`**

```toml
[env]
GHOSTTY_VT_PREBUILT_MSVC = "1"

[target.x86_64-pc-windows-msvc]
linker = "rust-lld"
```

- [ ] **Step 2: Make the root `Cargo.toml` a workspace** with `members = ["crates/nexus-core", "crates/nexus-app"]`, `resolver = "3"`, and a `[workspace.dependencies]` table holding every version used by more than one crate.

- [ ] **Step 3: Create `nexus-core`** with dependencies: `anyhow`, `thiserror`, `serde` (derive), `serde_json`, `serde_yaml`, `chrono`, `base64`, `regex`, `dirs`, `ghostty-vt = { version = "0.9.0", default-features = false }`, plus the crates the moved files need (`roxmltree`, `zip`, `flate2`, `tar`, `crc32fast`). Dev-dependency: `tempfile`. Use `git mv` for the four moved files. In `lib.rs` declare `pub mod runbook;` and `pub mod terminal;`, and leave `// pub mod files; (enabled in Task 5)` because `files/models.rs` imports the session model that Task 5 creates. Fix the `use crate::…` paths inside the two runbook files.

- [ ] **Step 4: Write the probe test** in `crates/nexus-core/src/terminal/mod.rs`

```rust
#[test]
fn probe_round_trips_text_through_ghostty() {
    assert_eq!(probe().unwrap().trim_end(), "ghostty-vt ok");
}
```

- [ ] **Step 5: Implement `pub fn probe() -> Result<String, String>`**: create an 80x24 ghostty-vt terminal, write `b"ghostty-vt ok"`, return the plain-text formatting of the screen.

- [ ] **Step 6: Write `nexus-app/src/main.rs`**: depends on `nexus-core`, `gpui` (package `gpui-pre`, `=0.3.10`, `default-features = false`, features `["windows-manifest"]`) and `gpui_platform` (package `gpui-pre-platform`, `=0.3.10`, `default-features = false`). It opens a 1280x780 window titled `NexusFX` showing the probe text. With the `--smoke` argument it prints `probe: <text>` and `window opened: true`, then quits with exit code 0.

- [ ] **Step 7: Verify**

Run: `cargo test --workspace`
Expected: the probe test and the moved runbook tests pass.

Run: `cargo build --release -p nexus-app` then `target\release\nexus-app.exe --smoke`
Expected: prints `probe: ghostty-vt ok` and `window opened: true`; exit code 0.

- [ ] **Step 8: Commit**

```bash
git add -A
git commit -m "refactor: split into nexus-core and nexus-app, prove the release build"
```

---

### Task 2: App paths, first-run import, atomic writes

**Files:**
- Create: `crates/nexus-core/src/paths.rs`, `crates/nexus-core/src/fsio.rs`
- Modify: `crates/nexus-core/src/lib.rs`
- Reference: Dart `lib/services/app_paths.dart`, `test/services/app_paths_test.dart`

**Interfaces:**
- Consumes: nothing.
- Produces:

```rust
// fsio.rs
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()>;

// paths.rs
#[derive(Clone, Debug)]
pub struct AppPaths { /* private */ }
pub enum FirstRunImport { AlreadyInitialised, CopiedFromDart(Vec<PathBuf>), NothingToCopy }
impl AppPaths {
    pub fn from_env() -> AppPaths;                                  // %USERPROFILE% (else %HOME%, else the current dir); Documents from dirs::document_dir()
    pub fn with_roots(home: &Path, documents: &Path) -> AppPaths;   // for tests
    pub fn data_root(&self) -> PathBuf;          // <home>\.nexus_fx-rs
    pub fn dart_data_root(&self) -> PathBuf;     // <home>\.nexus_fx
    pub fn settings_file(&self) -> PathBuf;      // <data_root>\config\settings.yaml
    pub fn sessions_file(&self) -> PathBuf;      // <data_root>\sessions.json
    pub fn known_hosts_file(&self) -> PathBuf;   // <data_root>\known_hosts.json
    pub fn snippets_file(&self) -> PathBuf;      // <data_root>\snippets.json
    pub fn default_logs_dir(&self) -> PathBuf;   // <documents>\NexusFX\logs
    pub fn default_runbook_dir(&self) -> PathBuf;// <documents>\NexusFX\nxnb
    pub fn app_log_file(&self) -> PathBuf;       // <default_logs_dir>\app-rs.log
    pub fn import_from_dart_if_first_run(&self) -> std::io::Result<FirstRunImport>;
}
```

- [ ] **Step 1: Write the failing tests** in `paths.rs` and `fsio.rs`

```rust
#[test]
fn paths_follow_the_spec_layout() {
    let p = AppPaths::with_roots(Path::new(r"C:\Users\u"), Path::new(r"D:\Docs"));
    assert_eq!(p.data_root(), PathBuf::from(r"C:\Users\u\.nexus_fx-rs"));
    assert_eq!(p.dart_data_root(), PathBuf::from(r"C:\Users\u\.nexus_fx"));
    assert_eq!(p.settings_file(), PathBuf::from(r"C:\Users\u\.nexus_fx-rs\config\settings.yaml"));
    assert_eq!(p.sessions_file(), PathBuf::from(r"C:\Users\u\.nexus_fx-rs\sessions.json"));
    assert_eq!(p.default_logs_dir(), PathBuf::from(r"D:\Docs\NexusFX\logs"));
    assert_eq!(p.default_runbook_dir(), PathBuf::from(r"D:\Docs\NexusFX\nxnb"));
    assert_eq!(p.app_log_file(), PathBuf::from(r"D:\Docs\NexusFX\logs\app-rs.log"));
}

#[test]
fn first_run_copies_the_four_dart_files_and_leaves_dart_untouched() {
    // temp home with .nexus_fx\{sessions.json,known_hosts.json,snippets.json,config\settings.yaml}
    // assert: CopiedFromDart lists four paths; each copy is byte-equal to its source;
    // every Dart file still has its original bytes.
}

#[test]
fn second_run_does_not_copy_again() {
    // after a first import, change the Dart sessions.json, call again:
    // result is AlreadyInitialised and the copy still holds the old bytes.
}

#[test]
fn first_run_without_a_dart_folder_creates_the_root_only() {
    // result is NothingToCopy and data_root() exists.
}

#[test]
fn write_atomic_replaces_content_and_leaves_no_temp_file() {
    // write "a", then "b": file reads "b"; the folder holds exactly one entry.
}

#[test]
fn write_atomic_creates_missing_parent_folders() {}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core paths fsio` and confirm the tests fail to compile.

- [ ] **Step 3: Implement both modules.** The import runs only when `data_root()` does not exist; an existing empty root counts as initialised. `write_atomic` writes `<file name>.tmp` beside the target, flushes, then renames over the target.

- [ ] **Step 4: Run** `cargo test -p nexus-core paths fsio`. Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): app paths, first-run import from the Dart folder, atomic writes"
```

---

### Task 3: Settings in the Dart YAML format

**Files:**
- Create: `crates/nexus-core/src/settings/mod.rs`, `model.rs`, `yaml.rs`, `crates/nexus-core/tests/fixtures/settings_default.yaml`
- Reference: Dart `lib/services/settings_service.dart` (field initialisers, the loader, `_saveSettings` at line 1315)

**Interfaces:**
- Consumes: `fsio::write_atomic`.
- Produces:

```rust
pub enum AppTheme { Antigravity, Light, CatppuccinMocha, CatppuccinMacchiato, VscodeDark, JetbrainsDarcula,
                    TokyoNight, TokyoNightStorm, Nord, OneDarkPro, Dracula, MonokaiPro, GruvboxDark }
pub enum TerminalThemeMode { AntigravityDark, FollowAppTheme, ClassicDark, HighContrast, MatrixGreen }
pub enum TerminalFontFamily { CourierNew, Consolas, CascadiaMono, JetbrainsMono, FiraCodeNerdFontMono, LucidaConsole, Monospace }
pub enum TabStyle { Pill, Classic, Attached }

pub struct Settings { /* one pub field per key written by _saveSettings, in snake_case, same order */ }
impl Default for Settings { /* the Dart initial values */ }

#[derive(Debug, thiserror::Error)]
pub enum SettingsError { Parse(String), Io(#[from] std::io::Error), ReadOnly }   // ReadOnly: the file failed to load

pub fn parse_settings(text: &str) -> Result<Settings, SettingsError>;
pub fn render_settings(settings: &Settings) -> String;

pub struct SettingsStore { /* private */ }
impl SettingsStore {
    pub fn load(path: PathBuf) -> SettingsStore;                 // never writes
    pub fn get(&self) -> &Settings;
    pub fn load_error(&self) -> Option<&str>;
    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> Result<(), SettingsError>;
}
```

Field typing: the four enums above are typed. Every other enum-valued key (`nexus_pulse_style`, `app_font_size`, `file_explorer_*`, `notebook_*_font`, …) is a `String` holding the Dart enum name; later stages convert them when they consume them. Numbers are `f64`, `i64` or `bool` matching the Dart field type. `Settings` also carries `unknown_blocks: Vec<String>`: top-level YAML blocks whose key is not known, kept verbatim and written after the known keys.

- [ ] **Step 1: Write the default fixture** `tests/fixtures/settings_default.yaml`. It was assembled from `_saveSettings` and the reported defaults; check every line against the Dart field initialisers and correct it if they differ.

```yaml
# Smart-E HE Application Settings
nexus_only_when_active: false
nexus_auto_close_tab_on_disconnect: false
nexus_auto_session_logging: true
nexus_cascade_exit: false
nexus_runbook_show_send_progress: false
nexus_runbook_auto_close: true
nexus_runbook_auto_close_delay: 1
show_nodes_tab: false
nexus_pulse_style: "neonSonarWave"
nexus_pulse_color: "emerald"
nexus_tab_style: "pill"
floating_command_width: 50
right_sidebar_width: 440
left_sidebar_width: 170
app_theme: "antigravity"
app_font_size: "medium"
border_animation_duration: 8.0
remember_me: true
remembered_username: "admin"
tools_page_view: "grid"
gilan_dashboard:
  url: ""
  username: ""
nodes_page_view:
  current: "cards"
  enabled:
    - "cards"
    - "tree"
    - "table"
    - "map"
auto_check_updates: true
auto_download_updates: false
transfer_notifications: true
reduce_motion: false
show_session_dialog_at_startup: true
update_remote_path: ""
runbook_folder: ''
local_shell: ''
logs_folder: ''
file_explorer_density: "standard"
file_explorer_font_family: "monospace"
file_explorer_icon_theme: "smart"
file_explorer_status_bar: "detailed"
file_explorer_archive_format: "tarGz"
file_explorer_sort_key: "name"
file_explorer_sort_descending: false
nexus_terminal_font_family: "jetbrainsMono"
nexus_terminal_font_size: 14.0
nexus_terminal_line_height: 1.25
nexus_terminal_theme_mode: "antigravityDark"
notebook_heading_font: "segoeUi"
notebook_heading_size: 20.0
notebook_text_font: "segoeUi"
notebook_text_size: 13.0
notebook_text_line_height: 1.5
notebook_code_font: "sameAsTerminal"
notebook_code_size: 13.0
notebook_max_width: 0.0
notebook_zoom: 1.0
notebook_render_markdown: true
pinned_tools:
  - "cluster_deployment"
```

- [ ] **Step 2: Write the failing tests** in `settings/yaml.rs` and `settings/mod.rs`

```rust
const DEFAULT: &str = include_str!("../../tests/fixtures/settings_default.yaml");

#[test]
fn defaults_render_exactly_as_dart_writes_them() {
    assert_eq!(render_settings(&Settings::default()), DEFAULT);
}

#[test]
fn a_dart_file_round_trips_byte_for_byte() {
    assert_eq!(render_settings(&parse_settings(DEFAULT).unwrap()), DEFAULT);
}

#[test]
fn themes_are_snake_case_and_other_enums_camel_case() {
    let mut s = Settings::default();
    s.app_theme = AppTheme::TokyoNightStorm;
    s.nexus_terminal_theme_mode = TerminalThemeMode::FollowAppTheme;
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
    let s = parse_settings("nexus_terminal_font_size: 99.0\nnexus_tab_style: \"bogus\"\nleft_sidebar_width: 9999\n").unwrap();
    assert_eq!(s.nexus_terminal_font_size, 14.0);   // range 8-36
    assert_eq!(s.nexus_tab_style, TabStyle::Pill);
    assert_eq!(s.left_sidebar_width, 170.0);        // range 50-480
}

#[test]
fn single_quoted_paths_escape_quotes_and_keep_backslashes() {
    let mut s = Settings::default();
    s.logs_folder = r"D:\it's\logs".into();
    let out = render_settings(&s);
    assert!(out.contains("logs_folder: 'D:\\it''s\\logs'\n"));
    assert_eq!(parse_settings(&out).unwrap().logs_folder, r"D:\it's\logs");
}

#[test]
fn unknown_top_level_blocks_survive_a_round_trip() {
    let text = format!("{DEFAULT}future_key: 7\nfuture_map:\n  a: 1\n");
    assert!(render_settings(&parse_settings(&text).unwrap()).ends_with("future_key: 7\nfuture_map:\n  a: 1\n"));
}

#[test]
fn load_never_writes_and_a_missing_file_gives_defaults() {
    // SettingsStore::load on a missing path: get() == defaults, load_error() is None, the file still does not exist.
}

#[test]
fn an_unparseable_file_is_reported_and_never_overwritten() {
    // file content ":\n  - [": load_error() is Some; update(..) returns Err; bytes on disk unchanged.
}

#[test]
fn update_writes_the_whole_file() {
    // update(|s| s.left_sidebar_width = 195.4) then reload: 195.0 on disk as "left_sidebar_width: 195".
}
```

- [ ] **Step 3: Run** `cargo test -p nexus-core settings`. Expected: compile failure.

- [ ] **Step 4: Implement.** Parse with `serde_yaml` into a `Value` and read each key leniently, applying the ranges from the Dart loader. Render by hand in `_saveSettings` order: doubles with Rust's `{:?}` formatting (prints `8.0`, `1.25`), the three sidebar/command widths rounded to integers, strings double-quoted, and `runbook_folder`, `local_shell`, `logs_folder` single-quoted with `'` doubled. `update` clamps to the same ranges before writing with `write_atomic`.

- [ ] **Step 5: Run** `cargo test -p nexus-core settings`. Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): settings store compatible with the Dart settings.yaml"
```

---

### Task 4: Credential vault

**Files:**
- Create: `crates/nexus-core/src/sessions/mod.rs`, `crates/nexus-core/src/sessions/vault.rs`
- Reference: Dart `lib/services/crypto_vault_service.dart`, `test/services/crypto_vault_service_test.dart`

**Interfaces:**
- Consumes: nothing. Adds dependencies `aes`, `cbc`, `sha2`, `rand`.
- Produces:

```rust
pub const PREFIX: &str = "enc:v1:";
#[derive(Debug, thiserror::Error)]
#[error("VaultDecryptError: {reason}")]
pub struct VaultDecryptError { pub reason: String }
pub fn encrypt(plain: &str) -> String;
pub fn decrypt(encoded: &str) -> Result<String, VaultDecryptError>;
```

- [ ] **Step 1: Write the failing tests** in `vault.rs`

```rust
#[test]
fn decrypts_a_value_written_by_the_dart_app() {
    // key = SHA-256("NexusFX::VaultSecretSalt::v1::2026::DesktopSSH"), IV = bytes 0..=15
    assert_eq!(decrypt("enc:v1:AAECAwQFBgcICQoLDA0ODw==:OKDVPRvLUg7r8xCMebGydA==").unwrap(), "hunter2");
}

#[test]
fn encrypt_round_trips_and_uses_a_fresh_iv() {
    let a = encrypt("p@ss wörd");
    let b = encrypt("p@ss wörd");
    assert!(a.starts_with(PREFIX));
    assert_ne!(a, b);
    assert_eq!(decrypt(&a).unwrap(), "p@ss wörd");
}

#[test]
fn empty_stays_empty() {
    assert_eq!(encrypt(""), "");
    assert_eq!(decrypt("").unwrap(), "");
}

#[test]
fn reads_the_legacy_xor_format() {
    assert_eq!(decrypt("KT85KD8u").unwrap(), "secret");   // base64(bytes ^ 0x5A)
}

#[test]
fn text_that_is_not_base64_is_returned_unchanged() {
    assert_eq!(decrypt("plain text!").unwrap(), "plain text!");
}

#[test]
fn a_corrupt_enc_v1_value_is_an_error_not_the_ciphertext() {
    assert!(decrypt("enc:v1:AAECAwQFBgcICQoLDA0ODw==:not-base64").is_err());
    assert!(decrypt("enc:v1:onlyonepart").is_err());
    assert!(decrypt("enc:v1:AAECAwQFBgcICQoLDA0ODw==:AAAAAAAAAAAAAAAAAAAAAA==").is_err()); // bad padding
}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core vault`. Expected: compile failure.
- [ ] **Step 3: Implement** with AES-256-CBC and PKCS7 padding; a random 16-byte IV per `encrypt`; output `enc:v1:<base64 iv>:<base64 ciphertext>` using standard padded base64.
- [ ] **Step 4: Run** `cargo test -p nexus-core vault`. Expected: PASS. Port any case in the Dart test file that is not covered above.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): credential vault compatible with the Dart enc:v1 format"
```

---

### Task 5: Session model and `sessions.json` format

**Files:**
- Create: `crates/nexus-core/src/sessions/model.rs`
- Modify: `crates/nexus-core/src/lib.rs` (enable `pub mod files;`), `crates/nexus-core/src/files/models.rs` (import path)
- Reference: Dart `lib/models/session_models.dart`, `lib/models/ssh_tunnel_models.dart`

**Interfaces:**
- Consumes: `sessions::vault::{encrypt, decrypt}`.
- Produces:

```rust
pub enum SessionProtocol { Ssh, Local }                              // "ssh" | "local"
pub enum AuthMethod { Password, PrivateKey }                         // "password" | "privateKey"
pub enum JumpHostMode { Direct, ExistingSession, CustomJumpHost }    // "direct" | "existingSession" | "customJumpHost"
pub enum TunnelMode { Multiplexed, LegacyInteractive }               // "multiplexed" | "legacyInteractive"

pub const DEFAULT_SCROLLBACK_LINES: u32 = 10_000;
pub const MIN_SCROLLBACK_LINES: u32 = 500;
pub const MAX_SCROLLBACK_LINES: u32 = 200_000;

pub struct SessionFolder { pub id: String, pub parent_id: Option<String>, pub name: String,
                           pub description: String, pub modified_at: chrono::NaiveDateTime }
pub struct SessionProfile { /* every field of the Dart SessionProfile, snake_case, same order as toJson;
                               passwords held in plain text in memory */ }
impl SessionProfile {
    pub fn new(id: String, name: String, now: chrono::NaiveDateTime) -> SessionProfile;   // Dart constructor defaults
    pub fn is_local(&self) -> bool;
}
pub struct SessionsFile { pub version: u32, pub folders: Vec<SessionFolder>, pub sessions: Vec<SessionProfile> }

// sessions/mod.rs — shared by the model and, from Task 6, the manager
#[derive(Debug, thiserror::Error)]
pub enum SessionsError { Parse(String), Io(#[from] std::io::Error), ReadOnly,
                         CircularJumpHost(String), NotFound(String), InvalidMove(String) }

pub fn parse_sessions(json: &str) -> Result<SessionsFile, SessionsError>;
pub fn render_sessions(file: &SessionsFile) -> String;
pub fn new_session_id(now_micros: i64) -> String;   // "sess_<micros>"
pub fn new_folder_id(now_micros: i64) -> String;    // "folder_<micros>"
```

- [ ] **Step 1: Write the failing tests** in `model.rs`

```rust
const DART_FILE: &str = r#"{
  "version": 1,
  "folders": [
    { "id": "folder_1", "parentId": null, "name": "Prod", "description": "", "modifiedAt": "2026-11-03T21:28:05.876738" }
  ],
  "sessions": [
    {
      "id": "sess_1", "parentId": "folder_1", "name": "web-01", "protocol": "ssh",
      "host": "10.0.0.5", "port": 2222, "fallbackHost": null, "sshMacs": "hmac-sha1",
      "customSshOptions": "", "description": "", "webEnabled": true, "webUrl": "",
      "autoReconnect": false, "reconnectIntervalSec": 30, "reconnectLimitMin": 0,
      "username": "ops", "authMethod": "password",
      "password": "enc:v1:AAECAwQFBgcICQoLDA0ODw==:OKDVPRvLUg7r8xCMebGydA==",
      "privateKeyPath": null, "privateKeyPassphrase": null, "loginScript": "",
      "jumpHostMode": "existingSession", "jumpSessionId": "sess_0",
      "customJumpHost": null, "customJumpPort": 22, "customJumpFallbackHost": null,
      "customJumpUsername": null, "customJumpPassword": null, "tunnelMode": "legacyInteractive",
      "customThemeName": null, "customFontSize": null, "scrollbackLines": 5000,
      "enableSessionLogging": true, "modifiedAt": "2026-11-03T21:28:05.876"
    }
  ]
}"#;

#[test]
fn reads_a_file_written_by_the_dart_app() {
    let f = parse_sessions(DART_FILE).unwrap();
    let s = &f.sessions[0];
    assert_eq!(s.password, "hunter2");
    assert_eq!(s.port, 2222);
    assert_eq!(s.ssh_macs, "hmac-sha1");
    assert!(s.web_enabled);
    assert_eq!(s.jump_host_mode, JumpHostMode::ExistingSession);
    assert_eq!(s.tunnel_mode, TunnelMode::LegacyInteractive);
    assert_eq!(s.scrollback_lines, 10_000);                 // a stored 5000 means "default"
    assert_eq!(s.modified_at.to_string(), "2026-11-03 21:28:05.876");
    assert_eq!(f.folders[0].modified_at.to_string(), "2026-11-03 21:28:05.876738");
}

#[test]
fn missing_fields_take_the_dart_defaults() {
    let f = parse_sessions(r#"{"sessions":[{"id":"sess_9"}]}"#).unwrap();
    let s = &f.sessions[0];
    assert_eq!((s.name.as_str(), s.port, s.ssh_macs.as_str(), s.username.as_str()), ("New Session", 22, "auto", ""));
    assert_eq!(s.scrollback_lines, 10_000);
    assert!(s.enable_session_logging);
    assert_eq!(s.reconnect_interval_sec, 30);
}

#[test]
fn unknown_enum_names_fall_back_like_dart() {
    let f = parse_sessions(r#"{"sessions":[{"id":"s","protocol":"telnet","authMethod":"x","jumpHostMode":"y","tunnelMode":"dedicated"}]}"#).unwrap();
    let s = &f.sessions[0];
    assert_eq!(s.protocol, SessionProtocol::Ssh);
    assert_eq!(s.auth_method, AuthMethod::Password);
    assert_eq!(s.jump_host_mode, JumpHostMode::Direct);
    assert_eq!(s.tunnel_mode, TunnelMode::Multiplexed);
}

#[test]
fn a_corrupt_credential_loads_as_empty_and_the_session_survives() {
    let f = parse_sessions(r#"{"sessions":[{"id":"s","name":"n","password":"enc:v1:AAAA:not-base64"}]}"#).unwrap();
    assert_eq!(f.sessions[0].password, "");
    assert_eq!(f.sessions[0].name, "n");
}

#[test]
fn render_writes_dart_key_order_nulls_and_encrypted_credentials() {
    let f = parse_sessions(DART_FILE).unwrap();
    let out = render_sessions(&f);
    assert!(out.starts_with("{\n  \"version\": 1,\n  \"folders\": ["));
    assert!(out.contains("\"fallbackHost\": null"));
    assert!(out.contains("\"tunnelMode\": \"legacyInteractive\""));
    assert!(out.contains("\"modifiedAt\": \"2026-11-03T21:28:05.876738\""));
    assert!(!out.contains("hunter2"));
    assert!(out.contains("\"password\": \"enc:v1:"));
    let again = parse_sessions(&out).unwrap();
    assert_eq!(again.sessions[0].password, "hunter2");
    // key order: "id" comes before "parentId" before "name" … "enableSessionLogging" before "modifiedAt"
}

#[test]
fn empty_password_is_written_as_empty_string_and_absent_passphrase_as_null() {}

#[test]
fn ids_use_the_dart_prefixes() {
    assert_eq!(new_session_id(1764331685876738), "sess_1764331685876738");
    assert_eq!(new_folder_id(7), "folder_7");
}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core sessions::model`. Expected: compile failure.
- [ ] **Step 3: Implement.** Parse through `serde_json::Value` so a missing or wrongly typed field takes its default instead of failing the whole file. Timestamps are local time without an offset; accept 0, 3 or 6 fractional digits and write 6 (`%Y-%m-%dT%H:%M:%S%.6f`). Render with two-space pretty JSON and the key order of the Dart `toJson`.
- [ ] **Step 4: Enable `pub mod files;`**, point its import at `crate::sessions::model::{SessionProfile, SessionProtocol}`, and fix what no longer compiles.
- [ ] **Step 5: Run** `cargo test -p nexus-core`. Expected: PASS, including the moved file-explorer tests.
- [ ] **Step 6: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): session model reading and writing the Dart sessions.json"
```

---

### Task 6: Session manager

**Files:**
- Create: `crates/nexus-core/src/sessions/manager.rs`
- Reference: Dart `lib/services/session_manager_service.dart`, `test/services/session_manager_service_test.dart`

**Interfaces:**
- Consumes: `sessions::model::*`, `sessions::SessionsError`, `fsio::write_atomic`.
- Produces:

```rust
pub enum ItemRef { Session(String), Folder(String) }
pub struct ResolvedRoute {
    pub target: SessionProfile,
    pub jump_host: Option<String>, pub jump_port: u16, pub jump_fallback_host: Option<String>,
    pub jump_username: Option<String>, pub jump_password: Option<String>,
    pub jump_private_key: Option<PrivateKeyRef>,
}
pub struct PrivateKeyRef { pub path: String, pub passphrase: Option<String> }
impl ResolvedRoute { pub fn has_jump_host(&self) -> bool; }

pub struct SessionManager { /* private */ }
impl SessionManager {
    pub fn load(path: PathBuf) -> SessionManager;
    pub fn load_error(&self) -> Option<&str>;
    pub fn folders(&self) -> &[SessionFolder];
    pub fn sessions(&self) -> &[SessionProfile];
    pub fn session(&self, id: &str) -> Option<&SessionProfile>;
    pub fn child_folders(&self, parent: Option<&str>) -> Vec<&SessionFolder>;
    pub fn child_sessions(&self, parent: Option<&str>) -> Vec<&SessionProfile>;
    pub fn breadcrumb(&self, folder: Option<&str>) -> Vec<&SessionFolder>;
    pub fn full_path_label(&self, session: &SessionProfile) -> String;
    pub fn search(&self, query: &str) -> (Vec<&SessionFolder>, Vec<&SessionProfile>);
    pub fn create_folder(&mut self, parent: Option<&str>, name: &str, description: &str) -> Result<SessionFolder, SessionsError>;
    pub fn create_session(&mut self, profile: SessionProfile) -> Result<SessionProfile, SessionsError>;
    pub fn update_session(&mut self, profile: SessionProfile) -> Result<(), SessionsError>;
    pub fn update_folder(&mut self, folder: SessionFolder) -> Result<(), SessionsError>;
    pub fn dependent_sessions(&self, jump_session_id: &str) -> Vec<&SessionProfile>;
    pub fn delete_session(&mut self, id: &str) -> Result<(), SessionsError>;
    pub fn delete_folder(&mut self, id: &str) -> Result<(), SessionsError>;
    pub fn copy_item(&mut self, item: ItemRef);
    pub fn cut_item(&mut self, item: ItemRef);
    pub fn has_clipboard(&self) -> bool;
    pub fn paste_into(&mut self, target: Option<&str>) -> Result<(), SessionsError>;
    pub fn move_session(&mut self, id: &str, target: Option<&str>) -> Result<(), SessionsError>;
    pub fn move_folder(&mut self, id: &str, target: Option<&str>) -> Result<(), SessionsError>;
    pub fn duplicate_session(&mut self, id: &str) -> Result<SessionProfile, SessionsError>;
    pub fn resolve_route(&self, session: &SessionProfile) -> Result<ResolvedRoute, SessionsError>;
    pub fn export_to_file(&self, path: &Path) -> Result<(), SessionsError>;
    pub fn import_from_file(&mut self, path: &Path, merge: bool) -> Result<(), SessionsError>;
}
```

- [ ] **Step 1: Write the failing tests** in `manager.rs`

```rust
#[test]
fn a_missing_file_seeds_the_local_session_and_saves_it() {
    // sessions() has one entry: id "sess_local_default", name "LOCAL", protocol Local,
    // description "Local system shell"; the file now exists.
}

#[test]
fn a_corrupt_file_is_never_overwritten() {
    // file bytes: `{"version":1,"sessions":[{"id":"s1","na`   (truncated)
    // load_error() is Some; sessions() is empty; create_session(..) returns Err(ReadOnly);
    // the bytes on disk are identical afterwards.
}

#[test]
fn an_empty_session_list_gets_the_local_session() {}

#[test]
fn copy_names_follow_dart() {
    // "web" -> "web - Copy" -> "web - Copy (2)"; copying "web - Copy" gives "web - Copy (2)".
}

#[test]
fn copying_a_folder_clones_its_whole_subtree_with_new_ids() {}

#[test]
fn cut_then_paste_moves_and_clears_the_clipboard() {}

#[test]
fn a_folder_cannot_be_moved_into_its_own_descendant() {}

#[test]
fn deleting_a_jump_session_resets_its_dependants_to_direct() {
    // dependant: jump_host_mode == Direct and jump_session_id == None afterwards.
}

#[test]
fn deleting_a_folder_deletes_everything_inside_it() {}

#[test]
fn route_through_a_chain_uses_the_last_session_in_the_chain() {
    // A -> jump B -> jump C (C direct): route.jump_host == C.host, jump_port == C.port,
    // jump_username == C.username, jump_password == C.password.
}

#[test]
fn route_carries_the_jump_sessions_private_key() {}

#[test]
fn route_with_a_custom_jump_host_uses_the_custom_fields() {}

#[test]
fn a_circular_jump_chain_is_an_error() {
    // A -> B -> A: Err(SessionsError::CircularJumpHost(_))
}

#[test]
fn a_missing_jump_session_resolves_to_a_direct_route() {}

#[test]
fn import_with_merge_replaces_by_id_and_keeps_the_rest() {}

#[test]
fn search_matches_name_host_username_description_across_folders_ignoring_case() {}

#[test]
fn children_are_sorted_by_name() {}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core sessions::manager`. Expected: compile failure.
- [ ] **Step 3: Implement**, porting behaviour method by method from the Dart service. Every mutating method saves with `write_atomic` and returns `Err(ReadOnly)` when `load_error()` is set. A missing file is the only case where `load` writes.
- [ ] **Step 4: Port the remaining cases** from the Dart test file, then run `cargo test -p nexus-core sessions`. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): session manager with Dart clipboard, delete and jump-route rules"
```

---

### Task 7: Known hosts and host-key verification

**Files:**
- Create: `crates/nexus-core/src/known_hosts.rs`
- Reference: Dart `lib/services/known_hosts_service.dart`, `test/services/known_hosts_service_test.dart`

**Interfaces:**
- Consumes: `fsio::write_atomic`. Adds dependency `tokio` (features `rt-multi-thread`, `sync`, `net`, `time`, `io-util`, `macros`).
- Produces:

```rust
pub enum HostKeyStatus { Trusted, Unknown, Changed }
pub enum HostKeyDecision { TrustAlways, TrustOnce, Reject }
pub struct HostKeyPrompt { pub host: String, pub port: u16, pub key_type: String, pub fingerprint: String,
                           pub status: HostKeyStatus, pub previous_fingerprint: Option<String>, pub via: Option<String> }

pub trait Prompter: Send + Sync + 'static {
    fn host_key(&self, prompt: HostKeyPrompt) -> tokio::sync::oneshot::Receiver<HostKeyDecision>;
}
pub struct RejectAll;                    // impl Prompter: answers Reject at once

pub struct KnownHosts { /* private */ }
impl KnownHosts {
    pub fn load(path: PathBuf) -> KnownHosts;
    pub fn load_error(&self) -> Option<&str>;
    pub fn check(&self, host: &str, port: u16, key_type: &str, fingerprint: &str) -> HostKeyStatus;
    pub fn previous_fingerprint(&self, host: &str, port: u16, key_type: &str, fingerprint: &str) -> Option<String>;
    pub fn trust(&mut self, host: &str, port: u16, key_type: &str, fingerprint: &str, persist: bool) -> std::io::Result<()>;
    pub fn remove(&mut self, host: &str, port: u16) -> std::io::Result<()>;
    pub fn fingerprints_for(&self, host: &str, port: u16) -> Vec<String>;
}

pub struct HostKeyVerifier { /* Arc<Mutex<KnownHosts>> + Arc<dyn Prompter> */ }
impl HostKeyVerifier {
    pub fn new(hosts: Arc<Mutex<KnownHosts>>, prompter: Arc<dyn Prompter>) -> HostKeyVerifier;
    pub async fn verify(&self, host: &str, port: u16, key_type: &str, fingerprint: &str, via: Option<String>) -> bool;
}
```

File format: `{"version":1,"hosts":[{"host","port","keyType","fingerprint","addedAt"}]}`. Fingerprints are OpenSSH style, `SHA256:<base64 without padding>`.

- [ ] **Step 1: Write the failing tests** in `known_hosts.rs`

```rust
#[test]
fn unknown_then_trusted_then_changed() {
    // empty store: check("Host.Example", 22, "ssh-ed25519", "SHA256:aaa") == Unknown
    // trust(.., persist: true): the same check is Trusted, and so is host "host.example" (case-insensitive)
    // check with "SHA256:bbb" == Changed, previous_fingerprint == Some("SHA256:aaa")
}

#[test]
fn rsa_algorithm_names_share_one_key() {
    // trusted under "rsa-sha2-512": "ssh-rsa" with the same fingerprint is Trusted,
    // with another fingerprint is Changed.
}

#[test]
fn a_different_key_family_or_port_is_unknown_not_changed() {}

#[test]
fn trust_once_is_not_written_to_disk() {
    // trust(.., persist: false): Trusted in this instance; a fresh load of the same path says Unknown.
}

#[test]
fn trust_once_on_a_changed_key_drops_the_saved_old_key() {
    // Dart behaviour: after a non-persistent trust of a changed key, a fresh load says Unknown.
}

#[test]
fn trust_always_replaces_the_old_key_of_the_same_kind() {}

#[test]
fn an_unparseable_file_is_never_overwritten() {}

#[tokio::test]
async fn verify_asks_once_for_concurrent_connections_to_the_same_host() {
    // prompter counts calls and answers TrustAlways after 50 ms; three concurrent verify calls
    // for the same host:port:fingerprint all return true; the prompter was called once.
}

#[tokio::test]
async fn reject_all_refuses_unknown_and_changed_keys_but_accepts_trusted_ones() {}

#[tokio::test]
async fn a_dropped_prompt_counts_as_reject() {}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core known_hosts`. Expected: compile failure.
- [ ] **Step 3: Implement**, porting `_family`, `_sameKind`, `check`, `trust`, `remove` and `verify` from the Dart service.
- [ ] **Step 4: Port the remaining Dart test cases**, then run `cargo test -p nexus-core known_hosts`. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): known-hosts store and trust-on-first-use verifier"
```

---

### Task 8: Terminal engine on ghostty-vt

**Files:**
- Create: `crates/nexus-core/src/terminal/frame.rs`, `engine.rs`, `ghostty.rs`, `input.rs`, `theme.rs`
- Modify: `crates/nexus-core/src/terminal/mod.rs` (remove `probe`), `crates/nexus-app/src/main.rs` (smoke path uses the engine)
- Reference: Dart `lib/theme/terminal_theme_helper.dart`; crate docs for `ghostty_vt::{terminal, render, key, mouse, paste, selection, fmt}`

**Interfaces:**
- Consumes: `settings::TerminalThemeMode`.
- Produces:

```rust
// frame.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct Rgb(pub u8, pub u8, pub u8);
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RunStyle { pub bold: bool, pub italic: bool, pub underline: bool, pub faint: bool, pub strikethrough: bool }
pub struct Run { pub col: u16, pub cells: u16, pub text: String, pub fg: Rgb, pub bg: Option<Rgb>, pub style: RunStyle }
pub struct Row { pub runs: Vec<Run>, pub selection: Option<(u16, u16)> }      // selected columns [start, end)
pub struct Cursor { pub col: u16, pub row: u16 }
pub struct Scrollbar { pub total_rows: usize, pub viewport_rows: usize, pub offset: usize }   // offset from the top
pub struct Frame { pub cols: u16, pub rows: u16, pub lines: Vec<Row>, pub cursor: Option<Cursor>,
                   pub scrollbar: Scrollbar, pub at_bottom: bool, pub alt_screen: bool,
                   pub mouse_reporting: bool, pub title: String }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct GridPoint { pub col: u16, pub row: u16 }   // viewport cell

// input.rs
pub enum Key { Char(char), Enter, Tab, Backspace, Escape, Up, Down, Left, Right, Home, End,
               PageUp, PageDown, Insert, Delete, F(u8) }
#[derive(Clone, Copy, Default)] pub struct Mods { pub ctrl: bool, pub alt: bool, pub shift: bool, pub meta: bool }
pub struct KeyInput { pub key: Key, pub mods: Mods, pub text: Option<String> }
pub enum MouseButton { Left, Middle, Right }
pub enum MouseKind { Press(MouseButton), Release(MouseButton), WheelUp, WheelDown }
pub struct MouseInput { pub kind: MouseKind, pub at: GridPoint, pub mods: Mods }

// theme.rs
#[derive(Clone)] pub struct TerminalColors { pub foreground: Rgb, pub background: Rgb, pub cursor: Rgb,
                                            pub selection: Rgb, pub selection_alpha: f32, pub ansi: [Rgb; 16] }
pub fn builtin_colors(mode: TerminalThemeMode) -> Option<TerminalColors>;   // None for FollowAppTheme

// engine.rs
pub enum Scroll { Lines(i32), Top, Bottom, ToRow(usize) }      // negative Lines scrolls up
pub enum SelectionRequest { Clear, Range { anchor: GridPoint, head: GridPoint }, Word(GridPoint), All }
pub enum TextScope { Screen, ScreenAndScrollback }
pub trait TerminalEngine {
    fn write(&mut self, bytes: &[u8]);
    fn take_replies(&mut self) -> Vec<u8>;
    fn resize(&mut self, cols: u16, rows: u16, cell_width_px: u32, cell_height_px: u32);
    fn size(&self) -> (u16, u16);
    fn frame(&mut self) -> Frame;
    fn scroll(&mut self, scroll: Scroll);
    fn encode_key(&mut self, key: &KeyInput) -> Vec<u8>;
    fn encode_paste(&mut self, text: &str) -> Vec<u8>;
    fn encode_mouse(&mut self, event: &MouseInput) -> Vec<u8>;
    fn select(&mut self, request: SelectionRequest);
    fn selection_text(&mut self) -> Option<String>;
    fn text(&mut self, scope: TextScope) -> String;
    fn clear(&mut self);
    fn set_colors(&mut self, colors: &TerminalColors);
}
pub fn new_engine(cols: u16, rows: u16, scrollback_lines: u32, colors: &TerminalColors) -> Box<dyn TerminalEngine>;
```

`new_engine` must be called on the thread that will use the engine. Until the first `resize`, the engine assumes 8x16 px cells (the mouse encoder needs a cell size). Inverse video is resolved inside the engine: a `Run` already carries the colours to paint. The cursor is always reported when it is inside the viewport, even if the application hid it (Dart `alwaysShowCursor`). `Frame.cursor` is `None` only when scrolled away from it.

- [ ] **Step 1: Write the failing tests** in `engine.rs`

```rust
fn engine(cols: u16, rows: u16) -> Box<dyn TerminalEngine> {
    new_engine(cols, rows, 10_000, &builtin_colors(TerminalThemeMode::AntigravityDark).unwrap())
}
fn line(f: &Frame, row: usize) -> String { f.lines[row].runs.iter().map(|r| r.text.as_str()).collect::<String>().trim_end().to_string() }

#[test]
fn antigravity_dark_uses_the_dart_colours() {
    let c = builtin_colors(TerminalThemeMode::AntigravityDark).unwrap();
    assert_eq!((c.background, c.foreground, c.cursor), (Rgb(0x0D, 0x0E, 0x12), Rgb(0xE2, 0xE5, 0xEB), Rgb(0x60, 0xA5, 0xFA)));
    assert_eq!(c.selection, Rgb(0x60, 0xA5, 0xFA));
    assert!((c.selection_alpha - 0.28).abs() < 0.001);
    assert!(builtin_colors(TerminalThemeMode::FollowAppTheme).is_none());
}

#[test]
fn plain_text_and_cursor_position() {
    let mut e = engine(80, 24);
    e.write(b"hello\r\nworld");
    let f = e.frame();
    assert_eq!((line(&f, 0), line(&f, 1)), ("hello".into(), "world".into()));
    let c = f.cursor.unwrap();
    assert_eq!((c.col, c.row), (5, 1));
}

#[test]
fn sgr_colours_and_styles_become_runs() {
    let mut e = engine(80, 24);
    e.write(b"a\x1b[1;31mB\x1b[0;4mc\x1b[0m\x1b[38;2;1;2;3md\x1b[0m\x1b[7me");
    let f = e.frame();
    let colors = builtin_colors(TerminalThemeMode::AntigravityDark).unwrap();
    let runs = &f.lines[0].runs;
    let b = runs.iter().find(|r| r.text == "B").unwrap();
    assert!(b.style.bold);
    assert_eq!(b.fg, colors.ansi[1]);
    assert!(runs.iter().find(|r| r.text == "c").unwrap().style.underline);
    assert_eq!(runs.iter().find(|r| r.text == "d").unwrap().fg, Rgb(1, 2, 3));
    let inv = runs.iter().find(|r| r.text == "e").unwrap();
    assert_eq!((inv.fg, inv.bg), (colors.background, Some(colors.foreground)));   // inverse resolved
}

#[test]
fn wide_characters_take_two_cells() {
    let mut e = engine(80, 24);
    e.write("a日b".as_bytes());
    let cells: u16 = e.frame().lines[0].runs.iter().filter(|r| !r.text.trim().is_empty()).map(|r| r.cells).sum();
    assert_eq!(cells, 4);
}

#[test]
fn split_utf8_and_escape_sequences_across_writes() {
    let mut whole = engine(80, 24);
    whole.write("é\x1b[32mok".as_bytes());
    let mut split = engine(80, 24);
    for chunk in [&b"\xC3"[..], b"\xA9\x1b", b"[3", b"2mo", b"k"] { split.write(chunk); }
    assert_eq!(line(&split.frame(), 0), line(&whole.frame(), 0));
    assert_eq!(split.frame().lines[0].runs.last().unwrap().fg, whole.frame().lines[0].runs.last().unwrap().fg);
}

#[test]
fn resize_reflows_wrapped_lines() {
    let mut e = engine(40, 5);
    e.write(b"line two that is long enough to wrap around the forty column edge");
    e.resize(20, 5, 8, 16);
    let f = e.frame();
    assert_eq!(line(&f, 0), "line two that is lon");
    assert_eq!(line(&f, 1), "g enough to wrap aro");
}

#[test]
fn zero_sized_resize_clamps_to_one_cell() {
    let mut e = engine(80, 24);
    e.resize(0, 0, 0, 0);
    assert_eq!(e.size(), (1, 1));
    e.write(b"x");
    let _ = e.frame();
}

#[test]
fn scrollback_scrolls_and_reports_the_scrollbar() {
    let mut e = engine(20, 5);
    for i in 0..50 { e.write(format!("row{i}\r\n").as_bytes()); }
    let bottom = e.frame();
    assert!(bottom.at_bottom);
    assert_eq!(bottom.scrollbar.viewport_rows, 5);
    assert!(bottom.scrollbar.total_rows >= 50);
    e.scroll(Scroll::Lines(-10));
    let up = e.frame();
    assert!(!up.at_bottom);
    assert!(up.cursor.is_none());
    assert_eq!(up.scrollbar.offset + 10, bottom.scrollbar.offset);
    e.scroll(Scroll::Bottom);
    assert!(e.frame().at_bottom);
}

#[test]
fn scrollback_limit_is_enforced_in_lines() {
    let mut e = new_engine(20, 5, 500, &builtin_colors(TerminalThemeMode::AntigravityDark).unwrap());
    for i in 0..5000 { e.write(format!("r{i}\r\n").as_bytes()); }
    let total = e.frame().scrollbar.total_rows;
    assert!(total >= 500 && total < 5000);   // old rows were pruned; ghostty prunes a page at a time
}

#[test]
fn selection_range_word_and_all() {
    let mut e = engine(40, 5);
    e.write(b"alpha beta gamma\r\nsecond line");
    e.select(SelectionRequest::Range { anchor: GridPoint { col: 6, row: 0 }, head: GridPoint { col: 9, row: 0 } });
    assert_eq!(e.selection_text().as_deref(), Some("beta"));
    assert_eq!(e.frame().lines[0].selection, Some((6, 10)));
    e.select(SelectionRequest::Word(GridPoint { col: 12, row: 0 }));
    assert_eq!(e.selection_text().as_deref(), Some("gamma"));
    e.select(SelectionRequest::All);
    assert_eq!(e.selection_text().as_deref(), Some("alpha beta gamma\nsecond line"));
    e.select(SelectionRequest::Clear);
    assert_eq!(e.selection_text(), None);
}

#[test]
fn keys_encode_like_xterm() {
    let mut e = engine(80, 24);
    let k = |key, mods| KeyInput { key, mods, text: None };
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    assert_eq!(e.encode_key(&k(Key::Enter, Mods::default())), b"\r");
    assert_eq!(e.encode_key(&k(Key::Up, Mods::default())), b"\x1b[A");
    assert_eq!(e.encode_key(&k(Key::Char('c'), ctrl)), b"\x03");
    assert_eq!(e.encode_key(&k(Key::F(5), Mods::default())), b"\x1b[15~");
    assert_eq!(e.encode_key(&KeyInput { key: Key::Char('a'), mods: Mods::default(), text: Some("a".into()) }), b"a");
    e.write(b"\x1b[?1h");                                   // application cursor keys
    assert_eq!(e.encode_key(&k(Key::Up, Mods::default())), b"\x1bOA");
}

#[test]
fn paste_is_bracketed_only_when_the_application_asked() {
    let mut e = engine(80, 24);
    assert_eq!(e.encode_paste("ls\n"), b"ls\r");
    e.write(b"\x1b[?2004h");
    assert_eq!(e.encode_paste("ls"), b"\x1b[200~ls\x1b[201~");
}

#[test]
fn mouse_is_encoded_only_while_tracking_is_on() {
    let mut e = engine(80, 24);
    let press = MouseInput { kind: MouseKind::Press(MouseButton::Left), at: GridPoint { col: 2, row: 1 }, mods: Mods::default() };
    assert!(e.encode_mouse(&press).is_empty());
    assert!(!e.frame().mouse_reporting);
    e.write(b"\x1b[?1000h\x1b[?1006h");
    assert!(e.frame().mouse_reporting);
    assert_eq!(e.encode_mouse(&press), b"\x1b[<0;3;2M");
}

#[test]
fn device_queries_produce_replies() {
    let mut e = engine(80, 24);
    e.write(b"\x1b[6n");
    assert_eq!(e.take_replies(), b"\x1b[1;1R");
    assert!(e.take_replies().is_empty());
}

#[test]
fn alt_screen_title_text_and_clear() {
    let mut e = engine(20, 5);
    e.write(b"\x1b]0;my title\x07before\r\n");
    assert_eq!(e.frame().title, "my title");
    assert!(e.text(TextScope::ScreenAndScrollback).contains("before"));
    e.write(b"\x1b[?1049h");
    assert!(e.frame().alt_screen);
    e.write(b"\x1b[?1049l");
    e.clear();
    assert!(!e.text(TextScope::ScreenAndScrollback).contains("before"));
}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core terminal`. Expected: compile failure.
- [ ] **Step 3: Implement `ghostty.rs`** as the only file that names ghostty-vt types. Build frames from `RenderState` rows and cells, merging neighbouring cells with equal colours and style into one `Run`. Convert the line limit to ghostty's byte limit with `set_scrollback_max_lines`. Use `key::Encoder`, `mouse::Encoder` and `paste::encode` with `set_options_from_terminal` before each encode. Take the four fixed colour sets from `terminal_theme_helper.dart`.
- [ ] **Step 4: Remove `probe`** and make the app's `--smoke` path print `engine: <first screen line>` after writing `ghostty-vt ok` through `new_engine`.
- [ ] **Step 5: Run** `cargo test -p nexus-core terminal` and `cargo run -p nexus-app -- --smoke`. Expected: PASS; the smoke run prints `engine: ghostty-vt ok`.
- [ ] **Step 6: Commit**

```bash
git add crates
git commit -m "feat(core): terminal engine on ghostty-vt behind the TerminalEngine trait"
```

---

### Task 9: Terminal thread, published frames, back-pressure

**Files:**
- Create: `crates/nexus-core/src/terminal/actor.rs`
- Reference: Dart `lib/services/terminal_output_scheduler.dart` (the 1 MiB / 256 KiB watermarks), `lib/widgets/ssh_tab_view.dart` (wheel and scroll rules)

**Interfaces:**
- Consumes: `terminal::engine::*`, `terminal::frame::*`, `terminal::input::*`, `terminal::theme::TerminalColors`.
- Produces:

```rust
pub const HIGH_WATER_BYTES: usize = 1024 * 1024;
pub const LOW_WATER_BYTES: usize = 256 * 1024;

pub struct TerminalConfig { pub cols: u16, pub rows: u16, pub scrollback_lines: u32, pub colors: TerminalColors }
#[derive(Clone)] pub struct TerminalHandle { /* private; Send + Sync */ }

/// The receiver yields bytes to write to the connection: encoded keys, pastes, mouse reports, terminal replies.
pub fn spawn_terminal(config: TerminalConfig) -> (TerminalHandle, tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>);

impl TerminalHandle {
    pub async fn feed(&self, bytes: Vec<u8>);          // waits while more than HIGH_WATER_BYTES are pending, until below LOW_WATER_BYTES
    pub fn feed_blocking(&self, bytes: Vec<u8>);       // the same rule for blocking reader threads
    pub fn pending_bytes(&self) -> usize;
    pub fn key(&self, key: KeyInput);                  // also scrolls to the bottom
    pub fn paste(&self, text: String);                 // also scrolls to the bottom
    pub fn mouse(&self, event: MouseInput);
    pub fn wheel(&self, lines: i32, at: GridPoint, mods: Mods);
    pub fn resize(&self, cols: u16, rows: u16, cell_width_px: u32, cell_height_px: u32);
    pub fn scroll(&self, scroll: Scroll);
    pub fn select(&self, request: SelectionRequest);
    pub fn clear(&self);
    pub fn set_colors(&self, colors: TerminalColors);
    pub fn set_visible(&self, visible: bool);
    pub fn on_frame(&self, wake: impl Fn() + Send + Sync + 'static);
    pub fn frame(&self) -> Arc<Frame>;                 // the latest published frame; clears the "frame ready" flag
    pub fn size(&self) -> (u16, u16);
    pub async fn selection_text(&self) -> Option<String>;
    pub async fn text(&self, scope: TextScope) -> String;
    pub fn shutdown(&self);
}
```

Wheel rule: when the application tracks the mouse, send wheel reports; else on the alternate screen, send `lines` Up or Down key presses; else scroll the viewport. `on_frame`'s callback fires only when a new frame is published and the previous one has been read, and never while the terminal is not visible.

- [ ] **Step 1: Write the failing tests** in `actor.rs`

```rust
fn cfg(cols: u16, rows: u16) -> TerminalConfig { /* AntigravityDark, 10_000 lines */ }
async fn settle(h: &TerminalHandle) { while h.pending_bytes() > 0 { tokio::time::sleep(Duration::from_millis(5)).await; } }

#[tokio::test]
async fn fed_bytes_show_up_in_the_published_frame() {
    let (h, _rx) = spawn_terminal(cfg(80, 24));
    h.feed(b"hello".to_vec()).await;
    settle(&h).await;
    assert!(h.text(TextScope::Screen).await.contains("hello"));
    assert_eq!(h.frame().lines[0].runs[0].text.trim_end(), "hello");
}

#[tokio::test]
async fn keys_and_replies_come_out_of_the_receiver() {
    let (h, mut rx) = spawn_terminal(cfg(80, 24));
    h.key(KeyInput { key: Key::Enter, mods: Mods::default(), text: None });
    assert_eq!(rx.recv().await.unwrap(), b"\r");
    h.feed(b"\x1b[6n".to_vec()).await;
    assert_eq!(rx.recv().await.unwrap(), b"\x1b[1;1R");
}

#[tokio::test]
async fn typing_returns_to_the_bottom() {
    // 50 lines, scroll(Lines(-10)), then key(Char('a')): the next frame has at_bottom == true.
}

#[tokio::test]
async fn wheel_scrolls_scrollback_on_the_main_screen_and_sends_arrows_on_the_alt_screen() {
    // main screen with scrollback: wheel(-3, ..) -> frame is not at_bottom, receiver is empty.
    // after "\x1b[?1049h": wheel(-3, ..) -> receiver yields three b"\x1b[A" (or one buffer holding all three).
    // after "\x1b[?1000h\x1b[?1006h": wheel(-1, ..) -> receiver yields an SGR wheel report starting b"\x1b[<64;".
}

#[tokio::test]
async fn a_flood_is_bounded_and_input_still_gets_through() {
    let (h, mut rx) = spawn_terminal(cfg(120, 40));
    let feeder = { let h = h.clone(); tokio::spawn(async move {
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..512 { h.feed(chunk.clone()).await; }                // 32 MiB
    })};
    let mut peak = 0;
    let mut key_seen = false;
    h.key(KeyInput { key: Key::Char('q'), mods: Mods::default(), text: Some("q".into()) });
    while !feeder.is_finished() {
        peak = peak.max(h.pending_bytes());
        if let Ok(b) = rx.try_recv() { key_seen |= b == b"q"; }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(peak <= HIGH_WATER_BYTES + 64 * 1024);
    assert!(key_seen || rx.try_recv().map(|b| b == b"q").unwrap_or(false));
}

#[tokio::test]
async fn wake_fires_once_until_the_frame_is_read_and_never_while_hidden() {
    // counter in on_frame; feed three chunks without reading: counter == 1.
    // frame(); feed again: counter == 2.
    // set_visible(false); feed: counter stays 2, but text() still contains the new output.
}

#[tokio::test]
async fn resize_reaches_the_engine() {
    // resize(100, 30, 8, 16); after settling, size() == (100, 30) and frame().cols == 100.
}

#[test]
fn feed_blocking_works_from_a_plain_thread() {}

#[tokio::test]
async fn shutdown_stops_the_thread_and_later_calls_do_not_panic() {}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core terminal::actor`. Expected: compile failure.
- [ ] **Step 3: Implement.** One `std::thread` per terminal owns the `Box<dyn TerminalEngine>` created on that thread. Control messages (keys, resize, scroll, selection) take priority over queued output. After each batch, build a frame, store it in an `Arc<Frame>` slot, drain `take_replies` into the sender, and fire the wake callback under the rule above.
- [ ] **Step 4: Run** `cargo test -p nexus-core terminal`. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): per-terminal thread with published frames and back-pressure"
```

---

### Task 10: Local shell connection

**Files:**
- Create: `crates/nexus-core/src/connection/mod.rs`, `crates/nexus-core/src/connection/local.rs`
- Reference: Dart `lib/services/local_pty.dart`, `windows_conpty.dart`, `test/services/local_shell_setting_test.dart`, `local_pty_test.dart`, `local_shell_size_test.dart`

**Interfaces:**
- Consumes: `terminal::actor::TerminalHandle`. Adds dependency `portable-pty = "0.9"`.
- Produces:

```rust
// connection/mod.rs
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectionStatus {
    Connecting,
    Connected { used_fallback: bool, via: Option<String> },
    Failed { message: String },              // never connected
    Stopped { message: String },             // was connected, then ended
}
pub struct ConnectionIo { pub terminal: TerminalHandle, pub status: tokio::sync::mpsc::UnboundedSender<ConnectionStatus> }
#[derive(Clone)] pub struct ConnectionHandle { /* private */ }
impl ConnectionHandle {
    pub fn send(&self, bytes: Vec<u8>);
    pub fn resize(&self, cols: u16, rows: u16);
    pub fn close(&self);
}

// connection/local.rs
pub struct ShellCommand { pub program: String, pub args: Vec<String> }
pub fn local_shell_candidates(setting: &str, env: &dyn Fn(&str) -> Option<String>) -> Vec<ShellCommand>;
pub fn spawn_local_with(candidates: Vec<ShellCommand>, size: (u16, u16), io: ConnectionIo) -> ConnectionHandle;
pub fn spawn_local(setting: &str, size: (u16, u16), io: ConnectionIo) -> ConnectionHandle;   // candidates from the real environment
```

- [ ] **Step 1: Write the failing tests** in `local.rs`

```rust
fn env(name: &str) -> Option<String> { match name { "SystemRoot" => Some(r"C:\Windows".into()), "TOOLS" => Some(r"D:\tools".into()), _ => None } }

#[test]
fn empty_setting_gives_the_two_powershell_candidates() {
    let c = local_shell_candidates("", &env);
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].program, r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    assert_eq!(c[0].args, ["-NoLogo"]);
    assert_eq!(c[1].program, "powershell.exe");
}

#[test]
fn a_setting_comes_first_with_percent_variables_expanded() {
    let c = local_shell_candidates(r"%TOOLS%\pwsh.exe -NoLogo", &env);
    assert_eq!(c[0].program, r"D:\tools\pwsh.exe");
    assert_eq!(c[0].args, ["-NoLogo"]);
    assert_eq!(c.len(), 3);
}

#[tokio::test]
async fn a_local_shell_runs_a_command_and_reports_its_exit() {
    // spawn_local("cmd.exe", (80, 24), io); status yields Connecting then Connected { used_fallback: false, via: None }.
    // send(b"echo nexus-local-ok\n"): within 10 s terminal.text(Screen) contains "nexus-local-ok".
    // send(b"exit 3\n"): status yields Stopped; the terminal text contains "[Process terminated with code 3]".
}

#[tokio::test]
async fn input_line_feeds_become_carriage_returns() {
    // send(b"echo a\r\necho b\n"): both "a" and "b" outputs appear.
}

#[tokio::test]
async fn resize_including_zero_is_applied_without_panicking() {
    // resize(100, 30) then resize(0, 0) (clamped to 1x1); `mode con` output shows 100 columns after the first.
}

#[tokio::test]
async fn a_shell_that_cannot_start_reports_failed() {
    // spawn_local_with(vec![ShellCommand { program: r"C:
o\such.exe".into(), args: vec![] }], ..) -> Failed { .. }.
}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core connection::local`. Expected: compile failure.
- [ ] **Step 3: Implement.** Try candidates in order until one starts. A blocking reader thread calls `terminal.feed_blocking`. Outgoing bytes have `\r\n` and `\n` replaced by `\r`. When the child exits, write `\r\n[Process terminated with code N]\r\n` into the terminal (copy the exact text from `local_pty.dart`) and send `Stopped`.
- [ ] **Step 4: Run** `cargo test -p nexus-core connection::local`. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): local shell connection over ConPTY"
```

---

### Task 11: SSH algorithm preferences and private-key loading

**Files:**
- Create: `crates/nexus-core/src/connection/algorithms.rs`, `crates/nexus-core/src/connection/keys.rs`
- Reference: Dart `lib/services/ssh_algorithm_helper.dart`, `ssh_key_loader.dart`, `test/services/ssh_key_loader_test.dart`

**Interfaces:**
- Consumes: nothing. Adds dependency `russh` (see Global Constraints).
- Produces:

```rust
// algorithms.rs
pub const MAC_OPTIONS: [&str; 6] = ["auto", "hmac-sha1", "hmac-sha2-256", "hmac-sha2-512",
                                    "hmac-sha2-256-etm@openssh.com", "hmac-sha2-512-etm@openssh.com"];
#[derive(Clone, Debug, PartialEq)]
pub struct AlgorithmPrefs { pub kex: Vec<&'static str>, pub host_key: Vec<&'static str>,
                            pub cipher: Vec<&'static str>, pub mac: Vec<&'static str> }
pub fn parse_options(custom_ssh_options: &str) -> std::collections::BTreeMap<String, String>;
pub fn build_algorithms(ssh_macs: &str, custom_ssh_options: &str) -> AlgorithmPrefs;
pub fn to_russh(prefs: &AlgorithmPrefs) -> russh::Preferred;

// keys.rs
#[derive(Debug, thiserror::Error)] #[error("{0}")] pub struct KeyLoadError(pub String);
pub fn expand_key_path(path: &str, home: &Path) -> PathBuf;                      // leading "~" becomes home
pub fn load_private_key(path: &str, passphrase: Option<&str>, home: &Path) -> Result<russh::keys::PrivateKey, KeyLoadError>;
```

Default lists, in order (wire names of the Dart lists, minus the three MACs russh lacks):

- kex: `curve25519-sha256`, `curve25519-sha256@libssh.org`, `ecdh-sha2-nistp521`, `ecdh-sha2-nistp384`, `ecdh-sha2-nistp256`, `diffie-hellman-group-exchange-sha256`, `diffie-hellman-group14-sha256`, `diffie-hellman-group-exchange-sha1`, `diffie-hellman-group14-sha1`, `diffie-hellman-group1-sha1`
- host key: `ssh-ed25519`, `rsa-sha2-512`, `rsa-sha2-256`, `ecdsa-sha2-nistp521`, `ecdsa-sha2-nistp384`, `ecdsa-sha2-nistp256`, `ssh-rsa`
- cipher: `aes256-gcm@openssh.com`, `aes128-gcm@openssh.com`, `chacha20-poly1305@openssh.com`, `aes256-ctr`, `aes192-ctr`, `aes128-ctr`, `aes256-cbc`, `aes192-cbc`, `aes128-cbc`
- mac: `hmac-sha2-256-etm@openssh.com`, `hmac-sha2-512-etm@openssh.com`, `hmac-sha2-256`, `hmac-sha2-512`, `hmac-sha1`

Check the names against the `.name` values of the dartssh2 enums in the Dart package cache before relying on them.

- [ ] **Step 1: Write the failing tests**

```rust
// algorithms.rs
#[test]
fn auto_gives_the_default_lists() {
    let p = build_algorithms("auto", "");
    assert_eq!(p.kex[0], "curve25519-sha256");
    assert_eq!(p.cipher[0], "aes256-gcm@openssh.com");
    assert_eq!(p.mac, ["hmac-sha2-256-etm@openssh.com", "hmac-sha2-512-etm@openssh.com", "hmac-sha2-256", "hmac-sha2-512", "hmac-sha1"]);
    assert_eq!(p.host_key.last(), Some(&"ssh-rsa"));
}

#[test]
fn a_chosen_mac_is_prioritised_and_non_aead_ciphers_move_first() {
    let p = build_algorithms("hmac-sha1", "");
    assert_eq!(p.mac[0], "hmac-sha1");
    assert_eq!(p.mac.len(), 5);
    assert_eq!(p.cipher[0], "aes256-ctr");
    assert_eq!(&p.cipher[6..], ["aes256-gcm@openssh.com", "aes128-gcm@openssh.com", "chacha20-poly1305@openssh.com"]);
}

#[test]
fn custom_options_restrict_unless_prefixed_with_plus() {
    let p = build_algorithms("auto", "-o KexAlgorithms=diffie-hellman-group14-sha1 Ciphers=+aes128-cbc");
    assert_eq!(p.kex, ["diffie-hellman-group14-sha1"]);
    assert_eq!(p.cipher[0], "aes128-cbc");
    assert_eq!(p.cipher.len(), 9);
}

#[test]
fn macs_in_custom_options_override_the_dropdown_and_restrict() {
    let p = build_algorithms("hmac-sha1", "MACs=hmac-sha2-512");
    assert_eq!(p.mac, ["hmac-sha2-512"]);
}

#[test]
fn host_key_options_accept_the_three_openssh_spellings() {
    for key in ["HostKeyAlgorithms", "PubkeyAcceptedAlgorithms", "PubkeyAcceptedKeyTypes"] {
        assert_eq!(build_algorithms("auto", &format!("{key}=ssh-rsa")).host_key, ["ssh-rsa"]);
    }
}

#[test]
fn unknown_names_fall_back_to_the_defaults() {
    assert_eq!(build_algorithms("auto", "KexAlgorithms=nonsense"), build_algorithms("auto", ""));
    assert_eq!(build_algorithms("hmac-md5", "").mac, build_algorithms("auto", "").mac);
}

#[test]
fn parse_options_lowercases_keys_and_accepts_the_dash_o_form() {
    let m = parse_options("-o MACs=hmac-sha1   KexAlgorithms = a,b");
    assert_eq!(m.get("macs").map(String::as_str), Some("hmac-sha1"));
    assert_eq!(m.get("kexalgorithms").map(String::as_str), Some("a,b"));
}

// keys.rs: generate keys in the test with russh::keys / ssh-key, write them to a temp dir.
#[test] fn loads_an_openssh_ed25519_key() {}
#[test] fn loads_an_encrypted_key_with_the_right_passphrase() {}
#[test] fn tilde_expands_to_home() { assert_eq!(expand_key_path(r"~\.ssh\id", Path::new(r"C:\Users\u")), PathBuf::from(r"C:\Users\u\.ssh\id")); }
#[test] fn error_messages_match_dart() {
    // missing file            -> "Private key file not found: <path>"
    // PuTTY-User-Key-File     -> "<path> is a PuTTY .ppk key. In PuTTYgen choose Conversions > Export OpenSSH key and use that file instead."
    // not PEM                 -> "<path> is not a PEM/OpenSSH private key."
    // encrypted, no passphrase-> "<path> is protected by a passphrase; enter it in the session properties."
    // wrong passphrase        -> "Wrong passphrase for <path>."
    // PKCS#8 (BEGIN PRIVATE KEY) -> starts with "<path> is in PKCS#8 format, which is not supported."
}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core connection::algorithms connection::keys`. Expected: compile failure.
- [ ] **Step 3: Implement**, porting `_resolveList` and `buildAlgorithms` exactly, and the key loader's checks in the same order as the Dart file. Copy every message from `ssh_key_loader.dart`.
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): SSH algorithm preferences and private-key loading"
```

---

### Task 12: SSH connection, direct

**Files:**
- Create: `crates/nexus-core/src/connection/ssh.rs`, `crates/nexus-core/tests/support/mod.rs` (in-process test server), `crates/nexus-core/tests/ssh_direct.rs`
- Reference: Dart `lib/services/ssh_service.dart`, `ssh_connection_direct.dart`, `ssh_connection_output.dart`

**Interfaces:**
- Consumes: `connection::{ConnectionIo, ConnectionHandle, ConnectionStatus}`, `connection::algorithms::*`, `connection::keys::load_private_key`, `known_hosts::HostKeyVerifier`, `sessions::manager::ResolvedRoute`.
- Produces:

```rust
pub enum SshAuth { Password(String), Key { path: String, passphrase: Option<String>, password: String } }
pub struct SshEndpoint { pub host: String, pub port: u16, pub fallback_host: Option<String>, pub username: String, pub auth: SshAuth }
pub struct SshSpec { pub target: SshEndpoint, pub jump: Option<SshEndpoint>, pub algorithms: AlgorithmPrefs, pub home: PathBuf }
impl SshSpec { pub fn from_route(route: &ResolvedRoute, home: &Path) -> SshSpec; }
pub const TCP_TIMEOUT: Duration = Duration::from_secs(10);
pub const KEEPALIVE: Duration = Duration::from_secs(15);
pub const TERM: &str = "xterm-256color";
pub fn spawn_ssh(spec: SshSpec, size: (u16, u16), io: ConnectionIo, verifier: Arc<HostKeyVerifier>,
                 runtime: &tokio::runtime::Handle) -> ConnectionHandle;
```

Test server (`tests/support`): a russh server on `127.0.0.1:0` with a configurable accepted password, accepted public key, keyboard-interactive mode, and a shell that prints `READY\r\n`, echoes input, records `window-change` sizes, and can be told to close the channel. `struct TestServer { pub port: u16, pub fingerprint: String, pub window_changes: Arc<Mutex<Vec<(u32, u32)>>>, pub pty_requests: Arc<Mutex<Vec<(String, u32, u32)>>>, .. }`.

- [ ] **Step 1: Write the failing tests** in `tests/ssh_direct.rs`

```rust
#[tokio::test] async fn password_login_reaches_the_shell() {
    // TrustAlways prompter. Status: Connecting, then Connected { used_fallback: false, via: None }.
    // terminal text contains "READY"; send(b"ping\r") is echoed into the terminal.
    // server recorded one pty request: ("xterm-256color", 100, 30) for size (100, 30).
}
#[tokio::test] async fn an_empty_username_logs_in_as_root() {}
#[tokio::test] async fn a_wrong_password_reports_failed_with_a_readable_message() {
    // Failed { message } where message mentions authentication; no Connected was sent.
}
#[tokio::test] async fn key_login_works_and_falls_back_to_the_password_when_one_is_set() {
    // key accepted -> Connected. Key rejected + password set and accepted -> Connected.
    // Key rejected + empty password -> Failed.
}
#[tokio::test] async fn keyboard_interactive_answers_every_prompt_with_the_password() {}
#[tokio::test] async fn an_unknown_host_key_is_checked_before_any_credential_is_sent() {
    // RejectAll prompter: Failed; the server saw zero authentication attempts.
}
#[tokio::test] async fn trust_always_saves_the_key_with_the_sha256_fingerprint() {
    // afterwards known_hosts.check("127.0.0.1", port, <type>, server.fingerprint) == Trusted
}
#[tokio::test] async fn a_changed_host_key_prompts_with_the_previous_fingerprint() {}
#[tokio::test] async fn a_refused_port_fails_within_the_timeout() {
    // connect to a closed local port: Failed within 12 s.
}
#[tokio::test] async fn the_server_closing_reports_stopped_not_failed() {}
#[tokio::test] async fn close_ends_the_connection() {
    // close(): the server sees the channel close; no further status after Stopped.
}
#[tokio::test] async fn a_restricted_kex_that_the_server_lacks_fails_cleanly() {}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core --test ssh_direct`. Expected: compile failure.
- [ ] **Step 3: Implement** the direct path, following `ssh_connection_direct.dart` for the order of authentication attempts and for the failure messages. The host-key check runs inside russh's `check_server_key` through `HostKeyVerifier::verify`. Request the PTY at the size passed in. Remote output goes to `io.terminal.feed(..).await`, which gives back-pressure for free.
- [ ] **Step 4: Run** `cargo test -p nexus-core --test ssh_direct`. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): direct SSH connection with host-key verification"
```

---

### Task 13: SSH jump host, fallback hosts, resize, close

**Files:**
- Modify: `crates/nexus-core/src/connection/ssh.rs`, `crates/nexus-core/tests/support/mod.rs` (allow `direct-tcpip`)
- Create: `crates/nexus-core/tests/ssh_routes.rs`
- Reference: Dart `lib/services/ssh_connection_direct.dart` (jump section), `ssh_service.dart` (resize debounce, close)

**Interfaces:**
- Consumes: Task 12.
- Produces: `pub const RESIZE_DEBOUNCE: Duration = Duration::from_millis(800);` and the behaviours below; no new public items.

- [ ] **Step 1: Write the failing tests** in `tests/ssh_routes.rs`

```rust
#[tokio::test] async fn connects_through_a_jump_host() {
    // two test servers; target reachable through the jump's direct-tcpip.
    // Connected { used_fallback: false, via: Some(_) }; terminal shows the target's "READY".
    // both host keys were verified: the target's prompt carried via == Some(<jump host>).
}
#[tokio::test] async fn the_jump_host_logs_in_with_its_own_credentials_and_defaults_to_root() {}
#[tokio::test] async fn a_dead_primary_target_falls_back_to_the_fallback_host() {
    // primary = closed port, fallback = live server: Connected { used_fallback: true, .. }.
}
#[tokio::test] async fn a_dead_primary_jump_host_falls_back_to_the_jump_fallback_host() {}
#[tokio::test] async fn both_hosts_dead_reports_failed_naming_the_last_error() {}
#[tokio::test] async fn resizes_are_debounced_and_duplicates_dropped() {
    // resize(100,30), resize(110,30), resize(120,40) within 100 ms: after 1.2 s the server
    // recorded exactly one window-change (120, 40). resize(120,40) again: still one.
}
#[tokio::test] async fn close_sends_ctrl_c_and_exit_then_disconnects() {
    // the server's shell received b"\x03" and a line "exit" before the channel closed.
}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core --test ssh_routes`. Expected: FAIL.
- [ ] **Step 3: Implement.** Open the jump session first, then a `direct-tcpip` channel to the target and run the target's SSH session over that channel's stream. One dedicated jump client per connection.
- [ ] **Step 4: Run** `cargo test -p nexus-core --test ssh_direct --test ssh_routes`. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): SSH jump host, fallback hosts, debounced resize"
```

---

### Task 14: Session log

**Files:**
- Create: `crates/nexus-core/src/session_log.rs`
- Reference: Dart `lib/services/ssh_log_service.dart`, `test/services/ssh_log_service_test.dart`, `logs_folder_setting_test.dart`

**Interfaces:**
- Consumes: nothing.
- Produces:

```rust
pub const FLUSH_INTERVAL: Duration = Duration::from_millis(200);
pub const MAX_BUFFERED_CHARS: usize = 4 * 1024 * 1024;
pub struct LogFailure { pub message: String, pub path: Option<PathBuf>, pub disk_full: bool }
pub fn session_log_path(logs_dir: &Path, session_name: &str, now: chrono::NaiveDateTime) -> PathBuf;
pub fn saved_output_path(logs_dir: &Path, label: &str, now: chrono::NaiveDateTime) -> PathBuf;
pub fn strip_csi(carry: &mut String, chunk: &str) -> String;
pub struct SessionLogger { /* private */ }
impl SessionLogger {
    pub fn open(path: PathBuf, on_failure: impl Fn(LogFailure) + Send + 'static, runtime: &tokio::runtime::Handle) -> SessionLogger;
    pub fn path(&self) -> &Path;
    pub fn is_active(&self) -> bool;
    pub fn write_output(&self, text: &str);
    pub fn write_command(&self, command: &str);      // a "[CMD] …" line, format as in the Dart service
    pub async fn close(&self);
}
```

- [ ] **Step 1: Write the failing tests** in `session_log.rs`

```rust
#[test]
fn paths_follow_the_dart_layout() {
    let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28).unwrap().and_hms_opt(9, 5, 7).unwrap();
    assert_eq!(session_log_path(Path::new(r"D:\L"), "web-01", now),
               PathBuf::from(r"D:\L\nexus\2026-11-28\session_web-01_2026-11-28_09-05-07.log"));
    assert_eq!(saved_output_path(Path::new(r"D:\L"), "web-01", now),
               PathBuf::from(r"D:\L\nexus\2026-11-28\terminal_web-01_2026-11-28_09-05-07.log"));
}

#[test] fn names_with_path_characters_are_sanitised_like_dart() {}

#[test]
fn only_csi_sequences_are_stripped_even_across_chunks() {
    let mut carry = String::new();
    assert_eq!(strip_csi(&mut carry, "a\x1b[31mb\x1b["), "ab");
    assert_eq!(strip_csi(&mut carry, "0mc"), "c");
}

#[tokio::test] async fn output_reaches_the_file_within_the_flush_interval() {}
#[tokio::test] async fn commands_are_recorded_as_cmd_lines() {}
#[tokio::test] async fn overflow_is_dropped_and_marked() {
    // write MAX_BUFFERED_CHARS + 1000 chars before the first flush: the file ends with the
    // Dart dropped-characters marker naming 1000.
}
#[tokio::test] async fn the_first_write_error_stops_logging_and_is_reported_once() {
    // open on a path whose parent is a file: on_failure called once, is_active() == false,
    // later write_output calls do nothing and do not panic.
}
#[tokio::test] async fn close_flushes_what_is_buffered() {}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core session_log`. Expected: compile failure.
- [ ] **Step 3: Implement**, porting the buffer, flush chain, marker text and failure message from the Dart service.
- [ ] **Step 4: Port the remaining Dart test cases**, then run `cargo test -p nexus-core session_log`. Expected: PASS.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): buffered session log in the Dart layout"
```

---

### Task 15: Workspace, the headless action surface

**Files:**
- Create: `crates/nexus-core/src/workspace.rs`, `crates/nexus-core/tests/workspace.rs`
- Reference: Dart `lib/services/ssh_service.dart` (the "Session stopped" block), `lib/widgets/ssh_tab_view.dart` (restart keeps the buffer), spec section 5.4

**Interfaces:**
- Consumes: everything from Tasks 2 to 14.
- Produces:

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] pub struct SessionId(pub u64);
pub struct WorkspaceConfig { pub paths: AppPaths, pub prompter: Arc<dyn Prompter> }
#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceEvent {
    StateChanged { id: SessionId, status: ConnectionStatus },
    FrameReady { id: SessionId },
    LogFailed { id: SessionId, message: String },
    Closed { id: SessionId },
}
#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError { UnknownProfile(String), UnknownSession(SessionId),
                          Route(#[from] SessionsError), Io(#[from] std::io::Error) }
pub struct SessionInfo { pub id: SessionId, pub profile_id: String, pub label: String,
                         pub is_local: bool, pub status: ConnectionStatus }
#[derive(Clone)] pub struct Workspace { /* Arc inner; Send + Sync */ }
impl Workspace {
    pub fn start(config: WorkspaceConfig) -> Workspace;
    pub fn paths(&self) -> &AppPaths;
    pub fn settings(&self) -> Arc<Mutex<SettingsStore>>;
    pub fn sessions(&self) -> Arc<Mutex<SessionManager>>;
    pub fn known_hosts(&self) -> Arc<Mutex<KnownHosts>>;
    pub fn first_run_import(&self) -> &FirstRunImport;
    pub fn subscribe(&self) -> tokio::sync::mpsc::UnboundedReceiver<WorkspaceEvent>;
    pub fn open_session(&self, profile_id: &str, size: (u16, u16)) -> Result<SessionId, WorkspaceError>;
    pub fn restart_session(&self, id: SessionId) -> Result<(), WorkspaceError>;
    pub fn close_session(&self, id: SessionId);
    pub fn open_sessions(&self) -> Vec<SessionInfo>;
    pub fn terminal(&self, id: SessionId) -> Option<TerminalHandle>;
    pub fn status(&self, id: SessionId) -> Option<ConnectionStatus>;
    pub fn send_bytes(&self, ids: &[SessionId], bytes: &[u8]);
    pub async fn read_text(&self, id: SessionId, scope: TextScope) -> Option<String>;
    pub fn resize(&self, id: SessionId, cols: u16, rows: u16, cell_width_px: u32, cell_height_px: u32);
    pub fn log_path(&self, id: SessionId) -> Option<PathBuf>;
    pub async fn save_output(&self, id: SessionId) -> Result<PathBuf, WorkspaceError>;
    pub fn terminal_colors(&self) -> Option<TerminalColors>;
}
```

Rules:
- `start` runs `import_from_dart_if_first_run`, then loads settings, sessions and known hosts, and owns a multi-thread tokio runtime.
- `open_session` resolves the route, picks scrollback from the profile clamped to 500..=200000, builds the terminal with `builtin_colors` of the settings theme mode (falling back to AntigravityDark while `FollowAppTheme` has no app palette), starts the connection, and starts a `SessionLogger` when both `nexus_auto_session_logging` and the profile's `enable_session_logging` are true. The logs folder is `settings.logs_folder` when not empty, else `paths.default_logs_dir()`.
- `resize` resizes both the terminal and the connection.
- On `Stopped`, the workspace writes the Dart "Session stopped" block into the terminal. When `nexus_auto_close_tab_on_disconnect` is true it then closes the session and emits `Closed`.
- `restart_session` starts a new connection on the same terminal, keeping its buffer.
- `FrameReady` is emitted from the terminal's `on_frame` callback.

- [ ] **Step 1: Write the failing tests** in `tests/workspace.rs` (each builds `AppPaths::with_roots` on temp dirs and uses the Task 12 test server)

```rust
#[tokio::test] async fn start_imports_dart_data_on_first_run_and_never_writes_to_the_dart_folder() {}
#[tokio::test] async fn opening_the_seeded_local_session_runs_a_command() {
    // open_session("sess_local_default", (80, 24)); events: StateChanged Connecting, Connected, and FrameReady.
    // send_bytes(&[id], b"echo ws-ok\r"); within 10 s read_text(id, Screen) contains "ws-ok".
}
#[tokio::test] async fn an_ssh_profile_connects_through_the_workspace() {}
#[tokio::test] async fn an_unknown_profile_id_is_an_error() {}
#[tokio::test] async fn a_circular_jump_chain_is_an_error_before_any_connection_starts() {}
#[tokio::test] async fn send_bytes_reaches_every_listed_session() {}
#[tokio::test] async fn a_dropped_ssh_session_gets_the_stopped_block_and_can_restart_keeping_its_buffer() {
    // server closes: StateChanged Stopped; terminal text contains the Dart "Session stopped" heading.
    // restart_session(id): Connected again; text still contains output from before the drop.
}
#[tokio::test] async fn auto_close_emits_closed_after_stopped() {}
#[tokio::test] async fn session_logging_writes_under_the_logs_folder_setting() {
    // logs_folder set to a temp dir: log_path(id) starts with <dir>\nexus\<today>\session_.
}
#[tokio::test] async fn logging_is_off_when_either_switch_is_off() {}
#[tokio::test] async fn save_output_writes_the_whole_buffer() {
    // file name starts with "terminal_"; content contains scrollback text.
}
#[tokio::test] async fn close_session_emits_closed_and_forgets_the_session() {}
#[tokio::test] async fn scrollback_is_clamped_to_the_dart_bounds() {}
```

- [ ] **Step 2: Run** `cargo test -p nexus-core --test workspace`. Expected: compile failure.
- [ ] **Step 3: Implement.** Copy the "Session stopped" block text from the Dart source. Pump the terminal's reply receiver into the current `ConnectionHandle`, so a restart only swaps the connection.
- [ ] **Step 4: Run** `cargo test -p nexus-core`. Expected: PASS for the whole crate.
- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core
git commit -m "feat(core): Workspace, the UI-free action surface"
```

---

### Task 16: Headless example and a bare terminal window

**Files:**
- Create: `crates/nexus-core/examples/headless_local.rs`, `crates/nexus-app/src/terminal_element.rs`, `crates/nexus-app/src/key_map.rs`
- Modify: `crates/nexus-app/src/main.rs`, `README.md` (create if missing: build prerequisites and the two commands below)

**Interfaces:**
- Consumes: `nexus_core::workspace::*`, `terminal::{frame::*, input::*, actor::TerminalHandle}`.
- Produces (used by Plan 1B):

```rust
// key_map.rs
pub fn key_input_from_keystroke(keystroke: &gpui::Keystroke) -> Option<nexus_core::terminal::input::KeyInput>;

// terminal_element.rs
pub struct TerminalMetrics { pub cell_width: gpui::Pixels, pub cell_height: gpui::Pixels }
pub fn measure_cell(window: &mut gpui::Window, font_family: &str, font_size: f32, line_height: f32) -> TerminalMetrics;
pub fn grid_size(bounds: gpui::Size<gpui::Pixels>, padding: gpui::Pixels, metrics: &TerminalMetrics) -> (u16, u16);
/// Paints one frame: cell backgrounds, text runs, block cursor (filled when focused, 1 px outline when not).
pub fn terminal_element(frame: std::sync::Arc<nexus_core::terminal::frame::Frame>,
                        colors: nexus_core::terminal::theme::TerminalColors,
                        metrics: TerminalMetrics, focused: bool) -> impl gpui::IntoElement;
```

The names and the core-facing types above are fixed. A gpui-facing parameter list may gain a context argument (`&mut gpui::App` or similar) where gpui 0.3.10 requires one.

- [ ] **Step 1: Write the example** `headless_local.rs`: start a `Workspace` on a temp home with `RejectAll`, open `sess_local_default` at 100x30, send `echo nexus-headless-ok\r`, wait up to 15 s for the text, print the screen, exit 0 (exit 1 on timeout).

- [ ] **Step 2: Run** `cargo run -p nexus-core --example headless_local`
Expected: output contains `nexus-headless-ok`; exit code 0.

- [ ] **Step 3: Write the failing tests** for the pure parts

```rust
// key_map.rs
#[test] fn printable_keys_carry_their_text() { /* "a" -> Key::Char('a') with text Some("a"); "shift-a" -> text Some("A") */ }
#[test] fn named_keys_map() { /* "enter", "tab", "backspace", "escape", "up", "pageup", "f5", "delete", "home" */ }
#[test] fn modifiers_map() { /* "ctrl-c" -> Char('c') with ctrl; "alt-left" -> Left with alt */ }

// terminal_element.rs
#[test]
fn grid_size_subtracts_padding_and_never_returns_zero() {
    let m = TerminalMetrics { cell_width: px(8.0), cell_height: px(17.5) };
    assert_eq!(grid_size(size(px(816.0), px(366.0)), px(8.0), &m), (100, 20));
    assert_eq!(grid_size(size(px(0.0), px(0.0)), px(8.0), &m), (1, 1));
}
```

- [ ] **Step 4: Run** `cargo test -p nexus-app`. Expected: compile failure.

- [ ] **Step 5: Implement the bare window.** `main.rs` starts a `Workspace` on `AppPaths::from_env()` with `RejectAll`, opens `sess_local_default`, and shows one window whose whole content is the terminal with 8 px padding: frames painted by `terminal_element`, key presses forwarded through `key_input_from_keystroke`, pasted text through `TerminalHandle::paste`, wheel through `TerminalHandle::wheel`, and the grid recomputed with `grid_size` whenever the window size changes. Font family, size and line height come from settings. Redraw when a `FrameReady` event arrives. The row height is an integer number of pixels and cell backgrounds are painted without anti-aliasing, as in the Dart painter. With `--smoke`, send `echo nexus-smoke-ok\r`, wait up to 20 s for it in `read_text`, print `smoke ok`, and quit with exit code 0 (1 on timeout).

- [ ] **Step 6: Verify**

Run: `cargo test --workspace`
Expected: PASS.

Run: `cargo build --release -p nexus-app` then `target\release\nexus-app.exe --smoke`
Expected: prints `smoke ok`; exit code 0.

Run: `target\release\nexus-app.exe` without arguments, capture the window to a PNG, and look at it.
Expected: a PowerShell prompt in the settings font on background `#0D0E12`, with a visible block cursor. Type `dir` and Enter: a directory listing appears and the window scrolls. Resize the window: the prompt reflows.

- [ ] **Step 7: Commit**

```bash
git add -A
git commit -m "feat: headless example and a bare ghostty-vt terminal window"
```
