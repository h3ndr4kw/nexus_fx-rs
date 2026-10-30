# NexusFX Rust (`nexus_fx-rs`) — Phase 2 Design Specification: Terminal Engine & Nexus Workspace

**Date:** 2026-10-30
**Target Project Directory:** `c:\Dev\projects\nexus_fx-rs`
**Reference Flutter Project:** `c:\Dev\projects\nexus_fx` (`ssh_service.dart`, `ssh_tunnel_manager.dart`, `ssh_log_service.dart`, `nexus_screen.dart`)
**Stack Additions:** `vt100 = "0.18"`, `portable-pty = "0.9"`, `russh = { version = "0.65", default-features = false, features = ["flate2", "ring", "rsa"] }`, `tokio = { version = "1.0", features = ["rt-multi-thread", "net", "time", "sync", "macros", "io-util"] }`, `regex = "1"`

---

## 1. Overview & Goals

**Phase 2** upgrades the `Nexus` workspace tab in `nexus_fx-rs` from a route-inspection shell into a full **Terminal Emulator, Local OS ConPTY/PTY Runner, Multi-Hop SSH & Multiplexed Tunnel Engine, Session Logger, and Multi-Tab Broadcast Workspace**.

### In-Scope Features
1. **Terminal State Machine & Theme Helper (`vt100` + `TerminalThemeHelper`):**
   - Full VT100/ANSI escape sequence parsing (`vt100::Parser`) with configurable dimensions (`rows`, `cols`) and scrollback buffer (`scrollback_lines` from `SessionProfile`).
   - Support for the 4 terminal color modes from `nexus_fx`: `FollowAppTheme`, `ClassicDark`, `HighContrast`, and `MatrixGreen`, mapping ANSI 16, 256-color, and 24-bit TrueColor cells to RGB hex values.
   - Shell prompt detection (`$`, `#`, `>`, `%`) to trigger automatic execution of `SessionProfile::login_script` lines once the remote or local shell prompt is ready.
2. **Session Logging Service (`SshLogService` & `SshSessionLogger`):**
   - Strips ANSI escape codes (`\x1B\[[0-?]*[ -/]*[@-~]`) before writing output to disk.
   - Formats explicit command markers (`\r\n[CMD] <command>\r\n`) and generates timestamped log file paths (`logs/<YYYY-MM-DD>/<session_name>_<YYYY-MM-DD_HH-mm-ss>.log`) when `enable_session_logging` is enabled.
3. **SSH Tunnel & Lease Manager (`SshTunnelManager`):**
   - Tracks master jump-host connections keyed by `TunnelKey { host, port, username }` and active channel leases (`TunnelLease`).
   - Supports both `TunnelMode::Multiplexed` (reusing an active master jump-host entry across multiple target sessions and reference-counting active leases) and `TunnelMode::Dedicated` (isolated jump-host connection per tab).
4. **Local PTY (`portable-pty`) & SSH (`russh`) Session Backends:**
   - **Local Shell:** Spawns native OS shells (`powershell.exe` on Windows, `$SHELL` or `/bin/sh` on Unix) via `portable-pty`.
   - **SSH Client:** Uses `russh` (with `ring` crypto backend, requiring no external CMake/NASM on Windows) supporting password and private-key authentication, automatic fallback to `fallback_host` when primary `host` connection fails, and direct TCP/IP channel forwarding (`channel_open_direct_tcpip`) over Jump Hosts.
5. **Interactive Nexus Workspace (`NexusWorkspaceView`):**
   - Multi-tab terminal management across Left and Right Split panes (tab switching, moving tabs between panes, closing tabs, and auto-closing on disconnect when `nexus_auto_close_tab_on_disconnect` is enabled).
   - **Broadcast Command Bar:** Uses mandatory `FuzzySearchableDropdown<BroadcastTarget>` (`All`, `Left`, `Right`, `Custom`), command history navigation (`Up` / `Down` arrows with draft preservation), and parallel command dispatch to all targeted tabs.

---

## 2. Architecture & Module Structure

```text
c:\Dev\projects\nexus_fx-rs\src\
├── theme/
│   ├── app_theme.rs
│   └── terminal_theme.rs            # NEW: NexusTerminalThemeMode, TerminalPalette, ANSI color resolver
├── services/
│   ├── session_manager.rs
│   ├── settings_service.rs
│   ├── ssh_log_service.rs           # NEW: SshLogService, SshSessionLogger, strip_ansi
│   ├── ssh_tunnel_manager.rs        # NEW: TunnelKey, TunnelLease, SshTunnelManager
│   └── terminal_session.rs          # NEW: TerminalBuffer, StyledTerminalCell, TerminalSession, LocalShellRunner, SshRunner
└── ui/
    └── nexus_workspace_view.rs      # UPDATED: Terminal grid view, BroadcastTarget FuzzySearchableDropdown, command history & split controls
```

---

## 3. Component Specifications

### 3.1 `TerminalThemeHelper` (`src/theme/terminal_theme.rs`)
- **`NexusTerminalThemeMode`:**
  - `FollowAppTheme` — derives background, foreground, cursor, and accent colors from the active `AppPalette`.
  - `ClassicDark` — background `0x0C0C0C`, foreground `0xCCCCCC`, cursor `0xFFFFFF`.
  - `HighContrast` — background `0x000000`, foreground `0xFFFFFF`, cursor `0x00FF00`.
  - `MatrixGreen` — background `0x050A05`, foreground `0x00FF41`, cursor `0x00FF41`.
- **`resolve_vt_color(color: vt100::Color, is_fg: bool, palette: &TerminalPalette) -> u32`:**
  - Maps `vt100::Color::Default`, `vt100::Color::Idx(0..=255)`, and `vt100::Color::Rgb(r, g, b)` to `u32` RGB hex values.

### 3.2 `SshLogService` & `SshSessionLogger` (`src/services/ssh_log_service.rs`)
- **`strip_ansi(input: &str) -> String`:**
  - Removes CSI ANSI escape sequences matching `\x1B\[[0-?]*[ -/]*[@-~]`.
- **`SshSessionLogger`:**
  - Can operate backed by a file (`PathBuf`) or an in-memory buffer (for deterministic unit testing).
  - `write_output(&mut self, raw: &str)` sanitizes `raw` via `strip_ansi` and appends non-empty text.
  - `log_command(&mut self, cmd: &str)` sanitizes and trims `cmd`, appending `\r\n[CMD] {clean}\r\n` if non-empty.

### 3.3 `SshTunnelManager` (`src/services/ssh_tunnel_manager.rs`)
- **`TunnelKey`:** `{ host: String, port: u16, username: String }`.
- **`TunnelLease`:** `{ lease_id: String, key: TunnelKey, target_host: String, target_port: u16, mode: TunnelMode, is_active: bool }`.
- **Lease Lifecycle:**
  - `acquire_lease(jump_host, jump_port, jump_username, target_host, target_port, mode) -> TunnelLease`
  - In `TunnelMode::Multiplexed`, multiple leases share the same `TunnelKey` master entry.
  - `release_lease(lease_id: &str)` marks the lease inactive and removes the master entry only when zero active leases remain for that `TunnelKey`.

### 3.4 `TerminalBuffer` & `TerminalSession` (`src/services/terminal_session.rs`)
- **`TerminalBuffer`:**
  - Wraps `vt100::Parser`.
  - `new(rows: u16, cols: u16, scrollback_lines: usize)`
  - `process_bytes(&mut self, bytes: &[u8])`
  - `resize(&mut self, rows: u16, cols: u16)`
  - `visible_lines(&self) -> Vec<String>` and `styled_grid(&self, palette: &TerminalPalette) -> Vec<Vec<StyledTerminalCell>>`
  - `cursor_position(&self) -> (u16, u16)`
- **Prompt Detection & Login Script Execution:**
  - `is_shell_prompt(buffer_tail: &str) -> bool`: trims trailing whitespace and checks if the last non-empty line ends with `$`, `#`, `>`, or `%` (excluding banner lines).
  - When a `TerminalSession` transitions into connected state and receives output whose tail matches `is_shell_prompt`, any pending `login_script` lines are sent sequentially (terminated with `\r\n`) and cleared so they only execute once per connection.
- **Fallback Host Resolution (`select_connect_hosts`):**
  - Returns `vec![(host, port), (fallback_host, port)]` when `fallback_host` is non-empty, allowing `SshRunner` to automatically retry against `fallback_host` if the primary host fails.

### 3.5 `NexusWorkspaceView` & Broadcast Command Bar (`src/ui/nexus_workspace_view.rs`)
- **`BroadcastTarget` Enum:**
  - `All` (`"All Connected Tabs"`)
  - `Left` (`"Left Pane Tabs"`)
  - `Right` (`"Right Split Pane Tabs"`)
  - `Custom` (`"Custom Selected Tabs"`)
  - Selected via mandatory `FuzzyDropdownState<BroadcastTarget>`.
- **Command History State:**
  - `command_history: Vec<String>`, `history_index: Option<usize>`, `command_draft: String`.
  - `history_up(&mut self, current_input: &str) -> String`: saves `current_input` to `command_draft` when entering history mode, then steps backward through `command_history`.
  - `history_down(&mut self) -> String`: steps forward through `command_history`, restoring `command_draft` when moving past the newest entry.
- **Broadcast Execution (`send_command`):**
  - Sends `format!("{}\r\n", cmd)` to all target tabs matching `BroadcastTarget` (and `selected_tab_ids` when `Custom`), logs `[CMD]` to each tab's `SshSessionLogger` if logging is enabled, and appends `cmd` to `command_history` (avoiding consecutive duplicates).

---

## 4. Testing Strategy (`cargo test`)

1. **`theme::terminal_theme::tests`:** Verify all 4 `NexusTerminalThemeMode` palettes and `resolve_vt_color` for default, indexed (ANSI 16 & 256 cube/grayscale), and RGB colors.
2. **`services::ssh_log_service::tests`:** Verify `strip_ansi` strips colour/cursor CSI codes while preserving plain text, and verify `SshSessionLogger` writes sanitized output and `[CMD]` entries.
3. **`services::ssh_tunnel_manager::tests`:** Verify `Multiplexed` lease sharing across multiple tabs on the same Jump Host and master cleanup only when the last lease is released, vs `Dedicated` mode isolation.
4. **`services::terminal_session::tests`:** Verify `TerminalBuffer` ANSI parsing, cursor positioning, resize, prompt detection (`is_shell_prompt`), one-shot `login_script` triggering on prompt, and primary-to-fallback host failover list generation.
5. **`ui::nexus_workspace_view::tests`:** Verify `BroadcastTarget` filtering (`All`, `Left`, `Right`, `Custom`), command history `Up`/`Down` navigation with draft restoration, and tab move/close between Left and Right split panes.
