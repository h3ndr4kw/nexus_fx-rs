# Visual ledger: sync to Dart `b9040a3`

Agents have no screen. Each task that changes what the app shows adds a section here: what was
built from which Dart file, every known difference and its reason, and what the owner should
compare side by side with the Dart app.

## Task 11A: terminal font weight, cell width and scroll speed

**Built from** Dart `eec7d17`: `lib/services/settings_service.dart`,
`packages/xterm/lib/src/ui/{terminal_text_style,painter,scroll_handler}.dart`,
`lib/widgets/ssh_tab_view.dart` (`_weight`).

- `nexus_terminal_font_weight` (100–900, default 400) and `nexus_terminal_font_weight_bold`
  (default 700): normal and bold terminal text. A value between hundreds draws as the hundred
  below it.
- `nexus_terminal_cell_width` (0.8–1.5, default 1): multiplies the font's own cell width, so
  fewer or more columns fit.
- `nexus_terminal_scroll_speed` (0.25–4, default 1): multiplies wheel movement while a
  full-screen program (`less`, `vim`) owns the screen.
- A change in `settings.yaml` reaches open tabs the way a font change does, and resets the
  tab's zoom like any font setting.

**Differs because**

- There is no control for these yet: Rust has no Settings screen (Stage 2), so they are set in
  `settings.yaml`. Dart has steppers on its Settings screen.
- `ui_zoom` and `interface_font` are kept in the file and not applied (Stage 2).
- Which weights look different depends on the installed font: the fallback fonts (Cascadia
  Mono, Consolas) have fewer weights than JetBrains Mono, so some steps look the same.

**To check** (set the key in the Rust `settings.yaml`, restart, compare with Dart at the same value)

- Weight 300 and 600: text is visibly lighter and heavier, and columns stay aligned.
- Bold weight 900: `ls --color` directory names are heavier than at 700.
- Cell width 1.2: letters are spaced out, box-drawing lines in `mc` or `htop` still join, and
  the column count matches Dart's for the same window width.
- Scroll speed 2 in `less`: one wheel notch moves twice as many lines; the scrollback at a
  shell prompt scrolls as before.

## Task 12: shared dialog frame, buttons and confirm

**Built from** Dart `b9040a3`: `lib/widgets/app_dialog.dart`,
`lib/widgets/file_explorer_dialog_shell.dart` (`_DialogShell`, `FileExplorerDialogButton`),
`lib/widgets/file_explorer_message_dialogs.dart` (`_TerminalButton`), and the callers in
`main_screen.dart`, `nexus_screen_tabs.dart`, `sessions_screen.dart`.

- The dialog card: 460 px wide, 10 px corners, 1 px border, a header with a 28 px tinted icon box
  and the title (14 px, semibold, one line), a divider, the body (13 px), a divider, and a footer
  with the buttons at the right, 10 px apart.
- The button: 6 px corners, 12.5 px text. Plain is neutral and darkens under the pointer; primary
  is the accent colour and danger is red, both as a 15 % tint with a 70 % border. The focused
  button has a 2 px border in the ink colour. A disabled button is at 45 %.
- The confirm question now uses this card in three places: exit (Ctrl+Q, icon "logout"), Close All
  tabs (warning triangle) and delete in the Sessions dialog (bin icon). All three are "danger":
  the confirm button is red and Cancel has the focus, so Enter cancels.
- Left, Right and Tab move between the two buttons; Enter and Space press the focused one; Escape
  and a click outside the card answer no.

**Differs because**

- Flutter fades and scales a dialog in; here it appears at once (no animations, spec 7.1).
- The exit question has no note about running file transfers: there are no transfers yet.
- A title too long for one line is cut with an ellipsis as in Dart, but where it is cut depends on
  the text renderer.
- Flutter moves focus with the arrow keys by geometry; here Left, Right and Tab all step to the
  other button, which is the same thing with two buttons.

**To check** (side by side with Dart, same theme)

- Ctrl+Q: card size and position, header icon box (red tint), title weight, the red "Exit" button,
  the focus border on "Cancel".
- Close All with two tabs open: the warning icon and the message text.
- Sessions dialog, Delete on a session and on a folder: bin icon, "Delete" / "Delete All".
- Hover over "Cancel": the background darkens to the divider colour; hover over the red button:
  no change.
- A light theme (for example Light 2026): the ink focus border is near black, and the card border
  is visible against the dimmed window.
