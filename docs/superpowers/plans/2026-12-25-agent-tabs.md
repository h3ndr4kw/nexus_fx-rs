# Agent Tabs and Agents Panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tab that runs Claude Code or Antigravity shows the agent's name, icon and state (turning while it works), and an `Agents` panel at the bottom of the Terminal sidebar lists every agent.

**Architecture:** `nexus-core/src/agents/` holds pure state rules, a process-tree lookup and one watcher task per `Workspace` that looks only at sessions with new output. It stores an `AgentInfo` per session and emits `WorkspaceEvent::AgentChanged`. `nexus-app/src/agents/` turns that into the tab's icon and label and the sidebar panel; `Tab.title` never changes.

**Tech Stack:** Rust 2024, tokio, `regex`, `sysinfo` 0.31 (already in `Cargo.lock`), ghostty-vt 0.9, gpui (`gpui-pre 0.3.10`).

**Spec:** `docs/superpowers/specs/2026-12-25-nexus-fx-rs-agent-tabs-design.md`. Read it with this plan; `§` below refers to it.

## Global Constraints

- UI copy, exactly: `Agents`, `Waiting`, `Working`, `Idle`, `Claude Code`, `Antigravity`; tooltip `<session name> · <agent> · <state>`.
- `Tab.title` stays the session name. Command Pane, Runbook targets, Duplicate Tab, sidebar group rows, the fullscreen label and logs keep using it (§6.2).
- `nexus-core` never depends on gpui. `ghostty.rs` stays the only file that names ghostty-vt types.
- No work without new output, apart from the 5 s recheck of local tabs that hold an agent (§4.3).
- The turning icon is the app's only animation: 8 steps, 125 ms each, one timer, stopped when nothing is Working (§6.4).
- Icons are drawn for this app, not the vendors' logos.
- Tests never touch `%USERPROFILE%\.nexus_fx`, `%USERPROFILE%\.nexus_fx-rs` or `Documents\NexusFX`; use `AppPaths::with_roots` and `shell::root::test_support`.
- Build with `CARGO_TARGET_DIR=D:/Development/projects/nexus_fx-rs/target`, `-j 2`, one cargo command at a time. No `cargo fmt`, no `cargo clean`.
- Commit only the task's files. End commit messages with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

- The person has scrolled up while the agent works: the state still comes from the live rows (Task 2 `the_probe_reads_the_live_screen_while_scrolled_back`).
- The connection drops while the watcher is reading: no agent comes back on a stopped tab (Task 4 `a_late_result_for_an_ended_connection_is_dropped`).
- `Antigravity.exe` (the IDE) started from the shell, or a reused PID, is not an agent (Task 3 `the_ide_is_not_an_agent`, `a_child_older_than_its_parent_is_ignored`).
- A server sends a title with control characters or a very long one: it is cleaned and cut, and the tab stays usable (Task 1 `control_characters_leave_the_title`, Task 5 `long_titles_are_cut_in_auto_width_only`).
- A click on an agent whose tab a group filter hides shows the tab and leaves the broadcast target alone (Task 6 `a_click_on_a_hidden_tabs_agent_shows_it_and_keeps_the_target`).

## File Structure

- Create `crates/nexus-core/src/agents/mod.rs`: `AgentKind`, `AgentState`, `AgentInfo`; module list.
- Create `crates/nexus-core/src/agents/rules.rs`: titles, screen regions, rule tables, `Tracker`.
- Create `crates/nexus-core/src/agents/process.rs`: the agent under a shell.
- Create `crates/nexus-core/src/agents/watch.rs`: the watcher loop.
- Create `crates/nexus-core/src/agents/LICENSE-herdr`: copy of herdr's `LICENSE`.
- Modify `crates/nexus-core/src/terminal/{engine,ghostty,actor}.rs`: live screen text, `probe`, `activity`.
- Modify `crates/nexus-core/src/connection/{mod,local}.rs`: `shell_pid`.
- Modify `crates/nexus-core/src/{lib,workspace}.rs`, `crates/nexus-core/Cargo.toml`.
- Create `crates/nexus-core/tests/agents.rs`: watcher tests against a real shell and the SSH test server.
- Create `crates/nexus-app/src/agents/{mod,look,model,panel}.rs`: look and label, panel rows, panel element.
- Create `crates/nexus-app/assets/icons/agent_claude.svg`, `agent_antigravity.svg`; modify `assets.rs`.
- Modify `crates/nexus-app/src/{main.rs,nexus/view.rs,shell/sidebar.rs,shell/root.rs}`, `README.md`.

---

### Task 1: State rules

**Files:**
- Create: `crates/nexus-core/src/agents/mod.rs`, `crates/nexus-core/src/agents/rules.rs` (tests at its end), `crates/nexus-core/src/agents/LICENSE-herdr`
- Modify: `crates/nexus-core/src/lib.rs` (`pub mod agents;`)

**Interfaces:**
- Produces, in `agents/mod.rs`:
  - `#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum AgentKind { Claude, Antigravity }` with `pub fn label(self) -> &'static str` (`Claude Code`, `Antigravity`)
  - `#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum AgentState { Waiting, Working, Idle }`
  - `#[derive(Clone, PartialEq, Eq, Debug)] pub struct AgentInfo { pub kind: AgentKind, pub state: AgentState, pub title: Option<String> }`
- Produces, in `agents/rules.rs` (all `pub(crate)`):
  - `enum Seen { State(AgentState), Unchanged, Nothing }` (`Unchanged` is rule C2, `Nothing` means no rule matched)
  - `fn look(kind: AgentKind, title: &str, screen: &str) -> Seen`
  - `fn by_title(current: Option<AgentKind>, title: &str) -> Option<AgentKind>` (§4.2)
  - `fn task_title(kind: AgentKind, title: &str) -> Option<String>` (§6.1)
  - `struct Tracker` with `fn new() -> Tracker` (Idle), `fn next(&mut self, seen: Seen) -> AgentState`, `fn unsure(&self) -> bool` (true between the first and second `Nothing` after Working or Waiting, §5.3)

Every function first strips a leading `Administrator: ` from the title (elevated Windows shells add it). The rules are static data, one ordered slice per `AgentKind`, so another agent is one more slice: `struct Rule { seen: Seen, region: Region, matches: fn(&str) -> bool }` with `enum Region { Title, LastFilled(usize), AfterLastLine, PromptBox, Screen }`. `LastFilled(n)` starts at the n-th non-blank row from the bottom. The patterns, compiled once in `LazyLock`s:

```rust
const TITLE_BUSY: &str = r"^[\x{2800}-\x{28FF}\x{25D0}-\x{25D3}] ";                       // C1
const TITLE_IDLE: &str = r"^✳(?: |$)";                                                   // C8, §4.2
const ESC_INTERRUPT: &str = r"^\s*[⏸⏵].*esc to interrupt(?:\s|·|$)";                     // C4
const SPINNER_LINE: &str = r"^\s*[*·✢✳✶✻✽]\s+\S.*…(?:\s+\(\d+[smh](?:\s|·)|\s*$)";       // C4
const BACKGROUND: &str = r"^\s*[*·✢✶✻✽]\s+Waiting for [1-9]\d* background agents? to finish\s*$"; // C4
const PROMPT: &str = r"^\s*❯";                                                           // C5
const FORM_FOOTER: &str = r"(?i)^\s*enter to (?:confirm|select)\b.*esc to cancel\s*$";   // C6
const YES_LINE: &str = r"(?i)^\s*❯?\s*(?:1\.\s*)?yes\b";                                 // C7
const AGY_FOOTER: &str = r"(?m)^\s*─{3,}\s*esc to cancel\b";                             // A4
const AGY_SPINNER: &str = r"^\s*[\x{2801}-\x{28FF}]+\s+\S";                              // A5
```

The order and the "contains" texts are §5.1 (C1 to C8) and §5.2 (A1 to A5).

- [ ] **Step 1: Write the failing tests.** Use this Claude screen, and the same with the last three rows changed where a test says so:

```rust
const IDLE: &str = "● Done.\n\n──────────── Release build ─\n❯ \n────────────────────\n  ⏵⏵ auto mode on (shift+tab to cycle)";
```

  - `a_turning_title_is_working`: titles `⠋ Fix login` and `◐ Fix login` with `IDLE` give `State(Working)`.
  - `the_prompt_box_is_idle_even_with_old_questions_above`: `IDLE` with `Do you want to proceed?\n❯ 1. Yes\nEsc to cancel\n` put before it, title `✳ x`, gives `State(Idle)`.
  - `a_permission_question_is_waiting`: `────────\nBash command\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel · Tab to amend`, title `✳ x`, gives `State(Waiting)`.
  - `a_choice_form_is_waiting_with_and_without_a_named_line_below`: `────\n❯ 1. A\n  2. B\nEnter to select · ↑/↓ to navigate · Esc to cancel` alone, and followed by `\n──── Release build ─`, both give `State(Waiting)`.
  - `a_spinner_line_is_working_without_a_title`: `✻ Pondering… (12s · esc to interrupt)` above the prompt box, title `""`, gives `State(Working)`.
  - `the_transcript_viewer_changes_nothing`: last row `Showing detailed transcript · ctrl+o to toggle`, title `✳ x`, gives `Unchanged`.
  - `antigravity_rows`: last rows `↑/↓ Navigate · tab Amend` + `esc to cancel` give Waiting; `↑/↓ Navigate · enter Select · esc Skip` + `esc to cancel` give Waiting; `────────\n esc to cancel` gives Working; `⣾ Thinking` + `────` + `> ` + `────` + `? for shortcuts` gives Working; `────\n> \n────\n? for shortcuts` gives `Nothing`.
  - `only_the_star_starts_claude_by_title`: `by_title(None, "✳ x") == Some(Claude)`; `by_title(None, "⠋ x") == None`; `by_title(Some(Claude), "⠋ x") == Some(Claude)`; `by_title(Some(Claude), "root@web: ~") == None`; `by_title(Some(Claude), "") == None`.
  - `the_task_title_drops_the_mark`: `✳ Release build` and `Administrator: ⠋ Release build` give `Some("Release build")`; `✳ Claude Code`, `✳ `, `C:\\Windows\\pwsh.exe` give `None`; any title for `Antigravity` gives `None`.
  - `control_characters_leave_the_title`: `"✳ a\u{1b}\u{7}b\nc"` gives `Some("abc")`.
  - `leaving_work_needs_two_looks`: `Working`, then `Nothing` returns Working with `unsure()`, then `Nothing` returns Idle; a `State(Idle)` after Working returns Idle at once; `Unchanged` keeps Waiting.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-core agents::rules`. Expected: compile error (items missing).
- [ ] **Step 3: Implement** both files. Copy `LICENSE` of `github.com/herdrdev/herdr` (local copy: `D:/Development/projects/herdr/LICENSE`) to `LICENSE-herdr`, and start `rules.rs` with: `//! Adapted from herdr's agent-detection manifests (github.com/herdrdev/herdr, Apache-2.0, see LICENSE-herdr); shortened and changed for NexusFX.`
- [ ] **Step 4: Run** the same command. Expected: 11 passed.
- [ ] **Step 5: Commit** `feat(core): rules that read an agent's state from its title and screen`.

### Task 2: Reading a terminal without showing it

**Files:**
- Modify: `crates/nexus-core/src/terminal/engine.rs`, `ghostty.rs`, `actor.rs` (tests in `actor.rs`)

**Interfaces:**
- Produces:
  - `TerminalEngine::title(&self) -> String`
  - `TerminalEngine::screen_text(&mut self) -> String`: the rows of the active screen (`Point::Active`, as `styled_line` does), one line per row, not unwrapped, row ends trimmed, wherever the viewport is. `text(TextScope::Screen)` reads the viewport and must not be used for this.
  - `#[derive(Clone, Debug, Default, PartialEq)] pub struct Probe { pub title: String, pub screen: String }` in `actor.rs`
  - `TerminalHandle::probe(&self) -> Option<Probe>` (async; `None` once the thread stopped), a `Query` like `Query::Text`, answered for hidden terminals too
  - `TerminalHandle::activity(&self) -> u64`: grows whenever queued output or local text was written to the engine. It is raised before that batch's queries are answered. Keys, resizes and scrolls do not change it.

- [ ] **Step 1: Write the failing tests** (helpers `cfg`, `settle` of `actor.rs`):
  - `the_probe_reads_the_live_screen_while_scrolled_back`: 20×5 terminal, feed `line 1` to `line 50`, `scroll(Scroll::Top)`; `probe().screen` contains `line 50` and not `line 1\n`; `frame()` still shows `line 1` afterwards (the probe does not move the viewport).
  - `a_hidden_terminal_answers_the_probe`: `set_visible(false)`, feed `\x1b]0;✳ Fix login\x07hello`; the probe has title `✳ Fix login` and `hello`.
  - `activity_grows_with_output_only`: read it after a `settle`; a key, a resize and a scroll leave it as it is, `feed` and `feed_local` raise it.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-core terminal::actor`. Expected: compile error.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -j 2 -p nexus-core terminal::`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(core): a terminal can be read without being shown`.

### Task 3: The agent under a local shell

**Files:**
- Create: `crates/nexus-core/src/agents/process.rs` (tests at its end)
- Modify: `crates/nexus-core/Cargo.toml` (`sysinfo = { version = "0.31", default-features = false, features = ["system"] }`), `crates/nexus-core/src/connection/mod.rs`, `crates/nexus-core/src/connection/local.rs`

**Interfaces:**
- Produces:
  - `ConnectionHandle::shell_pid(&self) -> Option<u32>`: an `Arc<AtomicU32>` in the handle, 0 = none. `local.rs::run` stores `child.process_id()` before it sends `Connected` and 0 when the shell has exited. SSH handles always give `None`.
  - `pub(crate) struct Proc { pub pid: u32, pub parent: u32, pub started: u64, pub name: String }`
  - `pub(crate) fn find(procs: &[Proc], shell: u32, args_of: &mut dyn FnMut(u32) -> Vec<String>) -> Option<AgentKind>`: breadth first from the shell's children, siblings by PID; a child with `started` below its parent's is skipped with everything under it; `args_of` is called only for `node` and `bun` (§4.1).
  - `pub(crate) struct Processes` with `fn new() -> Processes`, `fn refresh(&mut self)` (all processes, `ProcessRefreshKind::new()`), `fn agent_under(&mut self, shell: u32) -> Option<AgentKind>` (command lines read on demand with `with_cmd(UpdateKind::Always)` for that one PID)

- [ ] **Step 1: Write the failing tests:**
  - `the_nearest_agent_wins`: shell 1 → `pwsh.exe` 2 → `Claude.exe` 3 → `agy.exe` 4 gives `Claude`.
  - `the_ide_is_not_an_agent`: shell 1 → `Antigravity.exe` 2 gives `None`; with `agy.exe` or `antigravity-cli` gives `Antigravity`.
  - `node_counts_only_with_claude_codes_script`: `node.exe` with args `["node", r"C:\n\node_modules\@anthropic-ai\claude-code\cli.js"]` gives `Claude`; with `["node", "server.js"]` gives `None`.
  - `a_child_older_than_its_parent_is_ignored`: shell started 100, `claude.exe` started 50 gives `None`.
  - `a_parent_loop_ends`: PIDs 1 and 2 as each other's parent; `find` returns `None`.
  - `a_real_process_is_found_until_it_exits`: copy `std::env::current_exe()` to `<tempdir>/agy` (`agy.exe` on Windows), start it with `["--ignored", "--exact", "agents::process::tests::sleeper"]` where `#[test] #[ignore] fn sleeper()` sleeps 60 s; `refresh` and `agent_under(std::process::id())` give `Antigravity`; kill and wait, refresh again, `None`.
  - in `local.rs`: `a_running_shell_tells_its_pid`: `None` before `Connected`, `Some` after it, `None` after `Stopped`.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-core agents::process`. Expected: compile error.
- [ ] **Step 3: Implement.** `cargo tree -p nexus-core -i sysinfo` must show one `sysinfo` version, 0.31.4.
- [ ] **Step 4: Run** `cargo test -j 2 -p nexus-core agents::process`, then `cargo test -j 2 -p nexus-core connection::local`. Expected: all pass.
- [ ] **Step 5: Measure** 20 calls of `refresh` in a release build with a throwaway test and write the median in the commit message. At 50 ms or more, stop and tell the owner before Task 4: the 500 ms pace of §4.3 would then cost too much.
- [ ] **Step 6: Commit** `feat(core): find the agent running under a local shell`.

### Task 4: The watcher

**Files:**
- Create: `crates/nexus-core/src/agents/watch.rs`, `crates/nexus-core/tests/agents.rs`
- Modify: `crates/nexus-core/src/workspace.rs`

**Interfaces:**
- Consumes: Task 1 `look`, `by_title`, `task_title`, `Tracker`; Task 2 `probe`, `activity`; Task 3 `Processes`, `shell_pid`.
- Produces:
  - `WorkspaceEvent::AgentChanged { id: SessionId }`, sent with `emit_for` only when the stored value changed
  - `Workspace::agent(&self, id: SessionId) -> Option<AgentInfo>`
  - `#[doc(hidden)] pub fn pin_agent(&self, id: SessionId, agent: Option<AgentInfo>)`: for UI tests; stores and emits without any check, and from then on neither the watcher nor `on_status` touches that session's agent (else the watcher, finding no agent process, would take it away again)
  - `Session` gains `agent: Mutex<Option<AgentInfo>>` and `agent_pinned: AtomicBool`
- Behaviour:
  - `Workspace::start` spawns the loop on the workspace's runtime with a `Weak<Inner>`; it ends when the workspace is gone.
  - Each 500 ms: take the sessions that are `Connected` and have no `explorer`; forget what is kept of all others. One is due when `activity()` differs from the last look, when its `Tracker` is `unsure()`, or when it is local, has an agent and was last looked at 5 s ago or more. Read `activity()` before probing.
  - `Processes::refresh` runs at most once a round, in `spawn_blocking`, and only when a local session is due.
  - A due local session without an agent process is not probed. Probes run side by side (`JoinSet`), 1 s each at most; one that times out leaves its session due.
  - Another `AgentKind` than before starts a new `Tracker`.
  - A result is stored with the session's `agent` lock held, after checking that the status is still `Connected` and `generation` is the one read at the start of the round. `on_status` clears `agent` (and emits) after it stored a status other than `Connected`.

- [ ] **Step 1: Write the failing tests** in `tests/agents.rs` (`mod support;`, the `Env`, `ssh_profile`, `server` and `eventually` helpers as in `tests/workspace.rs`; titles are written with `ws.write_local(id, "\x1b]0;…\x07")`):
  - `claude_over_ssh_is_followed_by_its_title`: `✳ Fix login` → `agent(id) == Some(AgentInfo { kind: Claude, state: Idle, title: Some("Fix login") })` and one `AgentChanged`; `⠋ Fix login` → Working; `root@web: ~` → `None`.
  - `a_pinned_agent_stays`: pinned on a connected LOCAL session, it is still there after output and 1.5 s, and after `disconnect_session`.
  - `a_turning_title_alone_makes_no_agent`: `⠋ build` over SSH, wait 1.5 s → `None`.
  - `a_title_makes_no_agent_in_a_local_tab`: LOCAL with `local_shell` = `cmd.exe` (`/bin/sh` elsewhere), title `✳ x`, wait 1.5 s → `None`.
  - `a_local_agent_comes_and_goes_with_its_process`: the copied test binary of Task 3 (its own `#[ignore]` sleeper in this file) typed into LOCAL with `send_command` → `Some` with kind `Antigravity`, title `None`; `send_bytes(&[id], b"\x03")` → `None` within 10 s.
  - `an_ended_connection_has_no_agent`: SSH agent as above, `disconnect_session` → `None`, and an `AgentChanged` arrives.
  - `a_quiet_session_is_not_read_again` (unit test in `watch.rs` on the pure `fn due(...) -> bool` you extract): same activity, not unsure, no agent → `false`; local agent looked at 5 s ago → `true`; SSH agent looked at 5 s ago → `false`.
  - `a_late_result_for_an_ended_connection_is_dropped` (unit test in `workspace.rs`): store with an old generation, and with status `Stopped` → `agent` stays `None`, no event.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-core --test agents`. Expected: compile error.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -j 2 -p nexus-core`. Expected: all pass, the older tests included.
- [ ] **Step 5: Commit** `feat(core): the workspace follows the agents in its sessions`.

### Task 5: The tab's icon, name and movement

**Files:**
- Create: `crates/nexus-app/src/agents/mod.rs`, `crates/nexus-app/src/agents/look.rs` (tests at its end), `crates/nexus-app/assets/icons/agent_claude.svg`, `crates/nexus-app/assets/icons/agent_antigravity.svg`
- Modify: `crates/nexus-app/src/main.rs` (`mod agents;`), `crates/nexus-app/src/assets.rs` (`AgentClaude`, `AgentAntigravity`, and a line in its header that both are drawn for this app), `crates/nexus-app/src/nexus/view.rs`

**Interfaces:**
- Consumes: Task 4 `Workspace::agent`, `pin_agent`, `WorkspaceEvent::AgentChanged`; Task 1 types.
- Produces, in `agents/look.rs`:
  - `pub const SPIN_STEPS: u8 = 8; pub const SPIN_TICK: Duration = Duration::from_millis(125);`
  - `pub fn state_label(state: AgentState) -> &'static str`
  - `pub fn agent_label(info: &AgentInfo) -> String`: the title, else `kind.label()`
  - `pub fn tab_text(session_name: &str, agent: Option<&AgentInfo>, auto_width: bool) -> String`: an agent's label longer than 40 characters becomes 39 characters and `…` when `auto_width`; a session name is never cut
  - `pub fn agent_tooltip(session_name: &str, info: &AgentInfo) -> String`
  - `pub struct AgentLook { pub icon: IconName, pub color: Rgba8, pub turning: bool, pub badge: Option<Rgba8> }`, `pub fn agent_look(info: &AgentInfo, p: &AppPalette) -> AgentLook`: Claude `0xD97757`, Antigravity `0x4F8DF7`, at 60 % when Idle; `badge` is `p.warning` when Waiting
  - `pub fn agent_icon(selector: String, look: &AgentLook, step: u8) -> AnyElement`: 14 px svg, turned `step / 8` of a circle with `Transformation::rotate(gpui::percentage(..))` when `turning`; a 5 px badge at its lower right
- Produces, in `NexusView`: `pub fn spin_step(&self) -> u8`; `pub(crate) fn tab_text(&self, tab: &Tab) -> String`
- Icons: 24×24 viewBox, one colour. `agent_claude.svg`: a burst of rays of unequal length, so that a turn shows. `agent_antigravity.svg`: an arrow rising from an open arc.
- `render_tab`: with an agent the lead is `agent_icon("nexus-tab-agent-{session}")` with a 6 px gap, and the slot has the tooltip; without one the dot stays as it is. `on_workspace_event` handles `AgentChanged` for open tabs with a `cx.notify()` and starts the timer. The timer is one `Option<Task<()>>`: each `SPIN_TICK` it moves the step and notifies, and it ends, back at step 0, when no open tab's agent is Working.

- [ ] **Step 1: Write the failing tests.** In `look.rs`:
  - `the_label_is_the_title_or_the_agents_name`
  - `long_titles_are_cut_in_auto_width_only`: 60 × `é` → 40 characters ending in `…` with `auto_width`, unchanged without; a 60-character session name without an agent is unchanged
  - `the_tooltip_names_session_agent_and_state`: `"Debian · Claude Code · Working"`
  - `only_a_working_agent_turns_and_only_a_waiting_one_has_a_badge`

  In `nexus/view.rs` (gpui; the session is LOCAL, agents come from `workspace.pin_agent`; end with `cleanup`):
  - `an_agent_names_its_tab_and_leaves_the_session_name`: after `pin_agent(.., Some(Claude, Working, "Release build"))`: `tab_text == "Release build"`, `nexus-tab-agent-{id}` is drawn, `tabs().left()[0].title == "LOCAL"`, `duplicate` makes `LOCAL #2`; after `None`: `tab_text == "LOCAL"` and the icon is gone.
  - `a_runbook_target_is_still_found_by_the_session_name`: once LOCAL is `Connected` and has the same agent, the lookup in `runbook_run.rs:88` finds the tab for `LOCAL` and none for `Release build`.
  - `the_icon_turns_only_while_an_agent_works`: Working, then three times `cx.executor().advance_clock(SPIN_TICK)` and `run_until_parked` → `spin_step() == 3`; set Idle, advance again → 0, and it stays 0 after another second.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app agents::look` and then `cargo test -j 2 -p nexus-app nexus::view`. Expected: compile error.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** both again, then `cargo test -j 2 -p nexus-app nexus::`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(app): a tab shows the agent that runs in it`.

### Task 6: The Agents panel

**Files:**
- Create: `crates/nexus-app/src/agents/model.rs`, `crates/nexus-app/src/agents/panel.rs` (tests at the end of each)
- Modify: `crates/nexus-app/src/nexus/view.rs`, `crates/nexus-app/src/shell/sidebar.rs`, `crates/nexus-app/src/shell/root.rs`, `README.md`

**Interfaces:**
- Consumes: Task 5 `agent_label`, `agent_look`, `agent_icon`, `agent_tooltip`, `state_label`, `NexusView::spin_step`.
- Produces:
  - `#[derive(Clone, Debug, PartialEq)] pub struct AgentRow { pub session: SessionId, pub session_name: String, pub info: AgentInfo }`
  - `pub struct AgentSection { pub state: AgentState, pub rows: Vec<AgentRow> }`, `pub fn sections(rows: Vec<AgentRow>) -> Vec<AgentSection>`: Waiting, Working, Idle; empty ones left out; rows keep their order
  - `NexusView::agent_rows(&self) -> Vec<AgentRow>`: `strip_tabs()` order, hidden tabs included
  - `NexusView::show_tab(&mut self, session: SessionId, window: &mut Window, cx: &mut Context<Self>)`: when the filter hides the tab, `filter = TabFilter::All` and `refresh_filter()` as `open_tab` does (`selection` untouched), then `activate`
  - `pub fn render_agents_panel(root: &Root, p: &AppPalette, cx: &mut Context<Root>) -> Option<AnyElement>`: `None` without agents
  - `render_sidebar` gains `agents: Option<AnyElement>` after `groups`: a `flex_1` spacer, then the panel with `max_h(relative(0.45))`, a top border in `p.input_border` and its own scroll
- Selectors: `agents-panel`, `agents-section-waiting|working|idle`, `agent-row-{session}`, `agent-row-icon-{session}`. Rows are 26 px high, 12 px text, cut with an ellipsis, with the tooltip; a click calls `show_tab`. Header: `Agents` and the total; section line: the state and its count.
- `root.rs` passes the panel under the same condition as the groups section (Terminal page, not compact).

- [ ] **Step 1: Write the failing tests.** In `model.rs`: `waiting_comes_first_and_empty_states_are_left_out` (Idle 1, Waiting 2, Idle 3 → `[(Waiting, [2]), (Idle, [1, 3])]`). In `panel.rs` (gpui; `setup`, `session`, `group`, `open`, `shown` and `click` as in `groups/sidebar.rs` tests; agents come from `pin_agent`):
  - `the_panel_lists_agents_and_goes_with_the_last_one`: no panel; one agent → panel, its section and row; `None` → no panel.
  - `the_panel_is_only_in_the_wide_terminal_sidebar`: gone on the Settings page and at `MIN_COMPACT_WIDTH`.
  - `a_click_on_a_hidden_tabs_agent_shows_it_and_keeps_the_target`: two local sessions, both `Connected` (`local_session` and `wait_status` there; `command_targets` leaves out others), a in group A and b in none, agent in b, filter `Group(A)`; click `agent-row-{b}` → `filter() == TabFilter::All`, `front_session() == Some(b)`, and `command_targets()` is still only a.
  - `many_agents_leave_the_groups_in_view`: 30 agents → the panel's height is at most 45 % of the sidebar's and the `Terminal` row is still drawn.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app agents::`. Expected: compile error.
- [ ] **Step 3: Implement**, and change `README.md`: an `Agents (the owner's, not Dart's)` bullet after `Session groups` (what the tab and the panel show, that every other place keeps the session's name, and the limits of §4.1 and §4.2: SSH only for Claude Code through its title, tmux needs `set-titles on`, no agents inside an `ssh` typed in a local tab), and `Reduce motion` to: `the only animation is the turning icon of a working agent; there is no setting for it.`
- [ ] **Step 4: Run** `cargo test -j 2 -p nexus-app agents::`, then `groups::`, then `shell::`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(app): the Agents panel under the Terminal sidebar`.

---

## Final checks

- `cargo clippy --workspace --all-targets -j 2 -- -D warnings`. Expected: no warnings.
- `cargo test --workspace -j 2 --no-fail-fast`. Expected: all pass.
- By hand, in a run whose `USERPROFILE`, `HOME` and `NEXUS_DOCUMENTS_DIR` point to a fresh temp folder; write what was seen in `docs/superpowers/plans/2026-12-25-agent-tabs-visual-ledger.md`:
  1. Claude Code in a local tab: name, turning icon, a permission question (Waiting), Idle, and the old name after `/exit`. Record the raw titles.
  2. The same over SSH to the owner's Debian server, outside and inside tmux. Record whether the title changes after `/exit`.
  3. `agy` in a local tab. It was not on the owner's `PATH` on 2026-12-25; if it still is not, write `not checked` and tell the owner. Record its raw titles: if it sets useful ones, propose using them.
  4. All three tab styles, a light theme, Tab Width `Auto`, and the panel at the narrowest wide sidebar (110 px).
  5. CPU use with 10 quiet tabs (expected: about 0 %) and with one agent at work.
