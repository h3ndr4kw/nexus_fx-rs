# Visual ledger: the File Explorer, part 4B (compare)

Built from `file_explorer_view.dart`, `file_explorer_compare_dialog.dart` and `text_diff.dart`
(commit `eec7d17`). Texts, keys and the differences are in the spec
(`docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`, section 12).

## What the app now shows

- **Compare view:** nearly the size of the window (16 px inset), title `<left> <-> <right>`. A toolbar
  (the summary, `Ignore whitespace`, `Swap Sides`, previous and next change), a row with the two
  locations and their line endings, two columns with line numbers (`-` / `+` on changed rows),
  stripes where a side has no line, and a 14 px strip at the right marking the changes.
- **Colours:** Dart's: removed lines red, added lines green, the changed characters stronger.
- **Notice:** `BINARY FILES` with the two locations and sizes.
- **Menus:** `Compare Selected`, `Compare with '<pick>'`, `Select for Compare` (files only, at most
  two rows).
- **Help:** `=` Compare Selected.

## Known differences from Dart

Both sides scroll together, also sideways (the wheel, or `Shift` and the wheel); there is no
horizontal scroll bar. Tooltips of the toolbar are Dart's texts. The rest is in the spec.

**To compare:** the view with a long file, a CRLF file and a file with very long lines, the strip
at the right, and a compare of files on a real F5, side by side with the Dart app.
