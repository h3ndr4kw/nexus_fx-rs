# Visual ledger: the File Explorer, part 4A (open, view/edit, merge)

Built from `file_explorer_view.dart`, `file_explorer_file_dialogs.dart` and `external_tools.dart`
(commit `eec7d17`). Texts, keys and the differences are in the spec
(`docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`, sections 8 to 10).

## What the app now shows

- **OPEN WITH:** 520 px wide, five rows (Notepad++, Neovim, VS Code, Zed, Built-in Viewer), a
  `DEFAULT` badge on Notepad++; `1` to `5`, arrows or `j`/`k`, `Enter`, `Esc`.
- **Notices:** `EDITOR NOT FOUND`, `DOWNLOAD FAILED`, `REMOTE PCAP FILE`, `WIRESHARK NOT FOUND`,
  `LAUNCH FAILED`, and `CANNOT OPEN FILE` for a file the viewer will not take.
- **Run question:** `RUN DOWNLOADED FILE` for a program from a node, `Cancel` first.
- **Viewer:** 860 px wide, the file name as the title, a text area, `Save` (and `Ctrl+S`), the green
  line `File saved successfully`, a red band for a failed save, `FILE CHANGED` and
  `UNSAVED CHANGES` questions.
- **Merge:** `MERGE FILES` with the name field, starting with `merged_<millis>.<ext>`.
- **Menus:** `Open / View` on a file row; `Open With Code` and `Open With Zed` when found.
- **Help:** `Ctrl+j` Merge Selected, `o/v` Edit File.

## Known differences from Dart

The viewer uses a plain text area: no syntax colours and no line numbers. `Open / View` is shown
on the first row of a file menu (Dart has it as a later item). `o` and `v` on a folder go in, as
`Enter` does. The rest is in the spec.

**To compare:** OPEN WITH, the viewer with a long and a CRLF file, and MERGE FILES side by side
with the Dart app; the real editors, Wireshark and Windows default applications, which this
build could only drive through a stand-in.
