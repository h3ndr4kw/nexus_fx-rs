# Visual ledger: the Settings screen

Agents have no screen. Each task that changes what the app shows adds a section here: what was
built from which Dart lines, every known difference and its reason, and what the owner should
compare side by side with the Dart app (commit `eec7d17`, `lib/screens/settings_screen.dart`).

## Task 3: the page, its dropdown rows and the startup checkbox

**Built from** `settings_screen.dart` `build` (lines 148–243, 436–503, 676–687) and
`_buildSettingsSection`.

- The Settings page (Alt+4, or the sidebar's Settings item) is no longer one line of text. It
  scrolls, with 24 px around the content, and starts with "Application & Terminal Settings"
  (16 px bold).
- A section starts with its title in the theme's primary colour (13 px bold) and a 1 px line
  across the page.
- **Theme & Font** so far: App Theme, Terminal Theme, Terminal Font. Each row is a 140 px label
  (12 px) and a 280 px search dropdown, the same one the Properties dialog uses; rows are 12 px
  apart.
- **Session Tabs**: the two sentences (11 px, muted; the second names the style in use), then
  Tab Style and Tab Width.
- **Startup & Sessions**: a checkbox with "Show Sessions Manager dialog at startup"; the text
  toggles it too.
- A pick is written to `settings.yaml` at once and shows at once: the app theme, the terminals'
  colours and font, the tab strip.

**Differs because**

- A write that is refused (the settings file could not be read at start, or the disk refuses)
  shows a red toast "Settings were not saved: …", and the control goes back to the stored value.
  Dart keeps showing the new value and says nothing (design 8.1).
- The app theme changes when it has been written (a few milliseconds), not before.
- The App Theme box shows the theme on screen. After a theme picked in the command palette
  that could not be written, that is not the stored one.
- The checkbox line is 34 px high, like the checkbox lines of the Properties dialog; Dart's
  dense `CheckboxListTile` is taller (about 48 px).

**To check**

- The page next to Dart's: the title, the section titles and their lines, the label column, the
  width and look of the five dropdowns, the gaps between rows.
- Each dropdown: the list opens under the box, typing filters, Enter and a click pick, Escape
  closes; the names in each list and their order.
- App Theme recolours the whole window; Terminal Theme recolours open terminals; Terminal Font
  changes open terminals; Tab Style and Tab Width change the tab strip of the Nexus page, and
  the sentence under "Session Tabs" follows the style.
- The checkbox by a click on the box, on the text, and with Space while the box has focus; the
  Sessions dialog at the next start follows it.
- **Space and Enter everywhere else.** The review of this task found that the shared checkbox
  and the shared button acted twice on one key press (once when the key went down, once when it
  was let go), so Space left a box as it was. Fixed in both. Worth a try in the dialogs that
  use them: the checkboxes of Properties and Change Credentials with Space, and a button that
  stays open after it is pressed with Enter.
- A window too short for the page: the page scrolls with the wheel.

## Task 4: the font size row, the stepper rows and the status bar font size

**Built from** `settings_screen.dart` `_stepperRow` (lines 84–140), `build` (lines 236–385) and
`_buildStatusBarFontSizeRow` (lines 781–827).

- **Terminal Font Size**: the dropdown (9 to 32 pt, as `N pt`; a size typed into
  `settings.yaml` that is not in the list, such as 17, is in it while it is in use), then two
  28 px bordered buttons "−" and "+" (one point, 8 to 36), then a box with a terminal icon,
  `nexus@terminal:~ $` in the terminal font at that size (drawn between 10 and 18 pt) and
  `(N pt)`.
- **Font Weight** (100 to 900 by 100, with "Bold text is 700 (nexus_terminal_font_weight_bold in
  settings.yaml)." beside it), **Line Height** (80% to 200% by 5), **Cell Width** (80% to 150% by
  5), **Scroll Speed** (25% to 400% by 25): a label, a round "−", the value in 52 px, a round
  "+". A button at its bound is dimmed and does nothing.
- **Status Bar Font Size**: "−", the value as `11.5 pt` in 56 px, "+" (half a point, 10 to 18),
  with the same bordered buttons as the font size.
- Every step shows at once in open terminals and in the status bar of the Nexus page.

**Differs because**

- No **Zoom** row between the font size and Font Weight (it follows as its own piece of work).
  (Update 2026-12-12: built on `parity-ui-zoom`, see
  `docs/superpowers/specs/2026-12-12-nexus-fx-rs-ui-zoom-design.md`.)
- Status Bar Font Size is the last row of Theme & Font; in Dart it closes the tab beacon
  section, which Rust does not have.
- The round buttons are 32 px with the icon in the secondary text colour, and 38 % of the
  primary text colour when disabled. Dart takes both from Material 3's `IconButton` at compact
  density; the exact colours of its theme were not measured.
- Clicks faster than the writes each count (the step is taken from the stored value when the
  write happens). In Dart they count too, because its value changes before the write.
- The sample's font falls back as the terminal does when the chosen font is not installed
  (Cascadia Mono, then Consolas).
- A value typed into the file within a hundredth of a bound (line height 1.995) steps onto the
  bound. Dart ignores a change smaller than 0.01, so its button stays lit and does nothing.
- The bordered 28 px buttons show no highlight under the pointer; Dart's `InkWell` shows one.

**To check**

- The font size row next to Dart's: the gaps (8 px, 4 px, 16 px), the two buttons, the sample
  box and how it grows with the size up to 18 pt.
- The four stepper rows: row height (32 px and 8 px under it), the round highlight under the
  pointer, the dimmed button at a bound, the tooltips "Decrease" and "Increase".
- With a terminal open on the Nexus page: weight, line height, cell width and font size change
  in it at once; Scroll Speed inside `less`.
- Status Bar Font Size with a tab open: the bar grows and shrinks.
- A window narrower than the font size row (about 780 px with the sidebar shown): the sample
  box is cut at the edge.

## Task 5: the interface font

**Built from** `settings_screen.dart` (lines 42–47, 65–79, 393–416), `setInterfaceFont`
(`settings_service.dart` 1070–1077) and `AppTheme.interfaceFont` (`app_theme.dart` 555–679).

- **Interface Font**: a 280 px text field after Scroll Speed, 42 px high, with the hint
  `Installed font name, Enter to apply`.
- Enter saves the name and the field gives the focus up. A click anywhere else saves it too,
  and so does a shortcut that opens a dialog or the palette.
- The stored name is the typed one without `"` and `\` and without spaces around it; an empty
  field stores `Courier`. A field that is not being typed in shows the stored name.
- When the name is an installed font, everything in the window is drawn in it: the title bar,
  the sidebar, the pages, dialogs, menus, toasts and tooltips. The terminal, the status bar,
  monospace fields and the overlay at the end of a session keep their own fonts, as in Dart.

**Differs because**

- `Courier`, the default, and a name that is not installed leave the interface in the font it
  has today (decision 3 of the design). In Dart `Courier` is a font like any other.
- The name is matched to the installed fonts without regard to case (`segoe ui` is Segoe UI).
- A write the disk refuses is told in a toast and the field goes back to the stored name.
- After Enter the field shows the stored name (`Tahoma` for a typed `  "Tahoma" `). Dart leaves
  what was typed until the field is left.
- A font installed while the app runs is used after the name is entered again (or the app is
  started again): the fonts of the PC are listed when the setting changes.
- Leaving the Settings page saves the field and takes the focus from it.

**To check**

- Type `Tahoma` (or any installed font), press Enter: the whole window changes font at once,
  the terminal and the status bar do not. Hover a button: the tooltip is in the new font.
- Type a name that is not installed: nothing changes, and no error is shown (as in Dart).
- Empty the field and click elsewhere: it shows `Courier` and the interface is back to the
  font it had.
- The field next to Dart's: height (42 px), the 12 px text and the 16 px from the outline to
  it, the outline turning to the accent colour while it is typed in.
- The other text fields of the app (Properties, Change Credentials, the search boxes) draw
  14 px text in a 32 px input whatever size they ask for, and do not allow for the 8 px
  Flutter's compact density takes off a field on Windows: to compare with Dart on screen.
- With a wide font chosen: the labels of the 140 px column (`Status Bar Font Size:`) may wrap
  into two lines, as they would in Dart.

## Task 6: Local Terminal

**Built from** `settings_screen.dart` `_buildLocalShellRow` (lines 906–992), `_commitLocalShell`,
`setLocalShell` (`settings_service.dart` 1411–1417) and Material 3's `OutlinedButton.icon` and
`TextButton` (Flutter SDK `outlined_button.dart`, `text_button.dart`).

- The section **Local Terminal** sits between Session Tabs and Startup & Sessions.
- `Local shell` (12 px), then a row: a monospace field that fills the width (30 px high, 12 px
  text 10 px in, the hint is the default shell), `Browse…` with a folder icon, and `Use Default`
  while a shell is set.
- Under the row, 11 px: what new local tabs will start (`Using <default>  (default)`,
  `New local tabs start <shell>`, or in the error colour `Not found: <path>. New local tabs
  fall back to the default.`), then `Applies to local tabs opened after the change.
  %VARIABLES% are expanded.`
- Enter saves the trimmed text and the field gives the focus up; leaving the field saves too.
  `Browse…` opens the file picker with the button `Use This Shell` and saves the file picked.
  `Use Default` empties the setting.
- The buttons: 32 px high, 6 px corners, 11 px medium label in the accent colour, 8 % of that
  colour under the pointer. `Browse…` has a 1 px outline, a 14 px icon, 16 px before it and
  24 px after the label; `Use Default` has no outline and 12 px each side.

**Differs because**

- The field's font is Courier New where Dart names `Courier`, as in the status bar: Windows
  has no outline font called Courier.
- The file picker lists every file: gpui cannot filter it to `exe`, `bat` and `cmd`
  (design 8.1).
- The folder icon is `folder_open`, which the app already has; Dart names
  `folder_open_outlined`. The two are drawn alike.
- The outline of `Browse…` is white on the dark themes and black on the light ones: that is
  what Material's `outline` falls back to (`onBackground`) with the app's colour scheme. Read
  from the SDK, not measured on screen.
- The labels of the buttons have no letter spacing; Material's have 0.1 px.
- `Browse…` and `Use Default` are pressed as Flutter presses them: the mouse let go within
  18 px of where it went down, also when the button has moved in between (type a shell, then
  press `Browse…`: the field is saved and `Use Default` comes up beside it).
- A picker that cannot be opened is told in a toast (`The picker could not be opened: …`);
  Dart shows nothing.
- A path that is a folder counts as not found, as in Dart (`File.existsSync`).
- The note is worked out when the setting changes and when the page is shown, not on every
  frame: a shell that appears on disk later shows as found the next time the page is opened.

**To check**

- The row next to Dart's: the field's height against the buttons (30 px against 32 px), the
  8 px gaps, `Use Default` appearing and going.
- `Browse…`: the outline colour on a dark and on a light theme, the highlight under the
  pointer and the stronger one while pressed, the icon.
- Type `wsl.exe`, Enter: the note reads `New local tabs start wsl.exe`; open a local tab: it
  starts WSL.
- Type a path that does not exist: the note turns to the error colour.
- `%SystemRoot%\System32\cmd.exe`: the note shows the expanded path.

## Task 7: Logs

**Built from** `settings_screen.dart` lines 668–675, `_buildLogsFolderRow`,
`_buildSessionsFolderRow`, `_buildFolderRow` (838–904), `setLogsFolder` / `setSessionsFolder`
(`settings_service.dart` 1421–1446) and Material 3's `ListTile` (Flutter SDK `list_tile.dart`).

- The section **Logs** sits between Local Terminal and Startup & Sessions.
- Two rows, `Logs folder` and `Sessions folder`, each 64 px high across the page: the title
  (12 px) over the folder in use (11 px, muted, cut with an ellipsis), ending in `  (default)`
  while the setting is empty. The two lines are not in the middle of the row: as in a
  `ListTile`, the title's baseline is 32 px and the folder's 48 px under the row's top (with
  Segoe UI the lines begin about 18 and 36 px down), worked out from the interface font. At the right `Choose Folder…` (outlined, folder icon), and
  before it `Use Default` while a folder is set, 8 px between them.
- Under the rows, 11 px muted: `Session logs (nexus/<date>/). Logs already written stay where
  they are.`
- `Choose Folder…` opens the folder picker with the button `Use This Folder` and saves the
  folder picked; `Use Default` empties the setting.
- Logs folder: session logs begun after the change go to the new folder.
- Sessions folder: once the setting is written the session storage is opened again there, as
  at the start of the app. Nothing is moved or deleted in either folder, open tabs stay
  connected, and choosing the folder already in use reads it again (as in Dart). A folder that
  cannot be read leaves the list read-only and puts up the banner the start would put up;
  the banner goes when a readable folder is chosen.

**Differs because**

- The sentence does not name `app.log`: this app writes none (design, decision 7).
- The picker opens where Windows last left it, not in the folder in use: gpui cannot say
  where a picker starts (design 8.1).
- The default sessions folder is `%USERPROFILE%\.nexus_fx-rs\Sessions`, not Dart's
  `Documents\NexusFX\Sessions`: the Rust app never writes Dart's data.
- After a refused write of the settings the storage is not opened again and a toast tells
  why; Dart opens it anyway (design 5.6).
- `Move sessions to files?` is not asked after a folder change, as in Dart; with sessions
  still in the old single file, that file stays the one in use until the next start.
- The folder icon is `folder_open`, as on `Browse…`.
- The two lines have no letter spacing (Material's have 0.5 and 0.25 px).

**To check**

- The two rows next to Dart's: the height of the tiles (64 px), how far down the two lines
  sit (also with another Interface Font), the long path cut with `…` before the buttons, the 12 px before `Use Default`.
- `Choose Folder…` on the Sessions folder with the Dart app's folder
  (`Documents\NexusFX\Sessions`): the Sessions dialog lists Dart's sessions; `Use Default`
  brings the Rust app's own back. (That shares the folder with the Dart app: both then write
  it.)
- A logs folder of your own: open a session with logging on, the log is under
  `<folder>\nexus\<date>\`.
- With a tab open, choose another Sessions folder, end the tab's session (`exit`) and press
  Restart: the tab connects again though its session is not in the new folder.

## Task 8: Export / Import Sessions

**Built from** `settings_screen.dart` lines 719–775, `exportToFile` / `importFromFile`
(`session_manager_service.dart` 920–960) and Material 3's `ElevatedButton.icon` and
`OutlinedButton.icon` (Flutter SDK `elevated_button.dart`, `outlined_button.dart`).

- The last section, **Export / Import Sessions**, 24 px under the Startup & Sessions tile:
  8 px under its title a row of two buttons, 12 px apart, from the left edge.
- `Export Sessions to JSON`: filled with the accent colour, white label and icon (upload
  arrow), a light shadow. `Import Sessions from JSON`: outlined in the accent colour, label
  and icon (download arrow) in that colour. Both 32 px high with 4 px corners, a 14 px medium
  label, a 16 px icon, 16 px before the icon and 24 px after the label.
- Export opens the save dialog in the Documents folder with the name
  `nexus_fx_sessions.json`, writes every folder and session to the file picked, and says
  `Exported to <path>` in a green toast.
- Import opens the file picker and adds the folders and sessions whose id the app has not;
  an id the app has keeps the app's copy. It says `Imported sessions from <path>` in a green
  toast.
- A failure is told in a red toast with the reason. A file that is not a sessions export, or
  a sessions list that is read-only, changes nothing. When the disk refuses the session files
  after an import, the imported sessions stay in the list until the app is closed, as in
  Dart.
- The page ends 24 px under the buttons; in a short window it scrolls.

**Differs because**

- The save dialog and the file picker list every file: gpui cannot filter them to `*.json`
  (design 8.1). The name typed is used as it is; no `.json` is added (Dart's dialog adds none
  either).
- The save dialog opens in Documents; Dart's opens where Windows last left it (gpui wants a
  folder).
- Dart tells nothing when the export or the import fails; here a toast tells why.
- The exported file is not byte for byte Dart's (it has no `exportedAt`), but each app reads
  the other's.
- The shadow of the filled button is Material 3's first elevation as two box shadows; Flutter
  draws it from a light source. The stronger shadow under the pointer is not drawn.
- The labels have no letter spacing (Material's have 0.1 px).

**To check**

- The two buttons next to Dart's: height, corners, the icons, the white on the accent colour
  in a dark and a light theme, the shadow under the filled one, the highlight under the
  pointer.
- Export, then import the file into the Dart app (and the other way round): the sessions
  come over with their folders. The file holds the sessions as the session files hold them,
  passwords included (`enc:v1:` values).
- Import a file twice: the second time adds nothing.

## For the owner: where to start

Nobody has seen this page on a screen: every number in it was read from the Dart source and
the Flutter SDK and checked by tests that measure boxes, not pixels. Each section above ends
with its own "To check" list; this is the short route.

**Before the first look**

- The tests and the smoke run work in temporary folders. Opening the app yourself is the first
  thing that reads and writes your `%USERPROFILE%\.nexus_fx-rs`.
- The Sessions folder control is the one that can make this app write the Dart app's files: if
  you choose `Documents\NexusFX\Sessions`, both apps write there from then on. `Use Default`
  goes back.

**Side by side with the Dart app (same theme, same window width)**

1. The page as a whole: six sections in Dart's order, each title with its line, 24 px between
   sections. Dart's other sections (Runbooks, Notebook Typography, File Transfers, Keyboard
   Shortcuts, the beacon rows, Reduce motion) are absent on purpose.
2. Theme & Font: the dropdowns (280 px), the font size row with its preview, the four stepper
   rows, the Interface Font field, the status bar font size.
3. Local Terminal: the field in Courier New, the note under it (and the red one for a file
   that is not there), `Use Default` and `Browse…`.
4. Logs: the two rows. The point most worth a look is how far down the two lines of text sit
   in each row; it was worked out from font numbers, not seen. Try it once more with another
   Interface Font.
5. Export / Import Sessions: the filled and the outlined button, their icons and the shadow
   under the filled one.

**By hand**

- Change something in each section and look at `config\settings.yaml`: the key is written at
  once, and an open terminal tab follows (font, size, weight, line height, cell width).
- Type an interface font that is installed (for example `Segoe UI`, then `Consolas`): the
  whole window changes. One that is not installed changes nothing.
- Choose another Sessions folder with a tab open, end that tab's session and press Restart:
  it connects again.
- Export, import the file into the Dart app, and the other way round.

**Known differences that stay**

- No letter spacing on button labels and tile text (gpui has none); the widths of buttons can
  differ by a pixel or two from Dart's.
- File and folder pickers open where Windows last left them and list every file.
- The shadow of the filled button is drawn as two plain shadows.
- Every other text field of the app (Properties, Sessions) still draws 14 px text in a 32 px
  box whatever size it is given; only the Settings fields were made compact. That is a
  separate piece of work.
