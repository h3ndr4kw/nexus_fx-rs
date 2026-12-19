# Visual ledger: Keyboard Shortcuts (F1)

Built from `keyboard_shortcuts_dialog.dart`, `main_screen.dart`, `command_palette.dart` and `settings_screen.dart`
(commit `eec7d17`). Texts, rows and the differences are in the spec (section 16, 16.7).

## What the app now shows

- **Opened by** F1 (any modifiers), Ctrl+/, the palette entry `Show Keyboard Shortcuts` (first command after the
  sessions) and the Settings button `View Shortcuts (F1)`; not while another dialog, a menu or the palette is open.
- **The dialog:** at most 1080 x 640, in the app's draggable frame (title `Keyboard Shortcuts`, keyboard icon, close
  button; drag the title bar, double click recentres, Esc closes). Inside: the search row (34 px field with the
  search icon, hint `Type to search in keybindings`, a clear button while there is text, and the 32 px box with the
  keyboard and filter icons at its right), the table header (`Command`, `Keybinding`, `When`, `Source`) and 30 rows
  with key caps. `Smart-E HE` is green, the others grey.
- **Settings:** a section `Keyboard Shortcuts & Assistance` after File Transfers: `View All Keyboard Shortcuts`, the
  note, and the outlined button at the right.
- **File Explorer:** F1 now opens this dialog; `?` and the help button still open the Explorer's own help.

## Known differences from Dart

- The title bar is the app's shared one (38 px) instead of Dart's 44 px bar with its `Courier` title.
- 30 rows instead of 105 (the rest name keys this app does not have); see the spec, 16.3 and 16.7.
- The monospace face is the app's.

**To compare (needs a real screen):**
1. The dialog beside Dart's: the card colours in a dark and a light theme, the search row, the header, the row height,
   the key caps (padding, border), the column widths, the green source.
2. Search `ctrl`, `sidebar`, `explorer`, `zoom`: the rows that remain; a query with no match shows an empty table.
3. F1 and Ctrl+/ with a terminal focused (the terminal must not get an F1), in the File Explorer, in Settings, with
   the sidebar focused; Ctrl+/ on your keyboard layout (where `/` needs Shift it is not Ctrl+/).
4. The Settings tile: its height (72 px at least) and the button's outline colour against Dart's.
5. Drag the title bar, then Esc; open it from the palette and see that the focus returns to where it was.
