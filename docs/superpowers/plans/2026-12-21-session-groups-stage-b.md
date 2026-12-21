# Session Groups Stage B (UI) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show session groups in the Terminal sidebar and let the owner create, edit, fill and delete them from the sidebar, the tab menu and the Session Manager.

**Architecture:** A new `nexus-app/src/groups/` module holds pure, gpui-free logic (`model.rs`, `picks.rs`) plus the group dialog (`dialog.rs`) and the sidebar section and its menus (`sidebar.rs`). Everything reads `Workspace::groups()` at render time (no cache; the core keeps the parsed file in memory) and changes groups only through `Workspace::apply_group_ops`. The tab menu and the Session Manager gain one entry each that opens a second popup with the group list.

**Tech Stack:** Rust, gpui (`gpui-pre 0.3.10`), gpui-component 0.8.1, the app's own widgets (`widgets/menu.rs`, `widgets/app_dialog.rs`, `widgets/field.rs`, `widgets/dialog.rs`).

**Spec:** `docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md` (stage B = §5, §6, the app part of §9, plus the UI rules of §4.2–§4.4). Stage A (core) is done on this branch: `nexus_core::groups::{Group, GroupOp, Groups, GroupsError, GROUPS_FILE, name_problem, edit_ops, tabs_of, availability}`, `Workspace::groups() -> Arc<Mutex<Groups>>`, `Workspace::apply_group_ops(&[GroupOp]) -> Result<Vec<String>, GroupsError>`, `Groups::{groups, get, broken, conflicts, is_on, reload, folder}`.

## Global Constraints

- UI copy is English, exactly as the spec writes it: `New Group`, `Edit Group`, `Name`, `Search`, `Create`, `Save`, `Cancel`, `N selected`, `Lainnya`, `+ New Group`, `Save open tabs as group…`, `Add to group…`, `New group…`, `Open all`, `Rename…`, `Edit sessions…`, `Delete…`, `Remove from group`, `A group with this name already exists.`, `Delete group "<name>"? Its sessions are not deleted.`, `Groups are available once sessions are kept as files.`, `groups.nxgroups cannot be read: …` (the text of `Groups::broken()`).
- Groups show only on the Terminal page and never in compact sidebar mode (`shell/sidebar.rs::is_compact`).
- While `!SessionManager::uses_folder()` there is no `Add to group…` entry anywhere and the sidebar shows only the one line `Groups are available once sessions are kept as files.`
- While `load_error()` is set, or `Groups::broken()` is `Some`, group entries are present but disabled and the sidebar shows the reason line.
- Unknown session ids in a group are ignored when shown/counted/opened and are never removed except by an explicit action (stage A guarantees the file side; the UI must not send `RemoveMembers` for ids it never showed).
- Opening more than ten sessions at once asks first with `sessions::dialog::open_many_prompt` + `widgets::app_dialog::app_confirm`, as Quick Connect does.
- Never touch `%USERPROFILE%\.nexus_fx`, `%USERPROFILE%\.nexus_fx-rs` or `Documents\NexusFX`; gpui tests use `shell::root::test_support` (temp roots).
- Build: `CARGO_TARGET_DIR=C:/Dev/projects/nexus_fx-rs/target`, `cargo … -j 2`, one cargo command at a time, no `cargo fmt`/`clean`.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. No push.

## Review Focus

- A session open in two tabs (`kng1-app02` and `kng1-app02 #2`) is listed twice under its group and counts 2 (Task 1 test `a_session_open_twice_is_listed_twice`).
- A group whose members include ids this PC does not know: they are not listed, not counted, not opened by double-click/`Open all`, and saving the Edit dialog does not remove them (Task 1 `unknown_members_are_not_opened`, Task 3 `editing_keeps_members_this_pc_does_not_know`).
- Search narrowed so that ticked sessions are hidden: `N selected` still counts them and `Create` saves them (Task 2 `picks_survive_a_new_search`, Task 3 `create_saves_ticks_hidden_by_the_search`).
- A group deleted on another PC while this sidebar still shows it: any menu action on it shows `The group "<name>" was deleted elsewhere.` as an error toast and the group disappears from the sidebar (Task 5 `a_group_deleted_elsewhere_is_reported_and_dropped`).
- Deleting a folder in the Session Manager takes all sessions inside it out of every group; with an unreadable `groups.nxgroups` the delete still succeeds and the file is untouched (Task 7 `deleting_a_folder_removes_its_sessions_from_groups`, `a_broken_groups_file_does_not_block_deletes`).

---

## File Structure

- Create `crates/nexus-app/src/groups/mod.rs` — `pub mod model; pub mod picks; pub mod dialog; pub mod sidebar;` and `pub fn report(err: &GroupsError, window: &mut Window, cx: &mut App)` (error toast on the root).
- Create `crates/nexus-app/src/groups/model.rs` — pure: sidebar rows, dialog rows, add-to-group state and ops, members to open, sidebar notice.
- Create `crates/nexus-app/src/groups/picks.rs` — pure: checklist picks kept as session ids across searches.
- Create `crates/nexus-app/src/groups/dialog.rs` — `GroupDialog` (New/Edit).
- Create `crates/nexus-app/src/groups/sidebar.rs` — the group section element, its clicks and menus, and `add_to_group_items` shared by the tab menu and the Session Manager.
- Modify `crates/nexus-app/src/main.rs` or `lib.rs` (wherever modules are declared) — `mod groups;`.
- Modify `crates/nexus-app/src/shell/sidebar.rs`, `shell/root.rs` — slot for the section, collapsed state.
- Modify `crates/nexus-app/src/nexus/view.rs` — `strip_tabs`, public `activate`, tab menu entry.
- Modify `crates/nexus-app/src/sessions/dialog.rs`, `sessions/menus.rs` — menu entries, reload on open, `RemoveEverywhere` after deletes.
- Modify `README.md` — owner feature note.

---

### Task 1: Pure group model for the app

**Files:**
- Create: `crates/nexus-app/src/groups/mod.rs`, `crates/nexus-app/src/groups/model.rs` (tests in `#[cfg(test)] mod tests` at its end)
- Modify: the crate root module list (`mod groups;`)

**Interfaces:**
- Consumes: `nexus_core::groups::{Group, GroupOp}`, `nexus_core::workspace::SessionId`, `nexus_core::sessions::manager::SessionManager` (`sessions()`, `full_path_label`, `session`).
- Produces:
  - `#[derive(Clone, Debug, PartialEq)] pub struct TabRow { pub session: SessionId, pub profile_id: String, pub title: String }`
  - `#[derive(Clone, Debug, PartialEq)] pub struct GroupRow { pub id: String, pub name: String, pub tabs: Vec<TabRow> }` (count = `tabs.len()`)
  - `#[derive(Clone, Debug, PartialEq)] pub struct SidebarModel { pub groups: Vec<GroupRow>, pub others: Vec<TabRow> }`
  - `pub fn sidebar_model(groups: &[&Group], strip: &[TabRow]) -> SidebarModel` — groups in the given order (already sorted by `Groups::groups()`); each group's tabs = strip tabs whose `profile_id` is a member, strip order; `others` = strip tabs in no group.
  - `#[derive(Clone, Debug, PartialEq)] pub struct DialogRow { pub id: String, pub name: String, pub subtitle: String }`
  - `pub fn dialog_rows(m: &SessionManager) -> Vec<DialogRow>` — every session, flat, sorted by lowercase name then id; subtitle = folder path (`full_path_label` without the trailing ` / <name>`, empty at the root) + `"  "` + the Quick Connect text (`Local System Shell` or `Connect SSH to <host>:<port>`), folder part omitted when empty.
  - `pub fn row_matches(row: &DialogRow, query: &str) -> bool` — case-insensitive substring of name or subtitle; empty query matches all.
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub enum Membership { All, Some, None }`
  - `pub fn membership(group: &Group, sessions: &[String]) -> Membership`
  - `pub fn toggle_ops(group: &Group, sessions: &[String]) -> Vec<GroupOp>` — `All` → one `RemoveMembers` of `sessions`; otherwise one `AddMembers` of the sessions not yet members, in the given order.
  - `pub fn members_to_open(group: &Group, m: &SessionManager, strip: &[TabRow]) -> Vec<String>` — members known to `m`, not open in any tab, in session-list order (`m.sessions()` order).
  - `pub fn notice(m: &SessionManager, groups: &Groups) -> Option<String>` — `Err` text of `availability(m)` first, then `groups.broken()`, then, if `conflicts()` is not empty, `"Conflict copy of groups: <names joined by ", ">"`; else `None`.

- [ ] **Step 1: Write the failing tests** in `model.rs`:
  - `sidebar_lists_member_tabs_in_strip_order_and_the_rest_under_others`: groups `a`{s1,s2}, `b`{s3}; strip `[t(1,"s2"), t(2,"s9"), t(3,"s1")]` → `a.tabs` sessions `[1,3]`, `b.tabs` empty, `others` `[2]`.
  - `a_tab_in_two_groups_shows_in_both`: s1 in `a` and `b` → both list session 1, `others` empty.
  - `a_session_open_twice_is_listed_twice`: strip `[t(1,"s1") title "x", t(2,"s1") title "x #2"]`, group {s1} → tabs `[1,2]`, titles kept.
  - `unknown_members_are_not_opened`: group {s1, "gone", s2}, manager with s1, s2 (s2 listed before s1), strip has s1 open → `members_to_open == ["s2"]`.
  - `membership_and_toggle`: group {s1,s2}: `membership(["s1"])==All`, `(["s1","s3"])==Some`, `(["s3"])==None`; `toggle_ops(["s1","s3"]) == [AddMembers{id, ["s3"]}]`; `toggle_ops(["s1"]) == [RemoveMembers{id, ["s1"]}]`.
  - `dialog_rows_are_flat_sorted_with_folder_and_target`: sessions `Web` in folder `prod`, `api` at root → names `["api","Web"]`, subtitle of `Web` == `"prod  Connect SSH to web.example:22"` (use the host/port you set).
  - `the_notice_prefers_availability_then_broken_then_conflicts` with a legacy manager (`SessionManager::load(tmp/sessions.json)` with one session) → `Some("Groups are available once sessions are kept as files.")`; folder manager + groups dir holding `groups-PC.nxgroups` → `Some("Conflict copy of groups: groups-PC.nxgroups")`.
  Build managers with `SessionManager::open_storage(tmp/Sessions, tmp/sessions.json)` in a `tempfile::tempdir()`.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app groups::model` — Expected: compile error (module/items missing).
- [ ] **Step 3: Implement** the items above. `groups/mod.rs` also gets `report` (look the root up with `window.root::<Root>()` and call `Root::show_toast(err.to_string().into(), ToastKind::Error, Duration::from_secs(4), cx)`), with the other submodules declared as they are created.
- [ ] **Step 4: Run** the same command — Expected: 7 passed.
- [ ] **Step 5: Commit** `feat(app): session groups: sidebar and dialog rows, membership`.

### Task 2: Picks kept across searches

**Files:**
- Create: `crates/nexus-app/src/groups/picks.rs` (tests inside)

**Interfaces:**
- Produces: `#[derive(Clone, Debug, Default)] pub struct Picks { picked: BTreeSet<String>, cursor: usize, anchor: Option<usize> }` with
  - `pub fn new(picked: impl IntoIterator<Item = String>) -> Picks`
  - `pub fn picked(&self) -> &BTreeSet<String>`, `pub fn count(&self) -> usize`, `pub fn cursor(&self) -> usize`, `pub fn is_picked(&self, id: &str) -> bool`
  - `pub fn new_search(&mut self)` — cursor to 0, anchor cleared, picks kept.
  - `pub fn move_by(&mut self, delta: i32, shown: &[String])` — moves the cursor (clamped), clears the anchor (plain ↑/↓ and Ctrl+↑/↓).
  - `pub fn toggle(&mut self, row: usize, shown: &[String])` — flips that row's id, puts the cursor there (click, Ctrl+click, Space, Ctrl+Space).
  - `pub fn extend_by(&mut self, delta: i32, shown: &[String])` — Shift+↑/↓: the anchor is set at the cursor on the first extend; after moving, every row between anchor and cursor is ticked (rows left behind when shrinking are unticked only if this extend ticked them — keep a `BTreeSet<String>` of ids ticked by the current run).
  - `pub fn pick_all(&mut self, shown: &[String])` — Ctrl+A: ticks every shown id.
  `shown` is the list of session ids of the visible rows, in order. The palette's `palette/selection.rs` is row-indexed and cannot hold ids across searches; Task 2 is its id-keyed sibling, not a wrapper.

- [ ] **Step 1: Write the failing tests:** `picks_survive_a_new_search` (pick "a" in `["a","b"]`, `new_search`, shown `["b"]`, `count()==1`, `is_picked("a")`); `toggle_flips_and_moves_the_cursor`; `shift_extends_and_shrinks_its_own_run` (shown a..d, cursor 0, `extend_by(2)` → a,b,c picked; `extend_by(-1)` → c unpicked, a,b stay; a pick made before the run by `toggle` is never unpicked by the run); `ctrl_a_ticks_every_shown_row_only`; `the_cursor_stays_inside_the_list` (empty list, `move_by(1)` → 0).
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app groups::picks` — Expected: compile error.
- [ ] **Step 3: Implement** `Picks`.
- [ ] **Step 4: Run** — Expected: 5 passed.
- [ ] **Step 5: Commit** `feat(app): session groups: checklist picks kept across searches`.

### Task 3: The group dialog

**Files:**
- Create: `crates/nexus-app/src/groups/dialog.rs` (gpui tests in `#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: Task 1 `dialog_rows`, `row_matches`; Task 2 `Picks`; `nexus_core::groups::{name_problem, edit_ops, GroupOp}`; `Workspace::{groups, apply_group_ops, sessions}`.
- Produces:
  - `pub enum GroupDialogMode { New { preset: Vec<String> }, Edit { id: String, focus_name: bool } }`
  - `pub struct GroupDialog` with `pub fn open(workspace: &Workspace, mode: GroupDialogMode, window: &mut Window, cx: &mut App)`.
  - On open it calls `ws.groups().lock().reload()` (spec §4.3). Edit of an id that no longer exists after the reload: do not open; `groups::report(&GroupsError::Gone(name), …)` with the name from before the reload.
- Layout and behaviour (copy `nexus/snippet_dialogs.rs::SnippetEditor`: `open_modal`, `close_modal_view`, `dialog_layer(app_dialog(AppDialogSpec{..}, body, actions, footer_leading, cx))`, `text_field`, `app_button(..).primary().enabled(..)`; checkbox = `widgets::field::checkbox(id, checked)`; search change subscription as `sessions/dialog.rs:329-334`):
  - Title `New Group` / `Edit Group`; fields `Name`, `Search`; scrolling checklist of the `row_matches` rows (debug selectors `group-dialog-row-{i}`, `group-dialog-name`, `group-dialog-search`, `group-dialog-count`, `group-dialog-error`, `group-dialog-ok`); footer leading `N selected` (shown always, `0 selected` included); actions `Cancel` and `Create` (New) / `Save` (Edit).
  - Keys in the dialog: ↑/↓, Ctrl+↑/↓ → `move_by`; Shift+↑/↓ → `extend_by`; Space and Ctrl+Space (when the search box is not the focus for Space; Ctrl+Space always) → `toggle(cursor)`; Ctrl+A when the search box is empty or the list has focus → `pick_all`; Enter → OK when enabled; Esc → Cancel. Click and Ctrl+click on a row → `toggle(row)`.
  - Name error line under `Name`: `name_problem(&groups, name, except_id)` text when the name is non-empty and taken (`A group with this name already exists.`); OK disabled when the name is blank or taken.
  - New: `preset` ids (unknown ones dropped) start ticked. OK → `apply_group_ops(&[GroupOp::Create { name, sessions: picked in dialog_rows order }])`.
  - Edit: picks start as the group's members known to this PC; OK → `edit_ops(&before, name, &picked, &shown_ids)` where `before` is the group at open and `shown_ids` = every id in `dialog_rows` (all known sessions). Empty ops close without writing (stage A returns `Ok` and writes nothing).
  - An `Err` from `apply_group_ops` stays in the dialog on the error line (`group-dialog-error`) and the dialog stays open; `Ok` closes it and calls `window.refresh()`.

- [ ] **Step 1: Write the failing gpui tests** (pattern: `snippet_dialogs.rs:336-401` `click(selector)` + `top_modal::<GroupDialog>`; workspace from `test_support::root_window`; create sessions through `ws.sessions().lock().unwrap().create_session(..)`; if the test workspace is not in folder mode, use `root_window_with` to prepare a `Sessions` folder and ledger a ruling):
  - `create_saves_ticks_hidden_by_the_search`: sessions `kng1-app01`, `kng1-db01`, `web`; open New; tick `kng1-app01`; search `web`; tick `web`; `group-dialog-count` text == `2 selected`; name `kng1`; click OK → `ws.groups()` has `kng1` with members `[kng1-app01 id, web id]`; no modal left.
  - `a_taken_name_disables_create`: existing group `Prod`; type ` prod ` → error line text `A group with this name already exists.` and clicking OK leaves the modal open and the group count at 1.
  - `editing_keeps_members_this_pc_does_not_know`: group `g` created via `apply_group_ops` with `[known id, "sess_elsewhere"]`; open Edit; untick nothing, tick another known session; Save → members contain `"sess_elsewhere"`, the known id, the new id.
  - `editing_without_changes_writes_nothing`: modified time / bytes of `groups.nxgroups` unchanged after open Edit + Save.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app groups::dialog` — Expected: compile error.
- [ ] **Step 3: Implement** `GroupDialog`.
- [ ] **Step 4: Run** — Expected: 4 passed.
- [ ] **Step 5: Commit** `feat(app): session groups: New/Edit Group dialog`.

### Task 4: Groups in the Terminal sidebar (display, collapse, switch tab)

**Files:**
- Create: `crates/nexus-app/src/groups/sidebar.rs` (gpui tests inside)
- Modify: `crates/nexus-app/src/shell/sidebar.rs`, `crates/nexus-app/src/shell/root.rs`, `crates/nexus-app/src/nexus/view.rs`

**Interfaces:**
- Consumes: Task 1 `sidebar_model`, `notice`, `TabRow`.
- Produces:
  - `NexusView::strip_tabs(&self) -> Vec<TabRow>` (left pane then right, from `Tabs::left()/right()`).
  - `pub fn activate(&mut self, session: SessionId, window: &mut Window, cx: &mut Context<Self>)` on `NexusView` — the existing private `select` made public under this name (keep callers compiling).
  - Root field `group_collapsed: HashSet<String>` (group ids; `"__others"` for `Lainnya`), not persisted; all expanded by default.
  - `pub fn render_group_section(root: &Root, p: &AppPalette, cx: &mut Context<Root>) -> AnyElement` in `groups/sidebar.rs`.
  - `render_sidebar` gains a trailing parameter `groups: Option<AnyElement>`, placed right after the Terminal item inside a `flex_1` vertically scrolling container (id `sidebar-groups`), before File Explorer. Root passes `Some(..)` only when `current == Page::Nexus && !is_compact(width)`.
- Section content, top to bottom: the `notice` line if any (debug selector `groups-notice`; when the notice is the availability text, nothing else follows); one header row per group (`group-row-{id}`: ▾/▸, name, count) followed, when expanded, by its tab rows (`group-tab-{id}-{session}`); `Lainnya` (`group-row-__others`) only when `others` is not empty; `+ New Group` row (`group-new`). Clicking a header toggles collapse; clicking a tab row calls `NexusView::activate`; clicking `+ New Group` opens `GroupDialog` New with an empty preset. The row look follows `nav_item_look` (indent tab rows under the header).

- [ ] **Step 1: Write the failing gpui tests:**
  - `groups_and_others_show_under_terminal`: sessions s1, s2, s3 open as tabs; group `app` {s1, s2}; render → `group-row-<id>` exists with text containing `app` and `2`; `group-tab-<id>-<s1 session>` exists; `group-row-__others` exists with s3's tab under it.
  - `clicking_a_tab_row_switches_to_it`: two tabs, the second active; click the first's row → `NexusView` active session is the first.
  - `clicking_a_group_collapses_it`: click header → its tab rows are gone; click again → back.
  - `groups_are_hidden_off_the_terminal_page_and_when_compact`: switch to File Explorer → no `group-new`; back to Terminal with the sidebar width set below the compact limit → no `group-new`.
  - `the_old_sessions_file_shows_only_the_notice`: root prepared with a legacy `sessions.json` (`root_window_with`) → `groups-notice` text `Groups are available once sessions are kept as files.` and no `group-new`.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app groups::sidebar` — Expected: compile error.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — Expected: 5 passed; then `cargo test -j 2 -p nexus-app shell::` — Expected: no failures (sidebar signature change).
- [ ] **Step 5: Commit** `feat(app): session groups in the Terminal sidebar`.

### Task 5: Sidebar actions: open members, group and tab menus

**Files:**
- Modify: `crates/nexus-app/src/groups/sidebar.rs` (tests inside)

**Interfaces:**
- Consumes: Task 1 `members_to_open`, `toggle_ops`; Task 3 `GroupDialog::open`; Task 4 rows; `NexusView::open_profile`; `open_many_prompt`, `app_confirm`, `ConfirmSpec`; `show_popup_menu`, `MenuItem`; `groups::report`.
- Produces: `fn open_members(root: &mut Root, group_id: &str, window: &mut Window, cx: &mut Context<Root>)` used by double-click and `Open all`.
- Behaviour:
  - Double-click a group header (`click_count >= 2`, as `sessions/dialog.rs:757`) → `open_members`: ids from `members_to_open`, nothing when empty; more than ten → `app_confirm(ConfirmSpec::new(title, msg).confirm_label("Open").icon(IconName::PlayArrow))` from `open_many_prompt(n)`; each id via `NexusView::open_profile` (left pane). A double-click must not leave the group collapsed (the first click of the pair toggles; the second restores it).
  - Right-click a group header → `Open all` (enabled when `members_to_open` is not empty), `Rename…` (Edit, `focus_name: true`), `Edit sessions…` (Edit, `focus_name: false`), divider, `Delete…` (danger) → `app_confirm` with `Delete group "<name>"? Its sessions are not deleted.`, `.danger()`, confirm label `Delete` → `apply_group_ops(&[GroupOp::Delete { id }])`.
  - Right-click a tab row under a real group → `Remove from group` → `RemoveMembers { id, sessions: [profile_id] }`; the tab stays open. Not offered under `Lainnya`.
  - Right-click `+ New Group` → `New group…`, `Save open tabs as group…` (New with preset = profile ids of `strip_tabs()`, deduplicated, strip order).
  - Every group-changing entry is disabled while `notice` is `Some` (broken file, `load_error`); any `Err` goes to `groups::report`; after any result call `window.refresh()` so the sidebar re-reads `ws.groups()`.

- [ ] **Step 1: Write the failing gpui tests** (right-click + `popup-menu-row-{i}` as `terminal/find.rs:500-503`; double click by `simulate_click` with `click_count: 2` or two clicks per the `explorer/page.rs:696` test, whichever the existing tests use):
  - `double_click_opens_unopened_members_in_the_left_pane`: group {s1, s2, s3}, s1 open → after double-click, three tabs, the two new ones in the left pane.
  - `opening_more_than_ten_asks_first`: group of 11 unopened sessions → `modal_count` grows by one and no tab is opened until the confirm is accepted.
  - `remove_from_group_keeps_the_tab`: → group members lose s1; the tab of s1 still open and now under `Lainnya`.
  - `delete_asks_and_keeps_sessions`: confirm → group gone; session count unchanged.
  - `a_group_deleted_elsewhere_is_reported_and_dropped`: delete the group by writing `{"format":"nxgroups","version":1,"groups":[]}` to the file; use `Remove from group` on the stale row → an error toast containing `was deleted elsewhere.`; after the next render no `group-row-<id>`.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app groups::sidebar` — Expected: the 5 new tests fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — Expected: 10 passed.
- [ ] **Step 5: Commit** `feat(app): session groups: open members and the sidebar menus`.

### Task 6: `Add to group…` in the tab menu

**Files:**
- Modify: `crates/nexus-app/src/groups/sidebar.rs` (shared builder), `crates/nexus-app/src/nexus/view.rs` (`tab_menu`, tests in view.rs's test module)

**Interfaces:**
- Produces: `pub fn add_to_group_items(workspace: &Workspace, sessions: Vec<String>) -> Vec<MenuItem>` in `groups/sidebar.rs`: one `Action` per group from `ws.groups()` (label = group name, icon `IconName::Check` when `membership == All`, none otherwise; click → `apply_group_ops(&toggle_ops(..))`, `report` on `Err`, `window.refresh()`), then `Divider`, then `New group…` (opens `GroupDialog` New with `preset = sessions`). Group actions are disabled while `notice` is `Some`; `New group…` too.
- Ruling to ledger at the start of this task: the menu widget has no submenus (`widgets/menu.rs` `MenuItem` = `Action | Divider`), so the spec's `Add to group ▸` becomes an entry `Add to group…` that opens a second popup at the same position with `add_to_group_items`. Cost if wrong: one extra click; a real submenu can replace it later without touching the builder.
- `tab_menu`: after `Close Other Tabs`' divider group, add `Add to group…` (`IconName` for a folder/group icon of your choice from existing assets) only when `ws.sessions().lock().uses_folder()`.

- [ ] **Step 1: Write the failing gpui tests** in `nexus/view.rs` tests:
  - `the_tab_menu_adds_the_session_to_a_group`: group `app` {}; right-click the tab of s1; click `Add to group…`; the second popup's first row is `app`; click it → `app` members == [s1]; open again → that row has the check icon (assert via `membership` on the data, not pixels) and clicking it removes s1.
  - `the_tab_menu_has_no_group_entry_in_the_old_file_mode`: legacy root → no menu row labelled `Add to group…` (read labels of the open popup).
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app nexus::view::tests::the_tab_menu` — Expected: 2 failures.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — Expected: 2 passed.
- [ ] **Step 5: Commit** `feat(app): session groups: Add to group in the tab menu`.

### Task 7: Session Manager entries, reload, deletes; README

**Files:**
- Modify: `crates/nexus-app/src/sessions/menus.rs`, `crates/nexus-app/src/sessions/dialog.rs` (tests in its test module), `README.md`

**Interfaces:**
- Consumes: Task 6 `add_to_group_items`; Task 3 `GroupDialog::open`.
- Changes:
  - `MenuEntryKind::AddToGroup` (label `Add to group…`, not `single_only`, not danger), listed for `MenuTarget::Session` after the open/connect entries; wired in `is_wired`. `menu_items` drops it when `!uses_folder()`.
  - `SessionsDialog` keeps a `workspace: Workspace` clone (it is built from one in `new`). `run_menu(AddToGroup)` → second popup with `add_to_group_items(ws, selected)` where `selected = list.selected_sessions(m)` when `list.is_multi()`, else the clicked row's session.
  - On open (next to `lock(&sessions).reload()` at `dialog.rs:326`): `workspace.groups().lock().reload()`.
  - Deletes: collect the session ids that go away before deleting — `ItemRef::Session(id)` → `[id]`; `ItemRef::Folder(id)` → `m.sessions_in_folder(id, true)` ids; `finish_delete_many` → its ids. After a successful delete call `workspace.apply_group_ops(&[GroupOp::RemoveEverywhere { sessions }])` and ignore its `Err` (an unavailable or broken groups file must not turn a done delete into an error; ids left behind are ignored on use).
  - README: in the owner-features place (next to `**Layout (the owner's, not Dart's):**`, README.md ~115) add a short **Session groups (not in Dart)** paragraph: `groups.nxgroups` in the sessions folder, sidebar under Terminal, `+ New Group`, `Add to group…` in the tab menu and the Session Manager, double-click opens a group's sessions; broadcast to groups comes in stage C.

- [ ] **Step 1: Write the failing gpui tests** in `sessions/dialog.rs` tests (menu rows as at `dialog.rs:1820-1822`):
  - `add_to_group_takes_every_selected_session`: two sessions multi-selected; `Add to group…` → `app` → both members.
  - `deleting_a_folder_removes_its_sessions_from_groups`: folder `prod` with s1, s2; group {s1, s2, s3}; delete folder → group == {s3}.
  - `a_broken_groups_file_does_not_block_deletes`: write `{not json` to `groups.nxgroups`; delete s1 → s1 gone; file bytes unchanged.
  - `opening_the_sessions_dialog_reads_groups_again`: after `ws.groups()` was read, write a group to the file from outside; open the dialog → `ws.groups().lock().groups()` lists it.
- [ ] **Step 2: Run** `cargo test -j 2 -p nexus-app sessions::dialog` — Expected: the 4 new tests fail (or do not compile).
- [ ] **Step 3: Implement**, then the README paragraph.
- [ ] **Step 4: Run** `cargo test -j 2 -p nexus-app sessions::` — Expected: all pass.
- [ ] **Step 5: Commit** `feat(app): session groups in the Session Manager; README`.

## Final checks

- [ ] `cargo clippy -j 2 -p nexus-app --all-targets` — Expected: no warnings from files this plan touched.
- [ ] `cargo test -j 2 -p nexus-app --no-fail-fast` — Expected: all pass except the known timing-flaky `runbook::run_tests::a_held_or_repeated_enter_sends_once`, which must then pass alone. If the machine runs out of memory, run per module (`groups::`, `nexus::`, `sessions::`, `shell::`) and say so.
