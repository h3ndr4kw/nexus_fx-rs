# Visual ledger: Windows toast notifications for file transfers

Built from `transfer_notifier.dart`, `main_screen.dart` and `settings_screen.dart` (commit `eec7d17`). Texts, rules and
the differences are in the spec (`docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`,
section 15).

## What the app now shows

- **Settings, File Transfers** (between Startup & Sessions and Export / Import Sessions, 24 px apart): one check box
  line, `Desktop notifications for file transfers`, 12 px, and under it, 11 px muted, `Only while NexusFX is in the
  background: when a copy/move longer than 10 s finishes, any transfer fails, or a name conflict needs your decision.`
  On by default.
- **A toast**, only when the window is not the active one (or is minimized):
  - `Transfer complete` / `Copied 3 item(s) to <place>`: a job that worked 10 s or more;
  - `Transfer failed` / `Copy failed: <error>`: any failure;
  - `Transfer needs your decision` / `File 'a.txt' already exists in <place>. Choose Replace, Keep both or Skip in the
    transfer bar.`: once for each name that waits;
  - `<n> transfers complete` or `<n> transfers finished, <k> failed`, with up to three `• ` lines and `+<m> more`:
    jobs ending within 2 s of each other.
- A click on the toast restores the window if it is minimized and gives it the focus.

## Known differences from Dart

- The toast is made with WinRT directly, not with `local_notifier`; the shortcut is `NexusFX-rs.lnk` with the id
  `NexusFX.Rs`, so it never takes the place of the Dart app's `NexusFX` one.
- "In the background" is `is_window_active() == false` (also true for a minimized window).
- The toast shows the app's icon from the shortcut (the exe's own icon), Dart's the plugin's.

**To compare (needs a real screen, I cannot see it):**
1. Start a copy of a few hundred MB to another disk, switch to another window: a `Transfer complete` toast after it
   ends; none if you stay in the app.
2. A copy to a place you cannot write to: `Transfer failed`, however short.
3. A copy with a name that exists: `Transfer needs your decision`, once.
4. Two quick failures: one toast, `2 transfers finished, 2 failed`.
5. A click on the toast, with the window minimized and behind another one: it comes forward.
6. Turn the setting off in Settings: no toast. On again: toasts again.
7. Focus Assist / Do Not Disturb on: Windows keeps the toasts in the Action Center, as for any app.
8. The shortcut `NexusFX-rs.lnk` exists in the Start-menu programs folder after the first toast, and not before.
9. Settings page: the tile and its note next to Dart's, at a narrow and a wide window.
10. A click on an old toast in the Action Center (after other toasts came): may do nothing; not testable by me.
