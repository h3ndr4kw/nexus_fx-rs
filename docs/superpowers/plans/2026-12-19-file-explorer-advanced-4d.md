# File Explorer part 4D: the terminal beside a pane, and "open this folder in the other pane"

Spec: section 14 of `docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`
(approved 2026-12-19, all three decisions). Branch `parity-file-explorer-cli`.

**Global constraints.** Windows only. Texts, keys and statuses are Dart's. No fake controls, no animations.
The terminals are the File Explorer's own: never in `open_sessions()`, never a tab of the Nexus page.
`cargo ... -j 2`, one cargo command at a time, no `cargo clean`, no `cargo fmt`, long output to a log. Tests use
temp homes only; never the owner's data folders. Commit messages in English, with the Co-Authored-By line.

## Task 1: `nexus-core`, the shell of a folder

Files: `connection/local.rs`, `workspace.rs`, tests in both (and `tests/` of nexus-core if a fake node is needed).

1. `spawn_local` gets a start folder: `spawn_local_in(setting, dir: Option<&Path>, size, io)`; `start_one` sets
   `CommandBuilder::cwd` when there is one. `spawn_local` stays as it is (calls it with `None`).
2. `Session` gets `explorer: Option<ExplorerShell { dir: String, spec: Option<SshSpec> }>`.
   `Workspace::open_explorer_shell(&self, target: &NodeTarget, dir: &str, size: (u16, u16)) -> SessionId`:
   - `NodeTarget::Local`: a local session (this computer's shell from the Settings value) started in `dir`.
   - `NodeTarget::Ssh { spec, .. }`: `spawn_ssh` with that spec (a saved session brings its route with it; a
     typed host what was typed). On every `Connected` (first login and every restart) the session is sent
     `cd -- '<dir>'` + CR, quoted with the existing `shell_quote`.
   - Label: the last folder of `dir` (the whole path when it has none), as Dart. The profile of the session is
     a made one (never stored); `restart_session` uses the stored spec, not a profile lookup.
   - Logging as Dart: none for the local shell; a saved session as its profile says; a typed host per
     `nexus_auto_session_logging`.
3. `open_sessions()` leaves explorer shells out (so the Nexus lists, the sessions dialog and counts do not see
   them). Everything keyed by `SessionId` (`terminal`, `status`, `resize`, `close_session`, `restart_session`,
   `subscribe`, `close_all_and_flush`, `Drop`) works for them. Add `explorer_shells() -> Vec<SessionInfo>` for
   the page.
4. The auto-close rule: a shell that ends by `exit` (a `Stopped` that is not a lost connection) closes the
   session (`Closed` event) whatever the setting; a lost connection keeps it, unless "close the tab when the
   connection ends" is on (Dart's `onClosed` and `sessionEnd` handlers).

Tests: a local shell started in a temp folder reports that folder (`cd` output through the terminal text, or
`read_text`); not in `open_sessions()`, in `explorer_shells()`; closes with `close_session` and with
`close_all_and_flush`; `exit` closes it; for a node, the fake SSH server of `tests/support` sees the `cd` after
the login and again after `restart_session` (if the fake can host a shell; else the command is tested as a pure
function and the order by a unit test of the status handler).

## Task 2: the arrow button ("Open this folder in the other pane")

Files: `nexus-core/src/files/` (`mirror_target`), `nexus-app/src/explorer/{page,view,ops}.rs`, `tests.rs`.

- `mirror_target(source, destination)`: the destination when both are local or both are nodes, else the source
  (Dart's `mirrorTarget`).
- `ExplorerPage::mirror_to_other_pane(side)`: dual on; the active side stays `side`; the other pane takes the
  target by that rule (a pane whose target changes also drops its filter and cursor), the path of `side`, and is
  read at once (`reload`); `named_for` follows as when a node is picked. Header: a 28-px button before the
  refresh button (icon `ArrowForward` on the left pane, `ArrowBack` on the right), tooltip "Open this folder in
  the other pane", selector `fe-mirror-left|right`.
- Tests: two local panes (the other takes the path); local source and node destination (the other takes the
  source); two nodes (keeps its own); dual turns on; the status is unchanged.

## Task 3: the terminal pane

Files: new `nexus-app/src/explorer/cli.rs`; `model.rs` (a `cli: Cli` on `Tab`), `page.rs`, `view.rs`, `mod.rs`,
`dialogs.rs` is not touched.

- `Cli { tabs: Vec<CliTab>, active, shown, side }`; `CliTab { id: SessionId, view: Entity<TerminalView>,
  opened_for: String }` (target label + path, Dart's `_key`). A tab is per File Explorer tab, as Dart's
  controller is per view.
- `open_cli(side)`: dual on; the active pane becomes the other side; `cli.side = side; cli.shown = true`; the
  folder and target are those of the pane beside; `open_at` brings the tab opened for that folder forward or
  makes one (`open_explorer_shell` + `TerminalView::new` with the size of the area); the terminal gets focus.
  `new_cli_tab`, `duplicate_cli_tab` (same target and folder, label `<label> (<n>)`), `close_cli_tab`,
  `select_cli_tab(+/-)`, `show_files()` (focus back on the list).
- Layout (`panes()`): the covered side keeps its file pane mounted but hidden, the terminal pane draws in its
  place: a 36-px strip (tabs with a dot, the label cut at 180 px, `x`; right button `Duplicate`/`Close`; `+`
  with tooltip "New tab in the folder of the file pane"; `Files` with the folder icon at the right), under it
  the active tab's terminal (all tabs stay mounted; only the active one is drawn).
- Header buttons: the terminal icon button (tooltip "CLI here, in the other pane's folder", selector
  `fe-cli-left|right`) after the arrow; neither is drawn while the terminal is shown.
- Events: the page listens to the workspace; a `Closed` of a tab's session removes it; with no tabs left and the
  terminal shown the file pane comes back; `TerminalEvent::CloseTab` closes the tab.
- Closing a File Explorer tab (and the page being dropped) closes its terminals.

Tests (gpui): open makes one tab in the folder of the other pane and covers the side; opening again for the
same folder does not make a second; `+` and Duplicate; closing the last tab shows the files; `Files` hides but
the session stays (`explorer_shells()` still lists it); a closed File Explorer tab closes its shells; the
strip and the buttons by selector; the buttons are gone while shown.

## Task 4: keys and refusals

- `Page::on_key`: while the terminal is shown and has the keyboard, only `Ctrl+T` / `Ctrl+Tab` /
  `Ctrl+Shift+Tab` (step through the terminal tabs) and `Ctrl+W` (close the active one) are the page's; every
  other key is the terminal's (the function returns false, nothing reaches the file list). Verify with a test
  that a typed `d` or `Delete` does not ask to delete.
- A click on the file pane gives the keyboard back to the files (Dart's `Listener.onPointerDown`).
- `Tab` (switch pane) does nothing while the terminal is shown.
- `c`, `m`, drag and paste, which need the other pane's folder, are refused with the status "The other pane is a
  terminal. Click Files there first." (error tone), as `_refuseWhileCli`.
- `Ctrl+D` (dual off) and the status-bar toggle also hide the terminal (Dart `_toggleDualPane`).

## Task 5: the page around it

- Help rows are unchanged (Dart's help does not list the terminal keys); tooltips as Dart.
- The quit question is unchanged (decision 1): the shells are closed with the workspace.
- Update the existing 4C tests that count `open_sessions` only if Task 1 changed them.

## Task 6: close

README rows (the two buttons; keys while the terminal has the keyboard; what the shell does: local starts in the
folder, a node gets `cd -- '<folder>'` after every login); visual ledger
`docs/superpowers/plans/2026-12-19-file-explorer-advanced-4d-visual-ledger.md`; spec "Settled while building 4D";
`cargo clippy -j 2 --workspace --all-targets` clean; full `cargo test -j 2 --workspace`; an independent
read-only review of the whole branch (below); fixes; release build and `--smoke` with a temp home; report in
Indonesian with the options merge / keep. Never merge or push unasked.

## Review focus

- A shell or SSH session that leaks: closed with the page, with the File Explorer tab, with the window; a tab
  closed while connecting; `Closed` arriving twice; a restart after close.
- The `cd`: quoting of a folder with `'`, spaces, `$`, a newline; sent once per login, not twice; sent before the
  shell is ready (a banner or an MFA prompt in between) and what then.
- Keys: a key typed into the terminal must never act on the file list (delete, rename, copy) in any focus state,
  including right after `Files` and after a click on the strip; `Ctrl+W` closing a terminal tab never closing
  the File Explorer tab.
- Explorer shells showing up in the Nexus page, the sessions dialog, the taskbar progress, the exit flush or a
  count (`open_sessions()` users).
- The size of the terminal when the pane is covered, resized, or shown after being hidden (a zero-size resize).
- Secrets: a typed host's password in a label, a log, a debug print.
- Tests that pass for the wrong reason (a shell that never started; time-dependent waits).
