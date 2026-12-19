# Visual ledger: the File Explorer, part 4D (the terminal beside a pane, open in the other pane)

Built from `explorer_cli_controller.dart`, `explorer_cli_connection.dart`, `explorer_cli_pane.dart` and
`file_explorer_view.dart` (commit `eec7d17`). Texts, keys and the differences are in the spec
(`docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`, section 14).

## What the app now shows

- **Header of each pane:** the path bar, the source button, then two new 30 px buttons, then Refresh:
  the arrow (`arrow_forward` on the left pane, `arrow_back` on the right; tooltip "Open this folder in the other
  pane") and the terminal (tooltip "CLI here, in the other pane's folder"). Neither is drawn while a terminal is
  shown; the source button gives them their room.
- **Terminal pane:** in place of one file pane, a 36 px strip over the terminal. Tabs: a dot (green connected,
  grey not), the folder name cut at 180 px, `x`; the selected one has a filled, outlined body. `+` (tooltip "New tab
  in the folder of the file pane") after the tabs, and `Files` with a folder icon at the right edge.
- **Right button on a tab:** `Duplicate`, `Close`.
- **Status bar:** the refusal "The other pane is a terminal. Click Files there first." (red) for `c` / `m`.

## Known differences from Dart

- The strip scrolls sideways when the tabs do not fit (no scrollbar, as Dart's single-child scroll view); with very many
  tabs check how it looks.
- The `cd` is typed into whatever the node's shell is, as Dart does; on an F5 (`tmsh`) it fails and says so.
- The local shell is started in the folder (no `cd` typed), as Dart's `initialDirectory`.
- A terminal for a typed host (Custom SSH) keeps the credentials of the pane as they were when it was opened.
- The rest is in the spec, 14.3.

**To compare:** the two header buttons and the path bar's room in a narrow pane; the strip, the tabs, the dot, the
selected tab; the terminal's size and colours next to Dart's; `Duplicate` / `Close` menu; the end screen of a shell
that exits; a real F5 and a jump host; the user's own shells (`pwsh`, WSL); a full-screen program (`vim`, `htop`) in
the pane; `Ctrl+T` / `Ctrl+W` / `Ctrl+Tab` with the keyboard in the terminal and in the files.
