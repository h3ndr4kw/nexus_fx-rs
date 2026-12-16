# File Explorer 4A (buka, lihat/sunting, merge) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox syntax.

**Goal:** `Enter`/`o`/`v` membuka berkas (aplikasi bawaan, editor luar, Wireshark, penampil bawaan), `Ctrl+J` menggabungkan berkas, menu "Open With Code/Zed", di komputer ini dan di node.

**Architecture:** `nexus-core::files::external` (pencarian dan peluncuran program, UI-free, peluncur dapat diganti di tes), `files::text` (baca, simpan utuh, unduh salinan, merge; lokal dan node), metode baru di `Workspace`. App: `explorer/open.rs` (alur buka, dialog), `explorer/viewer.rs` (penampil/penyunting), `explorer/merge.rs` kecil di `ops.rs`.

**Tech Stack:** Rust, gpui-component 0.8.1 (`Editor`), russh/SFTP lewat `RemoteLink`, Windows `ShellExecuteW`.

**Spec:** `docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md` bagian 8 sampai 10.

## Global Constraints

- `cargo -j 1`, satu perintah sekali, tanpa `clean`/`fmt`; tes memakai folder temp, tidak pernah `%USERPROFILE%\.nexus_fx*` atau `<Documents>\NexusFX`.
- Tanpa kontrol palsu: tombol/menu hanya tampil bila berfungsi; tanpa animasi.
- Program dijalankan tanpa shell perantara; semua path di perintah node dikutip tunggal dengan `--`.
- Teks UI dalam bahasa Inggris persis seperti spec; commit diakhiri `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.

## Review Focus

- Nama berkas/folder berisi `&`, `^`, `%`, spasi, `'` dan `$()` saat membuka atau menggabung (tes: argumen utuh, perintah node terkutip).
- Berkas non-UTF-8, NUL, 0 byte, tepat 10 MiB dan 10 MiB + 1 di penampil.
- Simpan saat berkas sudah berubah di node, saat sambungan putus, saat nama sementara bentrok.
- Merge dengan sumber yang hilang, dua sumber sama, nama keluaran sudah ada, keluaran di antara sumbernya.
- Pembersihan folder `nexusfx_open` tidak menyentuh folder lain.

---

### Task 1: `files::external`

**Files:** Create `crates/nexus-core/src/files/external.rs`; modify `files/mod.rs` (`pub mod external;`).

**Interfaces:** Produces `Editor {NotepadPlusPlus, Nvim, VsCode, Zed, Builtin}` (+`label()`, `ALL`), `Kind {DefaultApp, Text, Pcap, Other}` and `kind_of(name)`, `is_runnable(name)`, `trait Launcher: Send + Sync {editor_path, wireshark_path, launch_editor, launch_args, launch_wireshark, open_default}`, `System` (implements it), `remote_folder_args(editor, host, port, user, path) -> Option<Vec<String>>`, `merged_name(first, millis)`.

- [ ] Tests: `kind_of("a.DOCX")==DefaultApp`, `"x.log"`/`"x.TXT"==Text`, `"c.pcapng"==Pcap`, `"readme"`/`"a."==Other`, `exe` is `DefaultApp` and runnable, `a.bat` runnable and `Other`; `remote_folder_args` for vscode (port 22 and 2222, hex authority), zed (ipv6 brackets, port suffix), refuses host `-x`, user `a b`, path `rel`; `merged_name("a.log",5)=="merged_5.log"`, `("noext",5)=="merged_5.txt"`.
- [ ] Implement pure functions with the lists copied from spec 8.1/8.4.
- [ ] `System`: editor search by fixed Windows paths then `where.exe`; launch with `Command` (no shell); `.cmd`/`.bat` via `Command` directly; Neovim via `wt.exe` or `CREATE_NEW_CONSOLE`; default app via `ShellExecuteW("open")`; non-Windows build returns "not available".
- [ ] `cargo test -p nexus-core external` passes.

### Task 2: `files::text` (read, save, copy, merge)

**Files:** Create `crates/nexus-core/src/files/text.rs`; modify `files/mod.rs`, `workspace.rs`, `tests/files_remote.rs`.

**Interfaces:** Produces `Loaded {text: String, fingerprint: u64, size: u64}`, `TEXT_LIMIT = 10 MiB`, and on `Workspace`: `read_text(&NodeTarget, path, name) -> Result<Loaded, FilesError>`, `save_text(&NodeTarget, path, text, fingerprint) -> Result<(), SaveError>` where `SaveError::{Changed, Failed(FilesError)}`, `save_text_over(...)` (forces after "Overwrite"), `download_copy(&NodeTarget, path, name) -> Result<PathBuf, FilesError>`, `merge_files(&NodeTarget, paths, dir, name) -> Result<(), FilesError>`, `clean_open_copies()`.

- [ ] Tests (local, in module): not UTF-8, NUL, empty, exactly limit / limit+1, CRLF survives a save, save replaces atomically and leaves no `.nexus-part`, merge puts one newline between files and refuses an existing name, merge of a folder refused, `clean_open_copies` removes only old dirs under `nexusfx_open`.
- [ ] Tests (fake server, `tests/files_remote.rs`, SFTP/shell/tmsh): read_text returns bytes, save over node keeps content and removes the part, a changed file gives `Changed`, merge on node gives `a\nb` and a missing source leaves no result, download_copy gives identical bytes and refuses `a:b`.
- [ ] Implement: read via `RemoteLink::download` into memory with `Flow` + a fresh `Control`; fingerprint = `DefaultHasher` over bytes; save = write `<path>.<pid>-<n>.nexus-part` (upload), size check, replace (local `rename`; node `cat part > file; rm part`), `Changed` when the node's current fingerprint differs; merge on node = one `{ cat -- 'a'; echo; cat -- 'b'; } > part` then `mv` with status via `said`, size check with `seen`.
- [ ] All pass.

### Task 3: open flow in the app

**Files:** Create `crates/nexus-app/src/explorer/open.rs`; modify `page.rs` (`open_cursor`, keys `o`, `v`, `ctrl-j`, menus), `mod.rs`, `assets.rs` + icons.

**Interfaces:** Consumes Task 1 and 2. Produces `ExplorerPage::open_item(side, window, cx)`, `OpenWith` dialog, notice dialogs, `launcher: Arc<dyn Launcher>` field (tests swap a fake).

- [ ] Tests in `explorer/tests.rs`: `Enter` on `a.docx` calls `open_default` on the file; on a node copy downloads first; `a.log` asks OPEN WITH, `3` launches VS Code with the path; missing editor shows EDITOR NOT FOUND; `.pcap` on a node shows REMOTE PCAP FILE; `a.exe` from a node asks "Run this file downloaded from"; `Cancel` has focus.
- [ ] Implement spec 8.1 to 8.4 with the status texts of the spec; icons `OpenInNew EditNote Terminal Code Bolt Visibility DescriptionOutlined Save WarningAmber`.
- [ ] Tests and `clippy -D warnings` pass.

### Task 4: viewer/editor

**Files:** Create `crates/nexus-app/src/explorer/viewer.rs`; modify `open.rs`.

- [ ] Spike test: an `Editor` holds 10 MiB and CRLF unchanged (`state.value()` equals input) — if it does not, the viewer uses a plain multi-line `Input` instead and the spec is amended.
- [ ] Tests: error read shows a dialog and no editor; `Save` writes; `Ctrl+S`; "changed since it was opened" ask; closing with unsaved text asks `Discard changes to '<name>'?`.
- [ ] Implement spec 8.5.

### Task 5: Merge

**Files:** modify `explorer/ops.rs`, `page.rs`, `dialogs.rs` (help rows).

- [ ] Tests: `Ctrl+J` with one row says `Please select at least 2 files to merge.`; with a folder says `Merge works on files, not folders.`; with two files opens `MERGE FILES` with `merged_<millis>.<ext>`; Enter merges, pane shows result with the cursor on it, marks cleared; existing name refused.
- [ ] Help rows: `o/v` `Edit File`, `Ctrl+j` `Merge Selected`; update `the_help_lists_only_what_works`.

### Task 6: menus

- [ ] Row menu `Open / View`; `Open With Code`/`Zed` in row and blank menus when installed (fake launcher in tests); node folders only for non-FE targets; status texts of spec 8.4.

### Task 7: finish

- [ ] Whole-branch independent review (read-only brief with data-folder rule), fixes, `cargo test --workspace -j 1`, `clippy --workspace --all-targets -- -D warnings`, release build, `--smoke`, screenshots of OPEN WITH and the viewer (temp home), README + visual ledger, report with merge / PR / keep.
