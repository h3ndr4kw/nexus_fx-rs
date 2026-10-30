# NexusFX Rust (`nexus_fx-rs`) — Phase 4 Design Specification: Dual-Pane File Explorer

**Date:** 2026-10-30
**Status:** Approved for Implementation (Option A: Hybrid SFTP & Shell Fallback)
**Scope:** Phase 4 — Dual-Pane File Explorer (Local & SFTP via Jump Host), Excel-Style `TableColumnFilterHeader`, Cross-Pane File Transfers with Progress Dialog, Archive Tools (`.zip`, `.tar.gz`), Built-in Editor/Viewer Modal, and Retro Terminal Shortcuts Help Dialog.

---

## 1. Overview & Architecture

Phase 4 ports the comprehensive dual-pane file management system from Flutter `nexus_fx` to Rust with `gpui`.

```
+----------------------------------------------------------------------------------------------------------------+
| Title Bar: NexusFX Dual-Pane File Explorer                                            [?] Shortcuts Help [X]   |
+----------------------------------------------------------------------------------------------------------------+
| Left Target: [FuzzySearchableDropdown: Local / SSH / Jump] | Right Target: [FuzzySearchableDropdown: Local / SSH / Jump] |
+------------------------------------------------------------+---------------------------------------------------+
| Address Bar: C:\Dev\projects\nexus_fx         [^ Up] [↻]   | Address Bar: /var/log/nexus              [^ Up] [↻]   |
+------------------------------------------------------------+---------------------------------------------------+
| [Name ▲▼ ⚲]          [Size ▲▼ ⚲]       [Modified ▲▼ ⚲]     | [Name ▲▼ ⚲]          [Size ▲▼ ⚲]       [Modified ▲▼ ⚲] |
| 📁 ..                 - -               - -                 | 📁 ..                 - -               - -             |
| 📁 src                - -               Oct 30 14:20        | 📄 app.log            14.2 MB           Oct 30 15:10    |
| 📄 Cargo.toml          2.4 KB            Oct 30 15:02        | 📄 syslog             2.1 MB            Oct 30 15:12    |
| 📄 README.md           5.1 KB            Oct 30 12:15        | 📦 backup.tar.gz      84.6 MB           Oct 29 02:00    |
+------------------------------------------------------------+---------------------------------------------------+
| Quick Filter: [/] search...                                | Quick Filter: [/] search...                       |
+------------------------------------------------------------+---------------------------------------------------+
| Status Strip: [Tab] Switch Pane | [c] Copy | [m] Move | [d] Delete | [r] Rename | [o/v] View | [F1] Help         |
+----------------------------------------------------------------------------------------------------------------+
```

### Key Architectural Decisions:
1. **Option A — Hybrid SFTP & Shell Fallback:**
   - Supports local filesystem natively (`std::fs`).
   - For SSH and Jump Host sessions (multiplexed via `SshTunnelManager` and `russh`), operations execute over the SSH connection. Where an SFTP channel is negotiated, SFTP commands are used; if SFTP is restricted or disabled on the target server, it automatically falls back to standard POSIX shell commands (`ls -la`, `cat`, `touch`, `mkdir -p`, `rm -rf`, `base64`), matching the resilient behavior of Flutter `nexus_fx`.
2. **Mandatory `FuzzySearchableDropdown<ExplorerNodeTarget>` (`GEMINI.md`):**
   - Both Left and Right panes have an independent `FuzzyDropdownState<ExplorerNodeTarget>` target selector. Selecting a target instantly connects or navigates the pane to that filesystem.
3. **Excel-Style Column Filter Headers:**
   - Column headers (`Name`, `Size`, `Modified`) support tri-state sorting (Ascending, Descending, None) and checklist filtering with search box and `(Select All)` / `Clear`.
4. **Smart File Icon Theme:**
   - Recognizes file categories by extension: Code (`.rs`, `.py`, `.js`, `.go`, etc.), Shell (`.sh`, `.bash`, `.ps1`), Config (`.json`, `.yaml`, `.toml`, `.conf`), Archives (`.zip`, `.tar.gz`, `.tgz`), Network Captures (`.pcap`, `.pcapng`), Documents (`.md`, `.txt`, `.docx`), Images, and Certs.
5. **Cross-Pane Transfers with Progress Dialog:**
   - Copy (`[c]`) and Move (`[m]`) transfer files between the active pane and the destination pane with recursive directory traversal and a modal `FileTransferProgress` dialog showing completed/total items, byte progress, and current filename.
6. **Built-in Editor / Viewer Modal:**
   - Reading or editing text files (`[o]` / `[v]` / double click) opens a modal viewer/editor supporting syntax viewing, editing, and saving back to local or remote storage.
7. **Archive Integration:**
   - Built-in compression and decompression for `.zip` (via crate `zip`) and `.tar.gz` (via `flate2`).

---

## 2. Component Specifications

### 2.1 File Explorer Models (`src/models/file_explorer_models.rs`)
- `ExplorerTargetType`: `Local`, `SessionSsh`, `CustomSsh`
- `ExplorerNodeTarget`:
  - `is_local: bool`
  - `target_type: ExplorerTargetType`
  - `label: String`
  - `host: String`
  - `port: u16`
  - `username: String`
  - `password: String`
  - `jump_host: Option<String>`
  - `jump_port: u16`
  - `jump_username: Option<String>`
  - `jump_password: Option<String>`
  - `session_id: Option<String>`
  - `display_label(&self) -> String`
- `FileExplorerItem`:
  - `name: String`
  - `path: String`
  - `is_dir: bool`
  - `size: u64`
  - `modified: String`
  - `modified_date_time: Option<DateTime<Utc>>`
  - `is_selected: bool`
  - Helper methods:
    - `format_size(bytes: u64) -> String`: returns B, KB, MB, GB formatted strings.
    - `format_datetime(dt: DateTime<Utc>) -> String`: formats as `Mon DD HH:MM` (e.g., `Oct 30 15:10`).
    - `parent_dir(parent_path: &str) -> FileExplorerItem`: returns `..` directory item.
    - `is_parent_dir(&self) -> bool`: returns true if `is_dir && name == ".."`.
- `PaneSide`: `Left`, `Right`
- `FileExplorerDensity`: `Compact` (22px row), `Standard` (28px row), `Large` (34px row)
- `FileExplorerFontFamily`: `Monospace`, `SansSerif`
- `FileExplorerIconTheme`: `Smart`, `Classic`
- `SmartIconKind`: `Folder`, `ParentFolder`, `Code`, `Shell`, `Config`, `Archive`, `Image`, `Document`, `Log`, `Pcap`, `Binary`, `Cert`, `DefaultFile`
- `TableColumnKey`: `Name`, `Size`, `Modified`
- `TableColumnFilter`:
  - `is_sorted: bool`
  - `sort_ascending: bool`
  - `selected_values: Option<HashSet<String>>`
- `FileTransferProgress`:
  - `title: String`
  - `current_file: String`
  - `completed_items: usize`
  - `total_items: usize`
  - `progress: f32` (0.0..1.0)
  - `current_bytes: u64`
  - `total_bytes: u64`

### 2.2 File Explorer Service (`src/services/file_explorer_service.rs`)
- **Local Filesystem:**
  - `list_local(dir_path: &Path, filter: &str) -> Result<Vec<FileExplorerItem>, std::io::Error>`
  - `create_local_file(dir_path: &Path, file_name: &str) -> Result<(), std::io::Error>`
  - `create_local_dir(dir_path: &Path, dir_name: &str) -> Result<(), std::io::Error>`
  - `delete_local(target_path: &Path) -> Result<(), std::io::Error>`
  - `rename_local(old_path: &Path, new_name: &str) -> Result<(), std::io::Error>`
  - `copy_local(src_path: &Path, dest_dir: &Path, on_progress: Option<&mut dyn FnMut(u64, u64)>) -> Result<(), std::io::Error>`
  - `move_local(src_path: &Path, dest_dir: &Path) -> Result<(), std::io::Error>`
  - `read_local_text(file_path: &Path) -> Result<String, std::io::Error>`
  - `write_local_text(file_path: &Path, content: &str) -> Result<(), std::io::Error>`
  - `merge_local(src_paths: &[PathBuf], dest_dir: &Path, new_file_name: &str) -> Result<(), std::io::Error>`
- **Archive Operations:**
  - `create_zip(src_paths: &[PathBuf], dest_zip: &Path) -> Result<(), std::io::Error>`
  - `extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), std::io::Error>`
  - `create_tar_gz(src_paths: &[PathBuf], dest_tar_gz: &Path) -> Result<(), std::io::Error>`
  - `extract_tar_gz(tar_gz_path: &Path, dest_dir: &Path) -> Result<(), std::io::Error>`
- **Remote / SSH Operations (Option A: Channel Commands & SFTP streaming):**
  - Parse `ls -la` outputs into `Vec<FileExplorerItem>`
  - Remote file reading (`cat`), writing (`base64` decode stream), deletion (`rm -rf`), renaming (`mv`), directory creation (`mkdir -p`), and merging (`cat ... > ...`).
  - Cross-transfer routines: `upload_local_to_remote` and `download_remote_to_local`.

### 2.3 Dual-Pane File Explorer UI (`src/ui/file_explorer_view.rs`)
- `PaneController`:
  - `target: ExplorerNodeTarget`
  - `current_path: String`
  - `items: Vec<FileExplorerItem>`
  - `filtered_items: Vec<FileExplorerItem>`
  - `selected_index: usize`
  - `multi_selected: HashSet<String>`
  - `is_loading: bool`
  - `error_message: Option<String>`
  - `filter_text: String`
  - `is_filtering: bool`
  - `column_filters: HashMap<TableColumnKey, TableColumnFilter>`
  - `target_dropdown: FuzzyDropdownState<ExplorerNodeTarget>`
- `FileExplorerViewState`:
  - `left_pane: PaneController`
  - `right_pane: PaneController`
  - `active_pane: PaneSide`
  - `is_dual_pane: bool`
  - `status_message: String`
  - `status_color: u32`
  - `show_help_dialog: bool`
  - `active_editor_file: Option<(String, String, bool)>` (path, content, is_remote)
  - `active_transfer_progress: Option<FileTransferProgress>`
- Navigation & Shortcuts:
  - `[Tab]`: Switch pane
  - `[Ctrl+d]`: Toggle dual pane view
  - `[j]` / `[k]` or `[Down]` / `[Up]`: Move cursor
  - `[Shift+Down]` / `[Shift+Up]`: Select range
  - `[Space]`: Toggle selection of current item
  - `[Enter]`: Enter directory or open file in editor
  - `[Backspace]`: Navigate to parent directory
  - `[/]`: Open quick filter input
  - `[c]`: Copy selected items from active pane to destination pane
  - `[m]`: Move selected items
  - `[d]` / `[Delete]`: Delete selected items
  - `[r]`: Rename active item
  - `[n]`: New file
  - `[N]`: New directory
  - `[o]` / `[v]`: View / Edit file in modal
  - `[Ctrl+j]`: Merge selected files into one
  - `[F1]` / `[?]`: Show shortcuts help modal

---

## 3. Verification & Testing Strategy

1. **Model & Formatting Tests (`src/models/file_explorer_models.rs`):**
   - `format_size` returns accurate representations for B, KB, MB, and GB boundaries.
   - `format_datetime` formats dates as `Mon DD HH:MM`.
   - `ExplorerNodeTarget::from_session` populates SSH host, port, username, password, and Jump Host settings.
   - Smart icon classifier resolves correct icon kinds and colors for code, script, config, archive, pcap, image, and document extensions.
2. **Local & Archive Service Tests (`src/services/file_explorer_service.rs`):**
   - Create files and directories, list with/without filter, and verify `..` parent item placement.
   - Copy file and directory trees locally with progress callback.
   - Rename, move, delete, and merge multiple files into one.
   - Create `.zip` and `.tar.gz` archives and verify lossless extraction.
3. **Dual-Pane UI Controller Tests (`src/ui/file_explorer_view.rs`):**
   - Dual-pane switching (`switch_pane`), cursor movement (`move_cursor`), range selection, multi-selection toggling (`toggle_select`).
   - Excel-style column sorting (A-Z / Z-A) and value filtering on `Name`, `Size`, and `Modified`.
   - Cross-pane copy/move simulation updating `FileTransferProgress` and refreshing both pane item lists.
   - Built-in editor loading, editing, saving, and dirty-tracking.
4. **Full Compilation Verification:**
   - `cargo test --no-default-features`, `cargo test`, and `cargo build` with `gui` enabled must pass with 0 errors and 0 warnings.
