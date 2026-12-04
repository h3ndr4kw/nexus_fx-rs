# Stage 1B visual ledger

Side-by-side checks of `cargo run -p nexus-app` against the Dart app (commit
`313ba7f`) at the same window size. Each line: matches / fixed in `<commit>` /
differs because `<reason>` / to check.

## Open questions for the owner

- UI font: Dart sets `fontFamily: 'Courier'` in `ThemeData`; on Windows that
  name has no DirectWrite face, so Flutter most likely falls back to its default
  (Segoe UI). The Rust shell uses gpui's default (Segoe UI). Compare the title
  and sidebar labels.

## Task 8: window shell, title bar, sidebar, pages, toasts, startup

- Empty window at start: 1280 x 780, centred, no native title bar, sidebar
  hidden, body card with radius 8 and the "The Nexus page is not built yet."
  line: to check.
- Title bar 38 px: bolt icon (18, primary) + "NexusFX" (13, bold); Dart's
  letter spacing 0.5 is not applied (gpui has no letter spacing): to check.
- Session Manager button: not shown until Task 13 wires it to the Sessions
  dialog (no button without an action); Dart shows it left of Settings.
- Title bar hovers: Settings, sidebar toggle, fullscreen,
  minimize, maximize: `ink` at 0.1 fill and `ink` icon; close: `#C42B1C` fill
  and white icon: to check.
- Tooltips (500 ms): white at 0.9 with black text on dark themes, 12 px: to
  check.
- Settings button selected state (primary at 0.15 fill, 0.4 border, primary
  icon) and toggling back to the previous page: to check.
- Sidebar open (Ctrl+B is Task 10; use the title bar toggle): items 36 px,
  selected fill and border, hover fill: to check.
- Sidebar compact (drag the sash below 85 px, or double-click it): icons 18 px
  centred, tooltip with the label after 300 ms: to check.
- Sash: col-resize cursor, accent line and dots on hover/drag, muted dots for
  3 s after touching the sidebar; width persists across restarts: to check.
- Maximize/restore by double-click on the title bar, by the caption button,
  and drag down from maximized: to check.
- Right-sidebar (runbook) toggle: not shown; the Nexus page and its runbook
  are not built yet (Task 18 and later).
