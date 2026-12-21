# Sessions search multi-select Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pick several sessions and open them from the Sessions dialog's search box with the keyboard.

**Architecture:** New keys in the `search_focused` branch of `SessionList::key`, reusing `extend_by`, `toggle` and `connect_many`; `SessionsDialog::on_key` consumes them so the text box never sees them; the footer shows `N selected`.

**Tech Stack:** Rust, gpui.

**Spec:** `docs/superpowers/specs/2026-12-21-nexus-fx-rs-sessions-search-multiselect-design.md`

## Global Constraints

- cargo with `-j 2`, one command at a time, no `cargo fmt`.
- Ctrl+A in the search box stays the text's select-all.
- More than 10 sessions ask first (`open_many_prompt`).

## Review Focus

- Shift+↓ on a folder row of the results does nothing (range stops at non-sessions) — covered in Task 1's test.
- Ctrl+Space on a folder row does nothing — Task 1.
- Ctrl+Enter with no session in the results returns `None` (no empty connect) — Task 1.
- Held Ctrl+Enter / Ctrl+Space (key repeat) never fires twice — Task 1.
- A typed character after a multi-selection selects row 0 alone again (`set_search`) — existing behaviour, Task 1 asserts it.

---

### Task 1: Keys in the search box

**Files:**
- Modify: `crates/nexus-app/src/sessions/list.rs` (`key`, search branch; tests)

**Interfaces:**
- Produces: `SessionList::key` in search returns `Select(i)` for Shift+↑/↓, `Select(i)` or `None` for Ctrl+Space, `ConnectMany(ids)` / `Connect(id)` / `None` for Ctrl+Enter.

- [ ] Step 1: test `search_box_picks_several_sessions_from_the_keyboard`: search `s0` in `five()`: Shift+↓ twice → `selected_sessions == [s01,s02,s03]`; Enter → `ConnectMany` of those; Ctrl+Space on s03 removes it; ↓ then Ctrl+Space on s04 adds back → `[s01,s02,s04]`; Ctrl+Enter → `ConnectMany` all five; repeat Ctrl+Enter → `None`; typing (`set_search`) → single again. Change `search_box_arrows_and_enter`: Ctrl+Enter now `Connect("s_inside_a")` (one result). Add folder case: search `f` in `with_folder_a` results folder + session; Ctrl+Space on the folder → `None`; Shift+↓ from the folder → `None`; search matching nothing → Ctrl+Enter `None`.
- [ ] Step 2: run `cargo test -j 2 -p nexus-app --lib sessions::list` → FAIL.
- [ ] Step 3: add arms: `"down"/"up" if shift && !ctrl && !alt => extend_by`, `"space" if ctrl && !shift && !alt => toggle cursor session`, `"enter" if ctrl && !shift && !alt => open shown sessions`. Ctrl+Space keeps the cursor row on the toggled session (unlike Ctrl+click, which moves the cursor away on removal) so the user can toggle it back.
- [ ] Step 4: rerun → PASS. Commit.

### Task 2: Dialog consumes the keys; footer count

**Files:**
- Modify: `crates/nexus-app/src/sessions/dialog.rs` (`on_key` consumed set; `render_footer`; a gpui test)

- [ ] Step 1: gpui test `the_search_box_keys_pick_sessions_and_the_footer_counts_them`: type into search, Shift+Down, assert the search text unchanged and footer element `sessions-selected-count` reads `2 selected`.
- [ ] Step 2: run → FAIL.
- [ ] Step 3: in search, consumed = old set ∪ {shift+up/down, ctrl+space, ctrl+enter}; footer label `{n} selected` (12 px, muted) left of Connect when n > 1.
- [ ] Step 4: run the dialog tests, then `cargo clippy -j 2 -p nexus-app`. Commit with the spec and plan.
