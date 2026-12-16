# Visual ledger: the File Explorer, part 3 (transfers)

Built from `file_explorer_view.dart`, `transfer_status_bar.dart`, `transfer_manager.dart` and
`transfer_taskbar_progress.dart` (commit `eec7d17`). Texts, keys and the differences are in the spec
(`docs/superpowers/specs/2026-12-15-nexus-fx-rs-file-explorer-transfer-design.md`).

## What the app now shows

- **Copy / Move confirmation:** `COPY CONFIRMATION` / `MOVE CONFIRMATION`, the question, and
  `To: <folder> (<node>)`; `y` / `n`.
- **Transfer bar:** below every page. One line with a status mark, the text, a 140 px bar and, for
  one job, its buttons. With more than one job a chevron opens the list (`TRANSFERS (N)`, at most
  180 px high). A name that is taken shows an amber row with `Replace`, `Keep both`, `Skip` and
  `Apply to all (N more)`.
- **Row menu:** `Copy to Clipboard`, `Copy Path`, `Copy to Other Pane`, `Move to Other Pane`,
  Rename, Mark, Delete; `Paste from Clipboard` beside New File and New Folder.
- **Drag:** a chip with the icon and name (`(+N items)`) follows the pointer; a folder takes a
  20 % tint and a border, the pane an 8 % tint. `MOVE TO FOLDER` and `DRAG & DROP TRANSFER`
  (Copy / Move / Cancel).
- **Closing:** `File transfers still running` with `Keep running` and `Cancel transfers & quit`.
- **Taskbar:** progress on the button in steps of one percent.
- **Help:** `c`, `Ctrl+c`, `m`, `Ctrl+v`.

## Known differences from Dart

A job under way has a fixed mark where Dart turns a spinner (nothing in this app turns). No
`SLOW MODE` badge and no Windows toast. The rest is in the spec.

**To compare:** the bar collapsed and open, the conflict row, both drop dialogs and the close
question side by side with the Dart app; and a download and an upload on a real F5.
