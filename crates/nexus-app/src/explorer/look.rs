//! The colours of the File Explorer page, worked out from the app theme: the
//! panes are sheets on a darker desk, and one accent tells what is marked and
//! where the cursor is. Not in Dart (owner, 2026-12-25). No drawing here.

use nexus_core::files::Density;

use crate::theme::palette::{AppPalette, Rgba8};

/// The corners of a sheet.
pub const SHEET_RADIUS: f32 = 8.0;

/// The corners of a row's highlight.
pub fn row_radius(density: Density) -> f32 {
    if density == Density::Compact { 4.0 } else { 6.0 }
}

/// What the page is painted with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Behind the sheets.
    pub desk: Rgba8,
    /// A pane.
    pub sheet: Rgba8,
    /// The edge of a sheet.
    pub edge: Rgba8,
    /// The edge of the pane that has the keyboard, when there are two.
    pub active_edge: Rgba8,
    /// What lies under the pointer.
    pub hover: Rgba8,
    /// A marked row.
    pub marked: Rgba8,
    /// The cursor's line and the tick of a marked row.
    pub accent: Rgba8,
    /// The place of the sidebar that is open. The sidebar lies on the desk.
    pub place: Rgba8,
    /// What is free of a drive, under the bar of what is taken.
    pub track: Rgba8,
}

/// A drive as full as this is nearly full.
const NEARLY_FULL: f32 = 0.9;

/// How one row is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLook {
    pub fill: Option<Rgba8>,
    pub ring: Option<Rgba8>,
    pub name: Rgba8,
    /// The size and the time.
    pub columns: Rgba8,
    /// The same under the pointer: muted text is just readable on the sheet
    /// and no longer on the highlight.
    pub columns_hovered: Rgba8,
}

impl Look {
    pub fn of(p: &AppPalette) -> Look {
        // Most dark themes have the lighter tone in `surface`; the light ones,
        // One Dark Pro and Dark Modern have it in `background`.
        let (desk, sheet) =
            if p.surface.luminance() > p.background.luminance() { (p.background, p.surface) } else { (p.surface, p.background) };
        Look {
            desk,
            sheet,
            edge: p.border_subtle().with_alpha(0.6),
            active_edge: p.primary.with_alpha(0.55),
            hover: p.text.with_alpha(0.06),
            marked: p.primary.with_alpha(if p.is_light { 0.12 } else { 0.16 }),
            accent: p.primary,
            place: p.text.with_alpha(0.11),
            track: p.text.with_alpha(0.14),
        }
    }

    /// The bar of a drive of which the part `used` (0 to 1) is taken.
    pub fn bar(&self, p: &AppPalette, used: f32) -> Rgba8 {
        if used >= NEARLY_FULL { p.error } else { p.warning }
    }

    /// A row; `strong` for a folder, whose name is brighter than a file's.
    pub fn row(&self, p: &AppPalette, strong: bool, marked: bool, cursor: bool) -> RowLook {
        let columns = if marked { p.primary_text() } else { p.muted() };
        RowLook {
            fill: marked.then_some(self.marked),
            ring: cursor.then_some(self.accent),
            name: if strong || marked { p.primary_text() } else { p.text },
            columns,
            columns_hovered: if marked { columns } else { p.text },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::{Cf, NON_TEXT_MINIMUM, TEXT_MINIMUM, palette, ratio};
    use nexus_core::settings::AppTheme;

    fn all() -> impl Iterator<Item = (&'static str, &'static AppPalette, Look)> {
        AppTheme::ALL.iter().map(|t| (t.dart_name(), palette(*t), Look::of(palette(*t))))
    }

    fn over(top: Rgba8, below: Rgba8) -> Cf {
        Cf::from(top).over(below.into())
    }

    #[test]
    fn the_sheet_is_the_lighter_tone_in_every_theme() {
        for (name, p, look) in all() {
            assert!(look.sheet.luminance() > look.desk.luminance(), "{name}");
            let mut tones = [look.desk, look.sheet];
            if tones != [p.background, p.surface] {
                tones.reverse();
            }
            assert_eq!(tones, [p.background, p.surface], "{name}");
        }
    }

    #[test]
    fn every_row_state_is_readable_in_every_theme() {
        for (name, p, look) in all() {
            for strong in [false, true] {
                for cursor in [false, true] {
                    let plain = look.row(p, strong, false, cursor);
                    let marked = look.row(p, strong, true, cursor);
                    let sheet = Cf::from(look.sheet);
                    let grounds = [
                        ("plain", sheet, [plain.name, plain.columns]),
                        ("hovered", over(look.hover, look.sheet), [plain.name, plain.columns_hovered]),
                        ("marked", over(look.marked, look.sheet), [marked.name, marked.columns]),
                        ("marked, hovered", over(look.marked, look.sheet), [marked.name, marked.columns_hovered]),
                    ];
                    for (state, ground, texts) in grounds {
                        for text in texts {
                            let r = ratio(text, ground);
                            assert!(r >= TEXT_MINIMUM, "{name}: {text:?} on a {state} row is {r:.2}:1");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_cursor_and_the_tick_stand_out_in_every_theme() {
        for (name, _, look) in all() {
            for (ground, below) in [("the sheet", Cf::from(look.sheet)), ("a marked row", over(look.marked, look.sheet))] {
                let r = ratio(look.accent, below);
                assert!(r >= NON_TEXT_MINIMUM, "{name}: the accent on {ground} is {r:.2}:1");
            }
        }
    }

    #[test]
    fn the_places_are_readable_in_every_theme() {
        for (name, p, look) in all() {
            assert_ne!(look.place, look.hover, "{name}: the open place is not the one under the pointer");
            let grounds = [Cf::from(look.desk), over(look.hover, look.desk), over(look.place, look.desk)];
            for ground in grounds {
                for text in [p.primary_text(), p.text] {
                    let r = ratio(text, ground);
                    assert!(r >= TEXT_MINIMUM, "{name}: {text:?} is {r:.2}:1");
                }
                for used in [0.5, 0.95] {
                    let r = ratio(look.bar(p, used), ground);
                    assert!(r >= NON_TEXT_MINIMUM, "{name}: the bar at {used} is {r:.2}:1");
                }
            }
            // Red from 90% on.
            assert_eq!(look.bar(p, 0.899), look.bar(p, 0.0), "{name}");
            assert_eq!(look.bar(p, 0.9), look.bar(p, 1.0), "{name}");
            assert_ne!(look.bar(p, 0.899), look.bar(p, 0.9), "{name}");
        }
    }

    #[test]
    fn a_marked_row_under_the_cursor_shows_both() {
        for (name, p, look) in all() {
            let row = |marked, cursor| look.row(p, false, marked, cursor);
            assert_eq!((row(false, false).fill, row(false, false).ring), (None, None), "{name}");
            assert_eq!((row(true, false).fill, row(true, false).ring), (Some(look.marked), None), "{name}");
            assert_eq!((row(false, true).fill, row(false, true).ring), (None, Some(look.accent)), "{name}");
            assert_eq!((row(true, true).fill, row(true, true).ring), (Some(look.marked), Some(look.accent)), "{name}");
            // The cursor changes no text.
            assert_eq!(row(false, true).name, row(false, false).name, "{name}");
            assert_eq!(row(true, true).columns, row(true, false).columns, "{name}");
        }
    }
}
