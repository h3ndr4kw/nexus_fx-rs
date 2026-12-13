# File Explorer, part 2 (file operations in place): plan

**Goal:** delete, rename, new file, new folder and copy path in the File Explorer, on this
computer and on SFTP, shell and tmsh (F5) nodes.

**Spec:** `docs/superpowers/specs/2026-12-13-nexus-fx-rs-file-explorer-operasi-design.md`
(texts, keys, menus and decisions are there; not repeated here).

## Global constraints

- `cargo test --workspace -j 1` and `cargo clippy --workspace --all-targets -j 1 -- -D warnings`
  stay green. Never `cargo fmt`, never `cargo clean`.
- Tests use temp folders and the in-process test server only; never the real data folders.
- No control that does nothing: copy, move, paste and file clipboard are not shown (part 3).
- Error texts never carry a password.

## Review focus

- A name or path holding quotes, `$()`, a leading `-`, spaces or a newline.
- Deleting a link or junction to a folder: its target's content must survive.
- A shell that reports no or a wrong exit status (tmsh).
- A second operation started while the first still runs; a tab closed before it ends.
- A delete that fails half way: what the pane shows and says.

## Tasks

### 1. Core: names and this computer (`files/ops.rs`)
Produces:
`validate_new_name(&str) -> Result<String, &'static str>`;
`local_create_file(dir, name)`, `local_create_dir(dir, name)`,
`local_rename(path, new_name)`, `local_delete(path)`, all `-> Result<(), FilesError>`.
Tests: the three name errors; existing name refused (other case too, Windows); rename that only
changes case works; delete of a folder with content; delete of a junction leaves the target;
missing entry is `'{name}' no longer exists.`; a drive root is refused.

### 2. Core: remote (`files/remote_ops.rs`, on `RemoteLink`)
Produces, on `RemoteLink`: `exists(path) -> Result<bool>`, `create_file(path)`,
`create_dir(path)`, `rename(from, to)`, `delete(path, is_dir)`.
- A shell command is sent as `<command> 2>&1; echo "__NEXUS_RC__$?"`; the marker, not the exit
  status of the channel, says how it ended (tmsh does not pass bash's status on). No marker:
  an error.
- `RemoteLink` remembers whether the probe found a shell; an SFTP node without one removes a
  folder by walking it over SFTP (links not followed).
- `/` and the empty path are refused for delete.
Test server: folders behind a mutex; `rm -rf`, `mv`, `mkdir`, `test`, `set -C; : >` in the
fake shell; SFTP `lstat`, `open`, `mkdir`, `rename`, `remove`, `rmdir`.
Tests: each operation on SFTP, shell and tmsh; permission denied is an error that names the
reason; hostile names arrive quoted; walk without a shell; no marker is an error.

### 3. Core: workspace
Produces on `Workspace`: `create_file(target, dir, name)`, `create_dir(target, dir, name)`,
`rename_entry(target, path, new_name)`, `delete_entry(target, path)`; all
`async -> Result<(), FilesError>`. The existence checks are here (`'{name}' already exists.`,
`'{name}' no longer exists.`), so is the time limit (30 s; delete 10 min). The task is not
aborted when the caller goes away. A link found dead by the first check is made anew once.
Tests: through a workspace against the server and temp folders.

### 4. App: confirm and prompt dialogs (`explorer/dialogs.rs`)
`ConfirmDialog` (y, n, Esc, arrows, Enter/Space; initial button chosen by the caller) and
`PromptDialog` (label, initial value, validator); `PathDialog` becomes a `PromptDialog` user.
Tests: default focus on Cancel keeps Enter from deleting; validator message stays in the dialog.

### 5. App: the operations (`explorer/ops.rs`, `page.rs`)
Targets (spec 4.1), keys (4.2), menus (4.3), help rows, delete/rename/new/copy path flows
(4.4 to 4.7), one operation per pane, reload of every pane on the changed folder (4.8).
`PaneState` gains `unmark(path)` and `move_to_name(name)` (keeps marks).
Tests: each flow in a temp home through keys and dialogs; menu items and their disabled state;
failed delete half way reloads and counts; second operation refused; closed tab.

### 6. Close
Visual ledger `2026-12-13-file-explorer-ops-visual-ledger.md`, README, whole-branch review
(opus), release build, `--smoke`, window captures.
