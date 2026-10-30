# NexusFX Rust (`nexus_fx-rs`) — Phase 2: Terminal Engine & Nexus Workspace Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement the Phase 2 Terminal Engine and Nexus Workspace for `nexus_fx-rs`, including 3 terminal theme modes (`matchAppTheme`, `light`, `solarizedLight`) + 256-color/RGB ANSI resolution, `SshLogService` (with ANSI stripping), `SshTunnelManager` (jump host connection multiplexing & Dynamic Port Forwarding lease tracking), `TerminalBuffer` (`vt100` parser + prompt detection + one-shot `login_script` + `fallback_host` failover + Local PTY via `portable-pty` and SSH via `russh`), and the full `NexusWorkspaceView` (Left/Right split view, Broadcast Command Bar with mandatory `FuzzySearchableDropdown`, and command history navigation).

**Architecture:**
- **Terminal Theme Layer (`src/theme/terminal_theme.rs`):** Maps `NexusTerminalThemeMode` + `AppPalette` into a 16-color + 256-color + 24-bit RGB `TerminalPalette` and resolves `vt100::Color` values.
- **SSH Log & Tunnel Services (`src/services/ssh_log_service.rs`, `src/services/ssh_tunnel_manager.rs`):** `SshLogService` strips ANSI escape sequences and writes timestamped session logs (`logs/ssh_<session>_<timestamp>.log`). `SshTunnelManager` deduplicates jump host connections by `(jump_host, jump_port, jump_username, auth_fingerprint)` and manages reference-counted leases (`TunnelLease`).
- **Terminal Session Engine (`src/services/terminal_session.rs`):** Wraps `vt100::Parser` in `TerminalBuffer` with scrollback, shell prompt detection (`is_shell_prompt`), one-shot `login_script` execution (`login_script_executed` guard), `select_connect_hosts` fallback failover, `LocalShellRunner` (`portable-pty`), and `SshRunner` (`russh` with `ring` crypto backend).
- **Nexus Workspace UI (`src/ui/nexus_workspace_view.rs`, `src/ui/main_workspace.rs`, `src/ui/settings_view.rs`):** Upgrades `NexusPaneState` with live `TerminalSessionHandle` instances per tab, broadcast target `FuzzyDropdownState<BroadcastTarget>`, command history (`Up`/`Down` with draft preservation), and GPUI terminal viewport rendering.

**Tech Stack:**
- Rust 2024 (`gpui-pre = "=0.3.10"`, `gpui-pre-platform = "=0.3.10"`)
- `vt100 = "0.18"`
- `portable-pty = "0.9"`
- `russh = { version = "0.65", default-features = false, features = ["flate2", "ring", "rsa"] }`
- `tokio = { version = "1.43", features = ["rt-multi-thread", "sync", "net", "time", "io-util", "macros"] }`
- `regex = "1.11"`

---

## File Structure

- **Modify:**
  - `Cargo.toml` — Add `vt100`, `portable-pty`, `russh`, `tokio`, `regex`.
  - `src/theme/mod.rs` — Export `pub mod terminal_theme;`.
  - `src/services/mod.rs` — Export `pub mod ssh_log_service;`, `pub mod ssh_tunnel_manager;`, `pub mod terminal_session;`.
  - `src/services/settings_service.rs` & `src/state/settings_store.rs` — Add `terminal_theme_mode: NexusTerminalThemeMode` and `ssh_logging_enabled: bool` persistence.
  - `src/ui/settings_view.rs` — Add `FuzzyDropdownState<NexusTerminalThemeMode>` and SSH logging toggle.
  - `src/ui/nexus_workspace_view.rs` — Upgrade `ConnectedTerminalTab` & `NexusPaneState` with `TerminalSessionHandle`, `BroadcastTarget`, `FuzzyDropdownState<BroadcastTarget>`, command history navigation, and GPUI terminal grid + broadcast bar rendering.
  - `src/ui/main_workspace.rs` — Wire terminal theme selection, SSH logging toggle, and broadcast bar actions.
- **Create:**
  - `src/theme/terminal_theme.rs` — `NexusTerminalThemeMode`, `TerminalPalette`, and `resolve_vt_color`.
  - `src/services/ssh_log_service.rs` — `strip_ansi`, `SshSessionLogger`, and `SshLogService`.
  - `src/services/ssh_tunnel_manager.rs` — `TunnelKey`, `TunnelLease`, and `SshTunnelManager`.
  - `src/services/terminal_session.rs` — `TerminalBuffer`, `TerminalCellSnapshot`, `is_shell_prompt`, `select_connect_hosts`, `LocalShellRunner`, `SshRunner`, and `TerminalSessionHandle`.

---

### Task 1: Dependencies & Terminal Theme Engine (`src/theme/terminal_theme.rs`)

**Files:**
- Modify: `Cargo.toml`
- Modify: `src/theme/mod.rs`
- Create: `src/theme/terminal_theme.rs`
- Modify: `src/services/settings_service.rs`
- Modify: `src/state/settings_store.rs`

- [ ] **Step 1: Add Phase 2 crates to `Cargo.toml`**
  Add `vt100 = "0.18"`, `portable-pty = "0.9"`, `russh = { version = "0.65", default-features = false, features = ["flate2", "ring", "rsa"] }`, `tokio = { version = "1.43", features = ["rt-multi-thread", "sync", "net", "time", "io-util", "macros"] }`, and `regex = "1.11"`.

- [ ] **Step 2: Write unit tests for `NexusTerminalThemeMode`, `TerminalPalette`, and `resolve_vt_color` in `src/theme/terminal_theme.rs`**
  Test:
  - All 3 `NexusTerminalThemeMode` modes (`MatchAppTheme`, `Light`, `SolarizedLight`) produce expected background/foreground/cursor colors.
  - `resolve_vt_color` resolves `vt100::Color::Default`, `vt100::Color::Idx(0..=15)`, `vt100::Color::Idx(16..=231)` (6x6x6 cube), `vt100::Color::Idx(232..=255)` (grayscale ramp), and `vt100::Color::Rgb(r, g, b)`.
  - `SettingsService` persists and loads `terminal_theme_mode` and `ssh_logging_enabled`.

- [ ] **Step 3: Implement `src/theme/terminal_theme.rs` and update `SettingsService` & `SettingsStore`**
  Run `cargo test --lib --no-default-features` and verify tests pass.

- [ ] **Step 4: Commit Task 1**
  `git commit -m "feat(theme): add NexusTerminalThemeMode, TerminalPalette, and 256-color/RGB ANSI resolver"`

---

### Task 2: SSH Log Service & Jump Host Tunnel Manager (`src/services/ssh_log_service.rs`, `src/services/ssh_tunnel_manager.rs`)

**Files:**
- Modify: `src/services/mod.rs`
- Create: `src/services/ssh_log_service.rs`
- Create: `src/services/ssh_tunnel_manager.rs`

- [ ] **Step 1: Write unit tests for `strip_ansi` and `SshLogService` in `src/services/ssh_log_service.rs`**
  Test:
  - `strip_ansi` removes CSI color codes (`\x1b[31m`, `\x1b[1;32m`, `\x1b[0m`), cursor moves (`\x1b[2J`, `\x1b[H`), and OSC sequences (`\x1b]0;title\x07`) while preserving plain text and newlines.
  - `SshSessionLogger` creates a timestamped log file in a temp directory, writes header metadata (`Session`, `Host`, `JumpHost`, `Started`), appends stripped output chunks, and writes a footer on `close()`.

- [ ] **Step 2: Write unit tests for `SshTunnelManager` in `src/services/ssh_tunnel_manager.rs`**
  Test:
  - `TunnelKey::from_route` produces identical keys for two target sessions sharing the same jump host `(host, port, username, auth_fingerprint)` and distinct keys when any field differs.
  - Acquiring two leases for the same `TunnelKey` increments `ref_count` to 2 and reuses the same `tunnel_id` (and same allocated local port in `DynamicPortForwarding` mode).
  - Releasing one lease decrements `ref_count` to 1 (tunnel remains active); releasing the second lease drops `ref_count` to 0 and removes the tunnel entry.

- [ ] **Step 3: Implement `src/services/ssh_log_service.rs` and `src/services/ssh_tunnel_manager.rs`**
  Run `cargo test --lib --no-default-features` and verify all tests pass.

- [ ] **Step 4: Commit Task 2**
  `git commit -m "feat(services): add SshLogService with ANSI stripper and SshTunnelManager with lease ref-counting"`

---

### Task 3: Terminal Session Engine (`src/services/terminal_session.rs`)

**Files:**
- Modify: `src/services/mod.rs`
- Create: `src/services/terminal_session.rs`

- [ ] **Step 1: Write unit tests for `TerminalBuffer`, `is_shell_prompt`, one-shot `login_script`, and `select_connect_hosts` in `src/services/terminal_session.rs`**
  Test:
  - `TerminalBuffer::feed_bytes` parses ANSI sequences (`\x1b[32mREADY\x1b[0m\r\nroot@node1:~# `) into cells with accurate foreground color, cursor position, and visible lines.
  - `is_shell_prompt` detects standard prompts (`root@host:~# `, `user@box:~$ `, `PS C:\Dev> `, `Router> `, `Switch% `) and rejects non-prompt lines (`Connecting to 10.0.0.1...`).
  - One-shot `login_script` triggers exactly once when the first shell prompt appears and never re-triggers on subsequent prompts.
  - `select_connect_hosts` returns `[host, fallback_host]` when `fallback_host` is non-empty and `[host]` otherwise; `connect_with_fallback` falls back to `fallback_host` when primary fails.

- [ ] **Step 2: Implement `src/services/terminal_session.rs` (`TerminalBuffer`, `LocalShellRunner` with `portable-pty`, `SshRunner` with `russh`, and `TerminalSessionHandle`)**
  Run `cargo test --lib --no-default-features` and verify all tests pass.

- [ ] **Step 3: Commit Task 3**
  `git commit -m "feat(terminal): add TerminalBuffer (vt100), prompt detector, one-shot login_script, fallback host, and PTY/SSH runners"`

---

### Task 4: Nexus Workspace Split View, Broadcast Bar & GPUI Terminal Grid (`src/ui/nexus_workspace_view.rs`, `src/ui/settings_view.rs`, `src/ui/main_workspace.rs`)

**Files:**
- Modify: `src/ui/nexus_workspace_view.rs`
- Modify: `src/ui/settings_view.rs`
- Modify: `src/ui/main_workspace.rs`

- [ ] **Step 1: Write unit tests for `NexusPaneState` broadcast targets, command history navigation, and split view in `src/ui/nexus_workspace_view.rs`**
  Test:
  - `BroadcastTarget` dropdown (`FuzzyDropdownState<BroadcastTarget>`) includes `AllConnectedSessions`, `ActiveLeftAndRightSplitPanes`, and individual open tabs.
  - Command history navigation (`history_up` / `history_down`) preserves the in-progress draft input when pressing `Up` and restores it when pressing `Down` past the latest entry; max 200 deduplicated entries.
  - `dispatch_broadcast_command` sends `command + "\n"` to all matching tabs according to the selected `BroadcastTarget`, records the command in history, and clears `broadcast_command`.

- [ ] **Step 2: Implement upgraded `src/ui/nexus_workspace_view.rs`, `src/ui/settings_view.rs`, and `src/ui/main_workspace.rs`**
  - Render the terminal character grid + cursor + connection status badge + scrollback indicator in `nexus_workspace_view::gpui_view`.
  - Render the bottom Broadcast Command Bar with `render_fuzzy_dropdown_display(&state.broadcast_target_dropdown, ...)` and Send button.
  - Add `FuzzyDropdownState<NexusTerminalThemeMode>` and SSH Session Logging toggle to `SettingsView`.

- [ ] **Step 3: Run full verification (`cargo test` and `cargo build`)**
  - Run `cargo test --no-default-features`
  - Run `cargo test`
  - Run `cargo build`
  Confirm 0 errors and 0 warnings.

- [ ] **Step 4: Commit Task 4**
  `git commit -m "feat(ui): upgrade NexusWorkspaceView with live VT100 grid, Broadcast Command Bar, and command history"`
