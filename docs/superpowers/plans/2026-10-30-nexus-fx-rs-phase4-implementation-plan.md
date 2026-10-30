# NexusFX Rust (`nexus_fx-rs`) — Phase 4: Dual-Pane File Explorer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement Phase 4 Dual-Pane File Explorer for `nexus_fx-rs`, including domain models (`ExplorerNodeTarget`, `FileExplorerItem`, `SmartIconKind`, `TableColumnFilter`), `FileExplorerService` (local operations, archives `.zip`/`.tar.gz`, remote SFTP/shell fallback routines, cross-transfers), and full GPUI `FileExplorerView` (dual independent panes with mandatory `FuzzySearchableDropdown`, Excel-style column filter headers, cross-pane transfers with progress dialog, built-in editor/viewer modal, and shortcuts help dialog).

**Architecture:**
- **Domain Models (`src/models/file_explorer_models.rs`):** Defines `ExplorerNodeTarget`, `FileExplorerItem` (with `format_size`, `format_datetime`, and parent directory navigation), `SmartIconKind` extension classifier, `TableColumnKey`, `TableColumnFilter`, and `FileTransferProgress`.
- **File Explorer Service (`src/services/file_explorer_service.rs`):** Implements local file management, recursive copy with progress, merging, archive compression/extraction (`.zip` and `.tar.gz`), remote command-driven operations (`ls -la` parsing, `cat`, `touch`, `mkdir -p`, `rm -rf`, `mv`, `base64` decode stream), and cross-pane transfers (`upload_local_to_remote`, `download_remote_to_local`).
- **Dual-Pane View (`src/ui/file_explorer_view.rs`, `src/ui/main_workspace.rs`):** Replaces placeholder view with interactive `FileExplorerView` containing independent `PaneController`s, `FuzzyDropdownState<ExplorerNodeTarget>`, Excel-style sort & checklist filter headers, keyboard navigation (`[Tab]`, `[Ctrl+d]`, `[j/k]`, `[Space]`, `[c]`, `[m]`, `[d]`, `[r]`, `[n]`, `[N]`, `[o/v]`, `[F1]`), and modal dialogs.

**Tech Stack:**
- Rust 2024 (`gpui-pre = "=0.3.10"`, `gpui-pre-platform = "=0.3.10"`)
- `zip = { version = "2.2", default-features = false, features = ["deflate"] }`
- `flate2 = "1.1"`
- `tar = "0.4"`
- `chrono = { version = "0.4", features = ["serde"] }`

---

## File Structure

- **Modify:**
  - `Cargo.toml` — Add `tar = "0.4"`.
  - `src/models/file_explorer_models.rs` — Comprehensive file explorer models, smart icon classifier, and column filter models.
  - `src/services/mod.rs` — Export `pub mod file_explorer_service;`.
  - `src/ui/mod.rs` — Export `pub mod file_explorer_view;` and deprecate placeholder.
  - `src/ui/main_workspace.rs` — Wire `FileExplorerView` into `MainWorkspaceState`.
- **Create:**
  - `src/services/file_explorer_service.rs` — Local filesystem, archive, and remote transfer service.
  - `src/ui/file_explorer_view.rs` — Dual-pane file explorer view, filter headers, editor modal, and help dialog.

---

### Task 1: File Explorer Models & Smart Icon Classifier (`src/models/file_explorer_models.rs`)

**Files:**
- Modify: `Cargo.toml`
- Modify: `src/models/file_explorer_models.rs`

- [ ] **Step 1: Add `tar = "0.4"` to `Cargo.toml` and write unit tests in `src/models/file_explorer_models.rs`**
  Test:
  - `FileExplorerItem::format_size` formats bytes into B, KB, MB, and GB boundaries.
  - `FileExplorerItem::format_datetime` formats timestamp as `Mon DD HH:MM`.
  - `ExplorerNodeTarget::from_session` accurately transfers SSH host, port, username, password, and Jump Host settings.
  - `SmartIconKind::from_filename` classifies `.rs`, `.py`, `.sh`, `.json`, `.zip`, `.pcap`, `.md`, `.png`, and `.pem` into distinct categories with corresponding colors.
  - `TableColumnFilter` evaluates sorting and multi-select checklist inclusion.

- [ ] **Step 2: Implement expanded `src/models/file_explorer_models.rs`**
  Run `cargo test --lib --no-default-features` and verify tests pass.

---

### Task 2: File Explorer & Archive Engine (`src/services/file_explorer_service.rs`)

**Files:**
- Modify: `src/services/mod.rs`
- Create: `src/services/file_explorer_service.rs`

- [ ] **Step 1: Write unit tests for `FileExplorerService` in `src/services/file_explorer_service.rs`**
  Test:
  - Local listing returns directory items and files, places `..` at the top when not at root, and applies case-insensitive filter.
  - File and folder creation, renaming, moving, and deletion work correctly.
  - Recursive directory copying updates progress callback.
  - Multi-file text merge concatenates file contents with newlines.
  - Archive creation and extraction (`.zip` and `.tar.gz`) restores files losslessly.
  - `parse_ls_output` parses POSIX `ls -la` rows into `FileExplorerItem`s with permissions, sizes, dates, and names.

- [ ] **Step 2: Implement `src/services/file_explorer_service.rs` and export in `src/services/mod.rs`**
  Run `cargo test --lib --no-default-features` and verify all tests pass.

---

### Task 3: Dual-Pane File Explorer UI, Column Filter Headers, Transfers & Modals (`src/ui/file_explorer_view.rs`, `src/ui/main_workspace.rs`)

**Files:**
- Modify: `src/ui/mod.rs`
- Create: `src/ui/file_explorer_view.rs`
- Modify: `src/ui/main_workspace.rs`

- [ ] **Step 1: Write unit tests in `src/ui/file_explorer_view.rs`**
  Test:
  - `PaneController` initializes with `FuzzyDropdownState<ExplorerNodeTarget>`, loads local items, and handles cursor navigation (`move_cursor`).
  - Column sorting toggles Ascending -> Descending -> Cleared; checklist filtering narrows displayed items.
  - Selection management: single-item select, range selection (`Shift+Down/Up`), and multi-select toggle (`[Space]`).
  - Active pane toggling (`[Tab]`) and dual-pane view toggling (`[Ctrl+d]`).
  - Cross-pane copy/move simulation initiates transfer progress and updates destination list.
  - Built-in text editor loads file content, allows editing, and saves.

- [ ] **Step 2: Implement `src/ui/file_explorer_view.rs` and wire into `src/ui/main_workspace.rs`**
  Implement full GPUI rendering:
  - Dual pane split layout with active pane border highlighting.
  - Address bar with breadcrumb path, Up button (`..`), and Refresh button.
  - Column header row with sort arrows and filter indicators.
  - Items list with smart extension icons and row selection.
  - Filter bar, shortcuts help dialog, editor/viewer modal, and transfer progress dialog.

- [ ] **Step 3: Run full verification (`cargo test` and `cargo build`)**
  - Run `cargo test --no-default-features`
  - Run `cargo test`
  - Run `cargo build`
  Verify 0 errors and 0 warnings.

- [ ] **Step 4: Commit Phase 4 implementation**
  `git commit -m "feat(explorer): implement Phase 4 Dual-Pane File Explorer (Local & SFTP via Jump Host, TableFilterHeader, Transfers, Archives & Editor)"`
