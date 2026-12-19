# Find in the terminal: plan

**Goal:** find text in a terminal's screen and scrollback, as the Dart app does.
**Spec:** `docs/superpowers/specs/2026-12-19-nexus-fx-rs-terminal-find-design.md`
**Execution:** native (in session), one review of the branch at the end.

## Global constraints

`cargo ... -j 2`, one at a time; no `cargo clean`, no rustfmt. Limits from the spec: 5000 matches, 200-character
seed, 120 ms, 500 ms.

## Review focus

Wide characters and combining marks (highlight columns); a match across a soft wrap that starts above the viewport;
`a*` (empty matches); output flowing while the bar is open (no view jump, no endless redraw); a full 200,000-line
scrollback (the terminal keeps going).

## Task 1: matching (core)

`terminal/search.rs`: `SearchQuery { text: String, case_sensitive: bool, regex: bool }`,
`Match { start_row: usize, start_col: u16, end_row: usize, end_col: u16 }` (end exclusive),
`Found { matches: Vec<Match>, truncated: bool, invalid: bool }`, `Pattern::new(&SearchQuery) -> Result<Option<Pattern>, ()>`,
`Line` (text of a logical line with the cell of each byte) and `Pattern::find_in(&Line, &mut Vec<Match>)`.
Tests: plain text escaped, case, regex, invalid regex, empty match skipped, wide character columns, limit.

## Task 2: engine, actor, frame

`TerminalEngine::{search(&SearchQuery) -> Found, set_highlight(Option<SearchQuery>)}`;
`Frame.highlights: Vec<Match>` (rows count from the top of the scrollback), `Frame.output: u64`;
`TerminalHandle::{search, highlight}`. Measure `search` on a full buffer and record the time here.
Tests: match in the scrollback, across a wrap, highlights follow scrolling, over a wrap above the viewport.

Measured (release, 160 columns): 10,000 lines 75 ms; 200,000 lines 1.5 s with no match, 42 ms when the limit of
5000 is met. Rows are read through the viewport: read from the top of the scrollback they took 48 s.

## Task 3: the bar (app)

`terminal/find.rs`; `KeyAction::Find`; `TerminalColors.{search_hit, search_current}` (Dart values, painted at 0.35
and 0.6); menu `Find...`. Tests: opens with the seed, counts, Enter walks up, Esc closes and clears, not sent.

## Task 4: README, visual ledger, gates, review, release, smoke
