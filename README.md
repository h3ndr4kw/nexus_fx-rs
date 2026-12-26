# NexusFX (Rust)

A Rust + [gpui](https://crates.io/crates/gpui-pre) port of the NexusFX desktop
app (SSH and local terminal workspace, session manager, notebook, SFTP file
explorer). The Flutter/Dart app at `../nexus_fx` is the reference for how it
looks and behaves.

The work happens in stages; see `docs/superpowers/specs/` and
`docs/superpowers/plans/`. Stage 1A built the UI-free `nexus-core`, and Stage 1B
delivers the `nexus-app` desktop shell (window chrome, sidebar, command palette,
Sessions & Properties dialogs, host-key prompt, Nexus tabs/split panes, and
the Ghostty-backed terminal view). That surface was then brought up to the Dart
app at commit `b9040a3`: sessions as one file each, the shared dialog look, the
Nexus status bar and the session-end overlay (spec and plan dated 2026-12-09).
The Settings page followed, from the Dart app at commit `eec7d17` (spec and plan
dated 2026-12-12); see "Settings" below. The File Explorer is built in four
parts; the first two, browsing and file operations in place, are in (specs and
plans dated 2026-12-13); see "File Explorer" below.

## Layout

| Crate | What it is |
|---|---|
| `crates/nexus-core` | Everything without a UI: settings and sessions in the Dart file formats, credential vault, known hosts, the ghostty-vt terminal engine, local shell (ConPTY) and SSH connections (jump host, fallback hosts), session logs, and the `Workspace` action surface. Never depends on gpui. |
| `crates/nexus-app` | The gpui desktop app. |
| `vendor/gpui-pre-windows` | gpui's Windows crate with a small patch for the zoom of the whole window; `vendor/README.md` lists the patch and what to do when gpui is upgraded. |

## Requirements

- Windows 10/11 x64. Linux builds and runs too, with limits: see "Linux" below.
- Rust 1.96 or newer with the `x86_64-pc-windows-msvc` toolchain.
- Network access on the first build: `ghostty-vt-sys` downloads the pinned
  prebuilt libghostty-vt release and checks its sha256.
- No Zig or extra linker install is needed: `.cargo/config.toml` links with
  `rust-lld` (shipped with Rust), which the prebuilt library requires.

### Linux

Tried on Debian 13 (X11). There is no prebuilt libghostty-vt for Linux, so it is
built from source with [Zig](https://ziglang.org/download/) 0.17.x, which must be
on `PATH` (or named by `ZIG`). The window needs these packages:

```sh
sudo apt install pkg-config libfontconfig-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libxcb1-dev
cargo build --release
```

The local shell is `$SHELL`. Not there on Linux: the zoom of the whole window,
desktop notifications, the sounds of the agents, the taskbar progress, and opening
files in other programs.

## Data

The app keeps its data in `%USERPROFILE%\.nexus_fx-rs`, in the Dart app's formats:

| What | Where |
|---|---|
| Sessions | `Sessions\`: one `.nxsh` file per session, one directory per folder (its description in `folder.nxfolder`). Passwords and passphrases are written as `enc:v1:` values, as the Dart app writes them. |
| Known hosts, snippets | `known_hosts.json`, `snippets.json` |
| Settings | `config\settings.yaml` |

Session logs go to `Documents\NexusFX\logs`, as in the Dart app.

On Linux the data folder is `~/.nexus_fx-rs`, and the sessions are not in it but
beside the logs and notebooks: `~/Documents/NexusFX/Sessions`. Sessions that an
earlier Linux build kept in `~/.nexus_fx-rs/Sessions` are copied there once, at
the first start without that folder; the earlier folder is left as it is.

**First run.** When `%USERPROFILE%\.nexus_fx-rs` does not exist yet, the app
copies the Dart app's data from `%USERPROFILE%\.nexus_fx`: known hosts,
snippets, settings and the sessions. The sessions come from the Dart app's
sessions folder (`Documents\NexusFX\Sessions`, or the `sessions_folder` of its
settings) when that holds `.nxsh` files, and from its `sessions.json` otherwise.
The Dart app's files are only read. `sessions_folder` is blank in the copied
settings, so from then on each app has its own sessions.

**Sessions still in `sessions.json`.** The sessions can still be in one
`sessions.json`: in a data folder made by an older build, or after a first run
that found the Dart app before it moved to files. The app then asks at startup
"Move sessions to files?". *Move* writes one `.nxsh` file per session into the
sessions folder and keeps the old file as `sessions.json.migrated`. *Not now*
changes nothing and the question comes again at the next start.

**Sharing the Dart app's sessions.** On the Settings page, under Logs, choose
the folder the Dart app uses as the *Sessions folder* (`Use Default` goes back
to the app's own). That writes `sessions_folder` in
`%USERPROFILE%\.nexus_fx-rs\config\settings.yaml`:

```yaml
sessions_folder: 'C:\Users\<you>\Documents\NexusFX\Sessions'
```

Both apps then read and write the same files. A file that changed outside the
app since it was read is not overwritten: the Sessions dialog says which
change was not saved, and it reads the folder again each time it opens.

**Importing again.** The copy from the Dart app happens once. To take the Dart
app's current data again, close the app and delete or rename
`%USERPROFILE%\.nexus_fx-rs`; the next start copies it afresh. Sessions that
were changed only in this app go with that folder.

## Settings

The Settings page (Settings in the sidebar) writes each change to
`config\settings.yaml` at once; open tabs take most changes as they are written (the local shell and
the logs folder are for tabs and sessions opened after). A write the
disk refuses is told in a toast and the control goes back to what the file
holds.

| Section | What it sets |
|---|---|
| Theme & Font | App theme, terminal theme, terminal font and its size (with a preview), zoom of the whole window (50 % to 200 %, with `Reset`), font weight (the bold weight is shown), line height, cell width, scroll speed, the interface font, the status bar's font size |
| Session Tabs | Tab style and tab width |
| Local Terminal | The shell of the local tab (`Browse…`, `Use Default`) |
| Logs | The logs folder and the sessions folder |
| Runbooks | The runbook folder (`Choose Folder…`, `Use Default`); `Show send progress` |
| Notebook Typography | Render Markdown, the fonts and sizes of headings, text and script cells, line height, content width, `Reset to defaults`, and a sample |
| Startup & Sessions | Whether the Sessions dialog opens at the start |
| Agents | Sounds from agents on or off (on by default) |
| File Transfers | Desktop notifications for file transfers on or off (on by default) |
| Keyboard Shortcuts & Assistance | `View Shortcuts (F1)`, which opens the list of shortcuts |
| Export / Import Sessions | All sessions to one JSON file, and from one (sessions the app already has are kept) |

Not there yet, though the Dart app's screen has them:

- **Command Pane:** `Ctrl+Shift+Space`, its button on the tab strip or `Broadcast` in the status bar. `Enter` sends
  the command to the picked tabs (all, unless chosen otherwise), `Shift+Enter` makes a line, `Up`/`Down` walk the
  history, `Ctrl+K` picks a saved snippet (kept in `snippets.json`). Lines that look destructive are asked about.
- **Running a cell on several nodes:** pick `Broadcast` as the target of a notebook or a cell (`Shift+T`, `t`); it
  runs on what the Command Pane sends to. Without a pick a cell runs on the active tab (Dart: on the Command Pane's).
- **Session fullscreen:** `Ctrl+Shift+Enter`, or `Fullscreen` in the menu of a terminal or of its tab, fills the
  screen with that session; the same keys, the bar at the top edge, `F11` or another page leave it.
- **Find in the terminal:** `Ctrl+F`, `Ctrl+Shift+F` or `Find...` in the menu searches the screen and the scrollback
  (match case, regular expression; no look-around or back-references); `Enter`/`F3` go to older output, with `Shift`
  to newer, `Esc` closes.
- **Layout (the owner's, not Dart's):** the title bar has Terminal and File Explorer buttons beside the app's name,
  and Settings right of the full screen button; the left sidebar lists only `Sessions` (a heading, with the groups under it), and the
  File Explorer page has none of them (it has one of its own, see "File Explorer"). Neither sidebar has a card: no fill and no border, they lie on the window, and only the
  page between them has a frame. The handle beside a sidebar shows a 2 px line while it is hovered or dragged and nothing
  otherwise (Dart: three grip dots, and a bar as wide as the handle). The space around the panels is 5 px everywhere, the title bar's page buttons included.
  Session tabs start as `Attached` (Dart: `Pill`), and there are three themes
  Dart lacks: `Zed One Dark` and `Zed One Light` (Zed's default themes) and `Herdr` (herdr-app's default dark theme, its
  terminal colours included). The exe carries the app icon (`crates/nexus-app/assets/app.ico`,
  the Dart app's own icon, 16 to 256 px; `app-icon.png` is its 512 px source) and its version, both put in by `crates/nexus-app/build.rs`. The title bar's sidebar button is not shown
  on the File Explorer page.
- **Session groups (the owner's, not Dart's):** groups of sessions from any folder, kept in `groups.nxgroups` in the
  sessions folder (so OneDrive carries them to other PCs). Under `Sessions` the sidebar lists each group with its open
  tabs and, dimmed, the members not open yet (a click selects one, a double-click opens it; the count is open/total; the
  right button on a session offers `Connect` or `Disconnect`, as it is), then `Other` for tabs in no group (it has the
  menu of a group: a name or other sessions make a new group of it, and `Delete` closes its tabs); the `+` in the
  `Sessions` heading makes one (its sessions open), the coloured square before its name folds a group (each group keeps its colour, one of six), a double-click opens a group's sessions, and
  a right-click renames, edits or deletes it. Picking a group (or `Other`) shows only its tabs in the strip and makes
  it the broadcast target; a click on `Terminal` in the title bar while it is shown gives back every tab and targets all. The row picked last is the one highlighted: a tab
  or a member takes the highlight from its group, which stays the filter and the target. The Command Pane's node picker
  can tick several groups, and Nexus Notebook cells synced with the Command Pane follow. `Add to group…` is in the menu
  of a tab and of a session in the Session Manager (for every selected session). Groups are off while the sessions are
  still in the old `sessions.json`.
- **Long lists (the owner's, not Dart's):** the magnifier beside that `+` opens a field that leaves the groups whose name
  matches, and of the others the sessions whose name or host does, folded groups included; `Esc` or the magnifier ends
  it. The list scrolls to the row that is lit when another one is. The sidebar's groups, the `Agents` panel and the
  command palette show a thin scroll bar while the pointer is over them and when they move.
- **Agents (the owner's, not Dart's):** a tab in which Claude Code, OpenCode or Antigravity (`agy`) runs shows the
  agent's icon and what Claude or OpenCode says it works on, else the agent's name. Before the close button a ring turns
  while the agent works, and a dot is there while it waits for an answer. A line above the terminal has the agent's
  name, the session's name and the same mark at its right end. The `Agents` panel at the bottom of the `Terminal`
  sidebar lists every agent under `Waiting`, `Working` and `Idle` with the time it has been so (`<1m`, `11m`, `2h`,
  `3d`), those in tabs the picked group hides too; a click goes to the tab. The clock in its heading lists them by group
  instead. One sound tells that an agent needs an
  answer, another that one finished (Settings, `Agents`; Windows only).
  Everything else (the Command
  Pane, the Nexus Notebook, the groups, `Duplicate Tab`, the logs) keeps the session's name, which the tab's tooltip
  shows. In a local tab the agent is found by its process, but not inside an `ssh` typed there. Over SSH only Claude Code
  (from the first time it is idle) and OpenCode are found, by the title they set; tmux passes that title on only with
  `set -g set-titles on` and `set -g set-titles-string '#T'`.
- **The tab beacon:** the feature itself is not built.
- **Reduce motion:** the only animation is the turning ring of a working agent; there is no setting for it.
- Moving between the controls with Tab.

The exported file holds the sessions as the session files do, passwords
included (as `enc:v1:` values).

### Keyboard Shortcuts

`F1` (with any modifier) or `Ctrl+/`, the palette entry `Show Keyboard Shortcuts`, or the button in Settings opens
a table of the shortcuts (Command, Keybinding, When, Source) with a search over all four columns. Dart's table is
fixed text of 105 rows, and most of them name keys this app does not have (editor and browser
bindings of another program); this one shows the 77 rows whose key does what the row says here, with Dart's
words. The dialog can
be dragged by its title bar, and `Esc` closes it. Rows are added as the features they belong to are built.

In every dialog with a form, and on the Settings page, `Tab` and `Shift+Tab` go to the next and previous control and
round at the ends, also out of a multi-line field; a control out of view is scrolled to. `Enter` or `Space` presses a
button, opens a dropdown or ticks a box. A list is one stop, with `↑`/`↓` inside it. Terminals still get their `Tab`, and
in the File Explorer it still changes panes.

## Runbooks

On the Nexus page, `Ctrl+Shift+B` slides the **Nexus Notebook** in from the right and gives it the keyboard; the
close button of its tab bar, or `Ctrl+Shift+B` again, hides it (it keeps its open documents). `Alt+L` shows it and
focuses it, `Alt+H` goes back to the terminal, `Alt+Shift+Left/Right` (or `H`/`L`) change its width by 40 px
(320 to 1200), `Alt+=` goes back to 440, and its left edge can be dragged (double click for 440).

- **Files tab:** the runbook folder (Settings, Runbooks; `Documents\NexusFX\nxnb` by default) as a tree of folders
  and `.nxnb .md .markdown .docx .sh .bash .txt .conf` files. Keys `j k h l`, the arrows, `Enter`, `Home`, `End`;
  `a` new file, `Shift+A` new folder, `r` or `F2` rename, `d` or `Del` delete (asks first), `Ctrl+X/C/V` cut, copy and
  paste; a right-click menu on a row and on the empty space; buttons for the same, to choose the folder, refresh and
  collapse. A cut item is dimmed.
- **A document** opens in a tab of its own: headings, Markdown text (lists, tables, quotes and callouts,
  images, links, code), and script cells as code boxes with line numbers. `j k` or the arrows select a block, `gg`
  and `G` jump, `Esc` clears; `Ctrl+=` and `Ctrl+-` zoom the document (60% to 200%, a chip shows when it is not
  100%). `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+W` change and close the sidebar's tabs while it has the keyboard.
- **Editing:** a click on a block's text (or `Enter` on the selected block) types in it; `Esc` leaves it. The bars that
  show at the top and bottom edge of a block, and the two buttons above the document, insert a script cell or a text
  block; the bin on the right of a block deletes it. With the keyboard: `a`/`b` a script cell above/below,
  `Shift+A`/`Shift+B` a text block (with `Ctrl+Alt` they also work while typing and start typing in the new block), `d`
  delete, `u` or `Ctrl+Z` bring it back, `y`, `p`, `Shift+P` copy and paste, `Ctrl+D` duplicate, `Alt+Up/Down` or
  `Shift+K`/`Shift+J` move. A task box is ticked with a click. An image is put in a text block with the button on the
  toolbar or `Ctrl+V` while typing; it is saved in an `images` folder beside the notebook.
- **Saving:** `Ctrl+S` or `:w`; `:w name` writes a new notebook beside this one (never over an existing file); `:q` or
  `Ctrl+W` closes the tab. A tab with changes shows `*`. A file that was changed by something else since it was opened
  is written over only when you save a second time. **Closing a tab, or the app, drops changes that were not saved**
  (as in Dart). `Ctrl+F` finds in the document (`Enter` / `Shift+Enter` step, `Esc` closes).
- **Running:** the play button of a script cell, or `Ctrl+Enter` / `Shift+Enter`, sends it to a terminal: every line
  in turn, each when the shell is back at a prompt (after 15 s the next one goes anyway; this computer's shell is not
  waited for). With text selected in the cell only the selected lines are sent. It runs on **the active tab** unless
  another connected session is chosen for the notebook (`Shift+T`, or `Run on:` on the toolbar) or for one cell (`t`);
  the choice is kept while the app runs, not in the file. With `Show send progress` (Settings, Runbooks) a dialog
  shows each line and `Esc` cancels; without it, the button of the cell being sent stops it. One script is sent at a
  time. A target that is not connected is not opened for you: open the session and send again.

## File Explorer

The File Explorer page (its title bar button, Alt+3, Ctrl+Shift+E)
browses folders in one or two panes, in tabs. A pane shows this computer or an
SSH node: a saved SSH session or a host typed in the node picker. It browses,
it deletes, renames and makes files and folders, and it copies and moves them
between panes, this computer and nodes.

It does not look like Dart's. The panes are two round sheets, a little lighter
than what is behind them, in the colours of the chosen theme. Of two panes, the
one with the keyboard has an accent edge. The row of the cursor has an accent
outline, a marked row an accent fill and a tick, and one row can have both.
Icons keep their colours, and green in a pane's header means that its files are
on a server.

`Open in File Explorer` in the menu of an SSH session in the Sessions dialog
opens a tab on that node and closes the dialog (Dart leaves it open).

Several sessions open at once from the Sessions dialog, also while typing in
its search box (not in Dart): `Shift+↑/↓` picks a range, `Ctrl+↑/↓` moves
without losing the picks, `Ctrl+Space` picks or drops the session under the
cursor, `Enter` opens the picks and `Ctrl+Enter` every session found. More
than ten ask first. Quick connect (`Ctrl+Space`) and the `+` of a pane take
the same keys, and `Ctrl+click` picks a row there; typing drops the picks.
They show the groups a session is in after its host, and find it by their names.
Dart's `Ctrl+Enter` in quick connect opens a web UI, which is not ported.

| What | How |
|---|---|
| Tabs | `Ctrl+T` (or `+`) asks for a node and opens it on the right, this computer on the left. `Ctrl+W`, `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Close All`, and a menu on the tab. |
| Panes | `Tab` or `Ctrl+H` / `Ctrl+L` picks the pane; `Ctrl+D` shows one or two; the handle between them is dragged (two clicks: half each). One pane is always the active one (in Dart the left one, also while the keys worked on the right one), so the keys that pick a pane change which one is shown. |
| Sidebar | Not in Dart. Beside one pane that shows this computer: `Home`; `Favorites`, with Desktop, Downloads, Documents, Pictures, Music, Videos and the folders you pinned; and `This PC`, with OneDrive and each drive: what is free on it, and a bar of what is taken, which turns red at 90%. A click opens the place in the pane, and the place that is open is lit. The numbers are read again every 10 seconds and by `Refresh`; a drive that does not answer has none. The right edge is dragged (two clicks: the first width). Pinned folders and the width are kept in `settings.yaml` (`file_explorer_pins`, `file_explorer_places_width`). On Linux there is no `This PC`. |
| Columns | Name, Modified, Type, Size (in Dart Name, Size, Modified). The type is the name Windows has for the extension, also for files on a node; elsewhere it is the extension. The size of a folder is what it holds, where Dart writes `[DIR]`: it is counted in the background (`…` until then), only for the folders in sight, or all of them when sorted by size. `Refresh`, an operation in the folder, and opening it again after a minute count it again. Folders on a node or a network drive are not counted (`–`). A narrow pane has no Type column. |
| Node of a pane | `F2`, `Ctrl+Space` or the source button in the pane's header, which reads `C` for a folder on that drive (`Local Drive (C)` in Dart). Under this computer each of its drives has a row (not in Dart); it opens at the root. Other credentials can be given for one choice; they are not saved. |
| Moving | `Up`/`k`, `Down`/`j`, `PageUp`, `PageDown`, `Home`, `End`; `Enter`/`Right`/`l` enters a folder; `Backspace`/`Left`/`h` goes up; a crumb of the path or the typed path (the pencil) goes anywhere. The wheel moves the cursor. |
| Marking | `Space`, `Shift` with the moving keys, `Ctrl+A`, `Ctrl+click`, `Shift+click`, the cell at the left of a row. `Esc` lets go. |
| Filter | `/` filters the list as it is typed; `Esc` closes it. |
| Order | A click on the head of a column; a second click turns it round. Kept in `settings.yaml`, for every pane. |
| Look | `Ctrl+Shift+S` (or the button in the status bar): density, font (of the whole page, sizes and dates too; in Dart only of names and paths), icons, status bar. `Ctrl +` / `Ctrl -` steps the density. |
| Delete | `d` or `Delete`: the marked rows, or the row of the cursor. It asks first (`Cancel` has the focus; `y` / `n`) and cannot be undone: nothing goes to the Recycle Bin. |
| Rename, new | `r` renames one item; `n` makes a file, `Shift+N` a folder. A name that is taken is refused. |
| Copy, move | `c` / `m`: the marked rows, or the row of the cursor, to the folder of the other pane (with one pane, the one that is hidden). It asks first (`y` / `n`). The job goes on in the background. |
| Drag | A row (or the marked rows) is dragged to a folder of its pane (asks, moves) or to the other pane (asks Copy, Move or Cancel; `c`, `m`, `Esc`). A folder lights up where it can be dropped. |
| Clipboard | `Ctrl+C` puts the rows on the Windows clipboard as files (a node's rows are downloaded first); `Ctrl+V` pastes files, or an image as `image_YYYYMMDD_HHMMSS.png`, into the folder of the pane. They go to and come from Windows Explorer. `Ctrl+X` cuts (not in Dart): `Ctrl+V` then moves the rows, once, without asking again; until then nothing happens to them. This works to and from Windows Explorer too, so files cut there are moved here. Rows cut on a node are moved straight from the node, and only by the window they were cut in. |
| Open | `Enter`, `o` or `v` on a file. Documents, pictures, media, archives, `exe` and `html` open with the Windows default application; `.log` and `.txt` ask which editor (Notepad++, Neovim, VS Code, Zed or the built-in viewer); `.pcap` goes to Wireshark; anything else opens in the built-in viewer. A file of a node is copied to a temporary folder first (copies older than 24 h are removed). A program or script from a node (`exe`, `msi`) asks before it runs. |
| Viewer | The built-in viewer edits UTF-8 text up to 10 MiB. `Save` or `Ctrl+S` writes the file whole; it asks when the file changed since it was opened, and when closing with text not saved. A file that is not UTF-8 text is refused, never shown as text that could be saved over it. |
| Merge | `Ctrl+J`: two or more marked files, one after the other (a line break between them), as a new file. A name that is taken is refused. On a node it runs on the node. |
| Compare | `=` on two marked files compares them side by side (the one above on the left); on one file it picks that file, and `=` on another file compares it with the pick (the pick stays across folders, panes and nodes). Files over 20 MiB are refused; a file with a NUL in its first 8 KB is binary and gets a notice instead. In the view: `F7` / `Shift+F7` (or `Alt+Down` / `Alt+Up`) step through the changes, `Swap Sides`, `Ignore whitespace` (on), the strip at the right jumps. Nothing is written. |
| Compress, extract | `z` makes an archive of the marked rows (or the row of the cursor) in the folder of the pane: `tar.gz` or `zip`, as chosen under `Ctrl+Shift+S`, COMPRESS FORMAT. `x` unpacks one archive (`.tar.gz`, `.tgz`, `.tar.bz2`, `.tbz2`, `.tbz`, `.tar.xz`, `.txz`, `.tar`, `.zip`) into a new folder. Both ask for the name first and refuse one that is taken. On this computer the work is done by the app (`tar.bz2` and `tar.xz` are unpacked with `tar.exe` of Windows 10 1803 and later); on a node `tar`, `zip` and `unzip` run there. The status bar shows the progress, and the page stays usable; one job runs at a time. The archive is written under a part name and put in place when whole, so a run that fails or is cut off leaves no archive and no half-made folder. A name inside an archive that would land outside the new folder is refused on this computer. Closing the window asks first while a job runs. |
| Up, new folder | The arrow before the path opens the folder above (`Backspace`); it is grey at a root. The folder with a plus after the path asks for a name and makes a new folder in that pane (`Shift+N`). The buttons are not in Dart. |
| Other pane | The sync button in a pane's header (an arrow in Dart) opens this folder in the other pane and shows two panes. Two nodes (or two local panes) keep their own source, so the same path can be compared on both; a local path means nothing on a node, so then the other pane takes this pane's source too. |
| Terminal | The `terminal` button in a pane's header covers this pane with a terminal in the folder of the pane beside it (which stays on screen and is the active one). This computer's shell starts in the folder; a node gets a shell on the same node and `cd -- '<folder>'` after every login (a restart too). A strip of tabs sits above it: `+` makes another terminal in the folder of the file pane, the right button on a tab offers `Duplicate` and `Close`, `x` closes it, `Files` brings the file pane back and the terminals run on. The same folder brings its terminal forward instead of making another. While the terminal has the keyboard, every key is the terminal's, except `Ctrl+T` / `Ctrl+Tab` (`Shift` backwards) to step through its tabs and `Ctrl+W` to close one; a click on a file pane gives the keyboard back to the files. Copy and move are refused while the other pane is a terminal, `Tab` does not switch panes, and `Ctrl+D` takes the terminal away. A shell that ends by itself takes its tab with it; a lost connection keeps the tab with its end screen. These terminals belong to the File Explorer tab: they are not tabs of the Nexus page, and closing the tab or the window closes them. |
| Windows | `Alt+Enter`: the property sheet Windows has for the marked rows, or the row of the cursor (one sheet for all of them). `Show in Windows File Explorer`, in the menu of a row, opens the folder there with the same rows picked. Both are for this computer's files only and are not in Dart. `Free up space`, on files and folders of OneDrive (or of another cloud that uses the Cloud Files of Windows): they stay in the cloud, and OneDrive takes them off this computer a little later, as with the same item in Windows Explorer. It does not ask first, since a file is downloaded again when it is opened. The item is grey when all the marked files are in the cloud only. |
| Menus | The right button on a row or below the rows. The menu of a row begins with `Cut`, `Copy`, `Rename` and `Delete` as buttons (the tooltip has the key and the number of rows; `Up` from `Open` reaches them, `Left` and `Right` step through them). The rest is the same as the keys do, `Compress...`, `Extract Here` (on an archive), `Compare Selected`, `Compare with '<pick>'`, `Select for Compare`, `Open / View`, `Open With Code` and `Open With Zed` (when installed), `Paste from Clipboard`, `Copy to Other Pane`, `Move to Other Pane`, `Copy Path` and, on a folder of this computer, `Pin to Sidebar` or `Unpin from Sidebar`. |
| Help | `?` (and the Help button). `F1` is the app's list of shortcuts, here as everywhere. |
| Leaving | `q`: lets go of the marks first, then closes the tab, and with one tab goes to the Nexus page. |

A remote folder is read over SFTP. Where a node has none, or SFTP refuses a
folder, it is read with `ls -la` over the same connection. A node whose login
shell is tmsh (an F5) is read with `ls -la` through `run util bash`; the user
then needs bash access, and is told so when it is missing. Two panes on one
node share one connection. A folder that takes longer than 30 s is an error
with `Retry`.

On a node these are done over SFTP, or with `mkdir`, `mv` and `rm` where SFTP
cannot (through `run util bash` on an F5), as the user of the connection. A
command that fails, or does not say how it ended, is reported as failed. A link
to a folder is removed or renamed itself; what it leads to stays. A pane takes
one operation at a time, and every pane showing a changed folder is read again.

### Transfers

Copies and moves (between this computer and a node, in either direction, and
from one node to another) are jobs in one queue for the whole app, shown in the
strip at the bottom of every page. Up to three run at once; jobs that use the
same node run one after another. Each can be paused (after the file in hand),
cancelled, and retried for what it left; `Pause all`, `Resume all`, `Cancel
all` and `Clear finished` act on all. A name that is taken asks `Replace`,
`Keep both` (`name (1).ext`) or `Skip`, for one item or, with `Apply to all`,
for the rest of the job. A job that ended well leaves the list after 5 s.

A file is written under `<name>.nexus-part` and takes its name only when its
size is the source's, so a name never holds half a file; a failed or cancelled
copy removes what it wrote. A move removes the source only after the copy is
whole, and keeps it when something inside was passed over. Links to folders are
not followed, and names Windows cannot hold (`a:b`, a trailing dot or space,
`CON`) are passed over, with a count in the result. On an F5 the bytes go
through `run util bash` (as a stream when tmsh hands on what it is sent, else in
pieces of 48 KB, up to 50 MB a file); on other nodes through SFTP, or
`cat` over the shell. The taskbar button shows the mean progress, and closing
the window asks first while a transfer is under way.

**Notifications.** While the window is in the background (not the active one, or
minimized) a Windows toast tells of a transfer that ended after 10 s of work, of
any that failed, however short, and, once, of a name that waits for your word.
Jobs ending within 2 s of each other are one toast; a job you cancelled never
makes one. A click on the toast brings the window forward. Settings, File
Transfers, turns them off. The first toast makes the Start-menu shortcut
`NexusFX-rs.lnk` (in `%APPDATA%\Microsoft\Windows\Start Menu\Programs`), which
Windows needs to show the toasts of a program that is not installed; the app
never removes it.

## Commands

Run the headless example (opens the local shell through `nexus-core` only,
runs a command and prints the screen):

```powershell
cargo run -p nexus-core --example headless_local
```

Build and run the app:

```powershell
cargo build --release -p nexus-app
target\release\nexus-app.exe            # the desktop app
target\release\nexus-app.exe --smoke    # opens the LOCAL tab, types a command, prints "smoke ok", exits 0
```

Tests:

```powershell
cargo test --workspace
```

## Packaging

```powershell
.\scripts\package.ps1                # build, check, smoke test, zip and installer
.\scripts\package.ps1 -SkipBuild     # package the existing target\release\nexus-app.exe
.\scripts\package.ps1 -NoInstaller   # folder and zip only
```

Under `dist\` it makes `NexusFX-rs-<version>-win-x64\` (the app folder),
its `.zip` (portable: unzip and run `nexus-fx-rs.exe`) and
`NexusFX-rs-<version>-setup.exe`. The version is the workspace `Cargo.toml`'s.
The script checks the release exe is a window app (no console window), runs
`--smoke` against a throwaway home folder, and copies in the Visual C++ runtime
DLLs the exe imports. The installer needs Inno Setup 6
(`winget install JRSoftware.InnoSetup`), the runtime DLLs Visual Studio's C++
tools.

The installer (`installer\nexusfx-rs.iss`) has its own AppId, so NexusFX-rs
installs beside the Dart NexusFX and upgrades only itself. It installs for all
users, or for the current user without admin rights; adds a Start menu entry
and, if ticked, a desktop one. Uninstalling leaves `%USERPROFILE%\.nexus_fx-rs`
(settings, sessions, logs) alone. The exe is not code-signed, so Windows
SmartScreen warns on first run ("More info", then "Run anyway").

On Debian (13 or newer: a package runs on the release it was built on and
later):

```sh
scripts/package-deb.sh                # build, smoke test, dist/nexusfx-rs_<version>_amd64.deb
scripts/package-deb.sh --skip-build   # package the existing target/release/nexus-app
sudo apt install ./dist/nexusfx-rs_*_amd64.deb
sudo apt remove nexusfx-rs
```

It installs `nexus-fx-rs` with a menu entry and the libraries it needs. The
smoke test needs a display, or `xvfb`; `--no-smoke` leaves it out. Removing the
package leaves `~/.nexus_fx-rs` and `~/Documents/NexusFX` alone.
