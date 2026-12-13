# Visual ledger: the File Explorer, part 2 (file operations)

Built from `file_explorer_view.dart` (commit `eec7d17`). Texts, keys and menus are in the spec
(`docs/superpowers/specs/2026-12-13-nexus-fx-rs-file-explorer-operasi-design.md`).

## What the app now shows

- **Delete Confirmation:** red border and `Delete` button, `Cancel` has the focus, `y` / `n`,
  `Esc` cancels.
- **Rename, New File, New Folder:** one field with its label; a name with `/` or `\`, `.`,
  `..` or nothing is refused under the field.
- **Row menu:** Open (folders), Copy Path, Rename, Mark/Unmark, Delete (red), divider,
  New File, New Folder, Refresh. With several marked rows Copy Path and Delete say how many,
  and Rename is disabled.
- **Blank menu:** New File, New Folder, Copy Path (of the folder), then the items of part 1.
- **Help:** `d/Del`, `r` and `n/N` are listed.

## Known differences from Dart

The spec lists them. One more, found while building: a command on a node is believed only when
it prints how it ended, because tmsh does not always hand back an exit status.

**To compare:** the three dialogs and both menus side by side with the Dart app, and a delete,
rename and new folder on a real Linux node and on a real F5.
