# Stage 1B visual ledger

> Superseded where `2026-12-09-sync-b9040a3-visual-ledger.md` covers a screen (dialogs, menus,
> title bar, sidebar, tab strip, session end, status bar, Sessions and Properties dialogs,
> startup and exit): compare those against Dart `b9040a3` with the new ledger.

Side-by-side checks of `cargo run -p nexus-app` against the Dart app (commit
`313ba7f`) at the same window size. Each line: matches / fixed in `<commit>` /
differs because `<reason>` / to check.

## Open questions for the owner

- UI font: Dart sets `fontFamily: 'Courier'` in `ThemeData`; on Windows that
  name has no DirectWrite face, so Flutter most likely falls back to its default
  (Segoe UI). The Rust shell uses gpui's default (Segoe UI). Compare the title
  and sidebar labels.
- `Alt+1`...`Alt+4` on the Nexus page: Dart's `main_screen.dart` handles them
  globally and returns `true`, shadowing the Nexus tab view's own `Alt+1`...`9`
  for `1`...`4`. Rust follows Dart (global only); confirm whether `Alt+1`...`4`
  should stay global or switch tabs when Nexus is active.
- `Ctrl+0`: Dart's global handler focuses the sidebar on every page, shadowing
  the terminal's `Ctrl+0` zoom reset. Rust keeps `Ctrl+0` global (`FocusSidebar`)
  and uses `Ctrl+Shift+0` / `Ctrl+Alt+0` for zoom reset; confirm if desired.

## Automated verification (Task 23)

- `cargo build --release`: passed.
- `target\release\nexus-app.exe --smoke`: printed `smoke ok`, exited 0.
- `cargo test --workspace`: all unit, integration (`redaction`, `ssh_direct`,
  `ssh_routes`, `workspace`), and `smoke` tests passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed with 0 warnings.
- Interactive side-by-side visual checks (`to check` lines below) remain for
  manual inspection of `target\release\nexus-app.exe` against the Dart app at
  1280 x 780.

## Task 8: window shell, title bar, sidebar, pages, toasts, startup

- Empty window at start: 1280 x 780, centred, no native title bar, sidebar
  hidden, body card with radius 8 and the "The Nexus page is not built yet."
  line: to check.
- Title bar 38 px: bolt icon (18, primary) + "NexusFX" (13, bold); Dart's
  letter spacing 0.5 is not applied (gpui has no letter spacing): to check.
- Session Manager button: not shown until Task 13 wires it to the Sessions
  dialog (no button without an action); Dart shows it left of Settings.
- Title bar hovers: Settings, sidebar toggle, fullscreen,
  minimize, maximize: `ink` at 0.1 fill and `ink` icon; close: `#C42B1C` fill
  and white icon: to check.
- Tooltips (500 ms): white at 0.9 with black text on dark themes, 12 px: to
  check.
- Settings button selected state (primary at 0.15 fill, 0.4 border, primary
  icon) and toggling back to the previous page: to check.
- Sidebar open (Ctrl+B is Task 10; use the title bar toggle): items 36 px,
  selected fill and border, hover fill: to check.
- Sidebar compact (drag the sash below 85 px, or double-click it): icons 18 px
  centred, tooltip with the label after 300 ms: to check.
- Sash: col-resize cursor, accent line and dots on hover/drag, muted dots for
  3 s after touching the sidebar; width persists across restarts: to check.
- Maximize/restore by double-click on the title bar, by the caption button,
  and drag down from maximized: to check.
- Right-sidebar (runbook) toggle: not shown; the Nexus page and its runbook
  are not built yet (Task 18 and later).

## Task 9: dialog frame, modal stack, menus, fields

Nothing opens these yet (Task 10 wires the first confirm with Ctrl+Q), so none
of this has been seen on screen: all "to check" once reachable.

- Dialog frame: 950 x 650 (shrinks to window minus 20 px each side, never
  below 700 x 500), radius 8, 1 px `input_border` border, black54 shadow
  (blur 24, spread 2, y 8): to check. Barrier black at 0.54: to check.
- Title bar 38 px: `surface_secondary` fill, 13 px semibold title, 16 px icon,
  close button 28 px round with 16 px icon; bottom border 1 px, 2 px primary
  while the bar has keyboard focus (Tab onto it): to check.
- Dragging the title bar, double-click recentre, Alt+arrows 16 px, Alt+Shift
  64 px, Alt+Home; Move cursor over the bar: to check. The dialog is held
  inside the window (Dart let it leave the screen): deliberate.
- Barrier click and Escape close the top dialog (Dart `showDialog` default):
  to check against dialogs that must not close that way.
- Popup menu: card `#22252C`, 1 px `#3A3E47` border, radius 8, 4 px vertical
  padding, 260-400 wide; rows 30 px, 4 px side margin, radius 4, label 13 px,
  shortcut 12 px right-aligned 32 px away, highlight `#2F3D52` for hover and
  keyboard alike, dividers 9 px with a 1 px `#33363E` line: to check.
- Menu shadow (Flutter elevation 12) is approximated by black at 0.4, blur 12,
  y 6: to check. Menu icons (not in Dart) draw 14 px before the label.
- Confirm dialog (Material 3 `AlertDialog`): radius 28, padding 24, 24 px
  title on `ink`, 13 px body, Cancel text button (primary) and the confirm
  button in the error colour (accent when not destructive), 40 px stadium
  buttons, 8 px apart. The M3 values are Flutter defaults, not read from Dart
  source: to check.
- Text field: 1.5 px outline in `input_outline`, primary when focused, error
  colour on error, radius 4, padding 16 x 16 (8 dense), hint at `dim_text(0.5)`:
  to check. gpui-component paints the text and caret; the caret and selection
  colours are mapped from the palette: to check.
- Checkbox 18 px, radius 4, `input_border` outline, primary fill, white check
  (on_primary on light themes): to check.

## Task 10: global shortcuts, command palette, quick connect

- Palette card: 620 wide, 60 px from the top, radius 10, `input_border` 1 px,
  shadow black 0.5 blur 20 y 10, transparent barrier; header 16 x 14 with a
  20 px search icon in primary and a 14 px borderless field; row 53 px
  (3 px accent bar when selected, 32 px icon box, label 13 semibold, subtitle
  11, badge 10 bold): to check. The gpui-component input may add its own
  inner padding or focus ring around the text: to check.
- Rows scroll with the arrow keys (`scroll_to_item`, Dart `jumpTo`): to check
  the scroll keeps the selected row fully visible.
- Palette lists only the 13 `Set Theme` rows for now. Session rows and
  Toggle Split View wait for Task 18, Open Sessions Manager for Task 13
  (`TODO` in `palette/items.rs`); Ctrl+Space and Alt+1 do nothing yet.
  Dart shows them: differs until those tasks land.
- Palette session label is the session name (Dart `s.name`), not the folder
  path label the brief named.
- Alt+1...4 on the Nexus page: `main_screen.dart` handles them in a
  `HardwareKeyboard` handler that returns true, so the focus tree (the Nexus
  tab view's own Alt+1...9) never sees them there. Implemented that way (global
  only). Could not observe the running Dart app: to observe.
- Ctrl+0: Dart's global handler focuses the sidebar on every page, so the
  terminal's Ctrl+0 zoom reset (`ssh_tab_view.dart`) is shadowed in Dart.
  Implemented as Dart (`FocusSidebar`, no `ResetZoom` action): to observe in
  the running app, and Task 19 must decide.
- Ctrl+Space is not routed on the File Explorer page (Dart skips it there).
- Alt+Left/Right (and Alt+[ / ]) resize the sidebar in 30 px steps, saved as
  `left_sidebar_width`; sidebar focus ring (surface 0.4 + accent 0.2 border)
  on the keyboard item: to check.
- Ctrl+Q: confirm "Exit NexusFX?" / "Are you sure you want to exit NexusFX?
  Any running terminal sessions will be terminated." (transfer note not
  applicable yet), Exit in the error colour: to check against Dart.
- Set Theme: the whole shell repaints at once and `app_theme` is saved:
  to check the Light theme switch leaves no stale colours.

## Task 13: Sessions dialog

- Dialog at startup (`show_session_dialog_at_startup`, default on): opens
  over the shell after the first frame, title `Sessions` with `dns_outlined`,
  800 x 500 up to 1020 x 660: to check against Dart.
- Title-bar Session Manager button (30 x 28, `dns_outlined` 16, tooltip
  `Session Manager`, 4 px before Settings), Alt+1 and the palette's
  `Open Sessions Manager` (`folder_special_outlined`) open it: to check.
  Alt+S still focuses the sidebar, as in Dart (the brief named Alt+S).
- Toolbar: `New` button (primary 0.15 fill, 0.3 border) whose menu holds only
  `New Folder (Ctrl+Shift+N)` for now; Cut, Copy, Duplicate, Paste, Delete
  icon buttons 30 x 30 with the disabled 0.35 muted colour; search box 240 x
  32 with the clear button: to check. The hint is drawn by the gpui-component
  input at its own size, not Dart's 11 px muted hint: differs, to check. The
  `New` menu opens at the pointer, not under the button as Dart's
  `PopupMenuButton`: differs.
- Not shown until their tasks (Dart shows them): New Session (toolbar menu,
  empty-area menu, Ctrl+N), New Session Here, Properties toolbar button with
  its divider, Properties / Rename / Properties menu items, Alt+Enter, the
  footer Connect button, Connect and Open in File Explorer menu items,
  double-click / Enter on a session (Tasks 15 and 18). Import from OpenSSH
  config / PuTTY are not in Stage 1B.
- A nested folder: breadcrumb `All Sessions > A > B` (12 px, current crumb
  bold primary), `..` row with `Up to A`, up-arrow and refresh at the right:
  to check.
- Search: spans every folder, no `..` row, first result selected, `/` and
  Ctrl+F focus it, Escape clears then leaves it: to check. A double click on a
  folder in the results opens it but keeps the query, as Dart's
  `onDoubleTap` does (Enter clears it): to observe.
- Each context menu (folder, session, empty area): Dart's labels with the
  shortcut in the label text (`Cut (Ctrl+X)`), drawn with the shared palette
  menu, not Dart's Material `showMenu`; Delete is not red and Connect not bold
  there, icons take the label colour: differs, to check.
- Drag-move: drag a row onto a folder row, a breadcrumb crumb, the up arrow
  or the `..` row; targets highlight (primary 0.25 fill, 1.5 border) and
  relabel (`(Drop here)`, `All Sessions (Drop to move to Root)`, `..
  [Drop here to move to X]`); the toast `Moved "X" to Y` is primary, 2 s. The
  drag preview's anchor (Dart: top-left at the pointer) follows gpui's grab
  offset: to check.
- Delete confirm: `Delete Session "X"?` with the jump-host wording when other
  sessions route through it, `Delete Folder "X"?` / `Delete All`; drawn by the
  shared confirm (24 px title): to check against Dart's AlertDialog.
- New Folder dialog: `Create New Folder` 14 px, fields with their labels above
  the box (Dart floats `labelText` inside the outline): differs, to check. The
  card is 280 wide (AlertDialog minimum): to check.
- Footer: Dart's plain 16 px checkbox (radius 3, 1.2 border) and `Show this
  dialog box at startup`, `Close` outlined button: to check.
- The modal stack now draws every open modal, so a menu or confirm opened from
  the dialog shows above it instead of replacing it.
- Errors from a read-only sessions store show as error toasts (`Cannot
  paste: ...`, `Cannot delete: ...`, `Failed to move: ...`).

## Task 15: Properties dialog

- Opens from Ctrl+N, Alt+Enter, the toolbar Properties button (`tune`, after
  an 8 px gap, a 20 px divider and 8 px gap), New Session / New Session Here
  and Properties / Rename / Properties in the menus. The Task 13 note above
  about these being hidden no longer applies (Connect and File Explorer still
  wait for Task 18).
- Frame: the shared `DraggableDialog` (38 px bar, 13 px semibold title,
  16 px `settings_ethernet` icon), 700 x 520 up to 840 x 640, the barrier
  does not close it. Dart's own title bar is 14 px w600 with an 18 px icon
  and 16 x 12 padding: differs, to check.
- Title `Properties of New Session` / `Properties of <name>`; error strip
  (error 0.15 fill, `error_outline` 16, 12 px text) under the title: to check.
- Category list 190 wide on `surface_secondary`, `Category:` 11 px bold
  muted, items 12 px with 14 px icons (`cable`, `lock_outline`, `alt_route`,
  `palette_outlined`, `description_outlined`), Authentication and Tunneling
  indented 16, selected primary 0.15 fill and 0.4 border: to check.
- Action column 115 wide: OK (filled accent) and Cancel (subtle outline),
  34 px high, radius 4, 12 px: to check. Dart's Connect button (accent
  outline, between them) is hidden until Task 18.
- Pages for an SSH session and for a local one (Authentication and
  Tunneling show the centred "not applicable" text for local): labels 110
  wide (Tunneling 130), 12 px fields with 10 x 8 padding and a 1.5 px
  outline (Dart's `OutlineInputBorder` is 1 px default): to check. Port 100
  wide, Interval / Limit / Jump Port 80.
- Checkbox rows (`CheckboxListTile` dense, leading box): 18 px box, 16 px gap,
  8 px vertical padding; the exact ListTile height is not reproduced: to
  check.
- Description (2 rows) and Login Script (4 rows, Consolas) are
  gpui-component textareas; the multi-line hint shows as the placeholder: to
  check.
- Password eye toggle (`visibility` / `visibility_off` 16) inside the field:
  to check.
- Dropdowns are the fuzzy dropdown (Folder with `Select folder...`, Jump
  Session with `No other SSH sessions available` / `Select Jump Host
  session...`): to check their trigger height against the 12 px fields.
- Validation shows Dart's message in the strip and stays on the current
  page (Dart does not switch tabs). A failed write (read-only store) keeps
  the dialog open with the toast `Cannot save the session: ...`.
- Folder Properties (Properties on a folder): the folder `AlertDialog` with
  `Folder Properties`, `Folder Name`, `Description`, Cancel / Save.
- The eight new icons are byte copies of google/material-design-icons
  `src/<category>/<name>/materialicons[outlined]/24px.svg`.

## Task 16: Host-key dialog (`host_key_dialog.dart` @ 313ba7f)

To check (open both variants against the test SSH server in
`crates/nexus-core/tests/support`, fresh `known_hosts.json`, then a changed key):
- Card 520 wide (Dart `maxWidth: 480` content + 2 x 20 padding), radius 6,
  1 px border in warning (unknown) / error (changed) at 0.6, surface fill,
  barrier not dismissible: to check.
- Title row: `verified_user` outlined / `gpp_bad` outlined 20 px in the tone,
  10 px gap, 15 px semibold title colour: to check.
- Body 13 px, line height 1.45; the target (`host` or `host:port`) is bold in
  the title colour but NOT monospace (gpui highlight runs cannot change the
  font family): to check.
- Fingerprint boxes: background fill, radius 4, padding 12/8/4/8, label
  `<label> · <keyType>` 11 px, fingerprint Consolas 12.5 (old key struck
  through in text colour), copy button (`copy_rounded` 16, tooltip
  `Copy fingerprint`): to check. The fingerprint is not selectable (Dart
  `SelectableText`); use the copy button.
- Buttons: unknown = Cancel (text-colour text button) / Connect once
  (outlined: title text, 1 px input-border outline) / Trust & connect (filled
  primary); changed = Replace key & connect (error text) / Cancel connection
  (filled primary): to check.
- Enter takes the Dart `autofocus` button (Trust & connect / Cancel
  connection) instead of a focused button; Escape rejects.
- One dialog at a time; a withdrawn prompt (`Prompter::cancel`) closes its
  dialog or leaves the queue silently.
- Icons are byte copies of google/material-design-icons
  `src/action/verified_user/materialiconsoutlined`,
  `src/device/gpp_bad/materialiconsoutlined`,
  `src/content/content_copy/materialiconsround` (24px.svg).

## Task 18: Nexus page and tab strip (`styled_tabs.dart`, `nexus_screen_view.dart`, `nexus_screen_tab_strip.dart`, `nexus_screen_tabs.dart` @ 313ba7f)

To check (open LOCAL a few times, then each Tab Style in settings.yaml
`nexus_tab_style: pill|classic|attached`):
- No tabs: `terminal` 64 px title colour 0.5, 24 gap, `NEXUS SSH TERMINAL`
  24 px weight 100 title colour (Dart letterSpacing 4.0 is NOT drawn: gpui has
  no letter spacing), 12 gap, `Press Ctrl+Space to quick-connect to a node`
  13 px text colour, on the app background: to check.
- Strip 36 px on surface with a 1 px input-border bottom edge; attached paints
  the edge behind the tabs so the active tab covers it: to check.
- Pill: margin 5/2, padding 10 left 5 right, radius 6, active fill text 0.08
  with a 0.12 border, hover text 0.04, close (13 px, 2 px pad) hidden on
  inactive tabs until hovered but its space kept; list padded 4 left: to check.
- Classic: padding 12, active fill background, 2 px primary underline, 1 px
  input-border right edge on every tab, close 14 px no pad, active label bold:
  to check.
- Attached: margin top 6 left 2, padding 12/8, top radius 6, active tab fill is
  the terminal background with a 1 px input-border top/left/right: to check.
- Status dot 8 px, 8 right margin: success when connected, error otherwise
  (Dart is binary; connecting is red). Dart's `RadarPulseIndicator` on the
  active connected tab is NOT ported (pulse styles are a later stage).
- "+" 36 high, 10 padding, `add` 16 px text 0.8, hover text 0.06, tooltip
  `New SSH session`: to check.
- Split button: `split_screen.svg` redraws `_SplitIconPainter` (16 x 14.4,
  1.5 stroke, radius 3, centre line); split on: primary on primary 0.15 fill,
  off: dim 0.7; classic adds a left input-border edge: to check.
- Close All (shown with more than one tab): 11 px; pill/classic red label,
  error 0.08 fill, error 0.45 border, weight 600; classic adds
  `delete_outline` rounded 14 px and 6 px side padding; attached neutral
  (dim 0.85, text 0.04 fill, input-border outline, weight 500): to check.
  Confirm: `Close All Tabs` / `Are you sure you want to close all N active SSH
  connections?` / destructive `Close All` (the shared confirm card, no
  warning icon as Dart's AlertDialog has).
- Split: two strips side by side with a 1 px divider, tools at the right end
  of the right strip; empty strips say `Left Pane (Empty)` / `Split Pane
  (Empty)` 12 px italic dim 0.5; empty bodies `splitscreen` outlined 40 px
  title 0.35 + `Primary pane empty` / `Split view active. Open an SSH client
  to display here.` 13 px dim 0.7: to check.
- Many tabs: the strip scrolls horizontally (no scrollbar look checked): to check.
- Tab menu (palette-style popup): Duplicate Tab, Close Tab, Close Other Tabs
  (disabled with one tab in the pane), divider, Close All Tabs, divider, Copy
  Session Log Path (only with a log). Dart's Fullscreen entry and pulse
  sections are not in Stage 1; Close All Tabs is not red in our menu.
- Tab body: one centred line `<title>: the terminal view is not built yet.`
  until Task 19.
- Command pane toggle button is not in Stage 1.
- Icons are byte copies of google/material-design-icons
  `src/image/control_point_duplicate/materialicons`,
  `src/action/tab_unselected/materialicons`,
  `src/communication/clear_all/materialicons`,
  `src/device/splitscreen/materialiconsoutlined`,
  `src/action/delete_outline/materialiconsround` (24px.svg).

## Task 19: Terminal view (to check)

Dart reference: `lib/widgets/ssh_tab_view.dart` @ 313ba7f.

- Tab body is now the terminal (replaces the Task 18 placeholder line).
- Padding 8 px on all sides (`EdgeInsets.fromLTRB(8, 8, 8, 8 + bottomInset)`,
  inset 0 here), background = terminal theme background: to check.
- Font: setting family with the Stage 1A fallback (Cascadia Mono, then
  Consolas; "monospace" = Consolas). Dart shows `JetBrains Mono` by default;
  this machine has only the JetBrainsMono NF variants, so we draw Cascadia
  Mono. Face against the running Dart app (spec 9): to check.
- Font size = setting, clamped 8-36; line height clamped 0.8-2.0; rows are
  whole pixels (round(size x height)): to check.
- Zoom (Dart: per tab, font size +/-1 pt, clamp 8-36, not a factor):
  Ctrl+Shift+= / Ctrl+(numpad)+ in, Ctrl+- / Ctrl+Shift+- out,
  Ctrl+Shift+wheel one step per wheel event. Plain Ctrl+= is NOT a zoom key
  in Dart (goes to the program). plain Ctrl+0 focuses the sidebar (global handler
  wins); Ctrl+Shift+0 and Ctrl+Alt+0 reset to the setting. Any settings change resets the tab's zoom to the setting
  (`_onSettingsChanged`).
- Scrollbar: 8 px thumb, radius 4, `inputBorder` at 0.8, right edge, shown
  only while the terminal has focus (`thumbVisibility: _isFocused`), min
  thumb 18 px. Thumb drags; a track click pages 0.8 of the viewport towards
  the click (Flutter `handleTrackTapDown`, no 100 ms animation): to check.
- Wheel: 20 px per wheel line (Flutter Windows), turned into whole rows by
  row height (3-line notch at 18 px rows = 3 rows): to check feel.
- Cursor: block, filled when focused, 1 px outline when not (1A painter).
- Split divider drag with htop running: remote keeps its size when the pane
  is narrower than one cell (no resize sent): to check in the app.

## Task 20: Terminal painting (`packages/xterm/lib/src/ui/box_drawing.dart`, `painter.dart` @ 313ba7f) (to check)

- Box drawing as geometry like Dart: light/heavy lines, ═ ║, ╴..╿, rounded
  ╭╮╯╰ (stroked quadratic curve), blocks ▀..▟ and shades ░▒▓ (alpha 0.25/0.5/0.75).
  Dashed lines (U+2504-250B) and the other doubles (╒..╬) use the font, as in Dart.
  Check `htop` meters/borders, `mc` panels (double borders fall back to font),
  a `tree` listing, and block-art logos for row gaps against Dart.
- Wide characters: runs split where cell width changes; CJK text and an emoji
  line should sit on the grid with the following text aligned.
- Faint: foreground at 0.5 opacity (Dart `withOpacity(0.5)`; 1A used 0.6).
- Cursor: character under the filled cursor takes the background colour, also
  inside multi-cell runs (1A only did this for 1-cell runs). The cursor stays
  one cell wide on a wide character: compare with Dart.

## Task 21: Selection, clipboard, terminal context menu (`ssh_tab_view.dart`, xterm `gesture_handler.dart` @ 313ba7f) (to check)

- Selection: drag selects characters, double-click a word, a press clears; the
  existing selection tint is reused. Drags and double-clicks select even when a
  program reports the mouse (no Shift rule, as xterm); only clicks are reported.
  Check `vim` with `set mouse=a`: click moves the cursor, drag selects text.
- Right-click while the program reports the mouse goes to the program; no menu.
- Keys: Ctrl+C copies with a selection, else ^C; Ctrl+Shift+C always taken;
  Ctrl+V / Ctrl+Shift+V / Shift+Insert paste; Alt+Insert pastes the selection;
  Ctrl+A selects all; Ctrl+F / Ctrl+Shift+F swallowed (no find bar yet).
- Menu order: Copy, Paste, Paste the selection, divider, Select All, Clear
  Buffer, Save Output to File, [Copy Session Log Path], divider, Zoom In, Zoom
  Out, Reset Zoom. Find and Fullscreen omitted. Log path row hidden without a log.
- Shortcut texts verbatim from Dart, including the odd literal "S" on Save
  Output to File; Clear Buffer and the log row have none.
- Copy Session Log Path icon is `accentPrimary` in Dart; the shared menu paints
  every icon in the row colour. Compare.
- Toasts: "No text selected to copy" / "Clipboard is empty" (Info, 1 s; Dart
  uses the default SnackBar colour), "Terminal output saved to <path>" (Success,
  4 s), "Failed to save terminal output: <e>" (Error), "Log path copied &
  opened: <path>". Save also writes Dart's green ✔ / red ✖ line in the terminal.
- Selection state is read live from the published frame (any row with a
  selection), so a selection the engine drops (alt screen, resize, eviction)
  no longer swallows Ctrl+C. A selection scrolled wholly out of the viewport
  counts as none (Ctrl+C then sends ^C); compare with Dart.
- A press reported to a mouse-reporting program gets no release when the
  gesture turns into a drag (xterm reports taps only). Check in `vim` with
  `set mouse=a`: press, drag, release, then type, and see that vim is not stuck
  in a drag.

## Task 22: connection lifecycle and exit (to check)

- Unreachable host: red bar at the bottom of the terminal (`errorColor` at 0.9,
  6/16 padding, white `error_outline` 16 px, message in white 12 px Consolas,
  then Retry and Close Tab on white 0.2). Text as Dart: "Failed to connect to
  <host>" (connect failed) or "Disconnected from <host>" (dropped before ever
  connecting); no "Session stopped" block in that case.
- Retry restarts in the same tab (yellow `[SYS] Restarting session to <host>...`
  line); Close Tab closes tab and session.
- `exit` in a connected shell: the "Session stopped" block (in the terminal, not
  an overlay, as 313ba7f). Enter (any modifiers) closes the tab; plain R
  restarts; other keys send nothing, but clipboard and zoom keys still work
  (as Dart, whose other handlers run after the stopped check).
- The tab status dot goes red on stop and back to green after a restart (the
  core now reports Connecting on restart).
- With "auto-close tab on disconnect" the block flashes and the tab closes.
- Log failure toast (Error, 8 s): "Disk full: session log for <label> stopped.
  The session is still running." or "Session log stopped: <error>".
- Quit with two sessions open (Ctrl+Q then Exit, the close button, Alt+F4):
  both logs end with their last output. Ctrl+Q waits for the flush before the
  window goes away; the close button closes the window first, then main flushes.
- Close a tab while its host-key dialog is open: the dialog disappears and
  `known_hosts.json` is unchanged.
