//! The Nexus tab strip in the three Tab Styles (`styled_tabs.dart` `StyledTab`,
//! `StyledTabBarFrame`, `StyledCloseAllButton`; `nexus_screen_tab_strip.dart`),
//! commit b9040a3.

use nexus_core::connection::ConnectionStatus;
use nexus_core::settings::TabStyle;

use crate::theme::palette::{AppPalette, Cf, Rgba8};

/// `StyledTabBarFrame.height`, the "+" button and the toolbar buttons.
pub const STRIP_HEIGHT: f32 = 36.0;
/// The status dot (`width: 8, height: 8, margin: right 8`).
pub const DOT_SIZE: f32 = 8.0;
pub const DOT_GAP: f32 = 8.0;
/// Width of the "+" button: the 16 px icon and its 10 px padding.
pub const NEW_TAB_WIDTH: f32 = 36.0;
/// The square around the "+" that lights up under the pointer; the button
/// itself is the whole slot.
pub const NEW_TAB_BOX: f32 = 24.0;
/// The strip above an attached tab, and below the pill it is while hovered.
/// Its label is in the middle of the strip, like the buttons at the right,
/// not of the tab, which reaches the page below (Dart does the latter, which
/// leaves the pill 1 px above the strip's edge; owner, 2026-12-25).
const ATTACHED_TOP: f32 = 6.0;
/// Narrowest a tab gets before the strip scrolls instead.
pub const MIN_TAB_WIDTH: f32 = 110.0;
/// What the strip keeps free per tab when it shares its width out.
pub const TAB_GAP: f32 = 4.0;

/// The width of every tab in a strip `strip_width` wide (`_buildTabListContent`).
/// Like Windows Terminal: tabs share the strip, shrinking from the Tab Width
/// `setting` down to [`MIN_TAB_WIDTH`] before the list scrolls. `None`: a
/// tab is as wide as its content (setting 0, "Auto").
pub fn tab_width(setting: i64, strip_width: f32, tabs: usize, left_pad: f32) -> Option<f32> {
    if setting <= 0 || tabs == 0 {
        return None;
    }
    let setting = setting as f32;
    // Not laid out yet: nothing to share.
    if strip_width <= 0.0 {
        return Some(setting);
    }
    let room = strip_width - NEW_TAB_WIDTH - left_pad - tabs as f32 * TAB_GAP;
    Some((room / tabs as f32).max(MIN_TAB_WIDTH).min(setting))
}

/// One side of a tab's border: colour and width.
pub type Side = Option<(Rgba8, f32)>;

/// Everything about one tab's look that depends on the style and state.
#[derive(Clone, Debug, PartialEq)]
pub struct TabLook {
    /// Outer margin: top, right, bottom, left.
    pub margin: [f32; 4],
    pub pad_left: f32,
    pub pad_right: f32,
    /// Below the label, where the box reaches further down than up.
    pub pad_bottom: f32,
    pub background: Option<Rgba8>,
    /// Border sides: top, right, bottom, left.
    pub border: [Side; 4],
    /// Corner radius of the top and of the bottom corners.
    pub radius_top: f32,
    pub radius_bottom: f32,
    pub label_color: Rgba8,
    pub label_size: f32,
    /// 400, 600 or 700.
    pub label_weight: u16,
    /// The close button is drawn (its space is always kept).
    pub close_visible: bool,
    pub close_icon_size: f32,
    /// Padding around the close icon.
    pub close_pad: f32,
    pub close_color: Rgba8,
    /// Gap between the label and the close button.
    pub close_gap: f32,
    /// Hover fill of the close button (classic uses the ink splash: none).
    pub close_hover: Option<Rgba8>,
}

/// `StyledTab._buildTab` for `style`. `attached_background` is the colour
/// the active attached tab joins (the terminal background).
pub fn tab_metrics(style: TabStyle, active: bool, hovered: bool, p: &AppPalette, attached_background: Rgba8) -> TabLook {
    let hovered = hovered && !active;
    // A hovered inactive pill, also what a hovered attached tab becomes.
    let hover_fill = Some(p.text.with_alpha(0.06));
    let hover_edge = Some((p.text.with_alpha(0.08), 1.0));
    let classic = style == TabStyle::Classic;
    let mut look = TabLook {
        margin: [0.0; 4],
        pad_left: 0.0,
        pad_right: 0.0,
        pad_bottom: 0.0,
        background: None,
        border: [None; 4],
        radius_top: 0.0,
        radius_bottom: 0.0,
        label_color: if active { p.text } else { p.dim_text(0.6) },
        label_size: 12.0,
        label_weight: match (active, classic) {
            (false, _) => 400,
            (true, true) => 700,
            (true, false) => 600,
        },
        close_visible: style != TabStyle::Pill || active || hovered,
        close_icon_size: if classic { 14.0 } else { 13.0 },
        close_pad: if classic { 0.0 } else { 2.0 },
        close_color: match (active, classic) {
            (false, _) => p.dim_text(0.5),
            (true, true) => p.text,
            (true, false) => p.dim_text(0.8),
        },
        close_gap: if style == TabStyle::Pill { 6.0 } else { 8.0 },
        close_hover: if classic { None } else { Some(p.text.with_alpha(0.1)) },
    };
    match style {
        TabStyle::Classic => {
            look.pad_left = 12.0;
            look.pad_right = 12.0;
            // Hovering previews the active look, a shade lighter: the
            // active colour mixed a little with the strip behind it.
            look.background = if active {
                Some(p.background)
            } else if hovered {
                Some(Cf::lerp(p.surface, p.background, 0.7).to_rgba8())
            } else {
                None
            };
            look.border[1] = Some((p.input_border, 1.0));
            look.border[2] = active.then_some((p.primary, 2.0));
        }
        TabStyle::Pill => {
            look.margin = [5.0, 2.0, 5.0, 2.0];
            look.pad_left = 10.0;
            look.pad_right = 5.0;
            look.background = if active {
                Some(p.text.with_alpha(0.08))
            } else if hovered {
                hover_fill
            } else {
                None
            };
            // Flutter draws the transparent border too; only its colour changes.
            look.border = [if active { Some((p.text.with_alpha(0.12), 1.0)) } else if hovered { hover_edge } else { None }; 4];
            look.radius_top = 6.0;
            look.radius_bottom = 6.0;
        }
        TabStyle::Attached => {
            look.margin = [ATTACHED_TOP, 0.0, 0.0, 2.0];
            look.pad_left = 12.0;
            look.pad_right = 8.0;
            look.pad_bottom = ATTACHED_TOP;
            look.radius_top = 6.0;
            if hovered {
                // A hovered inactive tab is a pill, not a half-attached tab.
                // Its box is centred on the line of the labels and has the
                // same horizontal padding less the 1 px border, so nothing
                // moves when the pointer arrives.
                look.margin = [ATTACHED_TOP, 0.0, ATTACHED_TOP, 2.0];
                look.pad_left = 11.0;
                look.pad_right = 7.0;
                look.pad_bottom = 0.0;
                look.background = hover_fill;
                look.border = [hover_edge; 4];
                look.radius_bottom = 6.0;
            } else {
                look.background = active.then_some(attached_background);
                let edge = active.then_some((p.input_border, 1.0));
                if active {
                    // For the border at the top.
                    look.pad_bottom += 1.0;
                }
                look.border = [edge, edge, None, edge];
            }
        }
    }
    look
}

/// The status dot: `connected ? successColor : errorColor`. Dart only tells
/// connected from not connected, so connecting is red too.
pub fn status_dot_color(status: Option<&ConnectionStatus>, p: &AppPalette) -> Rgba8 {
    if matches!(status, Some(ConnectionStatus::Connected { .. })) { p.success } else { p.error }
}

/// `StyledCloseAllButton`: label colour, fill, border, weight, and whether
/// the classic trash icon shows.
#[derive(Clone, Debug, PartialEq)]
pub struct CloseAllLook {
    pub foreground: Rgba8,
    pub fill: Rgba8,
    pub border: Rgba8,
    pub weight: u16,
    pub icon: bool,
    /// Outer padding left and right.
    pub pad: (f32, f32),
    /// Classic frames the toolbar buttons with a left edge.
    pub divider: bool,
}

pub fn close_all_look(style: TabStyle, p: &AppPalette) -> CloseAllLook {
    let classic = style == TabStyle::Classic;
    let red = style != TabStyle::Attached;
    CloseAllLook {
        foreground: if red { p.error } else { p.dim_text(0.85) },
        fill: if red { p.error.with_alpha(0.08) } else { p.text.with_alpha(0.04) },
        border: if red { p.error.with_alpha(0.45) } else { p.input_border },
        weight: if red { 600 } else { 500 },
        icon: classic,
        pad: if classic { (6.0, 6.0) } else { (4.0, 8.0) },
        divider: classic,
    }
}

/// Left padding of the tab list (`ListView.padding`): 4, and 0 in classic,
/// whose tabs begin at the edge. In attached it is 0 in Dart, where the first
/// tab nearly touches the panel's border (owner, 2026-12-25).
pub fn list_pad_left(style: TabStyle) -> f32 {
    if style == TabStyle::Classic { 0.0 } else { 4.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::{Cf, palette};
    use nexus_core::settings::AppTheme;

    fn p() -> &'static AppPalette {
        palette(AppTheme::Dracula)
    }
    const BODY: Rgba8 = Rgba8::hex(0x101010);

    fn look(style: TabStyle, active: bool, hovered: bool) -> TabLook {
        tab_metrics(style, active, hovered, p(), BODY)
    }

    // styled_tabs_test: 'pill hides an inactive tab close button until hovered'
    #[test]
    fn pill_hides_an_inactive_close_until_hovered() {
        assert!(look(TabStyle::Pill, true, false).close_visible);
        assert!(!look(TabStyle::Pill, false, false).close_visible);
        assert!(look(TabStyle::Pill, false, true).close_visible);
    }

    // 'classic shows close on every tab and underlines the active one'
    #[test]
    fn classic_shows_close_everywhere_and_underlines_the_active_tab() {
        assert!(look(TabStyle::Classic, false, false).close_visible);
        let active = look(TabStyle::Classic, true, false);
        assert_eq!(active.border[2], Some((p().primary, 2.0)));
        assert_eq!(active.border[1], Some((p().input_border, 1.0)));
        assert_eq!(active.background, Some(p().background));
        let inactive = look(TabStyle::Classic, false, false);
        assert_eq!(inactive.border[2], None);
        assert_eq!(inactive.background, None);
        assert_eq!((active.pad_left, active.pad_right), (12.0, 12.0));
        assert_eq!((active.close_icon_size, active.close_pad, active.close_gap), (14.0, 0.0, 8.0));
        assert_eq!(active.close_color, p().text);
        assert_eq!(inactive.close_color, p().dim_text(0.5));
    }

    // 'attached gives the active tab the content background'
    #[test]
    fn attached_active_tab_takes_the_content_background() {
        let active = look(TabStyle::Attached, true, false);
        assert_eq!(active.background, Some(BODY));
        assert_ne!(look(TabStyle::Attached, false, false).background, Some(BODY));
        let edge = Some((p().input_border, 1.0));
        assert_eq!(active.border, [edge, edge, None, edge]);
        assert_eq!(look(TabStyle::Attached, false, false).border, [None; 4]);
        assert_eq!((active.radius_top, active.radius_bottom), (6.0, 0.0));
        assert_eq!(active.margin, [6.0, 0.0, 0.0, 2.0]);
        assert_eq!((active.pad_left, active.pad_right), (12.0, 8.0));
    }

    // 'changing the Tab Style setting redraws open tabs': pill radius 6, classic none.
    #[test]
    fn pill_is_rounded_and_classic_square() {
        let pill = look(TabStyle::Pill, true, false);
        assert_eq!((pill.radius_top, pill.radius_bottom), (6.0, 6.0));
        assert_eq!(pill.margin, [5.0, 2.0, 5.0, 2.0]);
        assert_eq!((pill.pad_left, pill.pad_right), (10.0, 5.0));
        assert_eq!(pill.background, Some(p().text.with_alpha(0.08)));
        let edge = Some((p().text.with_alpha(0.12), 1.0));
        assert_eq!(pill.border, [edge; 4]);
        assert_eq!(look(TabStyle::Pill, false, false).background, None);
        assert_eq!((pill.close_icon_size, pill.close_pad, pill.close_gap), (13.0, 2.0, 6.0));
        assert_eq!(pill.close_color, p().dim_text(0.8));
        let classic = look(TabStyle::Classic, true, false);
        assert_eq!((classic.radius_top, classic.radius_bottom), (0.0, 0.0));
    }

    #[test]
    fn hover_looks_follow_dart() {
        // Classic: the active colour mixed a little with the strip behind it.
        let classic = look(TabStyle::Classic, false, true);
        assert_eq!(classic.background, Some(Cf::lerp(p().surface, p().background, 0.7).to_rgba8()));
        assert_eq!(look(TabStyle::Classic, false, false).background, None);
        assert_eq!(look(TabStyle::Classic, true, true).background, Some(p().background));
        assert_eq!(classic.border[2], None, "no underline on hover");

        // Pill: a fainter pill with a border.
        let pill = look(TabStyle::Pill, false, true);
        assert_eq!(pill.background, Some(p().text.with_alpha(0.06)));
        assert_eq!(pill.border, [Some((p().text.with_alpha(0.08), 1.0)); 4]);
        assert_eq!(look(TabStyle::Pill, false, false).border, [None; 4]);
        assert_eq!(look(TabStyle::Pill, true, true), look(TabStyle::Pill, true, false));

        // 'hovering an inactive attached tab shows a pill'
        let attached = look(TabStyle::Attached, false, true);
        assert_eq!(attached.background, Some(p().text.with_alpha(0.06)));
        assert_eq!(attached.border, [Some((p().text.with_alpha(0.08), 1.0)); 4]);
        assert_eq!((attached.radius_top, attached.radius_bottom), (6.0, 6.0));
        // As much room below the pill as above it (owner, 2026-12-25).
        assert_eq!(attached.margin, [6.0, 0.0, 6.0, 2.0]);
        // 'hovering an attached tab does not move its label or close button':
        // border + padding stay 12 and 8.
        let idle = look(TabStyle::Attached, false, false);
        assert_eq!((attached.pad_left + 1.0, attached.pad_right + 1.0), (idle.pad_left, idle.pad_right));
        assert_eq!(idle.margin, [6.0, 0.0, 0.0, 2.0]);
        // 'the active attached tab stays attached while another is hovered'
        assert_eq!(look(TabStyle::Attached, true, true), look(TabStyle::Attached, true, false));
    }

    #[test]
    fn the_labels_are_on_the_middle_line_of_the_strip() {
        for style in [TabStyle::Pill, TabStyle::Attached] {
            for (active, hovered) in [(false, false), (false, true), (true, false)] {
                let l = look(style, active, hovered);
                let edge = |side: Side| side.map_or(0.0, |(_, width)| width);
                let above = l.margin[0] + edge(l.border[0]);
                let below = l.margin[2] + edge(l.border[2]) + l.pad_bottom;
                assert_eq!(above, below, "{style:?} active {active} hovered {hovered}");
            }
        }
    }

    #[test]
    fn tab_width_is_the_setting_while_there_is_room() {
        assert_eq!(tab_width(200, 1200.0, 3, 0.0), Some(200.0));
        assert_eq!((NEW_TAB_WIDTH, MIN_TAB_WIDTH, TAB_GAP), (36.0, 110.0, 4.0));
    }

    #[test]
    fn tab_width_shrinks_to_share_the_strip() {
        assert_eq!(tab_width(200, 700.0, 4, 0.0), Some(162.0));
        // Pill pads the list by 4.
        assert_eq!(tab_width(200, 700.0, 4, 4.0), Some(161.0));
    }

    #[test]
    fn tab_width_never_goes_below_110() {
        assert_eq!(tab_width(200, 400.0, 6, 0.0), Some(110.0));
        // A setting under the minimum is the width; so is the setting while
        // the strip has not been measured yet.
        assert_eq!(tab_width(80, 400.0, 6, 0.0), Some(80.0));
        assert_eq!(tab_width(200, 0.0, 6, 0.0), Some(200.0));
    }

    #[test]
    fn auto_width_is_none() {
        assert_eq!(tab_width(0, 1200.0, 3, 0.0), None);
        assert_eq!(tab_width(-5, 1200.0, 3, 0.0), None);
        assert_eq!(tab_width(200, 1200.0, 0, 0.0), None);
    }

    #[test]
    fn labels_follow_the_style() {
        for style in TabStyle::ALL.iter().copied() {
            let inactive = look(style, false, false);
            assert_eq!((inactive.label_size, inactive.label_weight), (12.0, 400));
            assert_eq!(inactive.label_color, p().dim_text(0.6));
            assert_eq!(look(style, true, false).label_color, p().text);
        }
        assert_eq!(look(TabStyle::Classic, true, false).label_weight, 700);
        assert_eq!(look(TabStyle::Pill, true, false).label_weight, 600);
        assert_eq!(look(TabStyle::Attached, true, false).label_weight, 600);
    }

    // 'Close All is red in pill and classic, neutral in attached'
    #[test]
    fn close_all_is_red_except_in_attached() {
        let red = p().error;
        assert_eq!(close_all_look(TabStyle::Pill, p()).foreground, red);
        assert_eq!(close_all_look(TabStyle::Classic, p()).foreground, red);
        let attached = close_all_look(TabStyle::Attached, p());
        assert_ne!(attached.foreground, red);
        assert_eq!(attached.foreground, p().dim_text(0.85));
        assert_eq!(attached.border, p().input_border);
        assert_eq!(attached.weight, 500);
        let classic = close_all_look(TabStyle::Classic, p());
        assert!(classic.icon && classic.divider);
        assert_eq!(classic.pad, (6.0, 6.0));
        assert_eq!(classic.fill, red.with_alpha(0.08));
        assert_eq!(classic.border, red.with_alpha(0.45));
        assert_eq!(close_all_look(TabStyle::Pill, p()).pad, (4.0, 8.0));
        assert!(!close_all_look(TabStyle::Pill, p()).icon);
    }

    #[test]
    fn status_dot_colours_follow_dart() {
        let connected = ConnectionStatus::Connected { used_fallback: false, via: None };
        assert_eq!(status_dot_color(Some(&connected), p()), p().success);
        for s in [
            ConnectionStatus::Connecting,
            ConnectionStatus::Failed { message: "x".into() },
            ConnectionStatus::Stopped { end: nexus_core::connection::end::SessionEnd::exited(0) },
        ] {
            assert_eq!(status_dot_color(Some(&s), p()), p().error);
        }
        assert_eq!(status_dot_color(None, p()), p().error);
    }

    #[test]
    fn classic_alone_begins_at_the_edge() {
        assert_eq!(list_pad_left(TabStyle::Pill), 4.0);
        assert_eq!(list_pad_left(TabStyle::Classic), 0.0);
        // The first tab is as far from the panel's left edge as from its top.
        let [top, _, _, left] = look(TabStyle::Attached, true, false).margin;
        assert_eq!((list_pad_left(TabStyle::Attached) + left, top), (6.0, 6.0));
    }
}
