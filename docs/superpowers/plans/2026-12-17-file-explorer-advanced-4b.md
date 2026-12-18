# File Explorer part 4B (Compare) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (this session builds it inline). Steps use checkbox (`- [ ]`) syntax.

**Goal:** `=` compares two files side by side as the Dart app does (select for compare, binary notice, diff dialog).

**Architecture:** the diff engine and the binary test live in `nexus-core` (`files/diff.rs`, no UI); `Workspace::read_bytes` reads a file of any node with a limit; the app adds the compare flow to `ExplorerPage` (`explorer/compare.rs`) and the dialog (`explorer/compare_view.rs`).

**Tech Stack:** Rust, gpui-pre 0.3.10, gpui-component 0.8.1, russh-sftp (via the existing `RemoteLink`).

**Spec:** `docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`, section 12.

## Global Constraints

- Windows only; `-j 1`, one cargo command at a time, never `cargo clean`/`fmt`.
- No test reads or writes `%USERPROFILE%\.nexus_fx*` or `Documents\NexusFX`; tests use temp homes.
- Texts, colours and keys are Dart's (spec 12.1 and 12.3); no fake controls; no animations.
- Compare never writes anything.

## Review Focus

- A file that grows after it was listed (limit on bytes read, not only on the listed size).
- Two files that are the same file (compare with itself shows "No differences").
- A pane that reloads or a tab that closes while the files are read or the diff runs (stale answers dropped).
- A file with no final newline, CR only, a BOM, tabs, very long lines, 100 000 lines with one change.
- Files with invalid UTF-8 (shown as U+FFFD, nothing written).

---

### Task 1: The diff engine

**Files:** Create `crates/nexus-core/src/files/diff.rs`; modify `files/mod.rs` (`pub mod diff;`).

**Interfaces:** Produces `compute_text_diff(left, right, ignore_trim_whitespace: bool, tab_size: usize, timeout_ms: u64) -> TextDiff`, `looks_binary(&[u8]) -> bool`, `RowKind`, `DiffLine`, `DiffRow`, `Hunk`, `TextDiff`.

- [ ] Port `text_diff.dart` (Myers bisection, pairing, character diff with islands folded in).
- [ ] Tests: identical, one change, pairing with character ranges, added and removed, whitespace only with and without the option, line endings, empty sides, BOM, tabs, an expired limit still covers every line once, 10 000 lines with one change.
- [ ] `cargo test -p nexus-core --lib diff` passes.
- [ ] Commit.

### Task 2: Reading a file of a node

**Files:** Modify `crates/nexus-core/src/workspace.rs`.

**Interfaces:** Produces `Workspace::read_bytes(&NodeTarget, path, size, limit) -> Result<Vec<u8>, FilesError>` (a limit on the bytes read).

- [ ] Local: read with a limit; node: `RemoteLink::read_all`; refuse more than `limit` bytes.
- [ ] A node test in `tests/files_remote.rs` (read, over the limit).
- [ ] Commit.

### Task 3: The compare flow

**Files:** Create `crates/nexus-app/src/explorer/compare.rs`; modify `page.rs` (key `=`, `compare_mark` field, menus), `dialogs.rs` (help row), `mod.rs`.

**Interfaces:** Produces `ExplorerPage::{initiate_compare, select_for_compare, open_compare}`.

- [ ] `=` with the statuses of spec 12.1; refusals; the pick across panes and nodes.
- [ ] Menu items `Compare Selected`, `Compare with '<pick>'`, `Select for Compare`.
- [ ] Binary notice and status; 20 MiB refusal; read errors.
- [ ] App tests with a fake dialog opener (files in a temp home).
- [ ] Commit.

### Task 4: The dialog

**Files:** Create `crates/nexus-app/src/explorer/compare_view.rs`.

- [ ] Toolbar, locations row, two columns, gutter marks, filler stripes, overview strip, `F7` / `Shift+F7` / `Alt+Down` / `Alt+Up`, Swap, Ignore whitespace, `Esc`.
- [ ] The diff runs off the UI thread; an answer for a replaced computation is dropped.
- [ ] Tests: opens on the first change, steps and wraps, swap turns sides, toggle recomputes, identical files say so.
- [ ] Commit.

### Task 5: Finish

- [ ] README rows, visual ledger, spec notes.
- [ ] Clippy `--workspace --all-targets -- -D warnings`, full tests.
- [ ] Independent review of the whole branch (read-only), fixes, release build, `--smoke`, screenshots if possible.
- [ ] Report with merge / push and PR / keep.
