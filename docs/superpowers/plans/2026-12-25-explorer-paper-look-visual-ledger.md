# Visual ledger: the File Explorer as sheets on a desk

What was seen on 2026-12-25, on Windows 11 at 125 % scale, in a debug build of the app. Every run had
its own empty home folder with made-up files. The page before the change was pictured with the release
build of the same day, for comparison.

## 1. Looked at

| Theme | Tabs, font, density | What |
|---|---|---|
| Herdr | Attached, Monospace, Standard | two marked rows, the cursor on a third, the pointer on a fourth; the same page before the change |
| Herdr | Attached, Sans-Serif, Standard | marks, the filter, the Appearance preview, a pane that points at a server |
| Herdr | Attached, Monospace, Large | the rows behind the node picker |
| Light 2026 | Attached, Sans-Serif, Standard | marks, cursor, pointer, a drag over a folder and over the other pane |
| One Dark Pro | Attached, Sans-Serif, Standard | marks; a terminal in the right pane, which then has the accent edge |
| One Dark Pro | Pill, Sans-Serif, Standard | the strip above the page |
| Light | Attached, Monospace, Compact | one pane, the cursor on a marked row |
| Light | Classic, Sans-Serif, Standard | the right pane active, a mark left in the other one |

- **Found and mended:** the size and the time did not get brighter under the pointer. gpui gives a text the
  colour of a group's hover only in an element with an id.
- The contrasts are kept by tests in all 20 themes (`explorer/look.rs`): the texts of a marked row and of a
  row under the pointer 4.5:1, the line of the cursor and the tick 3:1.

**Not looked at:** a list of files on a real server (the test address refused the connection, so the header,
the error and the footer were seen, not the rows), the progress of an archive in the status bar, and the
other 16 themes with the eye.

## 2. Differences from Dart

| Part | Dart | Here |
|---|---|---|
| Panes | the colour of the page, a line between them | round sheets, 5 px apart |
| Active pane | its path and its cursor row | an accent edge too, also around a terminal with the keyboard |
| Row | a line below it | no line; a highlight under the pointer |
| Cursor | blue fill, bold blue name | accent outline, the name as in any row |
| Marked | `[*]`, green fill, texts and icon green | accent fill, a tick, the icon in its own colour |
| `..` | blue name | the name as of a folder |
| Buttons of the header | boxes | plain icons, lit under the pointer |
| Path | a box, blue or green | a soft field without an edge |
| Up and New Folder (2026-12-26) | in the menu and on a key only | buttons too, before and after the path, each an icon |
| Source button | blue, green for a server; `Local Drive (C)` | neutral, green for a server; `C` |
| Folder to the other pane | an arrow that points at it | the sync icon |
| Filter | green edge | accent edge |
| Column of the order | blue | the strong text colour, and the arrow |
| Footer and status bar | a line above each | no lines |
| Font | sizes, dates, columns and status always Courier New | the font of Appearance, everywhere on the page |

The active tab of the Attached style takes the colour behind the sheets, so that it still runs into the
page. That is another colour than before only in the themes whose surface is darker than their background.

## To compare by the owner

- Monospace against Sans-Serif under `Ctrl+Shift+S`: the choice that was saved has not been changed.
- Whether the outline of the cursor is easy enough to follow while `j` / `k` is held.
- A server's folder with real files in the right pane.
