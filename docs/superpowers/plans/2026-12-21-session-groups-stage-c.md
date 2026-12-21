# Session Groups Stage C Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A group picked in the sidebar filters the tab strip and becomes the broadcast target; the Command Pane node picker can target one or several groups; Nexus Notebook (Runbook) `Synced` cells follow.

**Architecture:** `nexus-core::broadcast::Selection` learns a `Groups` target keyed by group ids; the app turns ticked group ids into tab ids (`groups::model::group_tabs`) and hands them to `Selection` through a `TabSets` view of the strips. `NexusView` owns the sidebar choice (`TabFilter`); it hides tabs through `Tabs::set_hidden`, and setting the filter also sets the broadcast target. The sidebar (Root) only calls `NexusView::set_filter` and reads `NexusView::filter`.

**Tech Stack:** Rust, gpui-pre 0.3.10, gpui-component 0.8.1; crates `nexus-core`, `nexus-app`.

**Spec:** `docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md` (§5.1, §7; stages A and B are done on branch `session-groups`).

## Global Constraints

- Builds: `CARGO_TARGET_DIR=C:/Dev/projects/nexus_fx-rs/target`, `-j 1`, one cargo command at a time, no `cargo fmt`, no `cargo clean`.
- Tests never touch `%USERPROFILE%\.nexus_fx`, `%USERPROFILE%\.nexus_fx-rs`, `<Documents>\NexusFX` or the OneDrive sessions folder: gpui tests use `shell::root::test_support::root_window`, core tests temp dirs.
- gpui tests that open tabs call `cx.executor().allow_parking()` and close every tab at the end (`v.close_all(cx)` then `run_until_parked`).
- Copy (exact): empty filtered strip `No open tabs in <name>. Double-click the group to open its sessions.`; no target `No connected SSH sessions in the selected groups to send command.`; pane label `group <name>` (one group) or `<n> groups`.
- `Groups` target never turns into `All` by itself; unticking the last group is `None` (`Selection::clear`).
- Dart-parity code paths for `All`/`Left`/`Right`/custom keep their current behaviour and tests.
- Plan decision (not in the spec, ledger it as a ruling if it bites): when opening a tab outside the filter sends the filter back to `Terminal`, the broadcast target is **not** changed (only a sidebar choice by the person changes it; widening a group target to `All` silently would send commands to tabs nobody picked).

## Review Focus

1. Active tab hidden by a new filter while the terminal has keyboard focus: the pane must show (and keys go to) a visible tab, never a hidden one. Test in Task 3 (`hiding_the_active_tab_moves_to_the_first_shown`) and Task 4 (`picking_a_group_shows_a_member_in_each_pane`).
2. A ticked group deleted on another PC, or `groups.nxgroups` unreadable, while the target is `Groups`: deleted groups drop out of the target (none left → `None`), an unreadable file keeps the target and sends nothing. Test in Task 4 (`a_group_deleted_elsewhere_leaves_the_target`).
3. The same session in two ticked groups, or two tabs of one session: each tab gets the command once. Test in Task 2 (`group_tabs_has_no_duplicates_and_keeps_strip_order`).
4. Ctrl+Tab / Alt+1..9 with a filter on must not land on a hidden tab. Test in Task 3 (`next_and_numbers_skip_hidden_tabs`).
5. A filter set to a group that is then deleted from the sidebar menu: the strip shows all tabs again and the target is `None`, not `All`. Test in Task 4 (`deleting_the_picked_group_shows_every_tab`).

---

### Task 1: `Selection` with a `Groups` target (core)

**Files:**
- Modify: `crates/nexus-core/src/broadcast.rs`
- Modify (call sites only, behaviour unchanged): `crates/nexus-app/src/nexus/command_pane.rs`, `crates/nexus-app/src/nexus/view.rs`

**Interfaces:**
- Produces:
  - `BroadcastTarget::Groups` (new variant, last).
  - `pub struct TabSets<'a> { pub left: &'a [SessionId], pub right: &'a [SessionId], pub grouped: &'a [SessionId] }` — `grouped` = tabs of the ticked groups, strip order, no duplicates (empty unless the target is `Groups`).
  - `Selection::selected(&self, t: &TabSets) -> Vec<SessionId>`, `targets(&self, t: &TabSets, split: bool)`, `toggle(&mut self, id, t: &TabSets)`, `prune(&mut self, t: &TabSets)` (signatures change from `(left, right)` to `&TabSets`).
  - `Selection::groups(&self) -> &BTreeSet<String>`, `pick_group(&mut self, id: &str)` (only that group), `toggle_group(&mut self, id: &str)`, `pick_only(&mut self, ids: HashSet<SessionId>)` (custom set, `clear()` when empty), `retain_groups(&mut self, exists: impl Fn(&str) -> bool)`.

- [ ] **Step 1: Write the failing tests** in `broadcast.rs` `mod tests`:

```rust
fn sets<'a>(l: &'a [SessionId], r: &'a [SessionId], g: &'a [SessionId]) -> TabSets<'a> {
    TabSets { left: l, right: r, grouped: g }
}

#[test]
fn a_group_target_sends_to_its_tabs_with_or_without_a_split() {
    let (l, r, g) = (ids(&[1, 2]), ids(&[3]), ids(&[2, 3]));
    let mut s = Selection::default();
    s.pick_group("grp_a");
    assert_eq!(s.target(), BroadcastTarget::Groups);
    assert_eq!(s.targets(&sets(&l, &r, &g), true), ids(&[2, 3]));
    assert_eq!(s.targets(&sets(&l, &r, &g), false), ids(&[2, 3]));
}

#[test]
fn ticking_groups_adds_and_the_last_untick_is_none() {
    let mut s = Selection::default();
    s.toggle_group("a");
    s.toggle_group("b");
    assert_eq!(s.groups().iter().cloned().collect::<Vec<_>>(), ["a", "b"]);
    s.toggle_group("a");
    s.toggle_group("b");
    assert_eq!(s.target(), BroadcastTarget::Custom);
    assert!(s.selected(&sets(&ids(&[1]), &[], &[])).is_empty(), "None, not All");
}

#[test]
fn a_group_target_with_no_open_tab_stays_groups() {
    let mut s = Selection::default();
    s.pick_group("a");
    s.prune(&sets(&ids(&[1]), &[], &[]));
    assert_eq!(s.target(), BroadcastTarget::Groups);
}

#[test]
fn a_node_row_under_a_group_target_starts_from_its_tabs() {
    let (l, g) = (ids(&[1, 2, 3]), ids(&[2, 3]));
    let mut s = Selection::default();
    s.pick_group("a");
    s.toggle(SessionId(3), &sets(&l, &[], &g));
    assert_eq!((s.target(), s.selected(&sets(&l, &[], &[]))), (BroadcastTarget::Custom, ids(&[2])));
    assert!(s.groups().is_empty());
}

#[test]
fn all_none_and_gone_groups_clear_the_ticks() {
    let mut s = Selection::default();
    s.toggle_group("a");
    s.toggle_group("b");
    s.retain_groups(|id| id == "b");
    assert_eq!(s.groups().len(), 1);
    s.retain_groups(|_| false);
    assert_eq!(s.target(), BroadcastTarget::Custom);
    s.pick_group("a");
    s.select_all();
    assert!(s.groups().is_empty());
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j 1 -p nexus-core broadcast::`
Expected: compile errors (`TabSets`, `pick_group`, `BroadcastTarget::Groups` not found).

- [ ] **Step 3: Implement** in `broadcast.rs`: field `groups: BTreeSet<String>`; `selected` for `Groups` returns `t.grouped.to_vec()`; `targets` treats `Groups` like `Custom` (ignores `split`); `toggle` starts from `selected(t)` and clears `groups`; `prune` leaves a `Groups` target alone; `select_all`/`clear`/`pick_only` clear `groups`; `retain_groups` clears to `None` when no group is left. Move every existing test and app call site to `TabSets` (app passes `grouped: &[]` for now).

- [ ] **Step 4: Run the tests**

Run: `cargo test -j 1 -p nexus-core broadcast::` then `cargo test -j 1 -p nexus-app nexus::`
Expected: all pass (the old `nexus::` tests unchanged).

- [ ] **Step 5: Commit** `feat(core): broadcast Selection targets groups`

---

### Task 2: Filter and group-tab rules (app model)

**Files:**
- Modify: `crates/nexus-app/src/groups/model.rs`

**Interfaces:**
- Consumes: `TabRow { session, profile_id, title }`, `nexus_core::groups::Group`.
- Produces:
  - `#[derive(Clone, Debug, Default, PartialEq, Eq)] pub enum TabFilter { #[default] All, Group(String), Others }`
  - `pub fn group_tabs(ids: &BTreeSet<String>, groups: &[&Group], strip: &[TabRow]) -> Vec<SessionId>` — tabs whose profile is in any listed group, strip order, each tab once.
  - `pub fn hidden_tabs(filter: &TabFilter, groups: &[&Group], strip: &[TabRow]) -> HashSet<SessionId>` — `All`: none; `Group(id)`: tabs not in that group (a group that does not exist hides nothing); `Others`: tabs in any group.

- [ ] **Step 1: Write the failing tests** (`groups::model::tests`):
  - `group_tabs_has_no_duplicates_and_keeps_strip_order`: strip `[a#1, b, a#2, c]` (two tabs of `a`), groups `g1={a,b}`, `g2={b,c}`; `group_tabs({g1,g2})` == sessions of `[a#1, b, a#2, c]`; `group_tabs({g2})` == `[b, c]`; unknown id `{zz}` → empty.
  - `hidden_tabs_follows_the_filter`: same strip; `All` → empty; `Group(g1)` → `{c}`; `Others` with only `g1` existing → `{a#1, b, a#2}`; `Group("gone")` → empty.

- [ ] **Step 2: Run** `cargo test -j 1 -p nexus-app groups::model` — Expected: compile errors.
- [ ] **Step 3: Implement** both functions and `TabFilter`.
- [ ] **Step 4: Run** the same command — Expected: pass.
- [ ] **Step 5: Commit** `feat(app): group tab and filter rules`

---

### Task 3: Hidden tabs in `Tabs`

**Files:**
- Modify: `crates/nexus-app/src/nexus/tabs.rs`

**Interfaces:**
- Produces:
  - `Tabs::set_hidden(&mut self, hidden: HashSet<SessionId>)` — stores it; in each pane whose active tab is hidden, the first shown tab becomes active (none shown: active unchanged).
  - `Tabs::is_hidden(&self, s: SessionId) -> bool`
  - `Tabs::shown_tab(&self, pane: Pane) -> Option<&Tab>` — the active tab when shown, else `None`.
  - `next`/`prev`/`select_number` walk shown tabs only (`select_number(n)` = n-th shown tab).
- Indices everywhere else (`select`, `close`, `move_tab`, `position`, selectors `nexus-tab-{i}`) stay full-list indices.

- [ ] **Step 1: Write the failing tests** (`nexus::tabs::tests`):
  - `hiding_the_active_tab_moves_to_the_first_shown`: left `[1,2,3]` active 0; `set_hidden({1})` → active 1 (index of 2); `shown_tab(Left)` is session 2; `set_hidden({1,2,3})` → `shown_tab(Left) == None`.
  - `next_and_numbers_skip_hidden_tabs`: left `[1,2,3,4]`, hidden `{2,3}`, active 0; `next()` → session 4; `next()` → session 1; `select_number(2)` → session 4; `select_number(3)` → unchanged.
- [ ] **Step 2: Run** `cargo test -j 1 -p nexus-app nexus::tabs` — Expected: compile errors.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — Expected: pass, old tab tests too.
- [ ] **Step 5: Commit** `feat(app): tabs can be hidden`

---

### Task 4: `NexusView` filter, strip and broadcast target

**Files:**
- Modify: `crates/nexus-app/src/nexus/view.rs`, `crates/nexus-app/src/nexus/command_pane.rs`

**Interfaces:**
- Consumes: Tasks 1–3.
- Produces:
  - `NexusView::filter(&self) -> &TabFilter`
  - `NexusView::set_filter(&mut self, f: TabFilter, cx)` — sets the filter, then the target: `All` → `select_all`; `Group(id)` → `pick_group(id)`; `Others` → `pick_only(tabs of Others now)`; notifies.
  - private `refresh_filter(&mut self)` called at the top of `render` and from `command_targets`: reloads nothing (uses the in-memory `Groups`); a `Group` filter whose group is gone, or groups off/broken, becomes `All` (target untouched); computes `hidden_tabs` and calls `tabs.set_hidden`; when `groups.broken().is_none()`, `selection.retain_groups(|id| groups.get(id).is_some())`.
  - `open_tab`: after the tab opens, if the new session is hidden by the filter, the filter becomes `All` (target untouched, see Global Constraints).
  - `shown(pane)` uses `tabs.shown_tab`; `tab_list` skips hidden tabs (keeps `nexus-tab-{i}` with full indices; `tab_width` counts shown tabs); a `Group` filter with no shown tab in the left pane shows the empty-pane text `No open tabs in <name>. Double-click the group to open its sessions.` (right pane keeps its split text).
  - `command_pane.rs`: one helper `fn tab_sets(&self) -> (Vec<SessionId>, Vec<SessionId>, Vec<SessionId>)` builds left/right/grouped (grouped via `group_tabs(self.selection.groups(), …, &self.strip_tabs())`); every `Selection` call uses it. `send_command_pane` and `no_synced_target_text` use `selected groups` / `groups` for `Groups`.

- [ ] **Step 1: Write the failing gpui tests** (`nexus::view` tests; sessions `a1,a2,b1` with group `A={a1,a2}` via `ws.apply_group_ops`, tabs `a1,b1,a2` open):
  - `picking_a_group_shows_its_tabs_and_targets_it`: `set_filter(Group(A))` → `cx.debug_bounds("nexus-tab-1")` is `None` (b1 hidden), `nexus-tab-0`/`nexus-tab-2` shown; `selection.target() == Groups`; `command_targets()` (after marking nothing connected, use `selection.targets(&tab_sets)`) == `[a1, a2]`; `set_filter(All)` → all three shown and target `All`.
  - `picking_a_group_shows_a_member_in_each_pane`: active tab b1 → after `set_filter(Group(A))` the active terminal is a1's.
  - `opening_a_tab_outside_the_group_shows_every_tab`: filter `Group(A)`; `open_profile(b2)` → `filter() == All`, target still `Groups`.
  - `a_group_deleted_elsewhere_leaves_the_target`: tick `A` and `B` (`toggle_group`), delete `B` via `apply_group_ops`, render → `selection.groups() == {A}`; write a broken `groups.nxgroups` and `reload()` → groups unchanged and `command_targets()` empty.
  - `deleting_the_picked_group_shows_every_tab`: filter `Group(A)`, delete `A` → after a render `filter() == All`, every tab shown, `selection.target() == Custom` with nothing selected.
  - `an_empty_group_shows_the_hint`: group `C={}` → `set_filter(Group(C))` → the left pane shows the hint (assert via `cx.debug_bounds("nexus-empty-filter")`, a selector on that text).
  - In `command_pane` tests: `a_group_target_sends_only_to_its_tabs` (two tabs, one group of one, both connected as in `enter_sends_to_every_tab_and_clears_the_box`) → `sent` only on the member.
- [ ] **Step 2: Run** `cargo test -j 1 -p nexus-app nexus::` — Expected: compile errors, then the new tests fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -j 1 -p nexus-app nexus::` and `cargo test -j 1 -p nexus-app runbook::` — Expected: pass.
- [ ] **Step 5: Commit** `feat(app): the picked group filters the tab strip and is the broadcast target`

---

### Task 5: Sidebar picks the filter

**Files:**
- Modify: `crates/nexus-app/src/groups/sidebar.rs`, `crates/nexus-app/src/shell/sidebar.rs`, `crates/nexus-app/src/shell/root.rs`

**Interfaces:**
- Consumes: `NexusView::{filter, set_filter}`, `TabFilter`.
- Produces (behaviour):
  - Header row: the chevron is its own hit area `group-fold-{id}` (left press folds/unfolds); a left press elsewhere on the row picks `Group(id)` (`Others` for `__others`); double-click still unfolds and opens members, and picks the group.
  - Tab row `group-tab-{gid}-{session}`: picks that group (or `Others`), then activates the tab.
  - `Terminal` row: a press while the Terminal page shows sets `TabFilter::All` (in `Root::select_page` when `page == Page::Nexus`, also when already on it).
  - Picked row: the picked group's (or `Lainnya`'s) header gets the selected look (`nav_item_look(true, false, false, p)`); the `Terminal` nav item keeps its page look unchanged.
  - The `Delete…` and the deleted-elsewhere paths need nothing extra (Task 4's `refresh_filter`).

- [ ] **Step 1: Write the failing gpui tests** (`groups::sidebar::tests`):
  - `clicking_a_group_name_filters_and_the_chevron_only_folds`: click `group-row-{A}` → `view.filter() == Group(A)` and b1's strip tab hidden; click `group-fold-{A}` → folded, filter unchanged; click `Terminal` → `All`.
  - `clicking_a_tab_row_picks_its_group`: click `group-tab-{A}-{a2}` → filter `Group(A)`, active tab a2.
  - Update `double_clicking_a_folded_group_leaves_it_open` and the fold tests to press `group-fold-{id}` where they meant folding.
- [ ] **Step 2: Run** `cargo test -j 1 -p nexus-app groups::sidebar` — Expected: new tests fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -j 1 -p nexus-app groups:: shell::` — Expected: pass.
- [ ] **Step 5: Commit** `feat(app): the sidebar picks which tabs show`

---

### Task 6: Groups in the node picker, label, README

**Files:**
- Modify: `crates/nexus-app/src/nexus/command_pane.rs`, `README.md`

**Interfaces:**
- Consumes: Task 1 `toggle_group`, Task 2 `group_tabs`.
- Produces:
  - A **Groups** part above the node list in the picker (only when groups are on and at least one group exists): a caption `Groups`, then one row per group `command-group-{i}` (sorted by name): check icon when ticked, name, open-tab count (`group_tabs` of that group alone). A click calls `selection.toggle_group(id)` and **keeps the picker open** (several groups are ticked in a row).
  - The nodes button shows `group <name>` or `<n> groups` instead of the count while the target is `Groups`; tooltip `Select target nodes (<k> active)` unchanged.
  - README: in the session groups bullet, one sentence: picking a group in the sidebar shows only its tabs and makes it the broadcast target; the node picker can tick several groups.

- [ ] **Step 1: Write the failing gpui tests** (`nexus::command_pane` tests):
  - `ticking_two_groups_sends_to_their_union_once`: tabs t1(a), t2(b), t3(c); groups `G1={a,b}`, `G2={b,c}`; open picker, click `command-group-0` and `command-group-1` → picker still open; send `echo x` → each of t1,t2,t3 received it once.
  - `the_nodes_button_names_the_groups`: one group ticked → `view.read(|v| v.nodes_label())` == `Some("group G1")`; two → `Some("2 groups")`; target `All` → `None` (the button shows the count as today). `pub(crate) fn nodes_label(&self) -> Option<String>` is what the button draws.
  - `a_synced_cell_follows_the_group_target` (in `runbook::run_tests` style): target `Groups{G1}` → `synced_sessions()` == tabs of G1.
- [ ] **Step 2: Run** `cargo test -j 1 -p nexus-app nexus::command_pane runbook::` — Expected: fail.
- [ ] **Step 3: Implement**, README sentence.
- [ ] **Step 4: Run** the same — Expected: pass.
- [ ] **Step 5: Commit** `feat(app): broadcast to groups from the node picker`

---

## Final checks

- `cargo clippy -j 1 -p nexus-core -p nexus-app --all-targets` — Expected: no new warnings (the old `shortcuts.rs:434` stays).
- `cargo test -j 1 -p nexus-core` — Expected: all pass.
- `cargo test -j 1 -p nexus-app --no-fail-fast` — Expected: all pass.
