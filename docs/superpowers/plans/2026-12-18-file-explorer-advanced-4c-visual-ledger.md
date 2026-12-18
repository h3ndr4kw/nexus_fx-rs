# Visual ledger: the File Explorer, part 4C (compress, extract)

Built from `archive_commands.dart`, `file_explorer_view.dart` and `file_explorer_settings_dialog.dart`
(commit `eec7d17`). Texts, keys and the differences are in the spec
(`docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`, section 13).

## What the app now shows

- **Dialogs:** `COMPRESS` ("Archive 'x' as (tar.gz, change in Settings):", or "Archive N items as ...")
  and `EXTRACT` ("Extract 'x.zip' into new folder:"), the same prompt dialog as Rename, with a suggested name.
- **Status bar while a job runs:** instead of the status text, a 120 px bar, then
  `Compressing 'a.tar.gz'  ·  42%  ·  3/7 items  ·  1.2 MB / 3.0 MB`, then the entry being handled at the right.
- **Menu:** `Compress...` (`Z`, ` (N items)`) after Mark with a divider before it, `Extract Here` (`X`)
  after it for an archive; a divider before Delete also on a folder (no compare group there).
- **Help:** two rows after `o/v`: `z` Compress Selected, `x` Extract Archive (Dart's words).
- **Settings (`Ctrl+Shift+S`):** a COMPRESS FORMAT section between STATUS BAR and LIVE PREVIEW, two tiles,
  `tar.gz` ("Built into every Linux server") and `zip` ("Opens on any Windows; needs zip on servers").
- **Closing the window** with a job running: "Archive still running" / "Quit anyway" / "Keep running".
  Ctrl+Q's question adds a sentence.

## Known differences from Dart

- The bar has no motion: while the total is not known it is a short block (30%) at the start; Dart's
  indeterminate bar slides.
- The names taken for the suggestion are the rows the pane shows (a filter hides some); a taken name that
  is hidden is still refused when the job starts.
- Extract of a zip with a link in it is refused on this computer (it cannot make the link).
- The rest is in the spec, 13.3.

**To compare:** the dialogs, the bar and its text while a large folder is compressed, the menu rows, the help
dialog (two more rows: does it still fit?), the new Settings section; a compress and an extract on a real F5
(`tar`, `zip`, `unzip` of the node), side by side with the Dart app.
