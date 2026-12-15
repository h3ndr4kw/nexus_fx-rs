# File Explorer part 1 (browse) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The File Explorer page browses local folders and remote hosts (SFTP, or shell `ls` for hosts without it, F5 tmsh included) in two panes with tabs, as the Dart app does.

**Architecture:** Listing, sorting, pane state and remote links live in `nexus-core::files`, on the SSH connection code the Nexus tabs use. `nexus-app::explorer` draws it. Nothing in part 1 writes to a local or remote file.

**Tech Stack:** Rust 2024, tokio, russh 0.65, russh-sftp 3.0.1, gpui-pre 0.3.10, gpui-component 0.8.1.

**Spec:** `docs/superpowers/specs/2026-12-13-nexus-fx-rs-file-explorer-jelajah-design.md` (all sizes, texts, keys and rules are there; section numbers below refer to it).

## Global Constraints

- Dart reference is `nexus_fx` at `eec7d17`, read only through `git -C C:/Dev/projects/nexus_fx show eec7d17:<path>`.
- `nexus-core` never depends on gpui.
- No test, agent or run reads or writes `%USERPROFILE%\.nexus_fx`, `%USERPROFILE%\.nexus_fx-rs` or `Documents\NexusFX`; temp roots only.
- Cargo: `-j 2`, one command at a time, never `cargo clean` or `cargo fmt`.
- Each task ends with `cargo test --workspace -j 2` and `cargo clippy --workspace --all-targets -j 2 -- -D warnings` green, a visual-ledger section when it draws something, and one commit of its own files.
- No control is shown that does not work. No animation. Texts are Dart's, verbatim.
- Existing Nexus, Sessions, Settings and palette behaviour does not change; their tests keep passing untouched unless a task says otherwise.
- Never push. Session files hold passwords: none in output, fixtures or logs; errors shown on screen never carry a password.

## Review Focus

- A folder with tens of thousands of entries: the list stays responsive (only visible rows are drawn; sorting and filtering do not run per frame).
- A host that accepts the connection and then never answers a listing: the pane shows an error after 30 s and the app stays usable.
- A pane whose node is changed, or whose tab is closed, while it is still connecting: no late result lands in the wrong pane, a pending host-key dialog goes away, no connection leaks.
- File names with spaces, non-ASCII letters, or a leading dash, through the `ls -la` path: listed under their real name or, where Dart's parser cannot (runs of spaces), exactly as Dart shows them; never a crash.
- A local folder that cannot be read (permission denied, removed while shown): an error in the pane, not a panic and not another folder's contents.

---

### Task 1: Entries, formats, sort, typed explorer settings

**Files:** Create `crates/nexus-core/src/files/{mod.rs,model.rs}`; modify `crates/nexus-core/src/lib.rs`, `crates/nexus-core/src/settings/model.rs`.

**Produces:**
- `files::FileEntry { name, path, is_dir, size: u64, modified: Option<i64>, modified_text: Option<String> }`, `FileEntry::parent(path)`, `is_parent()`, `size_text()`, `modified_text_shown(utc_offset_secs)`.
- `files::format_size(u64) -> String`, `files::format_modified(secs: i64, utc_offset_secs: i32) -> String`.
- `files::SortKey { Name, Size, Modified }` with `label()`, `files::sort_entries(&mut [FileEntry], SortKey, descending: bool)`.
- On `Settings`: `explorer_density() -> Density { Compact, Standard, Large }` (`row_height()`, `font_size()`, `icon_size()`), `explorer_font() -> ExplorerFont { Monospace, SansSerif }`, `explorer_icons() -> IconTheme { Smart, Classic }`, `explorer_status_bar() -> StatusBarStyle { Detailed, Minimal }`, `explorer_sort() -> (SortKey, bool)`, and `set_explorer_density/..._sort` writing Dart's strings.

- [ ] Tests first (spec 4.1, 4.7): the six sort orders of Dart's fixture; `format_size` at 0, 1023, 1024, 1536, 1 MiB, 1 GiB, 1500 GiB (`"1500.0 GB"`); `format_modified` gives `"Oct  5 09:03"` and `"Dec 12 14:30"`; column texts for `..`, a folder with and without a time, a file with a time, with `modified_text`, with neither; settings parse case-insensitively where Dart does, exact where Dart is exact, unknown values fall to defaults, setters round-trip through the YAML writer.
- [ ] Run, see them fail; implement; run workspace tests and clippy; commit.

### Task 2: Pane state

**Files:** Create `crates/nexus-core/src/files/pane.rs`.

**Produces:** `files::PaneState` with `set_entries(Vec<FileEntry>, SortKey, bool)`, `resort(SortKey, bool)` (cursor stays on the same path), `shown() -> &[FileEntry]`, `cursor() -> Option<usize>`, `is_selected(&FileEntry)`, `selected_paths()`, `set_filter(&str)`, `open_filter()`, `close_filter()`, `filter()`, `filtering()`, `move_cursor(i32)`, `move_cursor_extending(i32)`, `set_cursor(usize)`, `toggle_select(usize)`, `toggle_select_keeping_cursor(usize)`, `select_range_to(usize)`, `toggle_select_all()`, `clear_selection()`, `focus_name(&str)`, `selection_text()`, `total_text()`, `selected_file_bytes()`, `has_selectable()`.

- [ ] Port every test of Dart's `test/controllers/explorer_pane_controller_test.dart` groups `filter`, `cursor`, `selection`, `focusIndex` (same fixtures, same expectations), plus the footer texts of spec 4.2.
- [ ] Fail, implement, green, commit.

### Task 3: Local listing, crumbs, typed paths

**Files:** Create `crates/nexus-core/src/files/local.rs`.

**Produces:** `files::FilesError` (Display is the on-screen text), `files::list_local(&Path) -> Result<Vec<FileEntry>, FilesError>` (blocking; callers use `spawn_blocking`), `files::default_local_dir(env lookup)`, `files::local_parent(&str) -> Option<String>`, `files::remote_parent(&str) -> String`, `files::crumbs(path, windows_local: bool) -> Vec<Crumb { label, path }>`, `files::validate_typed_path(text, windows_local, remote) -> Result<String, &'static str>`, `files::normalize_remote_dir(&str) -> String`.

- [ ] Tests in temp dirs (spec 4.3): files and folders with sizes and times; `..` present in a subfolder and absent at a root; a missing folder is an error; dotfiles listed; a folder link is a folder (skip where the OS refuses to make links); crumbs for `C:\Users\a`, `C:/Users/a`, `/`, `/home/x`; the two validation messages verbatim; remote parent of `/a/b`, `/a`, `/`; normalisation of `home`, `/home/`, `/`.
- [ ] Fail, implement, green, commit.

### Task 4: Test server speaks exec and SFTP; the SFTP dependency

**Files:** Modify `crates/nexus-core/Cargo.toml` (`russh-sftp = "=3.0.1"`), root `Cargo.lock`, `crates/nexus-core/tests/support/mod.rs`; create `crates/nexus-core/tests/support/sftp.rs` if the server side needs its own file.

**Produces (test support only):** server options `exec: ExecScript` (a function from the command string to `(stdout, stderr, exit_status)`), `sftp_root: Option<PathBuf>` (serves that temp folder over the `sftp` subsystem; `None` refuses the subsystem), and a ready-made `tmsh()` script: `echo X` answers `Syntax Error: unexpected argument "echo"`, `run util bash -c "echo <b64> | base64 -d | bash"` runs the decoded command through the same script, and a `bash_denied` variant answers `Syntax Error:` to that too.

- [ ] A test connects with the existing client code path's primitives (plain russh client in the test), runs `echo hi` over exec and reads stdout, stderr and status apart; opens SFTP and reads the temp folder's names.
- [ ] Existing connection tests still pass. Commit.

### Task 5: Remote links: connect without a terminal, shell probe, SFTP and `ls` listing

**Files:** Modify `crates/nexus-core/src/connection/ssh.rs` (split the connect-and-authenticate part from the terminal loop; no behaviour change for tabs); create `crates/nexus-core/src/files/remote.rs`, `crates/nexus-core/src/files/shell.rs`.

**Consumes:** Task 3's errors and path helpers, Task 4's server.

**Produces:**
- `connection::ssh::connect_authenticated(spec: &SshSpec, verifier/prompter as the tab path takes them, session: None) -> Result<AuthenticatedLink, String>` (exact shape is the implementer's, spec 6).
- `files::NodeTarget { Local, Ssh { label, session_id: Option<String>, spec: SshSpec } }`, `label()`, `is_local()`, `same_target(&self, &Self)`, `cache_key()`, `with_credentials(username, password)` (keeps key and jump), `NodeTarget::custom(host, port, username, password)`.
- `files::RemoteLink` with `async fn connect(...)`, `is_alive()`, `async fn list(&self, dir) -> Result<Vec<FileEntry>, FilesError>`, `async fn run(&self, cmd) -> Result<CommandOutput { stdout, stderr, status }, FilesError>`, `is_tmsh()`, `has_sftp()`.
- `files::parse_ls(&str) -> Vec<FileEntry>` (pure).

- [ ] Tests (spec 4.5): `parse_ls` on a real `ls -la` sample (total line, `.`/`..` skipped, dir flag, size, three date columns, names with one space, a symlink line keeps `-> target`, short lines skipped). Against the test server: SFTP listing equals the temp folder (dirs first, `..` first below the root, none at `/`); a server without SFTP lists through `ls`; SFTP failing for one folder falls to `ls`; `ls` with a non-zero status is an error carrying stderr's first line and no entries; tmsh server is detected, SFTP is not attempted, listing goes through `run util bash`; `bash_denied` gives the `Bash access denied on this node: ...` text verbatim; an unknown host key asks the prompter once and a refusal fails the link without authenticating; a listing that never answers fails after the limit (use a short limit in the test through a parameter).
- [ ] All existing SSH tests pass unchanged. Commit.

### Task 6: Workspace surface and the link cache

**Files:** Modify `crates/nexus-core/src/workspace.rs`; create `crates/nexus-core/src/files/links.rs`.

**Produces:** `Workspace::explorer_nodes() -> Vec<NodeTarget>` (Local, then every SSH session in the manager's order; a circular or missing jump becomes a direct route), `Workspace::node_for_session(profile_id) -> Option<NodeTarget>`, `async Workspace::list_dir(target: &NodeTarget, path: &str) -> Result<Vec<FileEntry>, FilesError>`, `Workspace::forget_remote(&NodeTarget)`, `Workspace::default_local_dir() -> String`; links closed by `close_all_and_flush*`.

- [ ] Tests: nodes from a session store with a direct, a jump and a LOCAL session; two `list_dir` calls reuse one connection (server counts connections); two concurrent calls on a cold cache make one connection; after the server drops the link the next call reconnects; `forget_remote` forces a new connection; local `list_dir` works without any server; closing the workspace closes the links.
- [ ] Green, commit.

### Task 7: One tab strip for Nexus and the explorer

**Files:** Create `crates/nexus-app/src/widgets/tab_strip.rs`; modify `crates/nexus-app/src/nexus/{view.rs,tab_strip.rs}`, `crates/nexus-app/src/widgets/mod.rs`.

**Produces:** a strip component taking height, the tabs (`icon`, `icon colour`, `label`, `active`, optional trailing), the "+" width and tooltip, the Close All tooltip, and callbacks for select, close, new, close-all and context menu; styles and widths from `nexus_tab_style` / `nexus_tab_width` as today.

- [ ] Nexus draws through it; every existing Nexus tab-strip test passes without edits to its assertions. A new test draws the component at height 38 with two tabs and checks the frame, "+" (34x38) and tab bounds.
- [ ] Screenshot of the Nexus page before and after (release binary, temp home): identical. Commit.

### Task 8: The explorer page: tabs, one pane drawn, local browsing with the keyboard

**Files:** Create `crates/nexus-app/src/explorer/{mod.rs,page.rs,tab.rs,pane.rs,rows.rs,icons.rs,status.rs}`; modify `crates/nexus-app/src/shell/root.rs` (the page replaces the placeholder), `crates/nexus-app/src/assets.rs` and `assets/icons/*` (Material icons that are missing), `crates/nexus-app/src/main.rs` if a module is added there.

**Consumes:** Tasks 1 to 3, 6 and 7.

**Produces:** `ExplorerPage` (tabs, add/close/close-all, tab menu, `Ctrl+T/W/Tab`), `ExplorerTab` (two `PaneView`s, active pane, dual flag, share, status line), `PaneView` (target, path, `PaneState`, load sequence number, loading/error), drawing of header, table header, rows, footer and the bottom status bar (spec 5.1, 5.2), the key table of spec 5.3 except filter and node picker, scroll-into-view, `q`.

- [ ] Tests (gpui, temp folder as the local start dir through a test hook): strip 38 high, one `Local Explorer` tab at start; row height, column widths and header label states for the three densities; cursor and selection fills; `..` first; the keys of spec 5.3 that this task covers, each with its effect on `PaneState` and on the path; entering a folder and going to the parent; a load error shows the error body with `Retry`; a stale load result is dropped (two loads, the first answering last); the footer and status texts; closing the last tab leaves a fresh local tab; `q` with one tab switches to the Nexus page.
- [ ] Ledger section; screenshot of the page at the three densities. Commit.

### Task 9: Mouse, sort, filter, dual pane, menus, typed path

**Files:** Modify `crates/nexus-app/src/explorer/*`; create `crates/nexus-app/src/explorer/{divider.rs,menus.rs,path_dialog.rs}`.

**Produces:** clicks (plain, double within 500 ms, Ctrl, Shift, mark cell, blank area), wheel moving the cursor, header-click sort persisted and applied to every pane of every tab, the filter bar and `/`, `Ctrl+D`, `Tab`, `Ctrl+H/L`, the divider (drag, clamp, double-click reset), breadcrumb clicks, `Type a path` and `CHANGE DIRECTORY`, row and area context menus with only the working items (spec 5.3).

- [ ] Tests for each of the above with the numbers of spec 5.2 and 5.3 (pane widths at `share` 0.5 and after a drag past the clamp; wheel `dy` 80, 81, 400, 1000, -1; sort message text; filter narrows, keeps the selection, `Esc` closes; menu items present and absent, disabled states; validation messages).
- [ ] Ledger section; screenshots of dual pane, filter open, a sorted column. Commit.

### Task 10: Node picker, credentials, custom SSH, remote panes

**Files:** Create `crates/nexus-app/src/widgets/list_modal.rs` (frame shared with the command palette), `crates/nexus-app/src/explorer/{node_picker.rs,credentials.rs,custom_ssh.rs}`; modify `crates/nexus-app/src/palette/view.rs` (draws through the shared frame, no visible change), `crates/nexus-app/src/explorer/*`.

**Produces:** the picker of spec 5.4 (`F2`, `Ctrl+Space`, the source button, `Switch Node...`, "+" and `Ctrl+T` for a new tab), pane reset and status messages on choosing, remote loading through `Workspace::list_dir`, the loading body, `Retry` (forgets the link) and `Edit Credentials`, tab label and icon following the right target, host-key prompts through the existing dialog, pending prompt dropped when no pane waits any more.

- [ ] Tests: palette tests unchanged; picker rows, badges (`LOCAL`, `SSH`, `ACTIVE`), filter on label or host, the two empty texts, keys, footer buttons; custom SSH defaults and the empty-host error; credentials keep the key; choosing a node resets the pane and relabels the tab (also from the left pane, Dart's quirk); with the in-process SFTP server as a saved session: connect, list, enter a folder, go up, error body on a refused password and recovery through `Edit Credentials`.
- [ ] Ledger section; screenshot of the picker. Commit.

### Task 11: Appearance dialog, zoom keys, help

**Files:** Create `crates/nexus-app/src/explorer/{appearance.rs,help.rs}`; modify `crates/nexus-app/src/explorer/*`.

**Produces:** the dialog of spec 5.5 (four radio groups and the live preview, saved at once, open panes follow), `Ctrl +/-` stepping the density, the status-bar buttons wired, the help dialog of spec 5.6 with only working rows.

- [ ] Tests: each tile writes its key and the open pane redraws with it; density steps stop at both ends; help rows are exactly the list of spec 5.6; dialogs close on their keys.
- [ ] Ledger section; screenshots. Commit.

### Task 12: Documents, release check, whole-branch review

**Files:** `README.md`, `docs/superpowers/plans/2026-12-13-file-explorer-browse-visual-ledger.md`, pointers in the earlier specs that say the page is not built.

- [ ] README: what the page does, what is not there yet (parts 2 to 4), the F5 path and what the owner must try on a real device.
- [ ] `cargo build --release -j 2`; `--smoke` on a temp home; screenshots of the final page.
- [ ] Whole-branch review by a fresh reviewer on the most capable model; one fix wave; one scoped re-review. Then the finishing-a-development-branch menu.
