# Find in the terminal: design

Approved by the owner on 2026-12-19 ("highlights by searching again").

## Intent

Parity with `terminal_find_bar.dart` and `terminal_search.dart` (`nexus_fx` eec7d17): find text in a terminal's
screen and scrollback. Non-goals: find in the runbook (built), replace, search across tabs.

## Behaviour

- Opened by `Ctrl+F`, `Ctrl+Shift+F` or the menu's `Find...`; also in the File Explorer's terminal. The keys are not
  sent to the shell. A selection of one line, at most 200 characters after trimming, fills the field.
- Floating at the top right: field `Find in buffer`, `Aa` (match case, off), `.*` (regular expression, off), status
  (`3 of 12`, `5000+`, `No results`, `Invalid regex`), previous, next, close.
- Every match is highlighted, the current one stronger. Soft-wrapped rows are one line. At most 5000 matches.
- A new search picks the match nearest the bottom. `Enter`/`F3` go to older output, with `Shift` to newer, wrapping.
  `Esc` closes, from the field or from the terminal.
- Typing searches after 120 ms. New output searches again at most every 500 ms and does not move the view.
- A match out of view is scrolled to the middle.

## Approaches

- A: keep the positions of the matches and highlight those (Dart, which has anchors that move with the text). Here
  the positions drift once the scrollback is full.
- B (chosen): the highlights are found again in the rows on screen for every frame; the search of the whole buffer is
  only for the count and for moving. Highlights are always right; the current match may lag up to 500 ms in a full,
  flowing buffer.

## Differences from Dart

- The `regex` crate has no look-around or back-references: they show `Invalid regex`.

## Parts

- `nexus-core/src/terminal/search.rs`: the query, the matching of rows, the matches.
- The engine reads rows, the actor answers a search and holds the query to highlight; a frame carries its highlights.
- `nexus-app/src/terminal/find.rs`: the bar.
