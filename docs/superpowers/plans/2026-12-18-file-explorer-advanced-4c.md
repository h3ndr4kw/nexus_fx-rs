# File Explorer part 4C (Compress, Extract) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (this session builds it inline). Steps use checkbox (`- [ ]`) syntax.

**Goal:** `z` compresses the marked rows and `x` extracts an archive, on this computer and on a node, as the Dart app does, with progress in the status bar.

**Architecture:** everything that is not UI lives in `nexus-core` (`files/archive.rs`: names, node commands, parsing, progress tracker; `files/archive_local.rs`: tar.gz, tar and zip with the crates in the tree, bsdtar for tar.bz2 and tar.xz; `RemoteLink::{compress, extract}` over `open_exec`); `Workspace` gives the page two async calls with a progress callback and counts running archive jobs for the quit guard; the app adds the flow to `ExplorerPage` (`explorer/archive.rs`), the status-bar progress, the menu rows, the help rows and the Settings tiles.

**Tech Stack:** Rust, gpui-pre 0.3.10, gpui-component 0.8.1, `tar` 0.4, `flate2` 1.1, `zip` 2.2, russh (via `RemoteLink`).

**Spec:** `docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`, section 13 (decisions 13.6 approved by the owner 2026-12-18).

## Global Constraints

- Windows only; `-j 2`, one cargo command at a time, never `cargo clean` or `cargo fmt`; long output to a log file in the job's `tmp`.
- No test reads or writes `%USERPROFILE%\.nexus_fx*` or `Documents\NexusFX`; tests use temp homes and temp folders.
- Texts, keys and statuses are Dart's (spec 13.1); no fake controls; no animations.
- Never a half-made archive or folder under its final name (spec 13.3, 1 to 3). Names are quoted for the shell, never put in one as they are.
- The existing `files/service.rs` archive functions stay as they are and are not used.

## Review Focus

- A failure or a lost connection in the middle: no archive under the final name, no `.nexus-part` left, the folder made by Extract removed, and only that folder.
- Extract of an entry with `..`, an absolute path, a link that points out, a name with `\` or a drive letter, on this computer.
- Names with spaces, quotes, `$`, a leading `-`, a newline; a name that exists (also one that appears while the job runs).
- Progress: no division by zero, never above 100%, the last 1% held back until the tool ended, a file larger than its listed size.
- A pane that reloads, a tab that closes, or a second `z` while a job runs; the job's answer applied to the right tab and folder.
- The quit guard counts the job, and a finished job stops counting even after an error.

---

### Task 1: The pure parts

**Files:** Create `crates/nexus-core/src/files/archive.rs`; modify `files/mod.rs` (`pub mod archive;`).

**Interfaces:** Produces `ArchiveKind`, `archive_kind_of(name)`, `archive_base_name(name)`, `unique_name(name, &existing, suffix)`, `default_archive_name(sources, current_dir_name, format, &existing)`, `ArchiveFormat` (`TarGz`, `Zip`, `label`, `extension`), `compress_command(...)`, `extract_command(...)`, `stats_command(...)`, `parse_stats(&str)`, `parse_verbose_line(line, bsdtar)`, `Progress`, `ProgressTracker`, `describe_failure(status, output, tool)`, `tool_for(...)`, `tar_checkpoint_records(bytes)`.

- [ ] Port `archive_commands.dart` (all but the two `Process` functions), with the node commands writing to `<name>.<pid>-<n>.nexus-part` and ending with `mv -- part final` only after the tool ended with 0 (spec 13.3, 1); a failed run removes the part.
- [ ] Tests, the Dart cases plus: a suffix alone is no archive name (`.zip`), upper-case suffixes, `.tar.gz` before `.gz`, a name with a quote, a newline and a leading `-`, the part name, a tracker fed bytes over the total, entries over the total, checkpoints with the last 1% held back, `finish`, tool-not-installed text for status 127 and for "not found" in the output.
- [ ] `cargo test -j 2 -p nexus-core --lib archive` passes.
- [ ] Commit.

### Task 2: Compress and extract on this computer

**Files:** Create `crates/nexus-core/src/files/archive_local.rs`; modify `files/mod.rs`.

**Interfaces:** Produces `compress_local(dir, names, archive_name, format, &mut dyn FnMut(Progress)) -> Result<(), FilesError>` and `extract_local(archive_path, dest_dir, kind, &mut dyn FnMut(Progress)) -> Result<(), FilesError>`, both blocking (the workspace runs them on a blocking thread).

- [ ] Compress: sizes of every entry first (the tracker's total), then entry by entry into the part file (`tar` + `flate2`, or `zip`), links stored as links, an unreadable file is the error with its path; rename to the final name when whole; a taken name is `'<name>' already exists.`.
- [ ] Extract `tar.gz`, `tar`, `zip`: the folder is created (it must not exist), entries are written one by one with the check of spec 13.3, 2 (a name that is absolute, has `..`, a drive letter or `\`, or goes through a link that points out, is refused with its name); on any error the folder is removed.
- [ ] Extract `tar.bz2`, `tar.xz`: `System32\tar.exe` run without a shell, entry lines as progress (`bsdtar = true`), error text from its messages, the tar.exe-not-found text; the folder is removed on error. Skipped with a message in a test when `tar.exe` is not there.
- [ ] Tests in temp folders: round trips of all three formats with nested folders, empty folders, a file with spaces and a non-ASCII name; progress ends at the total; an unreadable source leaves no part and no archive; a corrupt archive leaves no folder; a zip and a tar with `..`, an absolute name and a link out are refused and leave no folder; extract onto an existing folder is refused and the folder is untouched.
- [ ] `cargo test -j 2 -p nexus-core --lib archive_local` passes.
- [ ] Commit.

### Task 3: Compress and extract on a node, and the workspace calls

**Files:** Modify `crates/nexus-core/src/files/remote_ops.rs` (or a new `remote_archive.rs`), `crates/nexus-core/src/workspace.rs`, `crates/nexus-core/tests/support/mod.rs`, `crates/nexus-core/tests/files_remote.rs`.

**Interfaces:** Produces `RemoteLink::{compress, extract}(.., on_progress)`, `Workspace::{compress, extract}(&NodeTarget, ..., on_progress: impl Fn(Progress) + Send + 'static) -> Result<(), FilesError>` (local and node), `Workspace::archive_jobs() -> usize`.

- [ ] Node: probe stats (entries, bytes, checkpoint support; a failed probe only costs detail), then the verbose command over `open_exec` with the exit marker; lines to the tracker as they arrive; the last lines are the failure text; tool missing says so; the channel is read to its end.
- [ ] `Workspace`: runs local jobs on a blocking thread and node jobs on the runtime; the progress callback is called from there; a counter of running jobs that falls on every way out (use a guard).
- [ ] Extend the fake node to answer the archive commands (it runs `sh`, so `tar` is real; the `zip` test is skipped with a message when `zip` or `unzip` is not on the machine).
- [ ] Node tests: compress and extract with tar.gz, with a name that has a quote and a space, with a failing tool (part removed, no archive), with an existing archive name, with progress calls, with a lost connection (no archive under the final name).
- [ ] `cargo test -j 2 -p nexus-core` passes (the node tests).
- [ ] Commit.

### Task 4: The job on the page

**Files:** Create `crates/nexus-app/src/explorer/archive.rs`; modify `explorer/page.rs` (the job field, the `z` and `x` keys), `explorer/mod.rs`, `explorer/view.rs` (status bar), `explorer/dialogs.rs` if a dialog helper is needed.

**Interfaces:** Produces `ExplorerPage::{ask_compress, ask_extract}` and the status-bar progress.

- [ ] `ask_compress`: the refusals and statuses of spec 13.1, the `COMPRESS` prompt with the suggested name, the new-name rules and the taken-name refusal, the format from the stored setting.
- [ ] `ask_extract`: the same for `EXTRACT` (one file with an archive suffix).
- [ ] The job: one at a time on the page; progress from the workspace callback to the page (repaints at most every 100 ms); the finish says the success or error text and lists the pane again with the cursor on the new item, whichever pane or tab shows that folder; the pane of the job stays usable.
- [ ] Status-bar progress as spec 13.1 (120 px bar, indeterminate until known, percent, items, sizes, entry).
- [ ] App tests with temp folders: a compress and an extract on this computer, the statuses, a second `z` during a job, a name that is taken, a folder that is not an archive, the cursor after success, an error shows the error status and no progress stays.
- [ ] Commit.

### Task 5: Menu, help, Settings, quit guard

**Files:** Modify `explorer/page.rs` (menu rows), `explorer/dialogs.rs` (help rows, `AppearanceDialog` tiles), `crates/nexus-core/src/files/prefs.rs` (the format accessor), `crates/nexus-app/src/shell/root.rs` (`request_close`, `on_window_should_close`).

- [ ] Menu: `Compress...` (`Z`, ` (N items)`) before the compare group with its own divider, `Extract Here` (`X`) only for one file with an archive suffix; none for `..`.
- [ ] Help rows `z` "Compress", `x` "Extract"; the test `the_help_lists_only_what_works` is brought up to date.
- [ ] `ArchiveFormat` read and written through the settings (`tarGz`, `zip`), with a test that the stored value round-trips and that an unknown value reads as `tarGz`; the COMPRESS FORMAT section of the appearance dialog, two tiles with Dart's subtitles.
- [ ] Quit guard: a running archive job asks before the window or tab closes; the window closes after the owner says so, and the job is not waited for. Wording: title "Archive still running", text "A compress or extract is still running. Quitting stops it and may leave a partial file.", buttons "Quit anyway" and "Keep running".
- [ ] Tests for the menu rows, the tiles, the stored format and the quit question.
- [ ] Commit.

### Task 6: Finish

- [ ] README rows, visual ledger (`docs/superpowers/plans/2026-12-18-file-explorer-advanced-4c-visual-ledger.md`), spec notes ("Settled while building 4C").
- [ ] `cargo clippy -j 2 --workspace --all-targets` clean, full `cargo test -j 2 --workspace`.
- [ ] Independent review of the whole branch (read-only agent, the Review Focus above), fixes.
- [ ] Release build, `--smoke`, screenshots if possible.
- [ ] Report with merge / push and PR / keep.
