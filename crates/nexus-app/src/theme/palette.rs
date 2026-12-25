//! The 17 app palettes of the Dart app (`lib/theme/app_theme.dart`) with
//! their derived colours and the WCAG contrast arithmetic (`AppContrast`).
//!
//! Arithmetic follows Flutter 3.50 (the SDK `app_theme.dart` was built with,
//! `sky_engine/lib/ui/painting.dart`): a `Color` stores float channels,
//! `Color.lerp` is `a*(1-t) + b*t` per float channel, `Color.alphaBlend` and
//! `computeLuminance` work on those floats, and only a final colour that is
//! painted (or compared in a test) becomes 8-bit. `Cf` is that float colour;
//! `Rgba8` is the 8-bit result. Only `HSLColor.toColor` rounds to bytes
//! mid-computation, as in Flutter. The Dart caches are plain memoization,
//! kept here as `OnceLock`s.

use std::sync::OnceLock;

use nexus_core::groups::GroupColor;
use nexus_core::settings::AppTheme;
use nexus_core::terminal::frame::Rgb;
use nexus_core::terminal::theme::{TerminalColors, builtin_colors};

/// Minimum ratio for normal-size text (WCAG AA).
pub const TEXT_MINIMUM: f64 = 4.5;
/// Minimum ratio for UI component boundaries (WCAG 1.4.11).
pub const NON_TEXT_MINIMUM: f64 = 3.0;

/// An 8-bit sRGB colour with alpha, the painted form of a Flutter `Color`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// A Flutter `Color` with float channels in 0..=1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cf {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl From<Rgba8> for Cf {
    fn from(c: Rgba8) -> Cf {
        Cf {
            r: f64::from(c.r) / 255.0,
            g: f64::from(c.g) / 255.0,
            b: f64::from(c.b) / 255.0,
            a: f64::from(c.a) / 255.0,
        }
    }
}

impl Cf {
    /// `Color.withValues(alpha:)`: the alpha stays a float.
    pub fn with_alpha(self, a: f64) -> Cf {
        Cf { a, ..self }
    }

    /// `Color.lerp(a, b, t)`.
    pub fn lerp(a: impl Into<Cf>, b: impl Into<Cf>, t: f64) -> Cf {
        let (a, b) = (a.into(), b.into());
        let l = |x: f64, y: f64| (x * (1.0 - t) + y * t).clamp(0.0, 1.0);
        Cf { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: l(a.a, b.a) }
    }

    /// `Color.computeLuminance`.
    pub fn luminance(self) -> f64 {
        fn lin(c: f64) -> f64 {
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        }
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// `Color.alphaBlend(self, bg)` for an opaque `bg`.
    pub fn over(self, bg: Cf) -> Cf {
        if self.a == 0.0 {
            return bg;
        }
        let inv = 1.0 - self.a;
        Cf {
            r: self.a * self.r + inv * bg.r,
            g: self.a * self.g + inv * bg.g,
            b: self.a * self.b + inv * bg.b,
            a: 1.0,
        }
    }

    /// The 8-bit colour Flutter paints: `(x * 255).round()` per channel.
    pub fn to_rgba8(self) -> Rgba8 {
        let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba8 { r: q(self.r), g: q(self.g), b: q(self.b), a: q(self.a) }
    }
}

impl Rgba8 {
    pub const WHITE: Rgba8 = Rgba8::rgb(255, 255, 255);
    pub const BLACK: Rgba8 = Rgba8::rgb(0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba8 { r, g, b, a: 255 }
    }

    /// From `0xRRGGBB`, opaque.
    pub const fn hex(v: u32) -> Self {
        Rgba8::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    pub fn hsla(self) -> gpui::Hsla {
        gpui::Rgba {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: self.a as f32 / 255.0,
        }
        .into()
    }

    /// `Color.withValues(alpha:)`, painted: the alpha is quantised to 8 bits.
    pub fn with_alpha(self, a: f32) -> Rgba8 {
        self.with_alpha_f64(f64::from(a))
    }

    fn with_alpha_f64(self, a: f64) -> Rgba8 {
        Cf::from(self).with_alpha(a).to_rgba8()
    }

    pub fn rgb_triple(self) -> Rgb {
        Rgb(self.r, self.g, self.b)
    }

    /// `Color.computeLuminance`.
    pub fn luminance(self) -> f64 {
        Cf::from(self).luminance()
    }
}

/// WCAG contrast ratio between two opaque colours (1..21).
pub fn ratio(a: impl Into<Cf>, b: impl Into<Cf>) -> f64 {
    let (la, lb) = (a.into().luminance(), b.into().luminance());
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Contrast of `fg` at its own alpha, drawn over opaque `bg`.
pub fn ratio_over(fg: impl Into<Cf>, bg: impl Into<Cf>) -> f64 {
    let bg = bg.into();
    ratio(fg.into().over(bg), bg)
}

/// Smallest alpha (0.01 steps) at which `fg` reaches `minimum` on every
/// background; 1.0 if even the opaque colour does not.
pub fn min_alpha_for(fg: impl Into<Cf>, backgrounds: &[Cf], minimum: f64) -> f64 {
    let fg = fg.into();
    for step in 0..=100 {
        let a = f64::from(step) / 100.0;
        let c = fg.with_alpha(a);
        if backgrounds.iter().all(|bg| ratio_over(c, *bg) >= minimum) {
            return a;
        }
    }
    1.0
}

/// `from` blended toward `to` (2% steps) until it reaches `minimum` on every
/// background; `to` itself if nothing closer does.
pub fn toward_contrast(from: impl Into<Cf>, to: impl Into<Cf>, backgrounds: &[Cf], minimum: f64) -> Cf {
    let (from, to) = (from.into(), to.into());
    for step in 0..=50 {
        let c = Cf::lerp(from, to, f64::from(step) / 50.0);
        if backgrounds.iter().all(|bg| ratio(c, *bg) >= minimum) {
            return c;
        }
    }
    to
}

/// Flutter `HSLColor`, hue in degrees.
struct Hsl {
    h: f64,
    s: f64,
    l: f64,
}

fn to_hsl(c: Rgba8) -> Hsl {
    let (r, g, b) = (f64::from(c.r) / 255.0, f64::from(c.g) / 255.0, f64::from(c.b) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta == 0.0 {
        0.0
    } else if max == r {
        (((g - b) / delta) % 6.0) * 60.0
    } else if max == g {
        (((b - r) / delta) + 2.0) * 60.0
    } else {
        (((r - g) / delta) + 4.0) * 60.0
    };
    let h = if h < 0.0 { h + 360.0 } else { h };
    let l = (max + min) / 2.0;
    let s = if delta == 0.0 { 0.0 } else { (delta / (1.0 - (2.0 * l - 1.0).abs())).clamp(0.0, 1.0) };
    Hsl { h, s, l }
}

/// `HSLColor.toColor`: rounds to bytes.
fn from_hsl(c: &Hsl) -> Rgba8 {
    let chroma = (1.0 - (2.0 * c.l - 1.0).abs()) * c.s;
    let secondary = chroma * (1.0 - ((c.h / 60.0) % 2.0 - 1.0).abs());
    let m = c.l - chroma / 2.0;
    let (r, g, b) = match (c.h / 60.0).floor() as i32 {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    let q = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgba8::rgb(q(r), q(g), q(b))
}

/// `AppTheme.adaptToLight`: a colour picked for a dark UI, carried over to a
/// light background. Alpha is preserved.
pub fn adapt_to_light(c: Rgba8, background: Rgba8) -> Rgba8 {
    let hsl = to_hsl(c);
    let l = hsl.l;
    if l < 0.5 {
        // Surface / border: 0.0 -> 1.0, 0.5 -> 0.75.
        return Rgba8 { a: c.a, ..from_hsl(&Hsl { l: 1.0 - l * 0.5, ..hsl }) };
    }
    let fg = from_hsl(&Hsl { l: (1.0 - l).clamp(0.08, 0.45), ..hsl });
    let fg = toward_contrast(fg, Rgba8::BLACK, &[background.into()], TEXT_MINIMUM);
    Rgba8 { a: c.a, ..fg.to_rgba8() }
}

/// One app palette: the ten base colours plus every derived colour.
pub struct AppPalette {
    /// Which theme this is (Dart's `id`).
    pub theme: AppTheme,
    pub background: Rgba8,
    pub surface: Rgba8,
    pub primary: Rgba8,
    pub accent: Rgba8,
    pub text: Rgba8,
    pub title: Rgba8,
    pub input_border: Rgba8,
    pub error: Rgba8,
    pub success: Rgba8,
    pub warning: Rgba8,
    pub is_light: bool,
    surface_secondary_override: Option<Rgba8>,
    muted_override: Option<Rgba8>,
    primary_text_override: Option<Rgba8>,
    muted_cache: OnceLock<Cf>,
    min_alpha_cache: OnceLock<f64>,
    outline_cache: OnceLock<Cf>,
}

impl AppPalette {
    pub fn is_antigravity(&self) -> bool {
        self.theme == AppTheme::Antigravity
    }

    /// Neutral high-emphasis text, as the float colour Dart holds.
    pub fn primary_text_f(&self) -> Cf {
        match self.primary_text_override {
            Some(c) => c.into(),
            None if self.is_light => self.title.into(),
            None => Cf::lerp(self.text, Rgba8::WHITE, 0.5),
        }
    }

    pub fn primary_text(&self) -> Rgba8 {
        self.primary_text_f().to_rgba8()
    }

    /// Panel tone between background and surface (float).
    pub fn surface_secondary_f(&self) -> Cf {
        match self.surface_secondary_override {
            Some(c) => c.into(),
            None => Cf::lerp(self.background, self.surface, 0.5),
        }
    }

    pub fn surface_secondary(&self) -> Rgba8 {
        self.surface_secondary_f().to_rgba8()
    }

    /// Opaque muted text that still meets 4.5:1 on all three surfaces (float).
    pub fn muted_f(&self) -> Cf {
        match self.muted_override {
            Some(c) => c.into(),
            None => *self.muted_cache.get_or_init(|| {
                toward_contrast(
                    Cf::lerp(self.text, self.background, 0.35),
                    self.text,
                    &[self.background.into(), self.surface.into(), self.surface_secondary_f()],
                    TEXT_MINIMUM,
                )
            }),
        }
    }

    pub fn muted(&self) -> Rgba8 {
        self.muted_f().to_rgba8()
    }

    /// Foreground for text and icons on a primary fill.
    pub fn on_primary(&self) -> Rgba8 {
        if ratio(Rgba8::WHITE, self.primary) >= ratio(Rgba8::BLACK, self.primary) {
            Rgba8::WHITE
        } else {
            Rgba8::BLACK
        }
    }

    /// Text faded to `alpha`, never fainter than WCAG AA allows (float).
    pub fn dim_text_f(&self, alpha: f64) -> Cf {
        Cf::from(self.text).with_alpha(alpha.max(self.min_readable_text_alpha()))
    }

    pub fn dim_text(&self, alpha: f64) -> Rgba8 {
        self.dim_text_f(alpha).to_rgba8()
    }

    /// Text dimmed as far as it can go while still meeting 4.5:1.
    pub fn muted_text_f(&self) -> Cf {
        self.dim_text_f(0.0)
    }

    pub fn muted_text(&self) -> Rgba8 {
        self.muted_text_f().to_rgba8()
    }

    /// Lowest alpha at which text meets 4.5:1 on background and surface.
    pub fn min_readable_text_alpha(&self) -> f64 {
        *self.min_alpha_cache.get_or_init(|| {
            min_alpha_for(self.text, &[self.background.into(), self.surface.into()], TEXT_MINIMUM)
        })
    }

    /// Outline for text fields: the input border moved toward the text colour
    /// just far enough to reach 3:1 on background and surface (float).
    pub fn input_outline_f(&self) -> Cf {
        *self.outline_cache.get_or_init(|| {
            toward_contrast(
                self.input_border,
                self.text,
                &[self.background.into(), self.surface.into()],
                NON_TEXT_MINIMUM,
            )
        })
    }

    pub fn input_outline(&self) -> Rgba8 {
        self.input_outline_f().to_rgba8()
    }

    /// Dart `AppTheme.borderSubtle`: dividers and card borders.
    pub fn border_subtle(&self) -> Rgba8 {
        self.input_border
    }

    /// High-contrast "ink" for overlays: white on dark, near-black on light.
    pub fn ink(&self) -> Rgba8 {
        if self.is_light { Rgba8::hex(0x111827) } else { Rgba8::WHITE }
    }

    /// How the square of a group looks.
    pub fn group_color(&self, color: GroupColor) -> Rgba8 {
        let colours = if self.is_light { GROUP_COLOURS_LIGHT } else { GROUP_COLOURS };
        let i = GroupColor::ALL.iter().position(|c| *c == color).expect("GroupColor::ALL lists every colour");
        Rgba8::hex(colours[i])
    }

    /// A colour picked for a dark UI, carried over to this palette.
    pub fn adaptive(&self, c: Rgba8) -> Rgba8 {
        if self.is_light { adapt_to_light(c, self.background) } else { c }
    }
}


/// Base colours: background, surface, primary, accent, text, title,
/// input border, error, success, warning (`_palettes` in `app_theme.dart`).
const BASE_COLOURS: [(AppTheme, [u32; 10]); 20] = [
    (AppTheme::Antigravity, [0x0D0E12, 0x16181F, 0x60A5FA, 0x34D399, 0x9AA0A6, 0xE2E4E9, 0x232630, 0xF87171, 0x34D399, 0xFBBF24]),
    (AppTheme::CatppuccinMocha, [0x1E1E2E, 0x2A2B3D, 0x89B4FA, 0xF9E2AF, 0xCDD6F4, 0xCBA6F7, 0x45475A, 0xF38BA8, 0xA6E3A1, 0xFAB387]),
    (AppTheme::CatppuccinMacchiato, [0x24273A, 0x303446, 0x8AADF4, 0xEED49F, 0xCAD3F5, 0xC6A0F6, 0x494D64, 0xED8796, 0xA6DA95, 0xF5A97F]),
    (AppTheme::VscodeDark, [0x1E1E1E, 0x252526, 0x3794FF, 0xDCDCAA, 0xCCCCCC, 0x4EC9B0, 0x3C3C3C, 0xF25555, 0x89D185, 0xCCA700]),
    (AppTheme::JetbrainsDarcula, [0x2B2B2B, 0x313335, 0x589DF6, 0xFFC66D, 0xA9B7C6, 0x749FC0, 0x4B4B4B, 0xD58684, 0x78A66D, 0xBBB529]),
    (AppTheme::TokyoNight, [0x1A1B26, 0x24283B, 0x7AA2F7, 0xE0AF68, 0xA9B1D6, 0x7DCFFF, 0x383E5A, 0xF7768E, 0x9ECE6A, 0xFF9E64]),
    (AppTheme::TokyoNightStorm, [0x24283B, 0x2E334D, 0x7AA2F7, 0xE0AF68, 0xC0CAF5, 0x7DCFFF, 0x414868, 0xF7768E, 0x9ECE6A, 0xFF9E64]),
    (AppTheme::Nord, [0x2E3440, 0x3B4252, 0x88C0D0, 0xEBCB8B, 0xECEFF4, 0x96B1CC, 0x4C566A, 0xD89FA4, 0xA3BE8C, 0xDAA08E]),
    (AppTheme::OneDarkPro, [0x282C34, 0x21252B, 0x61AFEF, 0xE5C07B, 0xABB2BF, 0xC678DD, 0x3E4451, 0xE17079, 0x98C379, 0xD19A66]),
    (AppTheme::Dracula, [0x282A36, 0x343746, 0xBD93F9, 0xF1FA8C, 0xF8F8F2, 0x8BE9FD, 0x44475A, 0xFF7575, 0x50FA7B, 0xFFB86C]),
    (AppTheme::MonokaiPro, [0x2D2A2E, 0x3A373B, 0xFFD866, 0xFC9867, 0xFCFCFA, 0x78DCE8, 0x49464E, 0xFF7295, 0xA9DC76, 0xFFD866]),
    (AppTheme::GruvboxDark, [0x282828, 0x32302F, 0x83A598, 0xFABD2F, 0xEBDBB2, 0x8EC07C, 0x504945, 0xFC6857, 0xB8BB26, 0xFE8019]),
    (AppTheme::Light, [0xFFFFFF, 0xF4F5F7, 0x2563EB, 0x047857, 0x4B5563, 0x111827, 0xE2E5EA, 0xB91C1C, 0x047857, 0xA16207]),
    (AppTheme::Dark2026, [0x121314, 0x191A1B, 0x3994BC, 0x73C991, 0xBFBFBF, 0xD7D7D7, 0x2A2B2C, 0xF48771, 0x73C991, 0xE0B97F]),
    (AppTheme::Light2026, [0xFFFFFF, 0xFAFAFD, 0x0069CC, 0x358231, 0x404040, 0x202020, 0xE2E2E5, 0xAD0707, 0x358231, 0x667309]),
    (AppTheme::DarkModern, [0x1F1F1F, 0x181818, 0x4DAAFC, 0x73C991, 0xCCCCCC, 0xE0E0E0, 0x2B2B2B, 0xF85149, 0x73C991, 0xCCA700]),
    (AppTheme::LightModern, [0xFFFFFF, 0xF8F8F8, 0x005FB8, 0x587C0C, 0x3B3B3B, 0x1F1F1F, 0xE5E5E5, 0xC72E0F, 0x587C0C, 0x8A6A00]),
    // Not in Dart: Zed's default dark theme "One Dark" (editor background,
    // panel, accent, type (cyan; keyword purple is under WCAG AA), muted text, text, border,
    // error (#D07277 lightened to WCAG AA on the panel), created,
    // warning from zed's assets/themes/one/one.json).
    // Zed's "One Light" the same way (accent: type blue); every colour but the
    // text darkened to WCAG AA on the panel (#EBEBEC).
    (AppTheme::ZedOneLight, [0xFAFAFA, 0xEBEBEC, 0x3C5DDC, 0x316D9A, 0x58585A, 0x242529, 0xC9C9CA, 0xB8402F, 0x4A7340, 0x7C6713]),
    (AppTheme::ZedOneDark, [0x282C33, 0x2F343E, 0x74ADE8, 0x6EB4BF, 0xA9AFBC, 0xDCE0E5, 0x464B57, 0xD8898D, 0xA1C181, 0xDEC184]),
    // Not in Dart: "graphite", the default dark theme of herdr-app 0.1.21
    // (Apache-2.0): chrome, surface, accent, ansi6, muted, foreground, input
    // (over the surface), blocked, ansi2, working.
    (AppTheme::Herdr, [0x101114, 0x17191D, 0x96B2D7, 0x8CBDC3, 0x98999B, 0xEEEEEF, 0x383A3D, 0xF0705F, 0xA6BD91, 0xE5C07B]),
];

/// The squares of the groups in the order of `GroupColor::ALL`: the terminal
/// colours of herdr's "graphite", and of its light theme "paper".
const GROUP_COLOURS: [u32; 6] = [0x8CBDC3, 0xD8BE87, 0x96B2D7, 0xB5A2CE, 0xA6BD91, 0xDC8C95];
const GROUP_COLOURS_LIGHT: [u32; 6] = [0x0F6F74, 0x8F5D00, 0x1F62D0, 0x7A45C8, 0x1A7F37, 0xC62A2A];

fn base_colours(theme: AppTheme) -> [u32; 10] {
    BASE_COLOURS.iter().find(|(t, _)| *t == theme).map(|(_, b)| *b).expect("every theme has a palette")
}

fn build(theme: AppTheme) -> AppPalette {
    let c = base_colours(theme).map(Rgba8::hex);
    // Hand-picked values instead of derived ones: Dart's, and herdr's.
    let (surface_secondary, muted, primary_text) = match theme {
        AppTheme::Antigravity => (Some(0x13151B), Some(0x7B828E), Some(0xE2E4E9)),
        AppTheme::Light => (Some(0xF9FAFB), None, None),
        // herdr's canvas and foreground.
        AppTheme::Herdr => (Some(0x131518), None, Some(0xEEEEEF)),
        _ => (None, None, None),
    };
    AppPalette {
        theme,
        background: c[0],
        surface: c[1],
        primary: c[2],
        accent: c[3],
        text: c[4],
        title: c[5],
        input_border: c[6],
        error: c[7],
        success: c[8],
        warning: c[9],
        is_light: matches!(theme, AppTheme::Light | AppTheme::Light2026 | AppTheme::LightModern | AppTheme::ZedOneLight),
        surface_secondary_override: surface_secondary.map(Rgba8::hex),
        muted_override: muted.map(Rgba8::hex),
        primary_text_override: primary_text.map(Rgba8::hex),
        muted_cache: OnceLock::new(),
        min_alpha_cache: OnceLock::new(),
        outline_cache: OnceLock::new(),
    }
}

/// The palette of `theme`, built on first use and cached.
pub fn palette(theme: AppTheme) -> &'static AppPalette {
    static CACHE: [OnceLock<AppPalette>; AppTheme::ALL.len()] = [const { OnceLock::new() }; AppTheme::ALL.len()];
    let i = AppTheme::ALL.iter().position(|t| *t == theme).expect("AppTheme::ALL lists every theme");
    CACHE[i].get_or_init(|| build(theme))
}

/// `TerminalThemeHelper.resolveTheme` for `followAppTheme`.
pub fn follow_app_terminal_colors(p: &AppPalette) -> TerminalColors {
    if p.is_antigravity() {
        return builtin_colors(nexus_core::settings::TerminalThemeMode::AntigravityDark)
            .expect("antigravity colours are built in");
    }
    let rgb = |c: Rgba8| c.rgb_triple();
    let hx = |v: u32| rgb(Rgba8::hex(v));
    // herdr's own: its terminals are lighter than the window around them.
    if p.theme == AppTheme::Herdr {
        return TerminalColors {
            foreground: hx(0xD2D4D9),
            background: hx(0x17191D),
            cursor: hx(0xD2D4D9),
            selection: rgb(p.primary),
            // As near as an overlay comes to its #394454.
            selection_alpha: 0.28,
            search_hit: rgb(p.accent),
            search_current: rgb(p.warning),
            ansi: [
                0x45484F, 0xDC8C95, 0xA6BD91, 0xD8BE87, 0x96B2D7, 0xB5A2CE, 0x8CBDC3, 0xD2D4D9, 0x818793, 0xF0A5AD, 0xBAD5A2,
                0xEAD2A1, 0xB0CBEF, 0xCBB7E6, 0xA4D5DB, 0xF0F0F2,
            ]
            .map(hx),
        };
    }
    if p.is_light {
        return TerminalColors {
            foreground: rgb(p.title),
            background: rgb(p.background),
            cursor: rgb(p.primary),
            selection: rgb(p.primary),
            selection_alpha: 0.25,
            search_hit: hx(0xFFE58F),
            search_current: hx(0xFFC53D),
            // On a white background "white" must still be readable, so the
            // achromatic slots run from dark to mid grey.
            ansi: [
                hx(0x24292F),
                rgb(p.error),
                rgb(p.success),
                rgb(p.warning),
                rgb(p.primary),
                hx(0x8250DF),
                hx(0x0E7490),
                hx(0x6E7781),
                hx(0x57606A),
                hx(0xCF222E),
                hx(0x1A7F37),
                hx(0x9A6700),
                hx(0x0969DA),
                hx(0xA475F9),
                hx(0x1B7C83),
                hx(0x8C959F),
            ],
        };
    }
    TerminalColors {
        foreground: rgb(p.title),
        background: rgb(p.background),
        cursor: rgb(p.primary),
        selection: rgb(p.primary),
        selection_alpha: 0.35,
        search_hit: rgb(p.accent),
        search_current: rgb(p.primary),
        ansi: [
            hx(0x000000),
            rgb(p.error),
            rgb(p.success),
            rgb(p.warning),
            rgb(p.primary),
            rgb(p.title),
            rgb(p.accent),
            hx(0xE5E5E5),
            hx(0x666666),
            rgb(p.error),
            rgb(p.success),
            rgb(p.warning),
            rgb(p.primary),
            rgb(p.title),
            rgb(p.accent),
            hx(0xFFFFFF),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::settings::TerminalThemeMode;

    /// Literals of `_palettes` in `app_theme.dart` at b9040a3.
    const DART_BASE: [(AppTheme, [u32; 10]); 17] = [
        (AppTheme::Antigravity, [0x0D0E12, 0x16181F, 0x60A5FA, 0x34D399, 0x9AA0A6, 0xE2E4E9, 0x232630, 0xF87171, 0x34D399, 0xFBBF24]),
        (AppTheme::CatppuccinMocha, [0x1E1E2E, 0x2A2B3D, 0x89B4FA, 0xF9E2AF, 0xCDD6F4, 0xCBA6F7, 0x45475A, 0xF38BA8, 0xA6E3A1, 0xFAB387]),
        (AppTheme::CatppuccinMacchiato, [0x24273A, 0x303446, 0x8AADF4, 0xEED49F, 0xCAD3F5, 0xC6A0F6, 0x494D64, 0xED8796, 0xA6DA95, 0xF5A97F]),
        (AppTheme::VscodeDark, [0x1E1E1E, 0x252526, 0x3794FF, 0xDCDCAA, 0xCCCCCC, 0x4EC9B0, 0x3C3C3C, 0xF25555, 0x89D185, 0xCCA700]),
        (AppTheme::JetbrainsDarcula, [0x2B2B2B, 0x313335, 0x589DF6, 0xFFC66D, 0xA9B7C6, 0x749FC0, 0x4B4B4B, 0xD58684, 0x78A66D, 0xBBB529]),
        (AppTheme::TokyoNight, [0x1A1B26, 0x24283B, 0x7AA2F7, 0xE0AF68, 0xA9B1D6, 0x7DCFFF, 0x383E5A, 0xF7768E, 0x9ECE6A, 0xFF9E64]),
        (AppTheme::TokyoNightStorm, [0x24283B, 0x2E334D, 0x7AA2F7, 0xE0AF68, 0xC0CAF5, 0x7DCFFF, 0x414868, 0xF7768E, 0x9ECE6A, 0xFF9E64]),
        (AppTheme::Nord, [0x2E3440, 0x3B4252, 0x88C0D0, 0xEBCB8B, 0xECEFF4, 0x96B1CC, 0x4C566A, 0xD89FA4, 0xA3BE8C, 0xDAA08E]),
        (AppTheme::OneDarkPro, [0x282C34, 0x21252B, 0x61AFEF, 0xE5C07B, 0xABB2BF, 0xC678DD, 0x3E4451, 0xE17079, 0x98C379, 0xD19A66]),
        (AppTheme::Dracula, [0x282A36, 0x343746, 0xBD93F9, 0xF1FA8C, 0xF8F8F2, 0x8BE9FD, 0x44475A, 0xFF7575, 0x50FA7B, 0xFFB86C]),
        (AppTheme::MonokaiPro, [0x2D2A2E, 0x3A373B, 0xFFD866, 0xFC9867, 0xFCFCFA, 0x78DCE8, 0x49464E, 0xFF7295, 0xA9DC76, 0xFFD866]),
        (AppTheme::GruvboxDark, [0x282828, 0x32302F, 0x83A598, 0xFABD2F, 0xEBDBB2, 0x8EC07C, 0x504945, 0xFC6857, 0xB8BB26, 0xFE8019]),
        (AppTheme::Light, [0xFFFFFF, 0xF4F5F7, 0x2563EB, 0x047857, 0x4B5563, 0x111827, 0xE2E5EA, 0xB91C1C, 0x047857, 0xA16207]),
        (AppTheme::Dark2026, [0x121314, 0x191A1B, 0x3994BC, 0x73C991, 0xBFBFBF, 0xD7D7D7, 0x2A2B2C, 0xF48771, 0x73C991, 0xE0B97F]),
        (AppTheme::Light2026, [0xFFFFFF, 0xFAFAFD, 0x0069CC, 0x358231, 0x404040, 0x202020, 0xE2E2E5, 0xAD0707, 0x358231, 0x667309]),
        (AppTheme::DarkModern, [0x1F1F1F, 0x181818, 0x4DAAFC, 0x73C991, 0xCCCCCC, 0xE0E0E0, 0x2B2B2B, 0xF85149, 0x73C991, 0xCCA700]),
        (AppTheme::LightModern, [0xFFFFFF, 0xF8F8F8, 0x005FB8, 0x587C0C, 0x3B3B3B, 0x1F1F1F, 0xE5E5E5, 0xC72E0F, 0x587C0C, 0x8A6A00]),
    ];

    fn all() -> impl Iterator<Item = (AppTheme, &'static AppPalette)> {
        AppTheme::ALL.iter().map(|t| (*t, palette(*t)))
    }

    fn hsl_chroma(c: Rgba8) -> f64 {
        let h = to_hsl(c);
        h.s * (1.0 - (2.0 * h.l - 1.0).abs())
    }

    #[test]
    fn zed_one_light_uses_zeds_colours() {
        let p = palette(AppTheme::ZedOneLight);
        let got = [p.background, p.surface, p.primary, p.accent, p.text, p.title, p.input_border, p.error, p.success, p.warning];
        let want = [0xFAFAFA, 0xEBEBEC, 0x3C5DDC, 0x316D9A, 0x58585A, 0x242529, 0xC9C9CA, 0xB8402F, 0x4A7340, 0x7C6713];
        assert_eq!(got, want.map(Rgba8::hex));
        assert!(p.is_light);
    }

    #[test]
    fn zed_one_dark_uses_zeds_colours() {
        let p = palette(AppTheme::ZedOneDark);
        let got = [p.background, p.surface, p.primary, p.accent, p.text, p.title, p.input_border, p.error, p.success, p.warning];
        let want = [0x282C33, 0x2F343E, 0x74ADE8, 0x6EB4BF, 0xA9AFBC, 0xDCE0E5, 0x464B57, 0xD8898D, 0xA1C181, 0xDEC184];
        assert_eq!(got, want.map(Rgba8::hex));
        assert!(!p.is_light);
    }

    #[test]
    fn herdr_uses_the_colours_of_herdrs_graphite() {
        let p = palette(AppTheme::Herdr);
        let got = [p.background, p.surface, p.primary, p.accent, p.text, p.title, p.input_border, p.error, p.success, p.warning];
        let want = [0x101114, 0x17191D, 0x96B2D7, 0x8CBDC3, 0x98999B, 0xEEEEEF, 0x383A3D, 0xF0705F, 0xA6BD91, 0xE5C07B];
        assert_eq!(got, want.map(Rgba8::hex));
        assert_eq!((p.surface_secondary(), p.primary_text()), (Rgba8::hex(0x131518), Rgba8::hex(0xEEEEEF)));
        assert!(!p.is_light);
        // Its terminals have colours of their own.
        let t = follow_app_terminal_colors(p);
        assert_eq!((t.background, t.foreground), (Rgba8::hex(0x17191D).rgb_triple(), Rgba8::hex(0xD2D4D9).rgb_triple()));
        assert_eq!(t.ansi[6], Rgba8::hex(0x8CBDC3).rgb_triple());
    }

    #[test]
    fn the_squares_of_the_groups_stand_out_on_every_theme() {
        for (theme, p) in all() {
            let squares = GroupColor::ALL.map(|c| p.group_color(c));
            for (i, square) in squares.iter().enumerate() {
                // The sidebar lies on the window.
                let r = ratio(*square, p.background);
                assert!(r >= NON_TEXT_MINIMUM, "{}: square {i} is {r:.2}:1", theme.dart_name());
                assert!(!squares[..i].contains(square), "{}: square {i} twice", theme.dart_name());
            }
        }
    }

    #[test]
    fn every_theme_matches_dart_base_colours() {
        // Every Dart theme, and Zed One Dark, Zed One Light and Herdr (Rust only).
        assert_eq!(AppTheme::ALL.len(), DART_BASE.len() + 3);
        for (theme, expect) in DART_BASE {
            let p = palette(theme);
            let got = [
                p.background,
                p.surface,
                p.primary,
                p.accent,
                p.text,
                p.title,
                p.input_border,
                p.error,
                p.success,
                p.warning,
            ];
            for (i, (g, e)) in got.iter().zip(expect).enumerate() {
                assert_eq!(*g, Rgba8::hex(e), "{} colour #{i}", theme.dart_name());
            }
            assert_eq!(p.is_light, matches!(theme, AppTheme::Light | AppTheme::Light2026 | AppTheme::LightModern));
        }
    }

    #[test]
    fn every_palette_meets_wcag_aa_for_text() {
        for (theme, p) in all() {
            for bg in [p.background, p.surface] {
                let fgs = [
                    ("text", p.text.into()),
                    ("title", p.title.into()),
                    ("accent", p.accent.into()),
                    ("error", p.error.into()),
                    ("success", p.success.into()),
                    ("warning", p.warning.into()),
                    ("muted text", p.muted_text_f()),
                    ("dimText(0.3)", p.dim_text_f(0.3)),
                    ("hint", p.dim_text_f(0.5)),
                ];
                for (name, fg) in fgs {
                    let r = ratio_over(fg, bg);
                    assert!(r >= TEXT_MINIMUM, "{}: {name} on {bg:?} is {r:.2}:1", theme.dart_name());
                }
                let r = ratio(p.primary, bg);
                assert!(r >= TEXT_MINIMUM, "{}: primary on {bg:?} is {r:.2}:1", theme.dart_name());
                let r = ratio(p.input_outline_f(), bg);
                assert!(r >= NON_TEXT_MINIMUM, "{}: input outline on {bg:?} is {r:.2}:1", theme.dart_name());
            }
        }
    }

    #[test]
    fn outline_moves_only_as_far_as_needed() {
        let fg = Rgba8::hex(0x808080);
        assert_eq!(toward_contrast(fg, Rgba8::WHITE, &[Rgba8::BLACK.into()], 3.0).to_rgba8(), fg);
        let bg = Rgba8::hex(0x0D0E12);
        let c = toward_contrast(Rgba8::hex(0x232630), Rgba8::WHITE, &[bg.into()], 3.0);
        let r = ratio(c, bg);
        assert!((3.0..=3.4).contains(&r), "{r}");
    }

    #[test]
    fn dim_text_keeps_brighter_levels_as_they_are() {
        let p = palette(AppTheme::Dracula);
        assert_eq!(p.dim_text(0.9), p.text.with_alpha_f64(0.9));
        assert_eq!(p.dim_text_f(0.9).a, 0.9);
        // The alpha is 8-bit, so it matches the 0.01-step minimum within half a step.
        assert!((f64::from(p.dim_text(0.1).a) / 255.0 - p.min_readable_text_alpha()).abs() < 0.003);
    }

    #[test]
    fn default_colors_meet_aa_on_the_default_surfaces() {
        let p = palette(AppTheme::Antigravity);
        for fg in [p.muted_f(), p.text.into(), p.dim_text_f(0.3)] {
            for bg in [p.background.into(), p.surface.into(), p.surface_secondary_f()] {
                assert!(ratio_over(fg, bg) >= TEXT_MINIMUM, "{fg:?} on {bg:?}");
            }
        }
    }

    #[test]
    fn contrast_ratio_matches_the_wcag_reference_values() {
        assert!((ratio(Rgba8::WHITE, Rgba8::BLACK) - 21.0).abs() < 0.01);
        assert!((ratio(Rgba8::hex(0x777777), Rgba8::WHITE) - 4.48).abs() < 0.01);
    }

    #[test]
    fn the_two_new_light_themes_are_light() {
        for (t, p) in all() {
            let light = matches!(t, AppTheme::Light | AppTheme::Light2026 | AppTheme::LightModern | AppTheme::ZedOneLight);
            assert_eq!(p.is_light, light, "{}", t.dart_name());
        }
        assert!(palette(AppTheme::Light2026).is_light && palette(AppTheme::LightModern).is_light);
        assert!(!palette(AppTheme::Dark2026).is_light && !palette(AppTheme::DarkModern).is_light);
    }

    #[test]
    fn derived_colours_follow_the_palette() {
        let l = palette(AppTheme::Light);
        assert_eq!(l.background, Rgba8::WHITE);
        assert_eq!(l.primary_text(), l.title);
        assert!(l.ink().luminance() < 0.1);

        let a = palette(AppTheme::Antigravity);
        // Antigravity keeps its original hand-picked values.
        assert_eq!(a.background, Rgba8::hex(0x0D0E12));
        assert_eq!(a.surface, Rgba8::hex(0x16181F));
        assert_eq!(a.primary, Rgba8::hex(0x60A5FA));
        assert_eq!(a.input_border, Rgba8::hex(0x232630));
        assert_eq!(a.text, Rgba8::hex(0x9AA0A6));
        assert_eq!(a.surface_secondary(), Rgba8::hex(0x13151B));
        assert_eq!(a.muted(), Rgba8::hex(0x7B828E));
        assert_eq!(a.ink(), Rgba8::WHITE);
        assert_eq!(a.primary_text(), Rgba8::hex(0xE2E4E9));
    }

    /// Expected values come from an independent float simulation of
    /// Flutter 3.50's `Color.lerp` (`a*(1-t)+b*t`), `alphaBlend` and
    /// `computeLuminance` (python, scratchpad `sim2.py`), rounded to bytes
    /// only at the end with `(x*255).round()`.
    #[test]
    fn derived_colours_match_the_float_arithmetic_exactly() {
        let cases = [
            (AppTheme::Dracula, 0xAFB0B0, 0x81838E, 0x2E313E, 0xFCFCF9),
            (AppTheme::Light, 0x68707C, 0x878F99, 0xF9FAFB, 0x111827),
            (AppTheme::Nord, 0xABAFB6, 0x868D9C, 0x353B49, 0xF6F7FA),
        ];
        for (t, muted, outline, ss, pt) in cases {
            let p = palette(t);
            let n = t.dart_name();
            assert_eq!(p.muted(), Rgba8::hex(muted), "{n} muted");
            assert_eq!(p.input_outline(), Rgba8::hex(outline), "{n} outline");
            assert_eq!(p.surface_secondary(), Rgba8::hex(ss), "{n} surface_secondary");
            assert_eq!(p.primary_text(), Rgba8::hex(pt), "{n} primary_text");
        }
    }

    #[test]
    fn primary_text_stays_neutral_and_readable_on_every_palette() {
        for (t, p) in all() {
            assert!(hsl_chroma(p.primary_text()) < 0.15, "{}", t.dart_name());
            for bg in [p.background, p.surface] {
                assert!(ratio(p.primary_text_f(), bg) >= TEXT_MINIMUM, "{}", t.dart_name());
            }
        }
    }

    #[test]
    fn muted_text_meets_aa_on_every_palette_surface() {
        for (t, p) in all() {
            for bg in [p.background.into(), p.surface.into(), p.surface_secondary_f()] {
                assert!(ratio(p.muted_f(), bg) >= TEXT_MINIMUM, "{}", t.dart_name());
            }
        }
    }

    #[test]
    fn on_primary_is_the_higher_contrast_of_white_and_black() {
        assert_eq!(palette(AppTheme::Light).on_primary(), Rgba8::WHITE);
        assert_eq!(palette(AppTheme::MonokaiPro).on_primary(), Rgba8::BLACK);
    }

    #[test]
    fn adaptive_is_the_identity_on_dark_palettes() {
        let c = Rgba8::hex(0x98C379);
        for (_, p) in all().filter(|(_, p)| !p.is_light) {
            assert_eq!(p.adaptive(c), c);
        }
    }

    #[test]
    fn adaptive_maps_dark_surfaces_light_and_light_text_readable() {
        let p = palette(AppTheme::Light);
        assert!(p.adaptive(Rgba8::hex(0x171B24)).luminance() > 0.75);
        for fg in [0xD8DEE9, 0x98C379, 0xE5C07B, 0xFFFFFF] {
            let c = p.adaptive(Rgba8::hex(fg));
            assert!(ratio(c, p.background) >= TEXT_MINIMUM, "{fg:06X} -> {c:?}");
        }
    }

    #[test]
    fn adaptive_keeps_alpha() {
        let c = palette(AppTheme::Light).adaptive(Rgba8 { a: 0x40, ..Rgba8::hex(0x61AFEF) });
        assert_eq!(c.a, 0x40);
    }

    #[test]
    fn terminal_following_a_light_app_theme_uses_readable_achromatic_colours() {
        let p = palette(AppTheme::Light);
        let t = follow_app_terminal_colors(p);
        assert_eq!(t.background, p.background.rgb_triple());
        let c = |r: Rgb| Rgba8::rgb(r.0, r.1, r.2);
        for fg in [t.foreground, t.ansi[7], t.ansi[8]] {
            assert!(ratio(c(fg), p.background) >= TEXT_MINIMUM, "{fg:?}");
        }
        assert!((t.selection_alpha - 0.25).abs() < 1e-6);
    }

    #[test]
    fn terminal_following_antigravity_is_the_calibrated_dark_set() {
        let p = palette(AppTheme::Antigravity);
        let t = follow_app_terminal_colors(p);
        assert_eq!(t, builtin_colors(TerminalThemeMode::AntigravityDark).unwrap());
        assert_eq!(t.background, Rgb(0x0D, 0x0E, 0x12));
        assert_eq!(t.foreground, Rgb(0xE2, 0xE5, 0xEB));
        assert_eq!(t.cursor, Rgb(0x60, 0xA5, 0xFA));
        assert_eq!(t.ansi[0], Rgb(0x16, 0x18, 0x1E));
        assert_eq!(t.ansi[15], Rgb(0xFF, 0xFF, 0xFF));
    }

    #[test]
    fn terminal_following_a_dark_app_theme_uses_its_palette() {
        let p = palette(AppTheme::Dracula);
        let t = follow_app_terminal_colors(p);
        assert_eq!(t.foreground, p.title.rgb_triple());
        assert_eq!(t.ansi[1], p.error.rgb_triple());
        assert_eq!(t.ansi[6], p.accent.rgb_triple());
        assert_eq!(t.ansi[7], Rgb(0xE5, 0xE5, 0xE5));
        assert!((t.selection_alpha - 0.35).abs() < 1e-6);
    }
}
