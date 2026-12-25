# File Explorer Paper Look Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The File Explorer's panes are sheets on a darker desk, with quiet rows and one accent, in all 20 themes; nothing it does changes.

**Architecture:** `explorer/look.rs` works out every colour and state from the active palette, without drawing, so it is tested over all themes. `explorer/view.rs` draws with it. The highlight of a row is a box of its own under the row's content, so the row stays the whole click target.

**Tech Stack:** Rust 2024, gpui (`gpui-pre 0.3.10`), gpui-component 0.8.1.

**Spec:** `docs/superpowers/specs/2026-12-25-nexus-fx-rs-tampilan-file-explorer-design.md`; `§` below refers to it.

## Global Constraints

- Nothing is copied from Arke (AGPL-3.0): no code, no icon, not its name in the UI.
- Row heights 22/28/34, column widths, the 5 px handle and every debug selector stay.
- Hover `text` 6 %; marked `primary` 16 % (light themes 12 %); cursor 1 px full `primary`; active pane's edge `primary` 55 %.
- Contrast in every theme: text ≥ 4.5:1 and cursor line and tick ≥ 3:1, on the sheet and on a marked row.
- Saved settings are not changed. No new animation, theme or setting.
- Build with `CARGO_TARGET_DIR=D:/Development/projects/nexus_fx-rs/target`, `-j 2`, one cargo command at a time. No `cargo fmt`, no `cargo clean`.
- Tests and test runs of the app never touch `%USERPROFILE%\.nexus_fx-rs`.

## Review Focus

- The cursor stands on a marked row: both show (Task 1 `a_marked_row_under_the_cursor_shows_both`).
- A theme whose `surface` is darker than its `background`: the sheet is still the lighter one (Task 1 `the_sheet_is_the_lighter_tone_in_every_theme`).
- A click on the pixel between two highlights still picks a row (Task 2 `a_click_at_the_very_edge_of_a_row_picks_it`).
- The keyboard is in the terminal of a pane: the edge is on the terminal, and comes back to the files (Task 3 `the_accent_edge_is_where_the_keyboard_is`).
- One pane only: no accent edge, as there is nothing to tell apart (Task 3, same test).

## File Structure

- Create `crates/nexus-app/src/explorer/look.rs`: `Look`, `RowLook`, their tests.
- Modify `crates/nexus-app/src/explorer/{mod,view,dialogs,drop,tests}.rs`.
- Modify `README.md`; create `docs/superpowers/plans/2026-12-25-explorer-paper-look-visual-ledger.md`.

---

### Task 1: The colours and states

**Files:** Create `explorer/look.rs`; modify `explorer/mod.rs`.

**Interfaces (produces):**
- `pub struct Look { pub desk: Rgba8, pub sheet: Rgba8, pub edge: Rgba8, pub active_edge: Rgba8, pub hover: Rgba8, pub marked: Rgba8, pub accent: Rgba8 }`, `Look::of(p: &AppPalette) -> Look`
- `pub struct RowLook { pub fill: Option<Rgba8>, pub ring: Option<Rgba8>, pub name: Rgba8, pub columns: Rgba8, pub columns_hovered: Rgba8 }`, `Look::row(&self, p: &AppPalette, strong: bool, marked: bool, cursor: bool) -> RowLook` (`strong`: a folder or `..`)
- `pub const SHEET_RADIUS: f32`, `pub fn row_radius(density: Density) -> f32` (4 for Compact, else 6)

- [ ] **Step 1: Tests**, over `AppTheme::ALL`:
  - `the_sheet_is_the_lighter_tone_in_every_theme`: `sheet.luminance() > desk.luminance()`, both are `background`/`surface`.
  - `every_row_state_is_readable_in_every_theme`: for plain, hovered, marked and cursor rows, `ratio(name/columns over the row's ground) >= TEXT_MINIMUM`.
  - `the_cursor_and_the_tick_stand_out_in_every_theme`: `accent` ≥ `NON_TEXT_MINIMUM` on `sheet` and on `marked` over `sheet`.
  - `a_marked_row_under_the_cursor_shows_both`: `fill` and `ring` are `Some`; a marked row alone has no ring, a cursor alone no fill; the cursor changes no text colour.
- [ ] **Step 2:** `cargo test -j 2 -p nexus-app explorer::look` fails to compile (`Look` missing).
- [ ] **Step 3:** Implement. **Step 4:** the same command passes. **Step 5:** Commit.

### Task 2: Rows, column heads, footer and the font

**Files:** Modify `explorer/view.rs`, `explorer/dialogs.rs` (preview), `explorer/drop.rs` (chip), `explorer/tests.rs`.

**Interfaces:** Consumes Task 1. Produces `pub fn text_in(font: ExplorerFont, size: f32) -> Div` in `view.rs` (the font of Appearance), used for every text of the page; `FileDrag::chip(&self, cx, prefs: Prefs)`; debug selectors `fe-tick-{side}-{index}` (only on a marked row), `fe-ring-{side}` (only on the cursor's row).

- [ ] **Step 1: Tests** in `explorer/tests.rs`:
  - `a_marked_row_has_a_tick_and_the_cursor_a_ring`: at the start `fe-ring-left` exists and `fe-tick-left-1` does not; after `space` on row 1 `fe-tick-left-1` exists; after `escape` it is gone.
  - `a_click_at_the_very_edge_of_a_row_picks_it`: a click 0.5 px above the bottom of `fe-row-left-2` puts the cursor on 2.
  - `the_highlight_leaves_a_gap_and_the_row_keeps_its_height`: `fe-ring-left` is 2 px lower than its row, which is 28 px.
- [ ] **Step 2:** They fail (no such selectors). **Step 3:** Implement §5 "Baris" to "Ditandai", "Kepala kolom", "Kaki panel", "Huruf", "Seret ke folder"; the preview draws a cursor row and a marked row with the same `Look`.
- [ ] **Step 4:** `cargo test -j 2 -p nexus-app explorer` passes. **Step 5:** Commit.

### Task 3: Sheets, header, filter, status bar and terminal pane

**Files:** Modify `explorer/view.rs`, `explorer/tests.rs`.

**Interfaces:** Consumes Task 1. Produces `ExplorerPage::lit_side() -> Option<Side>`, the pane whose sheet has the accent edge.

- [ ] **Step 1: Tests:**
  - `the_panes_are_sheets_with_the_same_gap_around_them`: `fe-pane-left` begins `PANEL_GAP` right of `explorer-page`'s left edge, `fe-pane-right` ends `PANEL_GAP` before its right edge, and they are 5 px apart.
  - `the_accent_edge_is_where_the_keyboard_is`: left at the start; right after `tab`; none with one pane; on the terminal's side while it has the keyboard, back on the files after a click on them.
- [ ] **Step 2:** They fail. **Step 3:** Implement §5 "Panel", "Panel aktif", "Tombol header", "Path", "Tombol sumber", "Filter", "baris status", "Terminal di panel".
- [ ] **Step 4:** `cargo test -j 2 -p nexus-app` passes. **Step 5:** Commit.

### Task 4: Seen in the app, and written down

- [ ] **Step 1:** Run a debug build with a throwaway home folder; take pictures of the page in Herdr, a light theme and One Dark Pro, with marks, cursor, hover, filter, one pane, a terminal, both fonts, and the Appearance preview. Mend what looks wrong.
- [ ] **Step 2:** README (File Explorer: the look, and that it differs from Dart) and the visual ledger (what was seen, every difference from Dart, what to compare).
- [ ] **Step 3:** `cargo test -j 2 --workspace` and `cargo clippy -j 2 --workspace --all-targets` show nothing new. Commit.
