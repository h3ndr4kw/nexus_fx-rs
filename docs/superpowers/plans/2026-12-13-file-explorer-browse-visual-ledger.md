# Visual ledger: the File Explorer, part 1 (browse)

Each task that changes what the app shows adds a section here: what was built from which Dart
lines, every known difference and its reason, and what the owner should compare side by side
with the Dart app (commit `eec7d17`). The sizes, texts and keys are in section 5 of the spec
(`docs/superpowers/specs/2026-12-13-nexus-fx-rs-file-explorer-jelajah-design.md`).

## Task 7: the tab strip as a shared widget

**Built from** the Nexus tab strip that was already in `nexus/view.rs`, moved to
`widgets/tab_strip.rs` (`tab_slot`, `tab_frame`, `close_all_button`).

- The Nexus page draws its tabs through the shared widget. Nothing about the Nexus strip is
  meant to look different: same widths, borders, hover and close button.

**To compare:** the Nexus tab strip in each tab style (Settings, Tab Style) against how it
looked before this branch.

## Tasks 8 to 11: the page, its panes, the node picker and the dialogs

**Built from** `file_explorer_view.dart`, `main_screen.dart` (the explorer's tabs),
`file_explorer_node_picker_dialog.dart`, `file_explorer_settings_dialog.dart` and the help
dialog in `file_explorer_view.dart`.

- **The page** is no longer one line of text. It has a tab strip 38 px high with a `+` button
  (34 px wide) and, from two tabs on, `Close All`; below it one or two panes; at the bottom a
  status bar.
- **A tab** starts with this computer in both panes, on the home folder. A tab opened with a
  node has this computer at the left and the node at the right, and is named after the node.
- **A pane** has a header (the path as crumbs, a pencil for a typed path, the source button,
  refresh), the filter field when `/` opened it, the column heads (Name, Size, Modified; the
  sorted one carries an arrow), the rows, and a footer with the counts.
- **A row** has a mark cell, an icon by kind and extension, the name, the size and the time.
  Its height follows the density: 22, 28 or 34 px.
- **The handle** between the panes is 5 px wide; dragging it moves the split, two presses make
  the panes equal again.
- **Loading** shows the text of what is being done; **an error** shows its text with `Retry`,
  and for a remote node `Edit Credentials`.
- **The node picker** lists this computer and the saved SSH sessions, filtered as typed, with a
  key button on a session for other credentials and `Custom SSH` in its footer.
- **The credentials dialog** starts with the user and the password in use (the password
  hidden, with the eye button to show it), as Dart does. What is typed there is used for the
  pane and is not saved to the session.
- **Every pick of a node is told** in the status bar: `Connecting to {label}...`, then
  `Connected to {label}`; this computer too (`Local`).
- **The appearance dialog** (`Explorer Appearance & Font Settings`; Dart writes its titles in capitals and shows them in title case) has the density, font,
  icons and status bar tiles, with a preview. `Ctrl +` and `Ctrl -` step the density while it
  is open, as its footer says.
- **The help dialog** lists the shortcuts in two columns.

**Differs because**

- **What does not work yet is not shown:** the F-key bar, the buttons and menu items for
  copy, move, delete, rename, new file and folder, edit, compare, archive, the terminal beside
  a pane and "open in the other pane". The row menu has Mark/Unmark and Refresh only; the help
  dialog lists only the keys that work. `Enter` on a file does nothing.
- **The list draws only the rows in sight** and the wheel moves the cursor, as in Dart; there
  is no scroll bar.
- **No animations:** the accent bar on the handle, the hover of rows and tabs, and the dialogs
  appear at once.
- **A folder on this computer that does not exist is an error** with the path asked for. Dart
  shows the home folder under the old path.
- **A share (`\\server\share`) is one crumb,** and each crumb after it leads to a full path.
  Dart drops the `\\`, and its crumbs lead to folders beside the app.
- **On the `ls` road (every F5), a folder that is a link is opened:** the command ends the
  folder with `/`. Dart lists the one line of the link.
- **Under an error the pane has no rows:** the keys and the counts do not go on working on
  the folder before.
- **A crumb and a typed path start the folder afresh:** cursor on the first row, nothing
  marked. Dart keeps the old cursor for a crumb.
- **A late answer is dropped:** two quick moves cannot show the first folder under the second
  path.
- **A folder that takes more than 30 s is an error.** Dart waits without end.
- **Two panes on one node share one connection** and one host-key question.
- **The form fields of the dialogs use their placeholder as the label** (the app's field
  widget has no floating label).
- **The ACTIVE badge of the node picker** is drawn in the accent colour, a choice made from
  reading the Dart code, not from the screen.
- **Folders are listed when the page is first shown,** not when the app starts.

**Not tried on screen by the agent before the screenshots of Task 12:** see the last section.

## For the owner: where to start

1. **Nexus tabs:** open two or three tabs and compare the strip with the one before this
   branch, in the tab style in use.
2. **File Explorer, this computer:** the row heights in the three densities, the icons and
   their colours, the column widths, the path crumbs with a long path, the footer text.
3. **Two panes:** drag the handle, press it twice, `Ctrl+D`, and compare the accent of the
   active pane with Dart.
4. **A saved SSH session** in the right pane: the connecting text, the host-key dialog on a
   new host, the listing, and `Edit Credentials` after a wrong password.
5. **A real F5:** pick a session whose login shell is tmsh. The folder should be listed
   through `run util bash`; a user without bash access should see "Bash access denied on this
   node…". The tests used a made-up server that answers like tmsh, never a real F5.
6. **The node picker and the appearance dialog** against Dart: sizes, spacing, the badge.
