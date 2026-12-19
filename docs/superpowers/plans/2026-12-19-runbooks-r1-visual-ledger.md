# Visual ledger: Runbooks R1 (the sidebar, the Files tab, reading a document)

Built from `interactive_runbook_sidebar*.dart`, `nexus_screen*.dart`, `notebook_markdown.dart`,
`notebook_typography.dart`, `notebook_images.dart` and `settings_screen.dart` (commit `eec7d17`). The rules, the
decisions and the differences are in the spec (`docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`,
section 17).

## What the app now shows

- **The sidebar**, on the Nexus page only, to the right of the terminals (tab strip, panes and status bar), framed with
  a 1 px border (the input border at 60%) and 8 px corners, 3 px from the top, bottom and right edge. Its width is
  `right_sidebar_width` (440 by default, 320 to 1200); the terminals keep at least 400 px beside the left sidebar. A
  5 px handle on its left edge resizes it (double click: 440).
- **The tab bar** (36 px, the style of Settings → Session Tabs): a `Files` tab that cannot be closed, one tab for each
  open document (` *` after the name when it has unsaved changes, which R1 never has), and a close button (28 × 28,
  red `#C42B1C` under the pointer) at the right end.
- **The Files tab:**
  - A path row (10 × 6 padding, the surface at 50%, a line under it): a folder icon, the folder in Courier 11.5 bold,
    and the buttons (24 × 24: choose folder, new file, new folder, cut, copy, paste, rename, delete, refresh,
    collapse), on one line from 380 px of width, and under the path below that.
  - The tree: folders first, then files, each in alphabetical order without regard to case; 16 px per level of depth;
    a selected row has the primary colour at 15% behind it; a cut item is dimmed to 45%. An `images` folder that holds
    no notebook is not listed. An empty folder says `No runbook documents found.`
  - `Delete File` / `Delete Folder` ask `Are you sure you want to delete "<name>"?` first.
- **A document tab:** a toolbar (the file's icon and name, ` (Modified)` in the accent colour when it is), the zoom chip
  when the zoom is not 100%, and the blocks: headings in the primary colour (H1), the accent (H2), the text colour or
  dim (H6) with a rule under H1 and H2; text as Markdown; script cells as a box with line numbers and a bar at the left
  edge when selected. A file that cannot be read gives a tab with a red icon and `Failed to load <name>: <error>`.
- **Settings, Runbooks** (between Session Tabs and Local Terminal): the `Runbook folder` row, as the Logs and Sessions
  ones, with `Choose Folder…` and `Use Default`.
- **Keyboard Shortcuts (F1):** 23 more rows (53), see the README.

## Known differences from Dart

- A cut-paste or a rename onto a name that is there is refused (Dart replaces the file); a name with a path separator
  or `..` is refused.
- Images from a URL show the `Image not found` box.
- No slide animation of the sidebar (the app has none).
- The icons `NoteAddOutlined`, `UnfoldLessRounded`, `MenuBookRounded`, `LightbulbOutline`, `CampaignOutlined`,
  `ReportOutlined`, `BrokenImageOutlined` and `KeyboardArrowRight` are drawn again from the Material shapes, not
  copied: compare them at 14 to 16 px.
- No Send button or target chip on a script cell, no find bar, no Insert Image: those come with running (R3) and
  editing (R2).

**To compare (needs a real screen, I cannot see it):**
1. `Ctrl+Shift+B` on the Nexus page: the sidebar next to Dart's, at 440 px and at 1100 px of window width. Its frame,
   corners and the 3 px margins.
2. The tab bar: the three tab styles, the `Files` tab, a document tab, the close button and its red hover.
3. The path row and the buttons at 400 px and at 340 px of sidebar width (one line, then two); the tooltips.
4. The tree: indent, row height, folder and file icons, the selected tint, a cut row, the dividers between rows.
5. A real notebook: headings (sizes, colours, the rules), a list with check boxes, a table, a callout of each kind,
   an image that is there and one that is not, a link (opens in the browser), a code span.
6. A script cell: the line-number gutter, the box, the bar of the selected cell, with 1 line and with 30; a line longer
   than the box (how it wraps or scrolls; I did not check Dart).
7. `Ctrl+=` and `Ctrl+-` on a document, the chip, a click on the chip.
8. A `.docx` made by Word, and a `.sh` with several lines.
9. The resize handle: drag, double click, and `Alt+Shift+Left/Right`, `Alt+=`.
10. `Alt+L` from a terminal, `Alt+H` back; `Ctrl+Tab` and `Ctrl+W` with the keyboard in the sidebar and in the terminal.
11. A right-click on a row and on the empty space: the menus.
12. Settings → Runbooks next to Dart's.
