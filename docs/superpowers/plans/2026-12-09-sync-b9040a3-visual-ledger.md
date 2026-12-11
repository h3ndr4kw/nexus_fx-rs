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

## Task 13: menus follow the theme and show shortcuts in their own column

**Built from** Dart `b9040a3`: `lib/widgets/palette_widgets.dart` (`showPaletteMenu`,
`PaletteMenuColors`, `PaletteMenuItem`, `PaletteMenuDivider`) and the three right-click menus of
`lib/screens/sessions_screen.dart`.

- The menu card: dark themes keep the fixed dark card; the three light themes use their own
  surface and border, so the text is readable.
- A row is 30 px high with 24 px of padding left and 20 px right, and its highlight runs from
  edge to edge of the card (no rounded inset highlight any more). The pointer gives a faint
  highlight (4 %), the arrow keys a stronger one (12 %), as Flutter's ink does.
- The Sessions dialog's right-click menus have no icons now, and the shortcut sits right-aligned
  in its own column: `Enter`, `Ctrl+D`, `Ctrl+X`, `Ctrl+C`, `Ctrl+V`, `Alt+Enter`, `Del`,
  `Ctrl+N`, `Ctrl+Shift+N`. "Delete" is red and has its own group under a divider.

**Differs because**

- "Change Credentials..." was not in the folder menu at this task; Task 23 added it with its
  dialog.
- "Open in File Explorer" is not in the session menu: there is no File Explorer page yet.
- Flutter's ink has a short fade and a splash on click; here the highlight changes at once.
- The tab and terminal right-click menus have icons; Task 20 brought their rows up to date.
- The toolbar "New" menu still uses this card; in Dart it is a Material menu on the surface
  colour with 12 px text. Its labels and icons are Dart's.

**To check**

- Right-click a session, a folder and the empty area in the Sessions dialog: order of rows,
  dividers, shortcut column, red "Delete".
- Hover and arrow-key highlight strength against Dart.
- A light theme: the menu card is light, with a visible border.

## Task 14: host-key dialog on the shared dialog frame

**Built from** Dart `b9040a3`: `lib/widgets/host_key_dialog.dart`.

- The dialog is the shared card now, 520 px wide: header "Verify host identity" (shield icon,
  accent tint) or "Host key has changed" (crossed shield, red tint), then the sentence and the
  fingerprint boxes, then the buttons in the footer.
- First contact: "Cancel", "Connect once" (both plain) and "Trust & connect" (accent, focused).
- Changed key: "Replace key & connect" (red) and "Cancel connection" (accent, focused).
- Left and Right move between the buttons and stop at the ends; Tab goes round; Enter and Space
  press the focused button; Escape rejects. A click outside does nothing.

**Differs because**

- The host name in the sentence is bold in the title colour but not in a monospace font: gpui's
  inline highlight cannot change the font family (unchanged from before this task).
- The fingerprint cannot be selected with the mouse (Dart: `SelectableText`); the copy button is
  the way to take it (unchanged).
- The old coloured card border (orange for a new key, red for a changed one) is gone, as in Dart.

**To check**

- A first connection to a new host and a host whose key changed (edit `known_hosts` in a test
  profile): header icon and tint, button colours, which button has the focus border.
- The fingerprint box: struck-through old key, red border around the new one on a changed key.

## Task 15: the brand opens the Session Manager; Settings moves to the sidebar

**Built from** Dart `b9040a3`: `lib/screens/main_screen.dart` (`_buildTitleBar`, `_TitleBarBrand`,
`_buildSidebar`, `_buildSidebarItemTile`).

- Title bar: the bolt icon and the app name are a button now (6 px from the left, 28 px high,
  hover fill, tooltip "Session Manager" after 500 ms) that opens the Sessions dialog. The
  Session Manager button, the Settings button and the divider before the sidebar toggle are gone.
  The drag area is the empty space between the brand and the buttons.
- Sidebar: "Settings" (gear icon) sits at the bottom, 8 px above the edge, and toggles the
  Settings page; it is accent-coloured while that page shows. Up/Down in the sidebar never reach
  it; Alt+4 still toggles Settings.
- Sidebar items: 6 px corners, a 1 px border in every state (so the label does not shift), hover
  is a faint text-coloured pill (6 % fill, 8 % border), keyboard focus keeps the surface fill with
  a faint accent border.

**Differs because**

- No 100 ms / 120 ms colour transitions on the brand and the items (no animations, spec 7.1).
- No custom tools in the sidebar (and so no divider above them): tools are a later stage.
- No right-sidebar toggle in the title bar: the right sidebar is a later stage.

**To check**

- Hover and click the brand; the tooltip text; that dragging the window still works from the
  empty part of the title bar and a double click there maximizes.
- The Settings item at the bottom in both the wide and the icon-only sidebar; its tooltip in both.
- Item hover against Dart, on a dark and a light theme.

## Task 16: the shared resize handle; the page frame without the focus highlight

**Built from** Dart `b9040a3`: `lib/widgets/sidebar_resize_handle.dart` (`SidebarResizeHandle`,
`SashDotsController`), `lib/widgets/sliding_side_panel.dart`, `lib/screens/main_screen.dart`
(`build`), `lib/screens/nexus_screen.dart` (the `nexus_main_area` frame).

- Handle: 5 px wide, full height. The accent bar (accent at 50 %, fully rounded ends, 3 px from
  top and bottom) shows after the pointer has rested on the handle for 100 ms, and at once while
  dragging; it replaces the three grip dots (3 px, 3 px apart, muted text at 60 %).
- Grip dots: appear when the mouse moves anywhere in the window, go after 3 s without movement
  (not while the handle is hovered or dragged), and stay away after a click in the page until
  the pointer is over the sidebar or the handle again.
- Page frame: margin 3, radius 8, 1 px border at 60 %. The accent border and the glow that
  marked "the page was clicked last" are gone. The frame starts right at the handle.

**Differs because**

- The sidebar does not slide and fade in over 180 ms, and the bar and the dots do not fade over
  200 ms (no animations, spec 7.1). The bar also disappears at once when the pointer leaves;
  Dart waits 100 ms and then fades.
- One frame in the shell serves every page. In Dart the Nexus page draws the same frame itself
  because its right margin depends on the right sidebar, which is a later stage.

**To check**

- Rest the pointer on the handle: the bar after a short moment; cross it quickly: no flash.
- Drag the handle, double-click it (compact / default width).
- The dots: move the mouse, wait 3 s, click into a terminal, move over the sidebar.
- The page frame on a dark and a light theme: no accent outline after clicking into the page.

## Task 17: fixed tab width, new hover looks, "+" outside the tab list

**Built from** Dart `b9040a3`: `lib/screens/nexus_screen_tab_strip.dart` (`_buildTabListContent`,
`_buildNewTabButton`), `lib/widgets/styled_tabs.dart` (`StyledTab`).

- Tab width: every tab is as wide as the Tab Width setting (200 by default). When they no longer
  fit, they share the strip and shrink down to 110; below that the tab list scrolls. Setting 0
  ("Auto") keeps a tab as wide as its label.
- The "+" button (36 px) sits right after the last tab, outside the scrolling list, so it stays
  on screen.
- Labels are one line and end in an ellipsis when the tab is narrower; the close button sits at
  the right edge of a fixed-width tab.
- Hover on an inactive tab: classic gets a fill between the strip colour and the active tab's
  colour (70 % towards the active one); pill gets a 6 % fill with an 8 % border; attached turns
  into a pill of that same look (2 px lower at the top, 2 px above the strip's edge) without
  moving its label or close button.

**Differs because**

- The strip's width is known only after a first paint, so a new strip is drawn once at the set
  width and laid out again right after (no visible step expected).
- No drag and drop of tabs: not in the Rust port yet (out of this plan).

**To check**

- Open tabs until they shrink, then until the list scrolls; "+" must stay visible.
- A long session name in a narrow tab: ellipsis, close button at the right edge.
- Hover an inactive tab in each of the three Tab Styles, dark and light theme; in attached the
  label must not move.
- Split view: each pane's tabs share that pane's strip.

## Task 18: the session-end overlay replaces the "Session stopped" block

**Built from** Dart `b9040a3`: `lib/widgets/session_end_overlay.dart`, `lib/widgets/ssh_tab_view.dart`
(`_showSessionEndOverlay`, `_onConnectFailure`, `_restartSession`, `_handleKeyEvent`).

- When a session ends after it connected, or a connect fails, the terminal is covered by a black
  scrim at 35 % with two buttons in the middle of the pane: "Restart" (refresh icon;
  "Reconnect" after a lost connection) and "Close Tab". 36 px high, 10 px apart, 8 px corners,
  14 px medium text in Segoe UI. The chosen button is filled light blue (#A3C6FF) with dark
  text; the other is dark (#1C1F25) with a subtle outline. The colours are the same on every
  theme, as in Dart.
- After a failed connect the error is in a box with a red border above the buttons (max 560 px
  wide): an error icon, the title "Login failed" (the message mentions auth, password,
  permission denied, publickey, login or credential) or "Connection failed", and the message.
  This replaces the red "Failed to connect to <host>" bar. The bar "Disconnected from <host>"
  stays for a connection that dropped before it was ever connected.
- Chosen button at the start: Close Tab after an end, Restart after a failed connect. Enter and
  Space run it; Left / Right / Tab move it; hovering a button chooses it; a click runs it;
  R restarts whatever is chosen.
- The text block "Session stopped / Press <Return> ... / Press R ..." is no longer written into
  the terminal. No cursor is drawn under the overlay.

**Differs because**

- No blur of the terminal behind the scrim: gpui has no backdrop blur. The output stays
  readable through the 35 % scrim.
- No 120 ms colour transition on the buttons (no animations, spec 7.1).
- The error message cannot be selected with the mouse (Dart: `SelectableText`).
- A very tall error message is cut off at the pane's edge; Dart scrolls it.

**To check**

- `exit` in a local shell: the overlay, Close Tab chosen; arrows, Tab, hover, Enter, R.
- Pull the network on an SSH session: "Reconnect".
- A wrong password and an unreachable host: the red box with the right title; Restart chosen.
- Restart: the overlay goes, the yellow "[SYS] Restarting session to <host>..." line, the
  cursor back.
- Readability of the output behind the scrim on a light terminal theme.

## Task 19: the Nexus status bar

**Built from** Dart `b9040a3`: `lib/widgets/nexus_status_bar.dart`, `lib/screens/nexus_screen_view.dart`
(`_buildBottomStatusBar`).

- A bar across the bottom of the Nexus page while a tab is open, for the active tab's session:
  26 px high at the default font size (11.5), surface colour, a 1 px top border, 12 px side
  padding.
- From the left: a 7 px dot (green connected, amber connecting, red after a session ended, grey
  otherwise) with the state as tooltip; the state in semibold in the dot's colour ("Connected",
  "Connecting...", "Disconnected"); a "•"; the target in Courier New ("Local Shell", or
  `user@host:port`, with ` via <jump host>`), cut with an ellipsis when it does not fit; and,
  when the session is logged, "•" and a "Log" badge with a document icon whose tooltip is the
  log file's path. At the right: "UTF-8" in Courier New.
- Narrow bars drop items as in Dart: the state label under 300 px, the Log badge under 380 px,
  "UTF-8" under 470 px. Everything scales with Settings' status bar font size.

**Differs because**

- No "Broadcast: On/Off" control and no "Tunnels: N": those features are later stages (spec 7.1).
  So "UTF-8" stands alone at the right, without the "|" separator Dart puts before it.
- The Log badge is not clickable (Dart reveals the file in the File Explorer page, a later stage).
- The right group is not scaled down to 65 % of the bar: it holds one short word.

**To check**

- The bar under one pane and under a split view; the dot and the label while connecting,
  connected and after `exit`.
- An SSH session through a jump host: "user@host:port via <jump>".
- A logged session: the Log badge and its tooltip.
- A narrow window: the items go in the order above.

## Task 20: Save As, log-file actions and notices in the terminal's menu

**Built from** Dart `b9040a3`: `lib/widgets/ssh_tab_view.dart` (`_showContextMenu`,
`_saveTerminalOutputToFile`, `_changeLogFile`, `_stopLogging`, `_reportFileResult`,
`_pasteFromClipboard`, `_pasteSelection`), `lib/screens/nexus_screen_tabs.dart` (the tab menu's
`copy_log_path`).

- The terminal's right-click menu, after Clear Buffer: "Save Output to File..." (no shortcut
  text any more), then, while the session is logged, "Copy Session Log Path", then
  "Change Log File..." (or "Start Logging to File..." for a session without a log) with a
  folder-with-arrow icon, then, while logged, "Stop Logging" with a stop-in-a-circle icon.
- Save Output opens the Windows Save dialog in today's log folder (else the logs folder) with
  `terminal_<tab name>_<date>_<time>.log` filled in. The text is taken before the dialog opens.
  Cancel writes nothing and says nothing. A name typed without an extension gets `.log`.
- Change Log File opens the same dialog at the current log's folder with its file name; Start
  Logging offers `session_<tab name>_<date>_<time>.log`.
- Every result is one line above the prompt, green with a check mark or red with a cross, with
  Dart's texts ("Terminal output saved to ...", "Session log now goes to ...", "Already logging
  to ...", "Session logging stopped. Log kept at ...", "Log path copied: ...", "Failed to ...").
  No toast for these.
- The status bar's Log badge follows a log that starts, moves or stops.
- A paste (Ctrl+V, the menu, or pasting the selection) returns a scrolled-back terminal to the
  prompt.

**Differs because**

- Copy Session Log Path only copies: Dart also shows the file in its File Explorer page, a later
  stage (spec 7.1). The Windows Explorer window the earlier Rust build opened is gone, in both
  the terminal's and the tab's menu. The tab's menu still answers with a toast.
- The Save dialog lists "All files" only (gpui's dialog has no file-type list to set).
- A second Change Log File or Stop Logging while one is still running is ignored.

**To check**

- The four rows, their icons and order, with and without a log.
- The dialog's start folder and the offered name, for Save Output and for Change Log File.
- The green line above the prompt after each action, and the prompt drawn again under it; with
  a powerline prompt, its trailing coloured space (Task 11's open point).
- A red line when the file cannot be written (for example a folder without write access).
- Stop Logging: the Log badge leaves the status bar and the menu offers Start Logging.

## Task 21: the Sessions dialog reads the folder again and reports storage problems

**Built from** Dart `b9040a3`: `lib/screens/sessions_screen.dart` (`initState`, `_buildStorageWarning`,
`_showFolderDialog`, `_createNewFolder`, `_editSelectedProperties`, `_buildDialogFooter`); tests
`test/widgets/sessions_storage_test.dart`.

- Opening the dialog reads the sessions folder again: a session file added, changed or removed
  outside the app shows without a restart.
- A storage warning is a line between the breadcrumb and the table header: 12 px, error colour,
  12 px side and 6 px top/bottom padding, one line per problem. Texts as in Dart, for example
  "1 file could not be read and is left as it is." and "\"<name>\" changed outside the app, so
  your change was not saved. Make it again."
- A change the folder did not take (paste, duplicate, delete, move, folder create or save,
  session save) is reported by that line and the list shows what is on disk. It is no longer a
  toast. Other errors are still toasts.
- Create New Folder and Folder Properties are on the shared dialog frame, 460 px wide: header
  icon (folder-with-plus, folder outline) and title, "Folder Name" and "Description (optional)"
  / "Description" fields in the dialog field style, Cancel and Create / Save. A name that cannot
  be used shows as a 12 px error line under the fields and the dialog stays open; an empty name
  does nothing. Enter in a field confirms.
- Footer: Connect (primary; dimmed without a selected session) and Close as shared buttons,
  10 px apart.

**Differs because**

- The field labels sit above the fields. Dart draws them inside the field and floats them to
  the border when the field has text (Material `labelText`); the Rust field has no such label.
- Session Properties closes when the folder did not take the save, and the Sessions window
  shows the line, as in Dart. Its name check ("already exists in this folder") came with
  Task 24.

**To check**

- The warning line: drop an unreadable `.nxsh` file into the sessions folder, open the dialog.
- Folder dialogs against Dart: sizes, the header, the two fields, the error line's place, the
  buttons.
- Type an existing folder's name in another case ("ONE" for "one"): the dialog stays with
  "\"ONE\" already exists in this folder."
- The footer buttons' look and spacing; Connect dimmed with a folder selected.

## Task 22: selecting, connecting and deleting several sessions

**Built from** Dart `b9040a3`: `lib/screens/sessions_screen.dart` (`_multiSelected`, `_rangeAnchorId`,
`_selectedSessions`, `_toggleSessionSelection`, `_extendSessionSelectionTo`, `_selectAllSessions`,
`_connectSessions`, `_deleteSessions`, `_showSessionContextMenu`, `_buildSessionRow`,
`_buildToolbar`); test `test/widgets/sessions_multi_select_test.dart`.

- Ctrl+click adds a session to the selection or takes it out; Shift+click selects from the last
  session clicked without Shift to this one; Shift+Up/Down grow or shrink that range; Ctrl+A
  selects every session shown (only those the search shows). A plain click or a plain cursor move
  is one session again. Folders are never part of it.
- Every selected session row has the selection tint (accent at 15 %), not only the cursor row.
- Enter, the footer's Connect and the menu's Connect open the whole selection in list order.
  More than ten ask first: "Open N sessions?" / "This starts N connections at once, each in its
  own tab." with a play icon and Open / Cancel.
- Delete asks once: "Delete N sessions?" / "Are you sure you want to permanently delete these N
  sessions?", plus, when sessions outside the selection use some of them as a jump host, "Some
  of them are used as a Jump Host by N other session(s). Those sessions will be reset to Direct
  connection."
- While several are selected: Cut, Copy, Duplicate and Properties are dimmed in the toolbar and
  the menu and their shortcuts do nothing; no session row can be dragged.
- A right-click on a selected session keeps the selection; on any other row it selects that row.
- A press on a session row takes the keyboard from the search box (so Ctrl+A works after a
  search).

**Differs because**

- "Open in File Explorer" is not in the session menu yet (a later stage), so there is nothing to
  dim for it.
- After a multi-delete the first row is selected (as after a single delete in this port); Dart
  leaves nothing selected.

**To check**

- The tint on every selected row, with Ctrl+click, Shift+click, Shift+Arrow and Ctrl+A.
- Ctrl+A then Enter with more than ten sessions: the question, and that Cancel opens nothing.
- The delete question with and without the jump-host line.
- The dimmed toolbar icons and menu rows while several are selected.
- Dragging: a session cannot be dragged during a multi-selection, a folder still can.

## Task 23: Change Credentials dialog

**Built from** Dart `b9040a3`: `lib/widgets/change_credentials_dialog.dart`,
`lib/screens/sessions_screen.dart` (`_changeFolderCredentials`, the folder menu),
`lib/widgets/file_explorer_dialog_shell.dart` (`FileExplorerDialogFrame`); test
`test/widgets/change_credentials_dialog_test.dart`.

- The folder menu has "Change Credentials..." between Copy and Rename / Properties.
- The dialog is the shared frame, 460 px wide, key icon, title `Change Credentials - <folder>`
  with the folder name as written. The content has 16 px of padding on every side (the frame
  itself adds none here, unlike the confirm dialogs).
- Rows with a 130 px label in 12 px secondary text: "Sessions with user:" (the searchable
  dropdown: `All users (n)`, `(no user) (n)`, then each user with its count), "New username:"
  and "New password:" (dialog-style fields, 12 px, hint "Leave empty to keep"). 10 px between
  the rows.
- The password is hidden until the eye icon (16 px) is pressed; its tooltip is "Show password"
  / "Hide password".
- "Include subfolders" is a checkbox tile, the box first; the whole tile toggles. The users and
  their counts follow it; a picked user that the new scope does not have falls back to all.
- The summary line (12 px): "No sessions will change." in muted text, else "N session(s) will
  be updated: username on U, password on P." in primary text.
- Cancel and Apply (primary). Apply is dimmed while nothing would change.
- After Apply the dialog closes and a success toast says `Updated N session(s) in "<folder>"`.

**Differs because**

- The checkbox tile uses the Properties dialog's tile (8 px above and below, 16 px between box
  and label). Flutter's dense `CheckboxListTile` may be taller.
- When the sessions folder refuses some files (changed outside the app), the toast counts only
  the sessions that really hold the new login, and there is no toast when none do; the warning
  line of the Sessions window names the others. Dart counts all of them.
- The username field has the keyboard focus on open; Enter does nothing (as in Dart), Escape
  closes.

**To check**

- The padding of the content and the height of the "Include subfolders" tile against Dart.
- The dropdown opening over the dialog, and its counts after ticking "Include subfolders".
- The eye icon inside the password field and its two tooltips.
- Apply dimmed with both fields empty, lit once a change would happen.
- The toast after Apply, and the list behind it showing the new user names.

## Task 24: Properties: web-link rows, name check, shared buttons

**Built from** Dart `b9040a3`: `lib/widgets/session_properties_dialog.dart` (`_buildWebLinkRows`,
`_validateAndSave`, `_buildActionButtons`, the card), `lib/theme/app_theme.dart` (`_buttonShape`);
test `test/widgets/session_properties_web_links_test.dart`.

- Where "Web URL:" was (Connection page, with "Enable Web" ticked) there is now one row per web
  link: the label "Web Links:" on the first row only (110 px), a 140 px name field (hint
  "Name"), 6 px, the URL field filling the rest, and a remove button (close icon, 16 px, in a
  32 px round hover area, tooltip "Remove link"). 6 px under each row.
- The URL hint of the first row is "https://127.0.0.1:9200 (127.0.0.1 = the server itself;
  empty = https://<Host>)"; the other rows have it without the "empty = ..." part. When the
  first row is removed, the row that takes its place gets the first row's hint.
- Under the rows, in line with the fields: "Add link" (plus icon 14 px, 12 px medium text, both
  in the accent colour, 40 px high, 6 px corners). The new row is named "Web" when it is the
  only one, else "Link N".
- All rows can be removed; then only "Add link" is left.
- OK and Connect refuse a session name that another session in the same folder has, with
  `"<name>" already exists in this folder.` in the red strip under the title. A web link that is
  not an address is reported first.
- The dialog card has 10 px corners (the Sessions dialog keeps 8).
- OK (accent), Connect and Cancel are the shared dialog buttons, each as wide as the column.

**Differs because**

- Nothing known.

**To check**

- The row heights and the size of the remove button's hover circle against Dart.
- "Add link": its height, the gap between icon and text, and its hover tint.
- The three buttons in the right column against Dart (height, corners, the accent OK).
- The 10 px corners of the card, also where the title bar meets them.
- Long hints are cut off inside the URL field, not wrapped.

## Task 25: the question about moving sessions to files, and leaving at once

**Built from** Dart `b9040a3`: `lib/screens/main_screen.dart` (`_offerSessionMigration`, the
post-frame callback of `initState`, `_quitNow`, `_confirmAndExit`, `onWindowClose`); test
`test/screens/session_migration_prompt_test.dart`.

- When the sessions are still in the old single `sessions.json`, the app asks once after the
  window opens, before the Sessions dialog: title "Move sessions to files?", message "Move N
  session(s) to one file each in <folder>?" ("session" for one, "sessions" otherwise), a second,
  quieter paragraph "The old sessions.json is kept as sessions.json.migrated. If this folder is
  synced from another PC, wait for the sync to finish first.", buttons "Not now" and "Move"
  (Move has the accent colour and the first focus).
- Move: the sessions are written into the folder and the old file is renamed. Not now, Escape
  and a click outside the card: nothing is moved, and the question comes again at the next start.
- A move that failed is explained in a second dialog: title "Sessions were not moved", the
  reason as message, "The old sessions.json is still in use." below it, buttons "Cancel" and
  "OK". Both buttons only close it.
- After the answer (and after the notice, when there is one) the Sessions dialog opens, when
  "show the Sessions dialog at startup" is on. With that setting off the question is still asked.
- Ctrl+Q, then Exit: the window disappears at once. The process stays for at most one more
  second to finish the session logs, then ends. The title bar's close button and Alt+F4 end the
  same way.

**Differs because**

- The move runs on the UI thread, so the window does not repaint while the files are written
  (Dart writes them with asynchronous I/O). It is a fraction of a second for ordinary numbers of
  sessions, and the question dialog is already closed by then.
- Dart hides the window and then exits the process itself; here the window is removed and the
  app ends because its last window is gone. What the user sees is the same.
- Dart's `ClipboardTempStore.cleanup()` at exit has no counterpart: Rust has no such store yet.
- Dart asks about running file transfers before it leaves; there are none yet (Stage 4).

**To check**

- The question against Dart: card width, the two paragraphs, the order and looks of "Not now"
  and "Move".
- That the question is above an empty Nexus page (no Sessions dialog behind it) and that the
  Sessions dialog opens right after the answer.
- The notice after a failed move (make the sessions folder path a file to see it): the reason
  text wraps inside the card.
- Exit with several tabs open, one of them busy printing: the window goes at once, and each log
  file ends with the last output.

## For the owner: where to start

Every section above ends with its own "To check" list. This is the short route through them,
with the points no agent could settle.

**Before the first start on your own PC**

- According to the spec (section 11, number 2) your `%USERPROFILE%\.nexus_fx-rs` was made by an
  older build and holds a `sessions.json` copied on 2026-11-30. If that is still so, the app
  asks "Move sessions to files?" for those old sessions. To work with the Dart app's current
  sessions instead, either point `sessions_folder` at the Dart folder or delete
  `%USERPROFILE%\.nexus_fx-rs` so the first-run copy happens again (both are in the README,
  section Data).
- The tests and the smoke runs work in temporary folders; none of them is pointed at your real
  data folders. The first start of the app itself is the first thing that writes there.

**Two open questions**

- Does Alt+letter make the Windows bell sound? The Dart app needed a fix in its Flutter runner
  for that (`f1d6908`); nobody could listen to the gpui app. Try Alt+1 to Alt+4 and an Alt+letter
  that is not a shortcut.
- The powerline prompt: after a green or red notice line (Task 20), is the prompt's trailing
  coloured space still there?

**Keyboard after a chain of dialogs (fixed after the final review; please confirm by hand)**

- Sessions dialog, right-click a session, Properties, Cancel: the arrow keys, Enter and Escape
  must work in the list straight away, without a click.
- A start with the move question, answer it, close the Sessions dialog: Ctrl+B, Alt+1 and
  Ctrl+Q must work straight away.
- Ctrl+Shift+P, "Open Sessions Manager", close it: the same.

**Known limit**

- The sessions folder is read synchronously (spec 5.1). On a slow or cloud-synced drive the
  Sessions dialog waits while the folder is read, at opening and after a save that the folder
  refused. Dart reads it in the background.

**A route that touches every changed screen**

1. Start: the move question (when `sessions.json` is still in use), then the Sessions dialog.
2. Sessions dialog: the right-click menus (no icons, shortcut column, red Delete), a folder's
   "Change Credentials...", Ctrl+click / Shift+click / Ctrl+A, Delete on several, the New
   Folder dialog with a name that is already taken.
3. Properties of an SSH session: the web-link rows, "Add link", a name that is already taken.
4. Connect to a new host: the host-key dialog on the shared card.
5. Nexus page: the tab strip (open tabs until they shrink, hover an inactive tab in each tab
   style), the status bar (dot, state, target, Log badge), the resize handle and its dots.
6. Terminal right-click: Save Output to File, Change Log File, Stop Logging, and the notice
   line each of them prints above the prompt.
7. End a session three ways: `exit`, a wrong password, pulling the network. Each shows the
   overlay with the right buttons and the right one chosen.
8. Title bar: the brand opens the Sessions dialog; Settings is at the bottom of the sidebar.
9. Ctrl+Q: the red Exit question, and the window gone at once.
10. Once on a light theme (for example Light 2026): menus, dialogs and the focus borders.

**Set in `settings.yaml` until there is a Settings screen**

- `nexus_terminal_font_weight`, `nexus_terminal_font_weight_bold`, `nexus_terminal_cell_width`,
  `nexus_terminal_scroll_speed` (Task 11A), `nexus_tab_width`, `status_bar_font_size` and
  `sessions_folder`.
