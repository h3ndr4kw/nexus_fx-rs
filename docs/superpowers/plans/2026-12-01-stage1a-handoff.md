# Stage 1A handoff: what Plan 1B must know

Stage 1A (`docs/superpowers/plans/2026-11-28-stage1a-nexus-core.md`) is complete on branch
`parity-stage1` (commits `e51af50`..`2d0def1`): all 16 tasks, per-task reviews, one
whole-branch review (Opus, verdict "with fixes") and one fix wave (`2d0def1`), whose
re-review left one parked finding (first item below). This file keeps the execution
ledger's decisions and open items, which otherwise lived only in git-ignored scratch.

## Must do in Plan 1B (before or while building the UI on the core)

1. **First-run import retry after a later write.** After `FirstRunImport::Failed`, any write
   (settings update, known-hosts "trust always") creates `%USERPROFILE%\.nexus_fx-rs` through
   `fsio::write_atomic`, so the next run sees `AlreadyInitialised` and never retries. Show
   `Workspace::first_run_import()` = `Failed` to the user with a Retry action, and give the core
   a retry path (e.g. an import-complete marker written last, retry when it is missing).
2. **Restart rule.** `restart_session` is allowed on a live session; Dart only restarts a
   stopped tab. Allow it only after `Stopped`/`Failed`, and write Dart's
   `\x1b[33m[SYS] Restarting session to <host>...\x1b[0m` line.
3. **Host-key prompt tied to a tab.** `HostKeyPrompt` has no session id and no cancellation, so
   the dialog of a closed tab cannot be dismissed (and a late "Trust always" still saves the key).
   Add a request id and a cancel signal before building the dialog.
4. **Multi-consumer output tap.** `TerminalHandle::on_output` has one slot, used by the session
   log. Runbook "wait for prompt" (Stage 3) and broadcast need an output stream.
5. **App exit.** Add `Workspace::close_all_and_flush`.
6. **`[CMD]` logging.** Broadcast and runbook commands must reach `SessionLogger::write_command`.
7. **Collapsed panes.** Keep the last size when a pane holds less than one cell instead of
   sending 1x1 to the remote and reflowing the scrollback into one column.
8. **No `FrameReady` after `Closed`.** Clear the wake callback on detach (or ignore events for
   closed ids in the UI).
9. **Dart parity of local output.** The "Session stopped" block is logged (Dart writes it with
   `writeLocal`, not logged), and cyan/green progress lines are shown (Dart's `_log` drops them).
10. **Blocking work off runtime threads.** Encrypted-key KDF in `ssh.rs` `load_key`, the fsync in
    `KnownHosts::trust` inside russh's task, sync `fs::write` in `save_output`, the settings fsync
    under its mutex: use `spawn_blocking`.
11. **Terminal painting.** Selection and copy (Ctrl+C copies when there is a selection), context
    menu, box-drawing characters as geometry (Dart `box_drawing.dart`), per-cell glyph widths
    instead of the wide-character range check, FollowAppTheme colours from the app palette pushed
    with `TerminalHandle::set_colors`, and the real terminal font face checked against the
    running Dart app (spec section 9).
12. **Smaller core items worth doing with the UI:** exit status after EOF (`ssh.rs` reader stops
    at `Eof`), a key press republishing a full frame even when nothing changed, a banner/KEX
    timeout paused while a host-key prompt is open (a port that never sends a banner leaves a tab
    on "Connecting" forever), a stale `.nexus_fx-rs.importing-<pid>` folder from a killed run.

## Rulings (verbatim from the ledger)
- Task 3: Ruling: implementer concern "double-quoted strings escaped, Dart writes raw" — keep escaping; it yields valid YAML that Dart's parser reads identically for normal values, while raw Dart output would be invalid YAML for values containing quotes — cost if wrong: a value with \ or " renders differently from Dart (still parses the same).
- Task 5: Ruling: keep serde_json preserve_order — it is the simplest way to emit Dart toJson key order; feature unification makes every serde_json Map an IndexMap across the workspace, which changes no behaviour we rely on — cost if wrong: slightly slower JSON maps elsewhere; reversible by switching render to an ordered Serialize struct.
- Task 6: Ruling: import with merge keeps existing ids (local copy wins) and appends new ones, as Dart does; plan test renamed — the plan's Global Constraints say the Dart source wins — cost if wrong: re-importing an edited export does not update existing sessions.
- Task 6: Ruling: a parsed file with zero sessions gets LOCAL seeded and saved, as Dart does — the file parsed fine, so the write only adds an entry and keeps folders — cost if wrong: one load-time write the spec's "never write while loading" did not foresee.
- Task 7: Ruling (in dispatch): while known_hosts load_error is set nothing is written; persistent trust degrades to session-only and returns Ok — a corrupt file must never be overwritten, yet a user who trusts a key should still connect — cost if wrong: the trust is lost at restart and the user is asked again.
- Task 8: Ruling: selection_alpha test compares with 0x47/255 (Dart Color(0x4760A5FA)) instead of 0.28±0.001 — the plan's tolerance was tighter than the real value's distance from 0.28 — cost if wrong: none, the colour is copied from Dart.
- Task 8: Ruling: wide-character test rewritten to assert row cell total 80, first run "a日b" spanning 4 cells, and the next run starting at column 4 — runs include blank cells (needed to paint backgrounds), so same-style blanks merge into the text run and the plan's filter summed 80 — cost if wrong: none for behaviour.
- Task 8: Ruling: split-write test compares the fg of the run starting with "ok" rather than the last run — the last run is trailing blanks with default colours, which would pass even if the escape split were mishandled — cost if wrong: none.
- Task 8: Ruling: clear() erases scrollback and screen by feeding ED3+ED2+CUP to the local emulator only (nothing reaches the program); TextScope::Screen is built from the frame, ScreenAndScrollback from ghostty's plain formatter with trim — cost if wrong: Clear Buffer leaves the cursor at home until the shell redraws its prompt.
- Task 9: Ruling: TerminalEngine gains mouse_reporting() and alt_screen() — the wheel rule must know both for hidden terminals too, and building a frame per wheel tick would cost a full grid walk — cost if wrong: two extra trait methods for a future engine to implement.
- Task 9: Ruling: test helper settle() also awaits a text() round trip after pending_bytes()==0 — pending only counts output, so the plan's helper could return before a queued resize/scroll was applied — cost if wrong: none.
- Task 9: Ruling: control messages drained in the same batch are applied before output queued earlier in that batch — this is the plan's priority rule; a key typed right after output that switches cursor-key mode could be encoded with the old mode — cost if wrong: rare wrong arrow encoding immediately after a mode switch.
- Task 9: Ruling: text()/selection_text() are answered once the output queued ahead of them is written (not when the queue is empty), plus a flood test — otherwise a sustained flood starves them — the new test was not run against the earlier draft.
- Task 9: Ruling: showing a hidden terminal always republishes a frame (visibility change marks it dirty) — cost if wrong: one redundant frame per tab switch.
- Task 10: Ruling: the Local Shell setting is one executable path (spaces allowed) with arguments chosen by name (-NoLogo for powershell/pwsh only), not a command line — Dart LocalPty.shellsToTry/shellArguments do this and the plan's "%TOOLS%\pwsh.exe -NoLogo" test contradicted it — cost if wrong: a user cannot pass custom shell arguments (same as Dart).
- Task 10: Ruling: ConnectionHandle::resize ignores zero sizes instead of clamping to 1x1 — Dart resize() returns early for width/height <= 0 — cost if wrong: none.
- Task 10: Ruling: Connected.used_fallback is true when the first candidate failed and a later shell started — the field otherwise only means something for SSH fallback hosts — cost if wrong: the UI may label a local tab as "fallback".
- Task 10: Ruling: TextScope::ScreenAndScrollback now unwraps soft-wrapped rows (formatter with_unwrap) — whole lines are what search, save-output and the headless API want; found when a 100-column wrap split a message in the fallback test — cost if wrong: saved output loses the visual wrap points.
- Task 11: Ruling (in fix dispatch): implement OpenSSL legacy PEM decryption for AES-128/256-CBC (RSA and EC) ourselves, matching dartssh2; DES-EDE3 stays unsupported (Dart does not support it either) with a clear message — cost if wrong: users with DES-encrypted keys must convert them, as in Dart.
- Task 12: Ruling (in dispatch): a host-key rejection by the user does not trigger the fallback host; jump credentials default to root/empty like Dart, not the target's — cost if wrong: a refused key on the primary leaves the session failed instead of trying the fallback.
- Task 12: Ruling (in fix dispatch): no handshake deadline is added (a host-key prompt waiting on the user must not time out); racing Close against the connect phase is what ends a hung attempt — cost if wrong: an unattended headless caller that never closes can hang on a bannerless endpoint.
- Task 13: Ruling: keep jump-outer/target-inner fallback order (Jp→Tp, Jp→Tf, Jf→Tp, Jf→Tf) instead of Dart's target-outer order — it reuses one jump connection for both targets and reaches the same working pair; only the order of attempts and their status lines differ — cost if wrong: with both hops degraded, a different (still valid) pair may be chosen first and the progress lines read in a different order than in Dart.
- Task 14: Ruling: the overflow test writes after the flush to see the marker — Dart puts the "[LOG] N characters dropped" marker in front of the next write that fits, so the plan's "file ends with the marker" could not hold — cost if wrong: none (behaviour matches Dart).
- Task 14: Ruling: an open failure (folder or file cannot be created) calls on_failure once with path None and leaves the logger inactive, instead of returning an error — matches Dart's "path null when the file could not even be opened" and keeps open() infallible for the Workspace — cost if wrong: the caller learns of the failure through the callback only.
- Task 13: Ruling: a target authentication refusal does not move on to the next jump host (still tries the target fallback through the same jump) — narrows the jump-outer order ruling so credentials are submitted no more often than in Dart — cost if wrong: none for working routes.
- Task 15: Ruling (in dispatch): WorkspaceConfig gains runtime: Option<Handle> (None = own runtime for the UI, Some = tests' runtime) — creating/dropping a runtime inside #[tokio::test] panics — cost if wrong: one extra field for callers.
- Task 15: Ruling (in dispatch): TerminalHandle gains on_output(tap) so the Workspace can log raw output with a UTF-8 carry — connections feed the terminal directly, so there was no tap point — cost if wrong: a per-chunk callback on the terminal thread.
- Task 16: Ruling: terminal_element gains font: Font and font_size: Pixels parameters — the painter must shape text and the plan's TerminalMetrics has no font; the brief allows gpui-facing parameters to grow — cost if wrong: Plan 1B passes two more arguments.
- Task 16: Ruling: a terminal font family that is not installed falls back to Cascadia Mono, then Consolas ("monospace" maps to Consolas) — "JetBrains Mono" (the Dart default) is not installed on this machine (only JetBrainsMono NF variants), and gpui's own fallback may be proportional — cost if wrong: the face differs from what the Dart app shows; spec section 9 leaves the real face to be checked against the running Dart app.
- Task 16: Ruling: runs mixing narrow and wide characters are painted per character using an East-Asian-wide range check — frames carry cell counts per run, not per character — cost if wrong: rare emoji/symbol widths may misplace a glyph by one cell until Plan 1B adds per-cell widths.
- Final: Ruling: Minor 4 (Debug derived on types holding passwords: SshAuth/SshEndpoint/SshSpec/SessionProfile/ResolvedRoute/Settings) re-graded Important — a single {:?} in a 1B log line would leak credentials — enters the fix wave.
- Final: Ruling: deferred minor Task 3 (dq writes control characters raw → invalid YAML → read-only settings, all settings appear reset) re-graded Important — silent loss of all settings — enters the fix wave.
- Final: Ruling: Minor 10 (1A app prints "unknown session profile" instead of the sessions.json load error) enters the fix wave — the only place a corrupt file is reported to the user today — one-line fix.
- Final: Ruling: these go to the Plan 1B backlog instead of the fix wave, because they are UI-facing API decisions best made with the UI: restart only after Stopped/Failed + Dart "[SYS] Restarting session" line; Prompter request id + cancellation; multi-consumer output tap; close_all_and_flush; [CMD] logging from broadcast; keep last size when a pane holds < 1 cell; clear the wake callback on detach (FrameReady after Closed); stopped block not logged and cyan/green progress lines hidden (Dart parity); spawn_blocking for key KDF / known_hosts fsync / save_output / settings fsync; exit status after EOF; key press republishing full frames — cost if wrong: 1B must do them first.
- Final: Ruling: residual "write after failed import" is parked and carried to Plan 1B as a must-do (no second fix wave): the UI shows FirstRunImport::Failed with a Retry action, and the core gets a retry path when the root exists but the import never completed (e.g. an import-complete marker) — the failure is now surfaced instead of silent, the Dart files are intact, and the user sees the error before changing anything — cost if wrong: a user who changes a setting before retrying must copy the Dart files by hand.

## Deferred minors (verbatim from the ledger)
- Task 2: minor (deferred): first-run import creates the root before copying, so a copy failing midway (locked Dart file) is never retried — consider importing into a temp sibling and renaming. Carry to final review.
- Task 2: minor (deferred): no tests for "Dart folder present but empty", partial presence, existing empty root, rename-failure cleanup; read error lacks the file path.
- Task 3: minor (deferred): user comment lines between keys are dropped on save (Dart drops them too; spec says "unrecognised lines are preserved").
- Task 3: minor (deferred): dq escapes only \ " \n \r \t; other control chars written raw → invalid YAML → read-only store.
- Task 3: minor (deferred): update keeps unrounded widths in memory (195.4) while disk has 195.
- Task 3: minor (deferred): a non-mapping YAML document loads as defaults with no load_error, so the next update overwrites it.
- Task 3: minor (deferred): quoted top-level keys containing ':' mis-split in unknown_blocks; non-scalar pinned_tools items become "".
- Task 3: minor (deferred): CRLF test builds input from include_str fixture without normalising first (guarded by .gitattributes).
- Task 4: minor (deferred): legacy path uses strict STANDARD base64; Dart also accepts base64url alphabet (padding required in both) → a plain password that is valid padded base64url would XOR-decode in Dart but stay unchanged in Rust.
- Task 4: minor (deferred): rand 0.8 adds a second rand next to gpui's 0.9; no tests pin IV length != 16 or empty ciphertext; duplicate import and loosely-connected shape test.
- Task 5: minor (deferred): no all-fields-non-default round-trip test (swaps between customJump*/customThemeName/privateKeyPath/loginScript/reconnect* keys would go unnoticed).
- Task 5: minor (deferred): scrollbackLines negative or > u32 resets to 10000 where Dart keeps the raw value; modifiedAt forms Dart tryParse accepts (space separator, date-only) fall back to now; modifiedAt always 6 fractional digits (Dart omits zero fractions).
- Task 6: minor (deferred): search does not trim the query (Dart trims); duplicate ids not rejected on create (as Dart); manager.rs ~1160 lines incl. tests (route/clipboard could split later).
- Task 6: minor (deferred): a failed seed save now rolls memory back to empty, so LOCAL disappears from sessions() (manager is read-only then anyway); paste copies whole lists each time; rollback test does not cover update_*/move_folder/import failures or fail-then-succeed.
- Task 7: minor (deferred): failed save in verify's TrustAlways is swallowed without a log (user silently re-prompted next run); no test for cancelling the first verify mid-prompt or for concurrent Reject/dropped-sender/TrustOnce; status read outside the in-flight lock can cause a redundant prompt (never an accept).
- Task 7: minor (deferred): valid JSON of unexpected shape loads empty with no load_error and is overwritten on next save (as Dart); malformed entries dropped on save; addedAt leniency unproven by test.
- Task 8: minor (deferred): classic/high-contrast cursor alpha (0xAA) is dropped — TerminalColors.cursor has no alpha.
- Task 11: minor (deferred): "Wrong passphrase" inferred by re-decoding without passphrase (a corrupt encrypted file reads as wrong passphrase); Dart's "could not be parsed"/"could not be decrypted" messages not ported; no tests for case-insensitive option matching or MACs=+...; PEM header with trailing whitespace not tolerated; a stored removed MAC still reorders ciphers (as Dart).
- Task 11: minor (deferred): AES-*-CTR DEK-Info ciphers (accepted by Dart) are reported as unsupported.
- Task 11: minor (deferred): u8::from_str_radix accepts "+f" in a DEK IV; corrupt base64 / non-block-multiple ciphertext / post-decrypt parse failures all read as "Wrong passphrase"; BEGIN/END lines with trailing spaces rejected (russh exact match).
- Task 12: minor (deferred): no unit tests for SshSpec::from_route; jump key path not trimmed/empty-checked; exit-status after Eof lost; final Failed after fallback carries only the last host's error; Dart's "Using private key <path>" line not ported; RSA client key and passphrase keys untested through the connection.
- Task 12: minor (deferred → carried into Task 13): a Resize arriving after the PTY size is read but before Connected is stored and never sent.
- Task 12: minor (deferred): cancelling during a held host-key prompt leaves russh's session task and socket alive until the prompt is answered (a late TrustAlways still saves the key) — UI should dismiss the prompt of a closed tab; output may still be fed for up to 2 s after Close.
- Task 14: minor (deferred): a write failure after a successful open (disk full mid-session) is not covered by a test (hard to provoke on Windows); only the open failure is.
- Task 13: minor (deferred): cancelling during the target's host-key prompt behind a jump keeps the authenticated jump alive until answered; teardown may close the jump before the target's DISCONNECT passes; no timeout on channel_open_direct_tcpip (as Dart); debounce test cannot tell timer reset from fixed timer or last-sent from last-requested de-dup; no test for both jumps dead or jump key auth; timer branch drops the reader's end message; "Jump host {h}:{p}" adds the port vs Dart; jump key path printed unexpanded; rustfmt and a stale doc comment.
- Task 13: minor (deferred): relay queue has no hard cap for a target that ignores its window (suggest byte count + 8 MiB ceiling); a failed target attempt through a jump no longer closes its direct-tcpip channel (split halves lack ChannelCloseOnDrop) — the jump keeps a dead forward open if login succeeded but the shell was refused; a transport error during target auth counts as AuthRefused and skips the jump fallback.
- Task 15: minor (deferred): Dart-folder test checks sizes and only sessions.json bytes (no mtimes); clamp live check weak; no tests for pump-after-restart, UTF-8 tap end to end, or tasks ending after close; local-shell test matches the typed echo; restart holds the connection mutex across launch.
- Task 15: minor (deferred): owned-runtime Drop can hang on a 1-CPU machine if it runs on the only worker (block_on timeout not driven) — set worker_threads(2) minimum or join with recv_timeout; close_session concurrent with restart_session can leak one connection on a detached session; capture() in tests replaces the log tap.
