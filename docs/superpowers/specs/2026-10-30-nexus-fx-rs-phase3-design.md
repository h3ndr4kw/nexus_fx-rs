# NexusFX Rust (`nexus_fx-rs`) — Phase 3 Design Specification: Nexus Interactive Notebook

**Date:** 2026-10-30
**Status:** Draft for User Review
**Scope:** Phase 3 — Playbook/Runbook Models & Parser (`.nxnb`, `.md`, `.docx`, `.sh`), Hierarchical Runbook File Tree, Interactive Notebook Document Renderer (`ScriptCellState` with mandatory `FuzzySearchableDropdown`), and Multi-Target Script Execution with `FloatingSendProgressDialog`.

---

## 1. Objectives & Architectural Decisions

1. **100% Format Compatibility with Flutter `nexus_fx` Runbooks & Notebooks:**
   - Support `.nxnb` (Nexus Notebook Markdown), `.md`, `.markdown`, `.docx` (Word OpenXML archive `word/document.xml`), and plain script files (`.sh`, `.bash`, `.txt`, `.conf`).
   - Fenced code blocks (` ```sh ... ``` `) in Markdown/Notebook files and monospace-font (`Consolas`, `Courier`, `Cascadia`, `JetBrains Mono`, etc.) or code-styled paragraphs in `.docx` files automatically become executable `ScriptCell` blocks.
   - Headings (`#`..`######` or Word `Heading1`..`Heading6`/`Title`/`Subtitle`) become `Heading` blocks, and narrative paragraphs become `Text` blocks.
   - Editing and saving a `.docx` file preserves non-document entries in the ZIP container while updating `word/document.xml`.
2. **Mandatory `FuzzySearchableDropdown` for Script Cell Target Selection (`GEMINI.md`):**
   - Every `ScriptCell` block's target selector uses `FuzzyDropdownState<NotebookTarget>` (`SyncedWithCommandPane` or any `BroadcastTarget` from `NexusPaneState`), never a plain non-searchable dropdown.
3. **Selection-Aware Multi-Line Execution & Floating Progress Dialog:**
   - Running a `ScriptCell` extracts only the selected lines if a text range is selected, or all non-empty trailing-trimmed lines otherwise.
   - Executing a script cell updates `FloatingSendProgressState` (`target_node`, `current_line_index`, `total_lines`, `current_command`, `is_completed`, `error_message`) and dispatches each line to the resolved terminal tab(s) in `NexusPaneState`, recording `last_executed_time` and `last_executed_target` on the block.

---

## 2. Subsystem Design

### 2.1 Playbook Models (`src/models/playbook_models.rs`)
- `PlaybookBlockType`:
  - `Heading`
  - `Text`
  - `ScriptCell`
- `PlaybookBlock`:
  - `id: String`
  - `block_type: PlaybookBlockType`
  - `heading_level: u8` (`1..=6`)
  - `content: String`
  - `target_node_override: Option<String>`
  - `last_executed_time: Option<DateTime<Utc>>`
  - `last_executed_target: Option<String>`
  - `lines(&self) -> Vec<String>`: normalizes `\r\n` / `\r` to `\n` and trims trailing empty lines.
  - `selected_lines(&self, selection_range: Option<(usize, usize)>) -> Vec<String>`: extracts all lines overlapping the character byte/char selection range, matching Flutter `_getSelectedLines()`.
- `PlaybookDocument`:
  - `file_path: String`
  - `title: String`
  - `blocks: Vec<PlaybookBlock>`
  - `is_modified: bool`

### 2.2 Playbook Parser (`src/services/playbook_parser.rs`)
- `PlaybookParseError` (`thiserror::Error`):
  - `InvalidDocxArchive(String)`
  - `MissingDocumentXml`
  - `EmptyDocumentXml`
  - `XmlParse(String)`
  - `Io(std::io::Error)`
- `PlaybookParser`:
  - `parse_markdown(file_path: &str, content: &str) -> PlaybookDocument`
  - `parse_script(file_path: &str, content: &str) -> PlaybookDocument`
  - `serialize_to_markdown(doc: &PlaybookDocument) -> String`
  - `parse_docx(file_path: &str, bytes: &[u8]) -> Result<PlaybookDocument, PlaybookParseError>` (uses `zip` crate to read `word/document.xml`, extracts `<w:p>` paragraphs, checks `<w:pStyle>` for headings and `<w:rFonts>` / `<w:rStyle>` for monospace code blocks)
  - `serialize_to_docx(doc: &PlaybookDocument, existing_bytes: Option<&[u8]>) -> Result<Vec<u8>, PlaybookParseError>`
  - `load_from_path(path: &Path) -> Result<PlaybookDocument, PlaybookParseError>` and `save_to_path(doc: &PlaybookDocument, path: &Path) -> Result<(), PlaybookParseError>`

### 2.3 Interactive Runbook Right Sidebar (`src/ui/interactive_runbook_sidebar.rs`)
- **Tabs & File Tree:**
  - `active_tab_index: usize`: `0` = permanent `Files` tab; `1..=N` = `open_tabs[active_tab_index - 1]`.
  - `FileTreeNode`: `path: PathBuf`, `name: String`, `depth: usize`, `is_directory: bool`, `is_expanded: bool`.
  - Directory scanner filters for supported extensions (`.nxnb`, `.md`, `.markdown`, `.docx`, `.sh`, `.bash`, `.txt`, `.conf`), sorts folders and files case-insensitively, and supports:
    - `toggle_folder`, `collapse_all_folders`, `refresh_files`
    - `create_new_notebook(name)` (auto-appends `.nxnb`, writes `# <name>\n`, opens in tab)
    - `create_new_folder(name)`
    - `delete_path(path)` (closes any affected open tabs)
- **Notebook Document Editing, Find & Block Undo:**
  - `insert_block_above(index, block_type)` / `insert_block_below(index, block_type)`
  - `update_block_content(block_id, new_content)` (marks `doc.is_modified = true`, clears `last_executed_time`)
  - `delete_block(block_id)` (pushes onto `deleted_block_history` stack) and `undo_delete_block()`
  - `find_in_document(query)` -> populates `Vec<SearchMatchLocation { block_index, match_index_in_block }>`, with `next_match()` and `prev_match()`.
- **`ScriptCellWidget` & `FloatingSendProgressDialog`:**
  - Each `ScriptCell` has a `FuzzyDropdownState<String>` target selector (`"Synced with Command Pane"`, `"All Connected Sessions"`, `"Active Left & Right Split Panes"`, plus individual open tab labels).
  - Clicking **Run (▷)** or pressing `Ctrl+Enter` / `Shift+Enter` runs `execute_script_cell(block_id, selection_range, nexus_pane_state)`:
    - Opens `FloatingSendProgressState` with `total_lines`, steps through each line, sends it to the resolved target tab(s) in `NexusPaneState`, marks `is_completed = true`, and updates `block.last_executed_time` and `block.last_executed_target`.

---

## 3. Verification & Testing Strategy

1. **Markdown & Script Parser Roundtrip Unit Tests (`src/services/playbook_parser.rs`):**
   - Verify headings (`# H1`..`###### H6`), narrative paragraphs, and fenced code blocks (` ```sh ... ``` `) parse into `PlaybookDocument` and round-trip via `serialize_to_markdown`.
   - Verify plain `.sh` / `.conf` files parse as single-cell `PlaybookDocument`.
2. **DOCX Parser & Serializer Roundtrip Unit Tests (`src/services/playbook_parser.rs`):**
   - Verify `serialize_to_docx` + `parse_docx` round-trips headings (`Heading1`, `Heading2`), narrative paragraphs, and `Consolas` monospace code blocks, and preserves extra entries in an existing `.docx` ZIP archive.
   - Verify corrupt bytes or missing `word/document.xml` return `PlaybookParseError`.
3. **Selection-Aware Line Extraction & Runbook Sidebar Unit Tests (`src/ui/interactive_runbook_sidebar.rs`):**
   - Verify `PlaybookBlock::selected_lines` extracts only overlapping lines when a selection range is active, and all lines when collapsed.
   - Verify file tree scanning, `.nxnb` creation, block insertion/deletion/undo, document find (`next_match`/`prev_match`), and multi-target execution through `NexusPaneState` with `FloatingSendProgressState`.
4. **Full Build & GPUI Compilation Gate:**
   - `cargo test --no-default-features`, `cargo test`, and `cargo build` (with `gui` feature enabled) must exit 0 with 0 warnings.
