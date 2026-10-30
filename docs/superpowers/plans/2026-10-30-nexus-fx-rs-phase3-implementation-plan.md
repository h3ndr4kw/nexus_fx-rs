# NexusFX Rust (`nexus_fx-rs`) — Phase 3: Nexus Interactive Notebook Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement the Phase 3 Nexus Interactive Notebook for `nexus_fx-rs`, including `PlaybookBlock` / `PlaybookDocument` models (with selection-aware line extraction), `PlaybookParser` (supporting `.nxnb`, `.md`, `.markdown`, `.docx` via ZIP + OpenXML `word/document.xml`, and `.sh`/`.bash`/`.conf`/`.txt` scripts), and `InteractiveRunbookSidebar` (Right Sidebar with permanent `Files` tab, hierarchical file tree, opened notebook tabs, Find in Document, block editing/insertion/deletion/undo, `ScriptCellState` with mandatory `FuzzySearchableDropdown`, and multi-target execution with `FloatingSendProgressState`).

**Architecture:**
- **Playbook Models (`src/models/playbook_models.rs`):** Defines `PlaybookBlockType` (`Heading`, `Text`, `ScriptCell`), `PlaybookBlock` (with `lines()` and `selected_lines(selection_range)`), and `PlaybookDocument`.
- **Playbook Parser (`src/services/playbook_parser.rs`):** Implements `parse_markdown`, `serialize_to_markdown`, `parse_script`, `parse_docx`, `serialize_to_docx`, `load_from_path`, and `save_to_path`. Uses `zip` (with `deflate` feature) and `roxmltree` for `.docx` OpenXML `word/document.xml` parsing and round-trip archive preservation.
- **Interactive Runbook Sidebar & Script Cells (`src/ui/interactive_runbook_sidebar.rs`):** Implements the right-hand Nexus Notebook panel with hierarchical file tree (`FileTreeNode`), opened document tabs (`OpenRunbookTab`), document Find bar (`SearchMatchLocation`), block undo history (`DeletedBlockHistory`), per-cell `FuzzyDropdownState<String>` target selector, and `FloatingSendProgressState` modal execution progress card integrated with `NexusPaneState`.

**Tech Stack:**
- Rust 2024 (`gpui-pre = "=0.3.10"`, `gpui-pre-platform = "=0.3.10"`)
- `roxmltree = "0.21"`
- `zip = { version = "2.2", default-features = false, features = ["deflate"] }`

---

## File Structure

- **Modify:**
  - `Cargo.toml` — Add `roxmltree = "0.21"` and `zip = { version = "2.2", default-features = false, features = ["deflate"] }`.
  - `src/models/mod.rs` — Export `pub mod playbook_models;`.
  - `src/services/mod.rs` — Export `pub mod playbook_parser;`.
  - `src/ui/mod.rs` — Export `pub mod interactive_runbook_sidebar;`.
  - `src/ui/nexus_workspace_view.rs` — Embed `InteractiveRunbookSidebarState` into `NexusPaneState`, add right-sidebar toggle and GPUI rendering for the notebook sidebar and `FloatingSendProgressDialog`.
- **Create:**
  - `src/models/playbook_models.rs` — `PlaybookBlockType`, `PlaybookBlock`, and `PlaybookDocument`.
  - `src/services/playbook_parser.rs` — `PlaybookParseError` and `PlaybookParser`.
  - `src/ui/interactive_runbook_sidebar.rs` — `FileTreeNode`, `OpenRunbookTab`, `SearchMatchLocation`, `FloatingSendProgressState`, `InteractiveRunbookSidebarState`, and GPUI rendering (`render_interactive_runbook_sidebar`, `render_floating_send_progress_dialog`).

---

### Task 1: Playbook Models & Selection-Aware Line Extraction (`src/models/playbook_models.rs`)

**Files:**
- Modify: `Cargo.toml`
- Modify: `src/models/mod.rs`
- Create: `src/models/playbook_models.rs`

- [ ] **Step 1: Add `roxmltree` and `zip` to `Cargo.toml` and write unit tests in `src/models/playbook_models.rs`**
  Test:
  - `PlaybookBlock::lines()` normalizes `\r\n` and `\r` to `\n` and removes trailing blank lines.
  - `PlaybookBlock::selected_lines(Some((start, end)))` extracts only the lines overlapping `[start, end)` and removes trailing blank lines; returns all lines when `None` or collapsed `(pos, pos)`.

- [ ] **Step 2: Implement `src/models/playbook_models.rs` and export in `src/models/mod.rs`**
  Run `cargo test --lib --no-default-features` and verify tests pass.

---

### Task 2: Playbook Parser — Markdown, Script & DOCX OpenXML (`src/services/playbook_parser.rs`)

**Files:**
- Modify: `src/services/mod.rs`
- Create: `src/services/playbook_parser.rs`

- [ ] **Step 1: Write unit tests for `PlaybookParser` in `src/services/playbook_parser.rs`**
  Test:
  - `parse_markdown` extracts `# H1`..`###### H6` headings, text paragraphs, and fenced code blocks (` ```sh ... ``` `) into `PlaybookBlockType::ScriptCell`, sets document `title` from the first H1 (or fallback heading/filename), and round-trips via `serialize_to_markdown`.
  - `parse_script` wraps `.sh`/`.conf` content in a single `ScriptCell` block.
  - `serialize_to_docx` and `parse_docx` round-trip headings (`Heading1`, `Heading2`), narrative paragraphs, and `Consolas` monospace code blocks, and preserve custom extra files in an existing `.docx` ZIP archive.
  - `parse_docx` returns `Err(PlaybookParseError)` on invalid ZIP bytes or missing `word/document.xml`.

- [ ] **Step 2: Implement `src/services/playbook_parser.rs` and export in `src/services/mod.rs`**
  Run `cargo test --lib --no-default-features` and verify all tests pass.

---

### Task 3: Interactive Runbook Right Sidebar, `ScriptCellState` & `FloatingSendProgressDialog` (`src/ui/interactive_runbook_sidebar.rs`, `src/ui/nexus_workspace_view.rs`)

**Files:**
- Modify: `src/ui/mod.rs`
- Create: `src/ui/interactive_runbook_sidebar.rs`
- Modify: `src/ui/nexus_workspace_view.rs`

- [ ] **Step 1: Write unit tests in `src/ui/interactive_runbook_sidebar.rs`**
  Test:
  - File tree scanning filters supported extensions (`.nxnb`, `.md`, `.docx`, `.sh`, etc.), creates new `.nxnb` notebooks and folders, and opens documents in tabs.
  - Block operations (`insert_block_above`, `insert_block_below`, `update_block_content`, `delete_block`, `undo_delete_block`) and document search (`set_search_query`, `next_match`, `prev_match`) work accurately.
  - Every `ScriptCell` target dropdown uses `FuzzyDropdownState<String>` (`FuzzySearchableDropdown`).
  - Executing a script cell dispatches commands to the resolved target terminal(s) in `NexusPaneState`, updates `FloatingSendProgressState`, and records `last_executed_time` and `last_executed_target`.

- [ ] **Step 2: Implement `src/ui/interactive_runbook_sidebar.rs` and wire into `src/ui/nexus_workspace_view.rs`**
  Run `cargo test --lib --no-default-features`, `cargo test`, and `cargo build` and verify 0 errors and 0 warnings.

- [ ] **Step 3: Commit Phase 3 implementation**
  `git commit -m "feat(notebook): implement Phase 3 Nexus Interactive Notebook (PlaybookParser, RunbookSidebar, ScriptCell, ProgressDialog)"`
