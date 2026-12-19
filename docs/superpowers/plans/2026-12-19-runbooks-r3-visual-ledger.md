# Runbooks R3 (running): visual ledger

For the owner to check on screen and against a real node. The tests run against this computer's shell only, so
**waiting for the prompt of an SSH node has only been tested with a fake**.

| # | What to look at | How |
|---|---|---|
| 1 | Play button at the left of a script cell, not on the line numbers | open a notebook with code |
| 2 | Target and copy buttons at the top right, beside the delete bin | hover a script cell, also at 320 px |
| 3 | `-> name` chip and `Sent hh:mm:ss` label do not hide code | `t`, then send |
| 4 | `Run on:` chip on the toolbar | a notebook with a script cell |
| 5 | Target picker rows, current marker, arrows and `Enter` | `Shift+T` |
| 6 | Progress dialog, bar, countdown, `Esc` | Settings, Runbooks, Show send progress |
| 7 | Lines on an SSH node wait for the prompt (also `sudo`, a slow command, an F5) | send a few lines |
| 8 | Unplug the node during a run: the message names it | |
