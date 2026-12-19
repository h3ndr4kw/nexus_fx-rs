# Windows toast notifications for file transfers

Spec: section 15 of `docs/superpowers/specs/2026-12-16-nexus-fx-rs-file-explorer-lanjutan-design.md`
(approved 2026-12-19, all three decisions). Branch `parity-toast-notifications`.

**Global constraints.** Windows only. Texts, thresholds and rules are Dart's `transfer_notifier.dart`. No new
control Dart does not have. `cargo ... -j 2`, one cargo command at a time, no `cargo clean`, no `cargo fmt`, long
output to a log. **No test, smoke or run may create the Start-menu shortcut in a real folder or show a toast**: the
shortcut code takes its folder as an argument and is tested in a temp folder; the app's own shortcut is made only
on the first real toast. Tests use temp homes only. Commit messages in English with the Co-Authored-By line.

## Task 1: `nexus-core`, the rules

Files: `files/transfer/manager.rs`, new `files/transfer/notify.rs`, `files/transfer/mod.rs`, `shell/transfer_bar.rs`
(its test builds a snapshot).

- `TransferSnapshot.active_elapsed: Duration` (from `Job::active_elapsed`, which ends at `finished`).
- `notify.rs`: `MIN_DURATION` 10 s, `BATCH_WINDOW` 2 s, `Notice { title, body }`, and `Notifier` (state: the batch,
  the conflicts already told as `(job id, dest_path)`):
  - `finished(&mut self, job, enabled) -> bool`: a Failed job always counts, a Completed one when
    `active_elapsed >= MIN_DURATION`, Cancelled never; true when it opens a batch (the caller starts the timer).
  - `flush(&mut self, enabled, in_front) -> Option<Notice>`: empties the batch; none when empty, disabled or in
    front; else the title and body of spec 15.1 (one job: `Transfer failed` when it failed, else `Transfer
    complete`, body `result_summary()`; several: `<n> transfers complete` or `<n> transfers finished, <k> failed`,
    up to three `• ` lines, then `+<m> more`).
  - `conflicts(&mut self, jobs) -> Vec<(u64, Notice)>`: the conflicts that are pending and not told yet
    (`Transfer needs your decision`, `File|Folder '<name>' already exists in <dest>. Choose Replace, Keep both or
    Skip in the transfer bar.`); a conflict that is gone is forgotten so that a new one is told.
- Tests: every rule above with a built snapshot; no clock.

## Task 2: `nexus-app`, the driver

Files: new `shell/notify.rs`, `shell/mod.rs`, `shell/root.rs`.

- `trait Toaster { fn show(&self, title: &str, body: &str, on_click: Arc<dyn Fn() + Send + Sync>); }`.
- `TransferNotifier` (an entity made with the root, like `TransferBar`): subscribes to `subscribe_transfers`;
  `Finished(job)` -> `Notifier::finished`, and when true starts a `BATCH_WINDOW` timer (`cx.spawn_in`) that flushes;
  `Changed` -> `Notifier::conflicts(workspace.transfers())`, each shown at once when the setting is on and the
  window is not in front. The setting is read from the workspace's settings each time. "In front" is
  `window.is_window_active()`, replaceable in tests.
- A click: the `on_click` of the toast sends on a channel; a task on the window restores it if minimized and calls
  `window.activate_window()`.
- Tests with a fake `Toaster`: a long job in the background shows; in front it does not; disabled it does not; a
  short one does not; a failed short one does; two within 2 s are one; a conflict is told once, not again on the
  next `Changed`, and a later one is told; setting changed between finish and flush; a click activates the window.

## Task 3: the Windows `Toaster`

Files: `crates/nexus-app/Cargo.toml` (the `windows` crate, 0.62, features the window library already builds),
new `shell/toast_windows.rs`.

- `toast_xml(title, body)`: a `XmlDocument` built from a fixed skeleton with the texts added as text nodes (never
  parsed as markup).
- `shortcut_path(programs_dir)` and `ensure_shortcut(dir, exe, aumid)`: `NexusFX-rs.lnk` for the running program with
  the AppUserModelID `NexusFX.Rs`; made when absent; an existing one is left alone (and fixed if it points elsewhere).
- `WindowsToaster`: on the first `show`, makes the shortcut in `%APPDATA%\Microsoft\Windows\Start Menu\Programs`;
  `ToastNotificationManager::CreateToastNotifierWithId`, `Show`; `Activated` calls `on_click`. Errors are logged and
  never reach the user (Dart: `debugPrint`).
- Tests (Windows, temp folder only): the XML keeps `<`, `&`, quotes and newlines as text; the shortcut is made in a
  temp folder, has the id and the exe; it is not made twice; a second call with another exe fixes it.

## Task 4: Settings

Files: `settings/page.rs` (+ its tests).

- A section `File Transfers` between `Startup & Sessions` and `Keyboard Shortcuts & Assistance`: a check box tile
  `Desktop notifications for file transfers` with the note of spec 15.1, writing `transfer_notifications`; key
  `settings_transfer_notifications`, section `settings_section:File Transfers`. The test that lists the sections
  absent from the page drops `File Transfers`, and the order test gains it.

## Task 5: close

README (a row in the transfers part; the setting; the shortcut and where it is); visual ledger
`docs/superpowers/plans/2026-12-19-transfer-toast-notifications-visual-ledger.md`; spec "Settled while building";
`cargo clippy -j 2 --workspace --all-targets` clean; full `cargo test -j 2 --workspace`; an independent read-only
review of the branch; fixes; release build and `--smoke` with a temp home (no toast, no shortcut); report in
Indonesian with the options merge / keep. Never merge or push unasked.

## Review focus

- Anything that can make a toast or the shortcut appear in a test, in `--smoke`, or before the first real toast.
- The rules against Dart's file line by line (thresholds, `>=`, the conflict told once, cancelled never, the batch
  window, texts).
- Markup injection through a file name (title/body are text nodes), very long names, empty bodies.
- COM/WinRT: the thread the toast is made on, `CoInitialize` balance, a failure that panics instead of being logged.
- The click path: a channel that outlives the window, activation while minimized, a click after the window closed.
- The setting read at the right time (finish and flush), a timer that fires after the app dropped the notifier.
