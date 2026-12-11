# Visual ledger: the Settings screen

Agents have no screen. Each task that changes what the app shows adds a section here: what was
built from which Dart lines, every known difference and its reason, and what the owner should
compare side by side with the Dart app (commit `eec7d17`, `lib/screens/settings_screen.dart`).

## Task 3: the page, its dropdown rows and the startup checkbox

**Built from** `settings_screen.dart` `build` (lines 148–243, 436–503, 676–687) and
`_buildSettingsSection`.

- The Settings page (Alt+4, or the sidebar's Settings item) is no longer one line of text. It
  scrolls, with 24 px around the content, and starts with "Application & Terminal Settings"
  (16 px bold).
- A section starts with its title in the theme's primary colour (13 px bold) and a 1 px line
  across the page.
- **Theme & Font** so far: App Theme, Terminal Theme, Terminal Font. Each row is a 140 px label
  (12 px) and a 280 px search dropdown, the same one the Properties dialog uses; rows are 12 px
  apart.
- **Session Tabs**: the two sentences (11 px, muted; the second names the style in use), then
  Tab Style and Tab Width.
- **Startup & Sessions**: a checkbox with "Show Sessions Manager dialog at startup"; the text
  toggles it too.
- A pick is written to `settings.yaml` at once and shows at once: the app theme, the terminals'
  colours and font, the tab strip.

**Differs because**

- A write that is refused (the settings file could not be read at start, or the disk refuses)
  shows a red toast "Settings were not saved: …", and the control goes back to the stored value.
  Dart keeps showing the new value and says nothing (design 8.1).
- The app theme changes when it has been written (a few milliseconds), not before.
- The App Theme box shows the theme on screen. After a theme picked in the command palette
  that could not be written, that is not the stored one.
- The checkbox line is 34 px high, like the checkbox lines of the Properties dialog; Dart's
  dense `CheckboxListTile` is taller (about 48 px).

**To check**

- The page next to Dart's: the title, the section titles and their lines, the label column, the
  width and look of the five dropdowns, the gaps between rows.
- Each dropdown: the list opens under the box, typing filters, Enter and a click pick, Escape
  closes; the names in each list and their order.
- App Theme recolours the whole window; Terminal Theme recolours open terminals; Terminal Font
  changes open terminals; Tab Style and Tab Width change the tab strip of the Nexus page, and
  the sentence under "Session Tabs" follows the style.
- The checkbox by a click on the box, on the text, and with Space while the box has focus; the
  Sessions dialog at the next start follows it.
- **Space and Enter everywhere else.** The review of this task found that the shared checkbox
  and the shared button acted twice on one key press (once when the key went down, once when it
  was let go), so Space left a box as it was. Fixed in both. Worth a try in the dialogs that
  use them: the checkboxes of Properties and Change Credentials with Space, and a button that
  stays open after it is pressed with Enter.
- A window too short for the page: the page scrolls with the wheel.
