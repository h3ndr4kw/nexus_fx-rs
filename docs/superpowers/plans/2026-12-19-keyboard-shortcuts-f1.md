# Keyboard Shortcuts (F1)

Spec: section 16 of `docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`
(approved 2026-12-19, all three decisions). Branch `parity-keyboard-shortcuts`.

**Global constraints.** Texts, key names, `when` and `source` of every row are Dart's
(`keyboard_shortcuts_dialog.dart`, commit `eec7d17`). Only rows whose key does what the row says in this app are shown
(decision 1). `cargo ... -j 2`, one cargo command at a time, no `cargo clean`, no `cargo fmt`, long output to a log.
Tests use temp homes only. Commit messages in English with the Co-Authored-By line.

## The rows (decision 1), by Dart's number

Kept, 30 of 105: 1 Command Palette, 2 Quick Search Nodes, 3 Toggle Sidebar, 4 Open File Explorer, 6 Open Nexus,
7 and 8 Shrink / Enlarge Left Sidebar, 9 Focus Left Sidebar, 10 and 11 Sidebar Previous / Next Item, 17 Close Active
SSH Tab, 18 and 19 Next / Previous SSH Tab, 20 Switch to SSH Tab 1-9, 54 Toggle Full Screen, 56 Exit Application,
83-90 the File Explorer rows (F1, Tab, Space, C, Ctrl+C, Ctrl+V, M, Del), 92-97 the Terminal rows (Ctrl+Shift+C,
Ctrl+Shift+V, Alt+Insert, zoom in, zoom out, reset zoom).

Left out and why: 5 New NexusFX Window (no such key here: Ctrl+Shift+N is the Sessions dialog's new folder),
12 / 13 / 55 (command pane, runbook sidebar, session fullscreen: not built), 14-16, 21-53, 98-105 (Runbooks),
22 (Alt+H is the terminal's, but its row says Runbook), 57-82 (editor and browser bindings of another program),
91 (`R` renames here, it does not refresh).

## Task 1: the table and the filter

Files: new `crates/nexus-app/src/shortcuts_help.rs`, `main.rs` (mod).

- `ShortcutEntry { command, keys: &[&str], when, source }`, `SHORTCUTS: [ShortcutEntry; 30]` in Dart's order.
- `filter(query) -> Vec<&ShortcutEntry>`: trimmed empty = all; else lower-cased query part of the command, any key,
  the `when` or the source.
- Tests: 30 rows, none of the left-out commands; the sources are only `Smart-E HE`, `File Explorer`, `Nexus Terminal`;
  the filter (empty, spaces only, by command, key, when, source, no match, case); and a test that ties rows to the
  code: for each kept global row the key goes through `route_global` to the action, for the terminal rows through
  `terminal_key_action` / `clipboard_key`.

## Task 2: the dialog

Files: new `crates/nexus-app/src/shell/shortcuts_dialog.rs`, `shell/mod.rs`.

- `ShortcutsDialog` (content view) inside a `DraggableDialog` (title `Keyboard Shortcuts`, keyboard icon, max
  1080 x 640): search field (`text_field`, hint `Type to search in keybindings`, the clear button while there is
  text), the 32 px box with the two icons, the table header, the rows with key caps (alternating `#181818` /
  `#1C1C1C` adaptive, monospace), source colours. The search field has the focus on open; Escape and the close button
  close it (the modal stack does).
- `ShortcutsDialog::open(window, cx)`.
- Tests: opens with all 30 rows and the field focused; typing filters; the clear button; Escape closes; the close
  button closes; a query with no match shows no rows.

## Task 3: F1, Ctrl+/ and the palette

Files: `shortcuts.rs`, `shell/root.rs`, `explorer/page.rs`, `palette/items.rs`, `palette/view.rs` if needed.

- `GlobalAction::ShowShortcuts`: F1 (no Ctrl/Shift/Alt), and Ctrl+/ without Shift or Alt; not while a modal is open
  (already the router's rule). `Root::run_global` opens the dialog.
- The Explorer's `"f1" | "?"` becomes `"?"` (F1 never reaches it now); its help button and tooltip stay.
- `PaletteEntry::ShowKeyboardShortcuts`: label `Show Keyboard Shortcuts`, subtitle `All shortcuts for navigation,
  terminals, sessions and explorer (F1)`, keyboard icon, first among the non-session entries; running it opens the
  dialog after the palette has closed.
- Tests: F1 and Ctrl+/ route; Shift+/ , Alt+/, Ctrl+Shift+/ do not; in a modal they do not; F1 on the File Explorer
  page opens this dialog and not the Explorer help, `?` opens the Explorer help; the palette lists and runs the entry.

## Task 4: Settings

Files: `settings/page.rs`.

- Section `Keyboard Shortcuts & Assistance` between File Transfers and Export / Import Sessions (24 px apart): the
  title line `View All Keyboard Shortcuts`, the note, the outlined button `View Shortcuts (F1)` with the keyboard icon
  at the right; it opens the dialog.
- The test of the sections gains it (eight sections) and the export test's "section before" becomes this one; the list
  of absent sections drops it.

## Task 5: close

README (the dialog, F1, Ctrl+/, the rows shown, F1 in the File Explorer); visual ledger
`docs/superpowers/plans/2026-12-19-keyboard-shortcuts-f1-visual-ledger.md`; spec "Settled while building";
`cargo clippy -j 2 --workspace --all-targets` clean; full `cargo test -j 2 --workspace`; an independent read-only
review; fixes; release build (the owner's exe must be closed) and `--smoke` with a temp home; report in Indonesian
with merge / keep. Never merge or push unasked.

## Review focus

- Every shown row against the code: does the key do what the row says, in the place the `when` says?
- F1 and Ctrl+/ in all pages and with a terminal focused (the terminal must not get F1 sent as well), with the
  sidebar focused, while a dialog is open, with the palette open.
- The search: Unicode, very long query, keys with `+`, empty result.
- Focus: the dialog opening from Settings, from the palette (focus returns), and closing back to where it was.
- The Explorer's own keys after F1 stopped reaching it (`?`, the help button).
