# Visual ledger: sync to Dart `b9040a3`

Agents have no screen. Each task that changes what the app shows adds a section here: what was
built from which Dart file, every known difference and its reason, and what the owner should
compare side by side with the Dart app.

## Task 11A: terminal font weight, cell width and scroll speed

**Built from** Dart `eec7d17`: `lib/services/settings_service.dart`,
`packages/xterm/lib/src/ui/{terminal_text_style,painter,scroll_handler}.dart`,
`lib/widgets/ssh_tab_view.dart` (`_weight`).

- `nexus_terminal_font_weight` (100–900, default 400) and `nexus_terminal_font_weight_bold`
  (default 700): normal and bold terminal text. A value between hundreds draws as the hundred
  below it.
- `nexus_terminal_cell_width` (0.8–1.5, default 1): multiplies the font's own cell width, so
  fewer or more columns fit.
- `nexus_terminal_scroll_speed` (0.25–4, default 1): multiplies wheel movement while a
  full-screen program (`less`, `vim`) owns the screen.
- A change in `settings.yaml` reaches open tabs the way a font change does, and resets the
  tab's zoom like any font setting.

**Differs because**

- There is no control for these yet: Rust has no Settings screen (Stage 2), so they are set in
  `settings.yaml`. Dart has steppers on its Settings screen.
- `ui_zoom` and `interface_font` are kept in the file and not applied (Stage 2).
- Which weights look different depends on the installed font: the fallback fonts (Cascadia
  Mono, Consolas) have fewer weights than JetBrains Mono, so some steps look the same.

**To check** (set the key in the Rust `settings.yaml`, restart, compare with Dart at the same value)

- Weight 300 and 600: text is visibly lighter and heavier, and columns stay aligned.
- Bold weight 900: `ls --color` directory names are heavier than at 700.
- Cell width 1.2: letters are spaced out, box-drawing lines in `mc` or `htop` still join, and
  the column count matches Dart's for the same window width.
- Scroll speed 2 in `less`: one wheel notch moves twice as many lines; the scrollback at a
  shell prompt scrolls as before.
