# Command Pane: what to check on screen

The tests drive behaviour, not looks. To check by eye:

| Where | What to look at |
|---|---|
| Tab strip | The command pane button (only with two or more tabs), lit when open |
| Status bar | `Broadcast: Off` / `On (n)`, its colour and place before `UTF-8`, a narrow window |
| The pane | Floating bar over the bottom of the terminals: the terminals keep clear of it, also with four lines typed, split view and session fullscreen |
| Node picker | Opens above the pane: search, `All nodes (n)`, `None`, marks, online/offline |
| History | Menu from the clock button; `n lines` on a command of several lines |
| Destructive question | Amber icon, the lines, `Cancel` focused |
| Snippets | Picker (name, line count, description, two lines of script, edit button) and editor |
| Runbook | `Broadcast (a, b)` on the notebook's chip and a cell's label; the picker's first row |

Known differences in look from Dart: a clock icon for history, the history menu shows a count in text
rather than a badge, and the pane has no glow while sending.
