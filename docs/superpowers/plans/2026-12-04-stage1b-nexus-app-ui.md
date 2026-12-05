# Stage 1B: nexus-app UI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the Stage 1 UI of NexusFX on `nexus-core`: app shell, Sessions and Properties dialogs, host-key dialog, the Nexus tab with tabs, split and a full terminal, so a user can open the app, pick a session, connect and work, looking and behaving like the Dart app.

**Architecture:** Part A (Tasks 1–6) closes the core items Stage 1A handed over (`docs/superpowers/plans/2026-12-01-stage1a-handoff.md`). Part B (Tasks 7–23) rebuilds `crates/nexus-app` as small gpui components. Every rule that can be stated without gpui (shortcut routing, fuzzy score, tab bookkeeping, sessions-list navigation, Properties validation, box-drawing geometry, selection gestures) lives in a plain module with unit tests; the gpui views are thin and are checked side by side with the running Dart app.

**Tech Stack:** Rust 1.99 (edition 2024), gpui-pre 0.3.10, gpui-component 0.8.1, nexus-core (Stage 1A), tokio.

**Spec:** `docs/superpowers/specs/2026-11-28-nexus-fx-rs-parity-architecture-and-stage1-design.md` (Indonesian), sections 5.5, 7.1, 7.2, 7.3, 7.5, 8, 9. Also read the 1A handoff named above: its "Must do" list is Part A plus Tasks 19–22, and its rulings still hold.

## Global Constraints

- Everything in the Stage 1A plan's Global Constraints still holds (target, versions, data root, atomic writes, tests on temp roots only).
- **Dart reference is commit `313ba7f`, not the working tree** of `C:\Dev\projects\nexus_fx` (that checkout is ahead, at `ace5396`, and e.g. replaces the "Session stopped" block with an overlay). Read sources with `git -C C:\Dev\projects\nexus_fx show 313ba7f:<path>`. Where a size, colour, string, key or rule in this plan disagrees with that source, the source is right: use its value and say so in the commit message.
- `gpui-component = "0.8.1"` (it pins `gpui-pre =0.3.10`). Use it for text input, virtual lists, scrollbars, popovers and tooltips, restyled to Dart; write a component yourself when it cannot be made to look like Dart.
- `nexus-core` gains no gpui or UI dependency. No logic reachable only through UI state: an action the UI performs on sessions goes through `Workspace` or `SessionManager`.
- No fake controls: no text field without cursor/selection/clipboard, no button or menu item without an action. Menu items and buttons for Stage 2–4 features are not shown (spec 7.5).
- Fields Dart only stores (Reconnect automatically + Interval + Limit, Tunnel Mode, Custom Font Size, Login Scripts, Enable Web + Web URL) are shown and saved, with no runtime effect.
- Global shortcuts do nothing while a modal dialog is open.
- Icons: Material Icons as SVG files under `crates/nexus-app/assets/icons/`, with the Apache-2.0 licence file next to them. Dart's custom-painted sidebar/fullscreen icons (`sidebar_icon.dart`) are redrawn as paths.
- No animations (no sonar pulse, no popup/menu transitions); the tab status indicator is a plain 8 px dot.
- Each Part B task ends with a side-by-side check: run `cargo run -p nexus-app` and the Dart app at the same window size, compare the screen(s) the task touched, and record differences in `docs/superpowers/plans/2026-12-04-stage1b-visual-ledger.md` (fixed, or why not). Tasks name what to compare.

## Review Focus

Inputs the spec implies, a user will hit, and no feature test naturally covers; each has a test in the task named.

1. A tab closed while its host-key dialog is open: the dialog goes away, and nothing is saved to `known_hosts.json` (Tasks 3 and 16).
2. A split pane dragged or window resized until a pane is smaller than one cell: the remote keeps its last size and the scrollback is not reflowed into one column (Task 19).
3. A modal dialog open (Sessions, Properties, confirm) while the user presses a global shortcut such as Ctrl+B or Alt+1: nothing happens behind the dialog (Task 10).
4. Deleting a session that other sessions use as jump host, from the Sessions dialog: confirmation shown, dependants switched to Direct, the list refreshed (Task 13).
5. The first-run import failed and the user changes a setting before retrying: the next start still offers the import (Task 1).

---

## Part A: core items handed over by Stage 1A

### Task 1: First-run import that can be retried

**Files:**
- Modify: `crates/nexus-core/src/paths.rs`, `crates/nexus-core/src/workspace.rs`
- Test: `crates/nexus-core/src/paths.rs` (tests module), `crates/nexus-core/tests/workspace.rs`

**Interfaces:**
- Consumes: `AppPaths::import_from_dart_if_first_run`, `fsio::write_atomic`.
- Produces: `pub const IMPORT_MARKER: &str = ".import-complete";` in `paths`; `AppPaths::import_marker(&self) -> PathBuf` (`<data_root>\.import-complete`); `Workspace::first_run_import(&self) -> FirstRunImport` (now returns an owned clone; derive `Clone` on `FirstRunImport`); `Workspace::retry_first_run_import(&self) -> FirstRunImport`, which re-runs the import and, on success, reloads settings, sessions and known hosts from disk.

Rule: the import is complete when the marker exists. Root missing → import as today, write the marker last (inside staging, so the rename publishes it). Root present but marker missing → copy only the Dart files whose destination does not exist yet, then write the marker; a destination that already exists is never overwritten. Root present without marker and Dart folder absent → write the marker. Stale `.nexus_fx-rs.importing-*` siblings of the data root (any pid) are removed before importing.

- [ ] **Step 1: Write the failing tests** in `paths.rs`:

```rust
#[test]
fn a_write_after_a_failed_import_does_not_block_the_retry() {
    // Dart folder holds sessions.json; data root created by a settings write only.
    let (paths, _t) = temp_paths_with_dart(&[("sessions.json", "{\"version\":1}")]);
    crate::fsio::write_atomic(&paths.settings_file(), b"app_theme: nord\n").unwrap();
    let outcome = paths.import_from_dart_if_first_run();
    assert!(matches!(outcome, FirstRunImport::CopiedFromDart(ref v) if v.len() == 1));
    assert_eq!(std::fs::read_to_string(paths.settings_file()).unwrap(), "app_theme: nord\n");
    assert!(paths.import_marker().exists());
}

#[test]
fn a_completed_import_is_not_repeated() { /* marker present → AlreadyInitialised, Dart file changes not copied */ }

#[test]
fn stale_staging_folders_from_killed_runs_are_removed() { /* create .nexus_fx-rs.importing-999 → gone after import */ }
```

and in `tests/workspace.rs`: `retry_reloads_sessions_after_a_successful_retry` (lock a Dart `sessions.json` open for exclusive access so the first import fails, release it, call `retry_first_run_import`, assert the Dart session is in `sessions().lock().sessions()`).

- [ ] **Step 2: Run** `cargo test -p nexus-core import` — expect FAIL (no `import_marker`).
- [ ] **Step 3: Implement** the rule above and the two `Workspace` methods.
- [ ] **Step 4: Run** `cargo test -p nexus-core` — expect PASS, including all 1A tests.
- [ ] **Step 5: Commit** `fix(core): first-run import completes with a marker and can be retried`.

### Task 2: Local writes and session lifecycle rules

**Files:**
- Modify: `crates/nexus-core/src/terminal/actor.rs`, `crates/nexus-core/src/workspace.rs`, `crates/nexus-core/src/connection/ssh.rs`, `crates/nexus-core/src/connection/local.rs`
- Test: `crates/nexus-core/tests/workspace.rs`

**Interfaces:**
- Consumes: `TerminalHandle`, `Workspace`, `SESSION_STOPPED_BLOCK`.
- Produces:
  - `TerminalHandle::feed_local(&self, bytes: Vec<u8>)`: writes to the screen without passing the output taps (Dart `writeLocal`).
  - `Workspace::write_local(&self, id: SessionId, text: &str)`.
  - `WorkspaceError::NotStopped(SessionId)`; `restart_session` returns it unless the status is `Stopped` or `Failed`. Before relaunching it writes, through `write_local`, Dart's `"\r\n\x1b[?25h\x1b[33m[SYS] Restarting session to {host}...\x1b[0m\r\n"` where `{host}` is the profile's host (the `[?25h` is in the reference `ssh_tab_view.dart` `_restartSession` at `313ba7f`; check it).
  - `Workspace::close_all_and_flush(&self) -> impl Future<Output = ()>`: closes every open session and waits, bounded as `close_session_and_flush`, for all of them together.
  - After `Closed { id }` is emitted, no `FrameReady`/`StateChanged` for that id is emitted (clear the terminal's wake callback in `detach`, and drop status events for unknown ids).
  - The "Session stopped" block is written with `feed_local` (not logged). Progress lines Dart's `_log` does not put on screen (check `ssh_service.dart` `_log` at `313ba7f`: which colours reach the terminal) are not written to the terminal.

- [ ] **Step 1: Write the failing tests** in `tests/workspace.rs`:
  - `restart_is_refused_while_connected`: open the local session, wait for `Connected`, `restart_session` → `Err(WorkspaceError::NotStopped(_))`.
  - `restart_after_stop_writes_the_sys_line`: local shell, send `exit\r`, wait for `Stopped`, restart, the screen contains `[SYS] Restarting session to `.
  - `stopped_block_is_on_screen_but_not_in_the_log`: after `exit`, screen text contains `Session stopped`; after `close_session_and_flush`, the log file does not.
  - `no_frame_ready_after_closed`: subscribe, close, keep feeding the terminal handle you cloned earlier for 200 ms; no event for that id after `Closed`.
  - `close_all_and_flush_closes_every_session`: open two local sessions, call it, `open_sessions()` is empty and both log files end with their flushed output.
- [ ] **Step 2: Run** `cargo test -p nexus-core --test workspace` — expect the five to FAIL.
- [ ] **Step 3: Implement** the items listed in Produces.
- [ ] **Step 4: Run** `cargo test -p nexus-core` — expect PASS.
- [ ] **Step 5: Commit** `fix(core): restart only stopped sessions, local writes bypass the log, close_all_and_flush`.

### Task 3: Host-key prompts tied to a session and cancellable

**Files:**
- Modify: `crates/nexus-core/src/known_hosts.rs`, `crates/nexus-core/src/connection/ssh.rs`, `crates/nexus-core/src/workspace.rs`
- Test: `crates/nexus-core/src/known_hosts.rs` (tests), `crates/nexus-core/tests/ssh_direct.rs`

**Interfaces:**
- Consumes: `Prompter`, `HostKeyVerifier`, the connection's close path.
- Produces:
  - `HostKeyPrompt` gains `pub request: u64` (unique per prompt, from an `AtomicU64` in the verifier) and `pub session: Option<u64>` (the `SessionId.0` of the tab, `None` for callers outside a workspace).
  - `Prompter` gains `fn cancel(&self, request: u64) {}` (default empty).
  - `HostKeyVerifier::verify(&self, host, port, key_type, fingerprint, via, session: Option<u64>, cancel: tokio::sync::watch::Receiver<bool>) -> bool`. When `cancel` turns `true` while waiting, it calls `prompter.cancel(request)` and returns `false`; an answer arriving afterwards is ignored and nothing is saved.
  - `ConnectionHandle::close` sets the cancel signal of its connection (direct and both jump hops).

- [ ] **Step 1: Write the failing tests:**
  - In `known_hosts.rs`: `cancel_while_prompting_saves_nothing` — a test prompter that records `cancel` calls and holds its sender; start `verify`, flip the watch to `true`, assert `verify` returned `false`, `cancel` was called with the prompt's `request`, then send `TrustAlways` and assert `known_hosts.json` was not written.
  - `prompts_carry_the_session_and_distinct_requests` — two verifies → two prompts with different `request` and the given `session`.
  - In `tests/ssh_direct.rs`: `closing_during_the_host_key_prompt_ends_the_attempt` — connect to the test server with a holding prompter, `close()`, status ends `Failed` within 2 s and the prompter saw `cancel`.
- [ ] **Step 2: Run** `cargo test -p nexus-core cancel` — expect FAIL.
- [ ] **Step 3: Implement.** Keep 1A's in-flight de-duplication: a second verify for the same host/port/key joining an in-flight prompt also stops waiting when its own cancel fires, and the prompt is cancelled only when no waiter remains.
- [ ] **Step 4: Run** `cargo test -p nexus-core` — expect PASS.
- [ ] **Step 5: Commit** `feat(core): host-key prompts carry a request id and are cancelled with their session`.

### Task 4: Output stream for several consumers, and command logging

**Files:**
- Modify: `crates/nexus-core/src/terminal/actor.rs`, `crates/nexus-core/src/workspace.rs`
- Test: `crates/nexus-core/tests/workspace.rs`

**Interfaces:**
- Consumes: `TerminalHandle::on_output`, `SessionLogger::write_command`.
- Produces:
  - `TerminalHandle::add_output_tap(&self, tap: impl Fn(&[u8]) + Send + Sync + 'static) -> TapId` and `remove_output_tap(&self, id: TapId)`; `on_output` is removed (the session log becomes one tap). `pub struct TapId(u64)`.
  - `Workspace::subscribe_output(&self, id: SessionId) -> Option<tokio::sync::mpsc::UnboundedReceiver<String>>`: UTF-8-decoded output (same carry rule as the log tap); the tap is removed when the receiver is dropped (detected on the next send) or the session closes.
  - `Workspace::send_command(&self, ids: &[SessionId], command: &str)`: sends `command` + `"\r"` and calls `write_command(command)` on each session's logger. (Callers arrive in Stage 2–3; the UI does not call it in Stage 1.)

- [ ] **Step 1: Write the failing tests:** `two_output_subscribers_both_see_output` (local shell, two receivers, `echo` a split marker, both receive it, the log also has it); `send_command_writes_a_cmd_line_to_the_log` (log file contains Dart's `[CMD]` line format from `session_log.rs`); `dropped_subscriber_is_removed` (drop one receiver, output keeps flowing to the other and to the log).
- [ ] **Step 2: Run** `cargo test -p nexus-core --test workspace subscriber` — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p nexus-core` — expect PASS.
- [ ] **Step 5: Commit** `feat(core): multi-consumer output taps and logged commands`.

### Task 5: Blocking work off runtime threads; exit status; quieter frames

**Files:**
- Modify: `crates/nexus-core/src/connection/ssh.rs`, `crates/nexus-core/src/connection/keys.rs`, `crates/nexus-core/src/known_hosts.rs`, `crates/nexus-core/src/workspace.rs`, `crates/nexus-core/src/settings/mod.rs`, `crates/nexus-core/src/terminal/actor.rs`
- Test: same files' test modules, `crates/nexus-core/tests/ssh_direct.rs`

**Interfaces:**
- Produces: no new public items except `Workspace::save_output` staying `async` (now writes with `spawn_blocking`).

Items: (a) `load_key`'s encrypted-key KDF, `KnownHosts::trust`'s fsync inside russh's handler, `save_output`'s `fs::write`, and the settings fsync under its mutex all run under `tokio::task::spawn_blocking` (settings: clone the rendered text under the lock, write outside it, keep "memory follows disk only after a successful write"). (b) The SSH reader keeps reading after `Eof` until `ExitStatus`/`Close`, so the `Stopped` message carries the exit status the way Dart words it (check `ssh_service.dart`). (c) A key press whose encoding does not change the screen does not republish a frame.

- [ ] **Step 1: Write the failing tests:** `stopped_message_has_the_exit_status` (test server runs a shell that exits 3 → `Stopped { message }` contains Dart's exit wording with 3); `key_press_without_screen_change_publishes_no_frame` (count `on_frame` wakes around a key the shell ignores, e.g. F24, while visible: 0); `trust_does_not_block_the_runtime` (current-thread runtime; a `trust` running while a 10 ms interval ticks keeps ticking).
- [ ] **Step 2: Run** them — expect FAIL.
- [ ] **Step 3: Implement** (a)–(c).
- [ ] **Step 4: Run** `cargo test -p nexus-core` — expect PASS.
- [ ] **Step 5: Commit** `fix(core): blocking i/o off runtime threads, exit status after EOF, no idle frames`.

### Task 6: SSH banner timeout that waits for the user

**Files:**
- Modify: `crates/nexus-core/src/connection/ssh.rs`
- Test: `crates/nexus-core/tests/ssh_direct.rs`

**Interfaces:**
- Produces: `pub const BANNER_TIMEOUT: Duration = Duration::from_secs(10);` in `connection::ssh`.

Rule: after TCP connects, the attempt fails (and moves on to the fallback host, as any connect failure does) if the handshake has not reached host-key verification or authentication within `BANNER_TIMEOUT`. The clock is paused while a host-key prompt is open. Message: Dart's connect-timeout message from `ssh_connection_direct.dart`.

- [ ] **Step 1: Write the failing tests:** `a_port_that_never_sends_a_banner_fails` (a `TcpListener` that accepts and stays silent → `Failed` within 10–13 s; name both tests with `banner` so they can be run alone); `an_open_prompt_does_not_time_out` (holding prompter for 12 s, then `TrustOnce` → `Connected`).
- [ ] **Step 2: Run** `cargo test -p nexus-core --test ssh_direct banner` — expect FAIL.
- [ ] **Step 3: Implement** with a pausable deadline (the verifier reports prompt start/end to the attempt through a `watch` channel).
- [ ] **Step 4: Run** `cargo test -p nexus-core` — expect PASS.
- [ ] **Step 5: Commit** `fix(core): banner timeout that pauses during host-key prompts`.

---

## Part B: the app

Module layout of `crates/nexus-app/src/` after Part B (each file one component or one rule):

```
main.rs                 startup, window, exit
assets.rs               AssetSource for assets/icons/*.svg
theme/palette.rs        13 AppPalettes + derived colours (pure)
theme/mod.rs            Theme global, follow-app terminal colours
shell/root.rs           root view: title bar + sidebar + body + modal layer + toasts
shell/title_bar.rs      38 px bar, caption buttons, drag, double-click
shell/sidebar.rs        left sidebar, resize, keyboard nav
shell/placeholder.rs    File Explorer / Settings "not built yet" pages
shell/toast.rs          snackbars
widgets/dialog.rs       DraggableDialog + modal stack
widgets/menu.rs         popup menu (PaletteMenuItem look)
widgets/confirm.rs      confirmation dialog
widgets/field.rs        styled text input, checkbox, button
widgets/fuzzy.rs        fuzzy score (pure)
widgets/fuzzy_dropdown.rs
shortcuts.rs            global shortcut routing (pure)
palette/items.rs        palette entries and filtering (pure)
palette/view.rs         command palette + quick connect
sessions/list.rs        sessions-dialog list model and keys (pure)
sessions/dialog.rs      Sessions dialog view
sessions/menus.rs       its context menus
properties/form.rs      Properties form state and validation (pure)
properties/dialog.rs    Properties view
host_key.rs             host-key dialog + UiPrompter
nexus/tabs.rs           tab and pane bookkeeping (pure)
nexus/tab_strip.rs      strip, three styles
nexus/view.rs           Nexus page: panes, split, empty views
terminal/key_map.rs     (from 1A)
terminal/element.rs     painter (from 1A terminal_element.rs)
terminal/box_drawing.rs geometry for U+2500–259F (pure)
terminal/gestures.rs    mouse → selection requests (pure)
terminal/view.rs        one tab's terminal: input, zoom, menu, banners
```

### Task 7: App palettes and theme

**Files:**
- Create: `crates/nexus-app/src/theme/palette.rs`, `crates/nexus-app/src/theme/mod.rs`
- Modify: `crates/nexus-app/Cargo.toml` (add `gpui-component = "0.8.1"`; dev-dependency `gpui` with feature `test-support`), root `Cargo.toml` (`gpui-component` in workspace deps)
- Test: `crates/nexus-app/src/theme/palette.rs` (tests)

**Interfaces:**
- Consumes: `nexus_core::settings::{AppTheme, TerminalThemeMode}`, `nexus_core::terminal::theme::{TerminalColors, builtin_colors}`.
- Produces:
  - `pub struct Rgba8 { pub r: u8, pub g: u8, pub b: u8, pub a: u8 }` with `fn hsla(self) -> gpui::Hsla` and `fn with_alpha(self, a: f32) -> Rgba8`.
  - `pub struct AppPalette` with the ten base colours of `app_theme.dart` (`background, surface, primary, accent, text, title, input_border, error, success, warning`), `is_light`, and methods for every derived colour Dart has: `primary_text, surface_secondary, muted, on_primary, muted_text, dim_text(alpha), min_readable_text_alpha, input_outline, ink, adaptive(c)`; same contrast arithmetic as `AppContrast` (`ratio`, `min_alpha_for`, `toward_contrast`, minimums 4.5 and 3.0).
  - `pub fn palette(theme: AppTheme) -> &'static AppPalette` (lazily built, cached like Dart).
  - `pub fn follow_app_terminal_colors(p: &AppPalette) -> TerminalColors` (Dart `terminal_theme_helper.dart` FollowAppTheme rule).
  - `pub struct Theme { pub app: AppTheme, pub terminal_mode: TerminalThemeMode }` as a gpui `Global`, with `fn palette(&self)` and `fn terminal_colors(&self) -> TerminalColors`.

- [ ] **Step 1: Port the Dart tests** `test/theme/app_theme_contrast_test.dart`, `app_theme_light_test.dart` and `test/widgets/terminal_theme_antigravity_test.dart` (at `313ba7f`) as Rust tests in `palette.rs`, with their exact colour values; add `every_theme_matches_dart_base_colours` asserting the ten base colours of all 13 themes against the literals in `app_theme.dart` `_palettes`.
- [ ] **Step 2: Run** `cargo test -p nexus-app theme` — expect FAIL. (This is also the proof that `gpui-component` and gpui's `test-support` build here; if `test-support` does not build on Windows, drop it, note it in the ledger, and keep view behaviour in pure modules only.)
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p nexus-app` — expect PASS.
- [ ] **Step 5: Commit** `feat(app): the 13 Dart palettes with derived colours`.

### Task 8: Window shell, title bar, sidebar, pages, toasts, startup

**Files:**
- Create: `crates/nexus-app/src/assets.rs`, `crates/nexus-app/assets/icons/` (SVGs + `LICENSE`), `crates/nexus-app/src/shell/{root,title_bar,sidebar,placeholder,toast}.rs`
- Modify: `crates/nexus-app/src/main.rs` (replace the 1A bare window; keep `--smoke`, now: open the LOCAL session in a tab, run the marker check, quit)
- Test: `crates/nexus-app/src/shell/sidebar.rs` (tests), `crates/nexus-app/tests/smoke.rs`

**Interfaces:**
- Consumes: `Workspace`, `Theme`, `palette`.
- Produces:
  - `pub enum Page { Nexus, FileExplorer, Settings }`; `Root` view owning `Workspace`, the current `Page`, sidebar state, the modal stack (Task 9) and the toast host. Pages stay alive when switching (render all, show one).
  - `Root::show_toast(&mut self, text: SharedString, kind: ToastKind, duration: Duration, cx)`; `pub enum ToastKind { Success, Error }` (Dart `SnackBar` with `successColor`/`errorColor`, floating).
  - Sidebar: `pub fn clamp_sidebar_width(w: f32) -> f32` and `pub fn is_compact(w: f32) -> bool` using Dart's bounds (default 170, compact 50; read the min/max and compact threshold from `main_screen.dart`); the width is saved to `left_sidebar_width` when a drag ends.
  - Startup (spec 7.1 "Alur mulai"): `Workspace::start` → window 1280×780, min 800×500, no native title bar → if `first_run_import()` is `Failed(reason)`, a banner in the body with the reason and a **Retry** button calling `retry_first_run_import` → if a store has a `load_error`, a banner naming the file and the error → open the Sessions dialog when `show_session_dialog_at_startup`.
  - Title bar 38 px: icon + title, Session Manager button, Settings button (opens the Settings placeholder page), left-sidebar toggle, caption buttons fullscreen/minimize/maximize-restore/close with Dart hover colours and tooltips; drag moves the window, double-click toggles maximize. (Reuse the Win32 restore fix from `git show a1af8ca` if gpui's own `zoom_window` does not restore.)
  - Placeholder pages: one centred line saying the page is not built yet, no controls.

- [ ] **Step 1: Write the failing tests:** `sidebar_width_clamps_to_dart_bounds`, `compact_mode_below_dart_threshold` (values from `main_screen.dart`); port `test/widgets/sidebar_icon_test.dart` and `window_caption_buttons_test.dart` assertions that are about state (which glyph for maximized/restored, tooltip strings). `tests/smoke.rs`: runs `cargo run -p nexus-app -- --smoke` equivalent via `env!("CARGO_BIN_EXE_nexus-app")` with `USERPROFILE` and a documents override pointing at a temp dir; expects exit 0 and `smoke ok`. (`AppPaths::from_env` has no documents override today: add `NEXUS_DOCUMENTS_DIR`, read only when non-empty, documented as test-only, with a unit test in `paths.rs`.)
- [ ] **Step 2: Run** `cargo test -p nexus-app` — expect FAIL.
- [ ] **Step 3: Implement** per Dart `main.dart`, `main_screen.dart`, `window_caption_buttons.dart`, `window_drag_area.dart`, `sidebar_icon.dart`.
- [ ] **Step 4: Run** `cargo test -p nexus-app` — expect PASS. Then `cargo run -p nexus-app` and compare with Dart: empty window, title bar hover states, sidebar open/compact, maximize/restore by double-click. Record in the ledger.
- [ ] **Step 5: Commit** `feat(app): window shell with title bar, sidebar, pages and startup flow`.

### Task 9: Dialog frame, modal stack, menus, fields

**Files:**
- Create: `crates/nexus-app/src/widgets/{dialog,menu,confirm,field}.rs`
- Test: `crates/nexus-app/src/widgets/dialog.rs` (tests)

**Interfaces:**
- Produces:
  - `pub struct ModalStack` (held by `Root`): `push(&mut self, view: AnyView, focus: FocusHandle)`, `pop(&mut self)`, `is_open(&self) -> bool`; Escape closes the top dialog unless it handles Escape itself.
  - `DraggableDialog` element: title row draggable, offset clamped to the window; keyboard move as Dart (`draggable_dialog.dart`: arrow step, Home recentres). Pure helper `pub fn move_dialog(offset: Point<f32>, key: &str, shift: bool, window: Size<f32>, dialog: Size<f32>) -> Point<f32>`.
  - `popup_menu(items: Vec<MenuItem>) -> impl IntoElement`; `pub enum MenuItem { Action { label, icon: Option<&'static str>, shortcut: Option<&'static str>, enabled: bool, on_click: Rc<dyn Fn(&mut Window, &mut App)> }, Divider }`; look of `PaletteMenuItem` (`palette_widgets.dart`), no animation, keyboard up/down/enter/escape.
  - `confirm(title, body, confirm_label, destructive: bool, on_confirm)` pushed on the modal stack.
  - `text_field(...)` wrapping `gpui_component::input` with Dart's `InputDecoration` colours (input_border, input_outline, focus = primary), plus `checkbox` and `dialog_button(kind: Primary|Secondary|Danger)`.

- [ ] **Step 1: Port** `test/widgets/draggable_dialog_test.dart` and `palette_menu_test.dart` to tests of `move_dialog` and of menu keyboard selection (`next_enabled(items, from, delta) -> Option<usize>` skipping dividers and disabled items).
- [ ] **Step 2: Run** `cargo test -p nexus-app widgets` — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** tests — expect PASS. Compare a confirm dialog and a menu with Dart's (e.g. Ctrl+Q confirm once Task 10 wires it; for now render a sample behind a debug flag removed before commit).
- [ ] **Step 5: Commit** `feat(app): draggable dialogs, modal stack, menus and styled fields`.

### Task 10: Global shortcuts, command palette, quick connect

**Files:**
- Create: `crates/nexus-app/src/shortcuts.rs`, `crates/nexus-app/src/palette/{items,view}.rs`
- Modify: `crates/nexus-app/src/shell/root.rs`
- Test: `crates/nexus-app/src/shortcuts.rs`, `crates/nexus-app/src/palette/items.rs`

**Interfaces:**
- Consumes: `ModalStack::is_open`, `SessionManager::sessions`, `full_path_label`, `SettingsStore::update`.
- Produces:
  - `pub enum GlobalAction { ToggleSidebar, ToggleSplit, OpenSessionsManager, QuickConnect, CommandPalette, ShowPage(Page), ResetZoom, SidebarSelect(usize), PrevPage, NextPage, ToggleFullscreen, Quit, SidebarUp, SidebarDown, SidebarActivate }`.
  - `pub fn route_global(key: &str, mods: Mods, ctx: RouteContext) -> Option<GlobalAction>` with `pub struct RouteContext { pub modal_open: bool, pub sidebar_focused: bool, pub page: Page }`. Exactly the Stage 1 list of spec 7.1 (Ctrl+B, Ctrl+Shift+X, Ctrl+Shift+E, Ctrl+Space, Ctrl+Shift+P, Alt+S, Ctrl+0, Alt+1…4, Alt+Left/Right, F11, Ctrl+Q, sidebar keys); bindings taken from `main_screen.dart` `_handleKeyEvent`; keys for Stage 2+ (Ctrl+Shift+N, F1, Ctrl+/, Ctrl+Shift+B) return `None`. Alt+1…4 on the Nexus page: follow what spec section 9 asks to observe in the running Dart app, and write the observation in the ledger.
  - `pub enum PaletteEntry { Session { id: String, label: String }, OpenSessionsManager, ToggleSplitView, SetTheme(AppTheme) }`; `pub fn palette_entries(sessions: &SessionManager) -> Vec<PaletteEntry>`; `pub fn filter(entries: &[PaletteEntry], query: &str) -> Vec<usize>` (case-insensitive substring, Dart order); quick connect = sessions only.
  - Ctrl+Q opens `confirm` with Dart's text; confirming runs the exit path of Task 22.

- [ ] **Step 1: Write the failing tests:** one test per binding in the Stage 1 list (`ctrl_b_toggles_sidebar`, …); `nothing_routes_while_a_modal_is_open` (every binding with `modal_open: true` → `None`); `stage2_keys_are_not_bound`; port `test/widgets/command_palette_test.dart` filtering cases.
- [ ] **Step 2: Run** `cargo test -p nexus-app shortcuts palette` — expect FAIL.
- [ ] **Step 3: Implement** routing and the palette view (`command_palette.dart`, `palette_widgets.dart` look: `PaletteFrame`, `PaletteSearchHeader`, `PaletteRow`, `PaletteBadge`). "Set Theme" updates `app_theme` through `SettingsStore::update` and the `Theme` global.
- [ ] **Step 4: Run** tests — expect PASS. Compare palette and quick connect with Dart.
- [ ] **Step 5: Commit** `feat(app): global shortcuts, command palette and quick connect`.

### Task 11: Fuzzy searchable dropdown

**Files:**
- Create: `crates/nexus-app/src/widgets/fuzzy.rs`, `crates/nexus-app/src/widgets/fuzzy_dropdown.rs`
- Test: `crates/nexus-app/src/widgets/fuzzy.rs`

**Interfaces:**
- Produces: `pub struct FuzzyMatch { pub score: i32, pub positions: Vec<usize> }`; `pub fn fuzzy_match(query: &str, text: &str) -> Option<FuzzyMatch>` — Dart `FuzzySearchHelper` rules exactly; `FuzzyDropdown<T: Clone + 'static>` view: `new(items: Vec<T>, label: fn(&T) -> String, selected: Option<usize>, on_select)`, overlay with highlighted match positions and up/down/enter keys.

- [ ] **Step 1: Port** `test/widgets/fuzzy_searchable_dropdown_test.dart` score and ordering cases.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — expect PASS.
- [ ] **Step 5: Commit** `feat(app): fuzzy searchable dropdown with the Dart score`.

### Task 12: Sessions dialog list model

**Files:**
- Create: `crates/nexus-app/src/sessions/list.rs`
- Test: same file

**Interfaces:**
- Consumes: `SessionManager` (`child_folders`, `child_sessions`, `breadcrumb`, `search`, clipboard and move functions, `dependent_sessions`).
- Produces:
  - `pub enum Row { Parent, Folder(String), Session(String) }`; `pub struct SessionList { folder: Option<String>, query: String, selected: Option<usize> }` with `rows(&self, m: &SessionManager) -> Vec<Row>` (`..` first when inside a folder and not searching; search spans all folders), and `fn key(&mut self, key: &str, mods: Mods, m: &SessionManager) -> ListCommand`.
  - `pub enum ListCommand { None, Select(usize), Open(Row), Up, Connect(String), NewSession, NewFolder, Duplicate, Copy, Cut, Paste, Delete, Properties, FocusSearch, Close }` — every key of `sessions_screen.dart` `_handleKeyEvent` (Esc, arrows, j/k, PageUp/PageDown, Home/End, Enter/Right/l, Backspace/Left/h, Ctrl+N, Ctrl+Shift+N, Ctrl+D, Ctrl+C, Ctrl+X, Ctrl+V, Delete, Alt+Enter, `/`, Ctrl+F), with Dart's conditions (e.g. which keys only act when the search box is not focused).
  - `pub fn column_values(row: &Row, m: &SessionManager) -> [String; 8]` — the eight table columns in Dart order and formatting (read headers and cell formatting in `sessions_screen.dart`).

- [ ] **Step 1: Port** the list/keyboard cases of `test/widgets/sessions_screen_test.dart` as tests of `SessionList`, plus `search_ignores_case_and_spans_folders`, `parent_row_only_inside_a_folder`.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — expect PASS.
- [ ] **Step 5: Commit** `feat(app): sessions list model with the Dart keyboard map`.

### Task 13: Sessions dialog view

**Files:**
- Create: `crates/nexus-app/src/sessions/dialog.rs`, `crates/nexus-app/src/sessions/menus.rs`
- Modify: `crates/nexus-app/src/shell/root.rs` (title-bar button, palette entry and Alt+S open it)
- Test: `crates/nexus-app/src/sessions/menus.rs` (pure part), gpui test in `dialog.rs` if `test-support` builds

**Interfaces:**
- Consumes: `SessionList`, `ListCommand`, `confirm`, `popup_menu`, `text_field`, `DraggableDialog`, `Workspace`.
- Produces: `SessionsDialog::open(root: &mut Root, window, cx)`; it emits `SessionsEvent::Connect(profile_id)` (Nexus opens a tab, Task 17) and `SessionsEvent::EditProperties(Option<String>)` (Task 15). `pub fn menu_for(target: MenuTarget, has_clipboard: bool) -> Vec<MenuEntryKind>` with `pub enum MenuTarget { Folder, Session, Empty }` — the exact items and order of Dart's three context menus.

Contents (spec 7.2): toolbar (New Session, New Folder, Cut, Copy, Duplicate, Paste, Delete, Properties, search field), breadcrumb, 8-column table with `..` row, click selects, double-click opens folder / connects session, drag a row onto a folder row or breadcrumb moves it, context menus, footer (startup checkbox bound to `show_session_dialog_at_startup`, Connect, Close). Delete always asks; for a session used as a jump host the confirm text names the dependants (Dart wording), and `SessionManager::delete_session` already resets them to Direct. New Folder asks for a name with Dart's dialog. Errors from the manager (read-only after a load error) show as an error toast.

- [ ] **Step 1: Write the failing tests:** `menu_items_match_dart` for the three targets (labels and order from `sessions_screen.dart`); `deleting_a_jump_host_resets_dependants` drives the dialog's delete handler against a temp `SessionManager` holding A (jump host) and B (uses A) → after confirm, B's `jump_host_mode` is `Direct` and the rows no longer show A (Review Focus 4).
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** tests — expect PASS. Compare with Dart: dialog at startup, a nested folder, search, each context menu, a drag-move, delete confirm.
- [ ] **Step 5: Commit** `feat(app): Sessions dialog`.

### Task 14: Properties form model

**Files:**
- Create: `crates/nexus-app/src/properties/form.rs`
- Test: same file

**Interfaces:**
- Consumes: `SessionProfile`, `SessionFolder`, `nexus_core::connection::algorithms` (MAC list without the three unsupported MACs, spec 7.5).
- Produces:
  - `pub enum Category { Connection, Authentication, Tunneling, Appearance, Logging }` with labels `"Connection"`, `"Authentication"`, `"Tunneling (Jump Host)"`, `"Appearance"`, `"Logging"` and the indents 0/16/16/0/0.
  - `pub struct PropertiesForm` holding every editable field as text/bool/choice (all fields of `session_properties_dialog.dart` at `313ba7f`), built by `PropertiesForm::from_profile(p: &SessionProfile) -> Self` and `PropertiesForm::new_session(parent: Option<String>) -> Self`.
  - `pub fn validate(&self, m: &SessionManager) -> Result<SessionProfile, Vec<FieldError>>` with `pub struct FieldError { pub category: Category, pub field: &'static str, pub message: String }` — Dart's validation rules and messages; on error the dialog switches to the first error's category.
  - `pub fn jump_session_choices(&self, m: &SessionManager) -> Vec<(String, String)>` (id, label) — Dart's rule for which sessions may serve as jump host (excludes itself and sessions that would loop).

- [ ] **Step 1: Write the failing tests:** `round_trip_keeps_every_field` (profile with every field non-default → form → validate → equal except `modified_at`); one test per Dart validation rule (empty name, empty host for SSH, port out of range, key path required for private key, custom jump host required in custom mode, …, exact messages); `store_only_fields_are_kept` (auto_reconnect, intervals, tunnel mode, custom font size, login script, web fields); `unsupported_macs_are_not_offered`.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — expect PASS.
- [ ] **Step 5: Commit** `feat(app): Properties form model and Dart validation`.

### Task 15: Properties dialog view

**Files:**
- Create: `crates/nexus-app/src/properties/dialog.rs`
- Modify: `crates/nexus-app/src/sessions/dialog.rs`

**Interfaces:**
- Consumes: `PropertiesForm`, `Category`, `FuzzyDropdown`, `text_field`, `checkbox`, `DraggableDialog`.
- Produces: `PropertiesDialog::open(profile: Option<String>, parent: Option<String>, root, window, cx)`; OK saves (`create_session`/`update_session`) and closes; Connect saves then emits `SessionsEvent::Connect`; Cancel discards.

- [ ] **Step 1: Write the failing test** (gpui test if available, else none and say so in the commit): `ok_saves_and_closes` — open for a new session, fill name/host, OK, `SessionManager` contains it.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement** the left category list and the five pages exactly as `session_properties_dialog.dart` (labels, field order, dropdown contents, hints).
- [ ] **Step 4: Run** — expect PASS. Compare each category page with Dart, for an SSH and a local session.
- [ ] **Step 5: Commit** `feat(app): Properties dialog`.

### Task 16: Host-key dialog and the UI prompter

**Files:**
- Create: `crates/nexus-app/src/host_key.rs`
- Modify: `crates/nexus-app/src/main.rs` (pass `UiPrompter` instead of `RejectAll`)
- Test: same file

**Interfaces:**
- Consumes: `Prompter`, `HostKeyPrompt { request, session, .. }`, `HostKeyDecision` (Task 3), `ModalStack`.
- Produces: `pub struct UiPrompter` implementing `Prompter`: `host_key` forwards the prompt to the UI thread over a channel and returns the receiver; `cancel(request)` removes that prompt's dialog (or its queued entry). `pub fn buttons(status: HostKeyStatus) -> &'static [(&'static str, HostKeyDecision)]` — Unknown: Cancel / Connect once / Trust & connect; Changed: Replace key & connect / Cancel connection (labels and order from `host_key_dialog.dart`). Prompts queue: one dialog at a time.

- [ ] **Step 1: Port** `test/widgets/host_key_dialog_test.dart` (texts, buttons, Escape = reject) to tests of `buttons` and of the dialog's text builder; add `cancel_removes_a_queued_prompt` and `cancel_closes_the_open_dialog_and_answers_nothing` (Review Focus 1, UI half).
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — expect PASS. Compare both dialog variants with Dart (use the test SSH server from `crates/nexus-core/tests/support` with a fresh `known_hosts.json`, then with a changed key).
- [ ] **Step 5: Commit** `feat(app): host-key dialog bound to its session`.

### Task 17: Tab and pane bookkeeping

**Files:**
- Create: `crates/nexus-app/src/nexus/tabs.rs`
- Test: same file

**Interfaces:**
- Consumes: `SessionId`.
- Produces:
  - `pub enum Pane { Left, Right }`; `pub struct Tab { pub session: SessionId, pub profile_id: String, pub title: String }`; `pub struct Tabs { left: Vec<Tab>, right: Vec<Tab>, active: [Option<usize>; 2], focused: Pane, split: bool }`.
  - Methods: `open(&mut self, tab: Tab)` (into the focused pane, becomes active), `close(&mut self, pane, index) -> Tab` (Dart's next-active rule), `close_others`, `close_all -> Vec<Tab>`, `select`, `next(&mut self)`, `prev`, `select_number(n: usize)` (Alt+1…9; Dart's rule for 9 = last or ninth, check `nexus_screen_tabs.dart`), `set_split(&mut self, on: bool)` (off: right tabs appended to left, Dart order), `duplicate_title(&self, base: &str) -> String` (`"<name> #N"`, smallest N Dart would pick).

- [ ] **Step 1: Port** `test/controllers/terminal_tab_controller_test.dart` and the bookkeeping parts of `test/screens/nexus_screen_tab_strip_test.dart` as tests of `Tabs`.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — expect PASS.
- [ ] **Step 5: Commit** `feat(app): tab and pane bookkeeping`.

### Task 18: Nexus page and tab strip

**Files:**
- Create: `crates/nexus-app/src/nexus/tab_strip.rs`, `crates/nexus-app/src/nexus/view.rs`
- Modify: `crates/nexus-app/src/shell/root.rs`

**Interfaces:**
- Consumes: `Tabs`, `Workspace::{open_session, close_session, status, log_path}`, `TabStyle`, `popup_menu`, `confirm`, palette quick connect.
- Produces: `NexusView` (the Nexus page) with `open_profile(&mut self, profile_id: &str, cx)`; a tab whose `TerminalView` (Task 19) is created on open. Strip 36 px in the three `nexus_tab_style` looks (`styled_tabs.dart`: `StyledTab`, `StyledTabBarFrame`, `StyledCloseAllButton`), 8 px status dot coloured by `ConnectionStatus` (Dart colours), close button, "+" (quick connect), split button (`SplitScreenIcon` path), Close All (confirm). Double-click duplicates. Context menu: Duplicate Tab, Close Tab, Close Other Tabs, Close All Tabs (confirm), Copy Session Log Path. Tab keys: Ctrl+Tab / Ctrl+T / Ctrl+PageDown next, with Shift or Ctrl+PageUp previous, Ctrl+W, Alt+1…9, Alt+H (check its meaning in `nexus_screen.dart` at `313ba7f`). Split 50/50 with a 1 px divider; empty views for the left pane and the split pane as Dart.

- [ ] **Step 1: Port** `test/widgets/styled_tabs_test.dart` and `tab_style_everywhere_test.dart` cases that are pure (sizes and colours per style) as tests of a `tab_metrics(style: TabStyle, active: bool, hovered: bool) -> TabLook` helper in `tab_strip.rs`; `status_dot_colours_follow_dart`.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — expect PASS. Compare: each tab style, many tabs overflowing, split on/off, empty states, context menu.
- [ ] **Step 5: Commit** `feat(app): Nexus page with tab strip and split`.

### Task 19: Terminal view: input, size, scrolling, fonts, zoom

**Files:**
- Move: `crates/nexus-app/src/terminal_element.rs` → `crates/nexus-app/src/terminal/element.rs`, `key_map.rs` → `terminal/key_map.rs`
- Create: `crates/nexus-app/src/terminal/view.rs`
- Test: `crates/nexus-app/src/terminal/view.rs`, `crates/nexus-app/src/terminal/element.rs`

**Interfaces:**
- Consumes: `TerminalHandle`, `Workspace::{resize, terminal}`, `Theme::terminal_colors`, settings font family/size/line height, `TerminalFontFamily`.
- Produces:
  - `TerminalView::new(workspace, id, window, cx)`; `set_active(bool)` (calls `TerminalHandle::set_visible`).
  - `pub fn grid_size(bounds, padding, metrics) -> Option<(u16, u16)>` — **changed**: `None` when the area holds less than one full cell in either direction; the view then sends no resize and keeps the last size (Review Focus 2).
  - `pub fn clamp_zoom(z: f64) -> f64` with `nexus_core::settings::{ZOOM_MIN, ZOOM_MAX}` and Dart's step; effective font size = setting × zoom clamped to 8–36; line height 0.8–2.0. Zoom is per tab: Ctrl+=, Ctrl+-, Ctrl+0 (reset; on the Nexus page Ctrl+0 resets the focused tab's zoom, as Dart), Ctrl+Shift+wheel.
  - Scrollbar 8 px from `Frame.scrollbar`, wheel with Dart's lines per notch, sticks to bottom on output when `at_bottom`.
  - FollowAppTheme: when the theme or terminal mode changes, every open terminal gets `set_colors` (handoff 11).
  - Font: keep the 1A fallback ruling; check the face against the running Dart app (spec 9) and record it in the ledger.

- [ ] **Step 1: Write the failing tests:** `grid_size_is_none_below_one_cell`, `grid_size_counts_whole_cells`, `zoom_steps_and_clamps_like_dart`, `font_size_clamps_to_8_36`; port `test/widgets/terminal_font_size_settings_test.dart` and the visibility rule of `ssh_tab_view_foreground_test.dart`.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.** Resize goes straight to `Workspace::resize` (the core debounces SSH by 800 ms and resizes the local shell at once).
- [ ] **Step 4: Run** — expect PASS. Then in the app: drag the split divider to the edge with `htop` running; the remote keeps its size and the scrollback stays intact. Compare font, padding and scrollbar with Dart.
- [ ] **Step 5: Commit** `feat(app): terminal view with sizing, scrolling, fonts and zoom`.

### Task 20: Terminal painting: widths, box drawing, attributes, cursor

**Files:**
- Modify: `crates/nexus-core/src/terminal/frame.rs`, `crates/nexus-core/src/terminal/ghostty.rs` (runs split where cell width changes), `crates/nexus-app/src/terminal/element.rs`
- Create: `crates/nexus-app/src/terminal/box_drawing.rs`
- Test: `crates/nexus-core/src/terminal/ghostty.rs` (tests), `crates/nexus-app/src/terminal/box_drawing.rs`

**Interfaces:**
- Produces:
  - `Run` gains `pub wide: bool` (every character in the run takes two cells); the painter drops `is_wide` and places glyphs at `cells / char_count` steps.
  - `pub enum BoxShape { Rect(RectF), Line { from: PointF, to: PointF, width: f32 }, Arc(...) }` (whatever `box_drawing.dart` draws); `pub fn box_glyph(c: char, cell: SizeF) -> Option<Vec<BoxShape>>` for U+2500–259F, geometry as Dart `packages/xterm/lib/src/ui/box_drawing.dart`.
  - Attributes: fg/bg, bold, italic, underline, faint (Dart's dim factor), inverse, strikethrough; cursor: filled block when focused, outlined when not, no blink, always shown; selection fill with `selection_alpha`.

- [ ] **Step 1: Write the failing tests:** core `mixed_width_row_splits_runs_by_width` (`"a日b"` → runs `a` (1 cell), `日` (wide), `b`); port `test/terminal/box_drawing_render_test.dart` as tests of `box_glyph` (shapes for `─ │ ┌ ┼ ═ ╭ █ ▀ ░`, half-cell positions).
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — expect PASS. Compare `htop`, `mc`, a `tree` listing, CJK text and an emoji line with Dart.
- [ ] **Step 5: Commit** `feat(terminal): per-run widths, box drawing as geometry, full attributes`.

### Task 21: Selection, clipboard and the terminal context menu

**Files:**
- Create: `crates/nexus-app/src/terminal/gestures.rs`
- Modify: `crates/nexus-app/src/terminal/view.rs`
- Test: `crates/nexus-app/src/terminal/gestures.rs`

**Interfaces:**
- Consumes: `TerminalHandle::{select, selection_text, paste, key, clear, text}`, `SelectionRequest`, `Workspace::{save_output, log_path}`, `Root::show_toast`.
- Produces:
  - `pub enum Gesture { Down { at: GridPoint, clicks: u8, shift: bool }, Drag(GridPoint), Up }`; `pub struct SelectionTracker`; `fn on(&mut self, g: Gesture, mouse_reporting: bool, shift: bool) -> Option<SelectionRequest>` — drag selects, double-click selects a word, mouse reporting to the app only for click and wheel (spec 7.5) unless Shift is held (Dart rule).
  - `pub enum ClipboardKey { Copy, CopyAlways, Paste, PasteSelection, SelectAll, None }`; `pub fn clipboard_key(key: &str, mods: Mods, has_selection: bool) -> ClipboardKey` — Ctrl+C copies only with a selection (otherwise the key goes to the terminal as ^C), Ctrl+Shift+C, Ctrl+V, Ctrl+Shift+V, Shift+Insert, Alt+Insert (paste the selection), Ctrl+A.
  - Context menu (exact order from `ssh_tab_view.dart`): Copy, Paste, Paste the selection, Select All, Clear Buffer, Save Output to File, Copy Session Log Path, Zoom In, Zoom Out, Reset Zoom. Save Output writes Dart's green/red local line (`write_local`) and a toast; Copy Session Log Path is disabled when there is no log.

- [ ] **Step 1: Write the failing tests:** one per `clipboard_key` rule (`ctrl_c_without_selection_is_not_copy`, …); `double_click_requests_word_selection`; `drag_while_app_reports_mouse_selects_only_with_shift`.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — expect PASS. Compare in the app: select/copy/paste in PowerShell and over SSH, `vim` with mouse on, every context-menu item.
- [ ] **Step 5: Commit** `feat(terminal): selection, clipboard rules and context menu`.

### Task 22: Connection lifecycle in tabs, and app exit

**Files:**
- Modify: `crates/nexus-app/src/terminal/view.rs`, `crates/nexus-app/src/nexus/view.rs`, `crates/nexus-app/src/main.rs`
- Test: `crates/nexus-app/src/terminal/view.rs` (pure part)

**Interfaces:**
- Consumes: `WorkspaceEvent`, `ConnectionStatus`, `Workspace::{restart_session, close_session, close_all_and_flush}`, `UiPrompter::cancel` path (closing a tab closes the session; core cancels the prompt, Task 3).
- Produces:
  - `pub enum TabPhase { Connecting, Connected, FailedBanner(String), Stopped }` and `pub fn next_phase(phase: &TabPhase, status: &ConnectionStatus, was_connected: bool) -> TabPhase` — Dart's rules from `ssh_tab_view.dart` `initState` listener: failure before ever connecting → error banner with **Retry** (restart) and **Close Tab**; disconnect after connecting → the core's "Session stopped" block, then Enter closes the tab and R restarts in the same tab; with `nexus_auto_close_tab_on_disconnect` the tab closes instead.
  - `LogFailed` → error toast with Dart's two texts (disk full / other).
  - Exit (close button, Ctrl+Q confirmed, window close): run `close_all_and_flush` before the process ends, bounded, then quit.

- [ ] **Step 1: Write the failing tests** for `next_phase`: `failure_before_connect_shows_banner`, `stop_after_connect_is_stopped_phase`, `restart_from_stopped_goes_connecting`, `auto_close_setting_closes_instead`.
- [ ] **Step 2: Run** — expect FAIL.
- [ ] **Step 3: Implement**, including key handling in the Stopped phase (Enter/R only; other keys ignored, as Dart).
- [ ] **Step 4: Run** — expect PASS. In the app: connect to an unreachable host (banner, Retry, Close Tab), `exit` a local shell (block, R, Enter), close a tab while its host-key dialog is open (dialog disappears, `known_hosts.json` unchanged — Review Focus 1), quit with two sessions open and check both logs end with their last output.
- [ ] **Step 5: Commit** `feat(app): connection lifecycle in tabs and flushed exit`.

### Task 23: Release build, smoke and the visual ledger

**Files:**
- Modify: `crates/nexus-app/tests/smoke.rs`, `README.md` (how to run, where data lives)
- Finish: `docs/superpowers/plans/2026-12-04-stage1b-visual-ledger.md`

- [ ] **Step 1: Run** `cargo build --release` — expect success; run `target\release\nexus-app.exe --smoke` — expect `smoke ok`, exit 0.
- [ ] **Step 2: Run** `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` — expect PASS.
- [ ] **Step 3: Walk the spec 7.1–7.3 bullets** one by one in the release binary next to the Dart app at 1280×780; every bullet gets a ledger line: matches / fixed in `<commit>` / differs because `<reason>`. Open questions for the owner (font face, Alt+1…4) are listed at the top.
- [ ] **Step 4: Commit** `docs: Stage 1B visual ledger; release build verified`.
