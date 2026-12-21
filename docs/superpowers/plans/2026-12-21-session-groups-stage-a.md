# Session groups, stage A (core) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Named groups of sessions, kept in `groups.nxgroups` in the sessions folder, with the rules of the design and no UI.

**Architecture:** A new `nexus-core/src/groups.rs` holds the model, reads and writes the file, and applies changes as operations on the latest file contents (read again before every save). Pure helpers turn ticked groups into open tabs and tell whether groups can be changed (`SessionManager` state). `Workspace` shares one `Groups` behind `Arc<Mutex<_>>` that follows the sessions folder.

**Tech Stack:** Rust, serde_json, tempfile (tests).

**Spec:** `docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md` (§4, §8 stage A, §9 core tests).

## Global Constraints

- `nexus-core` never depends on gpui or any UI crate.
- cargo with `-j 2`, one command at a time, no `cargo fmt`, no `cargo clean`.
- Tests use temp folders only (`tempfile`, `AppPaths::with_roots`); never `%USERPROFILE%\.nexus_fx`, `.nexus_fx-rs` or any `Documents\NexusFX`.
- Code, comments and commit messages in English; end commits with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- File name `groups.nxgroups`; JSON with two-space indent; root `"format": "nxgroups"`, `"version": 1`, `"groups": [...]`; each group `id`, `name`, `sessions`.
- Group ids `grp_<local micros>`, unique among the groups in the file.
- Unknown keys at the root and in each group survive a rewrite.
- A session id is never removed from a group except by an explicit operation (§4.4).
- Texts (exact): `A group with this name already exists.` / `The group "<name>" was deleted elsewhere.` / `groups.nxgroups cannot be read: <reason>` / `Groups are available once sessions are kept as files.`

## Review Focus

- A file a person edited in Notepad: UTF-8 BOM and CRLF are read fine; a whitespace-only file is zero groups and writable — Task 1.
- A file from a newer app (`version` other than 1) or with two groups of the same `id` is treated as unreadable and never overwritten — Task 1.
- Saving one group keeps ids of sessions this PC does not know in every group, including the one saved — Task 2.
- Names differing only by case or outer spaces collide; renaming a group to its own name in another case is allowed — Task 2.
- The `.tmp` left by an interrupted write is not reported as a OneDrive conflict copy; `groups-PC.nxgroups` and `groups (1).nxgroups` are — Task 1.

---

### Task 1: Model and reading `groups.nxgroups`

**Files:**
- Create: `crates/nexus-core/src/groups.rs`
- Modify: `crates/nexus-core/src/lib.rs` (`pub mod groups;`)
- Test: `crates/nexus-core/tests/groups.rs`

**Interfaces:**
- Produces:
  - `pub const GROUPS_FILE: &str = "groups.nxgroups";`
  - `#[derive(Clone, Debug, PartialEq)] pub struct Group { pub id: String, pub name: String, pub sessions: Vec<String>, extra: serde_json::Map<String, Value> }` (`extra` private: unknown keys of the group)
  - `pub struct Groups` with `pub fn load(folder: &Path) -> Groups`, `pub fn reload(&mut self)`, `pub fn folder(&self) -> &Path`, `pub fn groups(&self) -> Vec<&Group>` (sorted by lowercase name, then id), `pub fn get(&self, id: &str) -> Option<&Group>`, `pub fn broken(&self) -> Option<&str>` (the full `groups.nxgroups cannot be read: …` text), `pub fn conflicts(&self) -> &[String]` (file names, sorted)

- [ ] **Step 1: Write the failing tests** in `tests/groups.rs` (helper `fn folder() -> TempDir`, `fn write(dir, text)`):
  - `a_missing_file_is_no_groups`: `load` on an empty folder → `groups().is_empty()`, `broken() == None`, `conflicts().is_empty()`.
  - `groups_are_read_and_sorted_by_name`: file with groups `"b-app"` (`grp_2`, sessions `["s2","s1","s2"]`) and `"A-db"` (`grp_1`) → names `["A-db", "b-app"]`; `get("grp_2").unwrap().sessions == ["s2", "s1"]` (duplicates dropped, order kept).
  - `notepad_files_are_read`: same JSON with a leading `\u{feff}` and `\r\n` line ends → 2 groups, not broken; a file of `"  \r\n"` → no groups, not broken.
  - `an_unreadable_file_is_reported`: for each of `{not json`, `{"format":"other","version":1,"groups":[]}`, `{"format":"nxgroups","version":2,"groups":[]}`, two groups with `"id":"grp_1"`, a group whose `sessions` is a string → `groups().is_empty()` and `broken().unwrap().starts_with("groups.nxgroups cannot be read: ")`.
  - `conflict_copies_are_listed`: files `groups.nxgroups`, `groups-PC.nxgroups`, `groups (1).nxgroups`, `groups.nxgroups.tmp`, `other.nxgroups`, `a.nxsh` → `conflicts() == ["groups (1).nxgroups", "groups-PC.nxgroups"]` (case-insensitive match of `groups*.nxgroups`, excluding `groups.nxgroups` itself).
  - `reload_sees_changes_made_outside`: load, overwrite the file with one more group, `reload()` → the new group is there.

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j 2 -p nexus-core --test groups`
Expected: FAIL to compile (`nexus_core::groups` missing).

- [ ] **Step 3: Implement `groups.rs` reading**

Parse as `serde_json::Value` after stripping a leading BOM; validate by hand (root object, `format == "nxgroups"`, `version == 1`, `groups` array; each group an object with non-empty string `id`, string `name`, array of strings `sessions`; ids unique) and keep the root's other keys and each group's other keys in private maps. Any failure sets `broken` and leaves no groups; an I/O error other than not-found does too. Whitespace-only is zero groups.

- [ ] **Step 4: Run the tests**

Run: `cargo test -j 2 -p nexus-core --test groups`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core/src/groups.rs crates/nexus-core/src/lib.rs crates/nexus-core/tests/groups.rs
git commit -m "feat(core): session groups: the groups.nxgroups file and reading it"
```

### Task 2: Changing groups with operations

**Files:**
- Modify: `crates/nexus-core/src/groups.rs`
- Test: `crates/nexus-core/tests/groups.rs`

**Interfaces:**
- Consumes: Task 1's `Groups`, `Group`, `GROUPS_FILE`.
- Produces:
  - `#[derive(Clone, Debug, PartialEq)] pub enum GroupOp { Create { name: String, sessions: Vec<String> }, Rename { id: String, name: String }, AddMembers { id: String, sessions: Vec<String> }, RemoveMembers { id: String, sessions: Vec<String> }, RemoveEverywhere { sessions: Vec<String> }, Delete { id: String } }`
  - `#[derive(Clone, Debug, PartialEq, Eq)] pub enum GroupsError { NameEmpty, NameTaken, Gone(String), Unavailable(String), Io(String) }` with `Display`: `Enter a name for the group.` / `A group with this name already exists.` / `The group "<name>" was deleted elsewhere.` / the text as given / `groups.nxgroups cannot be saved: <reason>`
  - `impl Groups { pub fn apply(&mut self, ops: &[GroupOp]) -> Result<Vec<String>, GroupsError> }` → ids of the groups created, in op order
  - `pub fn name_problem(groups: &[&Group], name: &str, except_id: Option<&str>) -> Option<GroupsError>` (`NameEmpty` / `NameTaken`)
  - `pub fn edit_ops(before: &Group, name: &str, picked: &BTreeSet<String>, shown: &HashSet<String>) -> Vec<GroupOp>`

- [ ] **Step 1: Write the failing tests**
  - `create_writes_the_file`: `apply(&[Create { name: " kng1-app ", sessions: ["s1","s2"] }])` → returns one id starting with `grp_`; the file parses with `format "nxgroups"`, `version 1`, one group named `kng1-app` (trimmed); text is two-space indented (`"\n  \"format\""` present).
  - `names_collide_without_case_or_spaces`: with `kng1-app` saved, `Create { name: "KNG1-APP " }` → `Err(NameTaken)` and the file is unchanged; `Create { name: "  " }` → `Err(NameEmpty)`; `Rename { id: <kng1-app>, name: "KNG1-App" }` → `Ok`.
  - `changes_apply_to_the_latest_file`: load A and B (two `Groups` on one folder); A creates `g` with `["s1"]`; B (not reloaded) applies `AddMembers { id: g, ["s2"] }` → `Ok`; A applies `AddMembers { id: g, ["s3"] }` → file has `["s1","s2","s3"]`.
  - `a_group_deleted_elsewhere_stays_deleted`: A creates `g` named `web`; B loads; A deletes it; B's `Rename { id: g, "web2" }` → `Err(Gone("web".into()))` (name known before reading again); file has no groups; `Delete` of a missing id → `Ok`.
  - `unknown_sessions_and_keys_survive`: file written by hand with group `x` (`sessions ["gone-1","s1"]`, extra key `"color":"red"`) and root key `"note":1`; `AddMembers { id: x, ["s2"] }` → file still has `"gone-1"`, `"color":"red"`, `"note":1`.
  - `remove_everywhere_drops_sessions_from_all_groups`: two groups both holding `s1` → `RemoveEverywhere { ["s1"] }` → neither holds it, other members stay.
  - `nothing_is_written_when_an_op_fails`: `[Create { "a" }, Rename { id: "nope", "b" }]` → `Err(Gone("nope".into()))`, no `a` on disk.
  - `a_broken_file_is_never_overwritten`: write `{not json`; `apply(&[Create { "a" }])` → `Err(Unavailable(_))`; bytes on disk unchanged.
  - `edit_ops_only_touch_what_the_dialog_showed`: `before` = `{ id: g, name: "web", sessions: ["s1","s2","gone"] }`, `shown = {s1,s2,s3}`, `picked = {s2,s3}`, name `"web"` → `[AddMembers { g, ["s3"] }, RemoveMembers { g, ["s1"] }]` (no `gone`, no `Rename`); name `"web-2"` adds `Rename { g, "web-2" }` first; nothing changed → `[]`.

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j 2 -p nexus-core --test groups`
Expected: FAIL to compile (`GroupOp`, `apply` missing).

- [ ] **Step 3: Implement**

`apply`: remember the names of known groups, `reload()`; if `broken` → `Unavailable(text)`; apply the ops in order on a copy (names checked against the copy as it stands, ids from `grp_{Local::now().timestamp_micros()}` bumped until unused, new groups appended in file order, `AddMembers` skips ids already present); on the first error return it with nothing written; else serialize with `serde_json::to_string_pretty` (root: `format`, `version`, `groups`, then the kept root keys; group: `id`, `name`, `sessions`, then its kept keys) and `crate::fsio::write_atomic` to `folder/GROUPS_FILE` (I/O error → `Io`). `edit_ops` yields `Rename` (if the trimmed name differs), then `AddMembers` (picked − before, sorted), then `RemoveMembers` (before ∩ shown − picked, in `before` order), each only when non-empty.

- [ ] **Step 4: Run the tests**

Run: `cargo test -j 2 -p nexus-core --test groups`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core/src/groups.rs crates/nexus-core/tests/groups.rs
git commit -m "feat(core): session groups: operations applied to the latest file"
```

### Task 3: Open tabs of groups, and when groups can change

**Files:**
- Modify: `crates/nexus-core/src/groups.rs`
- Test: `crates/nexus-core/tests/groups.rs`

**Interfaces:**
- Consumes: Task 1's `Group`; `crate::workspace::SessionId`; `crate::sessions::manager::SessionManager` (`uses_folder()`, `load_error()`).
- Produces:
  - `pub fn tabs_of(groups: &[&Group], checked: &BTreeSet<String>, tabs: &[(SessionId, &str)]) -> Vec<SessionId>` — `tabs` are `(tab, profile id)` in strip order (left, then right)
  - `pub fn availability(m: &SessionManager) -> Result<(), GroupsError>` — `Unavailable("Groups are available once sessions are kept as files.")` when `!m.uses_folder()`; `Unavailable("Groups cannot be changed while the sessions cannot be read.")` when `m.load_error().is_some()`

- [ ] **Step 1: Write the failing tests**
  - `ticked_groups_give_their_open_tabs_once_in_strip_order`: groups `a = [p1, p2]`, `b = [p2, p3]`; tabs `[(T1,"p3"), (T2,"p2"), (T3,"p1"), (T4,"p2"), (T5,"p9")]`; checked `{a,b}` → `[T1,T2,T3,T4]`; checked `{a}` → `[T2,T3,T4]`; checked `{"deleted"}` → `[]`; no tabs → `[]`. Tabs are `SessionId(1)`…`SessionId(5)` (`SessionId(pub u64)`).
  - `groups_wait_for_the_move_to_files`: `SessionManager::open_storage(folder, legacy)` with a legacy `sessions.json` written via `SessionManager::load(legacy)` + `create_session` → `availability(&m) == Err(Unavailable("Groups are available once sessions are kept as files."))`; with no legacy file → `Ok(())`.
  - `groups_do_not_change_while_sessions_cannot_be_read`: corrupt legacy file `{"version":1,"sessions":[{"id":"s1","na` → `Err(Unavailable(..cannot be read..))`. (A corrupt legacy file also means `!uses_folder()`; assert the `load_error` text wins: check `load_error` first.)

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j 2 -p nexus-core groups`
Expected: FAIL to compile.

- [ ] **Step 3: Implement `tabs_of` and `availability`** in `groups.rs`; `availability` checks `load_error()` before `uses_folder()`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -j 2 -p nexus-core groups`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core/src/groups.rs crates/nexus-core/tests/groups.rs
git commit -m "feat(core): session groups: open tabs of ticked groups, and when groups can change"
```

### Task 4: Groups in the Workspace, beside the session store

**Files:**
- Modify: `crates/nexus-core/src/workspace.rs`
- Test: `crates/nexus-core/tests/workspace.rs`, `crates/nexus-core/tests/session_manager_folder.rs`

**Interfaces:**
- Consumes: Tasks 1–3 (`Groups::load/folder/apply`, `availability`, `GroupOp`, `GroupsError`).
- Produces:
  - `impl Workspace { pub fn groups(&self) -> Arc<Mutex<Groups>> }` — loaded from `sessions().storage_folder()` at start; each call loads again from the current folder when it differs from `Groups::folder()`
  - `impl Workspace { pub fn apply_group_ops(&self, ops: &[GroupOp]) -> Result<Vec<String>, GroupsError> }` — `availability(&sessions)` first (lock sessions, release before locking groups), then `groups().apply(ops)`

- [ ] **Step 1: Write the failing tests**
  - In `tests/workspace.rs`: `groups_live_in_the_sessions_folder` (`#[tokio::test]`, `Env::new().start()`): `apply_group_ops(&[Create { "kng1", ["sess_local_default"] }])` → `Ok`; the file `sessions().lock().storage_folder().join("groups.nxgroups")` exists; `groups().lock().groups()` has `kng1`.
  - In `tests/workspace.rs`: `groups_are_off_while_sessions_are_in_the_old_file`: write a legacy `sessions.json` at `paths.legacy_sessions_file()` before `start()` (via `SessionManager::load` + `create_session`) → `apply_group_ops(&[Create { "a", [] }])` is `Err(Unavailable(..kept as files..))` and no `groups.nxgroups` exists anywhere under the temp dir.
  - In `tests/session_manager_folder.rs`: `the_session_store_leaves_groups_alone`: open the folder store, create a session, write `groups.nxgroups` with known bytes, then create, rename and delete sessions and `reload()` → bytes unchanged and `storage_warning() == None`.

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -j 2 -p nexus-core --test workspace groups` then `cargo test -j 2 -p nexus-core --test session_manager_folder groups`
Expected: the workspace tests fail to compile (`apply_group_ops` missing); the store test may already pass (it pins existing behaviour).

- [ ] **Step 3: Implement** the `groups` field (`Arc<Mutex<Groups>>`) in `Workspace`'s inner state and the two methods.

- [ ] **Step 4: Run the whole core suite**

Run: `cargo test -j 2 -p nexus-core --no-fail-fast`
Expected: PASS (all binaries).

- [ ] **Step 5: Commit**

```bash
git add crates/nexus-core/src/workspace.rs crates/nexus-core/tests/workspace.rs crates/nexus-core/tests/session_manager_folder.rs
git commit -m "feat(core): session groups in the Workspace, following the sessions folder"
```
