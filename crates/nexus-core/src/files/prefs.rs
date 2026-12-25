//! The File Explorer's settings as the page uses them
//! (`file_explorer_*` in `settings.yaml`). The loader has already turned
//! what the file says into one of Dart's names, or left the default.

use crate::files::entry::SortKey;
use crate::settings::Settings;

/// `FileExplorerDensity`: the height of a row and the sizes in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Compact,
    Standard,
    Large,
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Compact, Density::Standard, Density::Large];

    pub fn name(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Standard => "standard",
            Density::Large => "large",
        }
    }

    pub fn row_height(self) -> f32 {
        match self {
            Density::Compact => 22.0,
            Density::Standard => 28.0,
            Density::Large => 34.0,
        }
    }

    pub fn font_size(self) -> f32 {
        match self {
            Density::Compact => 11.5,
            Density::Standard => 13.0,
            Density::Large => 15.0,
        }
    }

    pub fn icon_size(self) -> f32 {
        match self {
            Density::Compact => 14.0,
            Density::Standard => 18.0,
            Density::Large => 22.0,
        }
    }

    /// One step up (`Ctrl +`); the largest stays.
    pub fn larger(self) -> Density {
        match self {
            Density::Compact => Density::Standard,
            _ => Density::Large,
        }
    }

    /// One step down (`Ctrl -`); the smallest stays.
    pub fn smaller(self) -> Density {
        match self {
            Density::Large => Density::Standard,
            _ => Density::Compact,
        }
    }
}

/// `FileExplorerFontFamily`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplorerFont {
    Monospace,
    SansSerif,
}

impl ExplorerFont {
    pub fn name(self) -> &'static str {
        match self {
            ExplorerFont::Monospace => "monospace",
            ExplorerFont::SansSerif => "sansSerif",
        }
    }
}

/// `FileExplorerIconTheme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconTheme {
    Smart,
    Classic,
}

impl IconTheme {
    pub fn name(self) -> &'static str {
        match self {
            IconTheme::Smart => "smart",
            IconTheme::Classic => "classic",
        }
    }
}

/// `FileExplorerStatusBarStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusBarStyle {
    Detailed,
    Minimal,
}

impl StatusBarStyle {
    pub fn name(self) -> &'static str {
        match self {
            StatusBarStyle::Detailed => "detailed",
            StatusBarStyle::Minimal => "minimal",
        }
    }
}

impl Settings {
    pub fn explorer_density(&self) -> Density {
        match self.file_explorer_density.as_str() {
            "compact" => Density::Compact,
            "large" => Density::Large,
            _ => Density::Standard,
        }
    }

    pub fn set_explorer_density(&mut self, density: Density) {
        self.file_explorer_density = density.name().to_string();
    }

    pub fn explorer_font(&self) -> ExplorerFont {
        if self.file_explorer_font_family == "sansSerif" { ExplorerFont::SansSerif } else { ExplorerFont::Monospace }
    }

    pub fn set_explorer_font(&mut self, font: ExplorerFont) {
        self.file_explorer_font_family = font.name().to_string();
    }

    pub fn explorer_icons(&self) -> IconTheme {
        if self.file_explorer_icon_theme == "classic" { IconTheme::Classic } else { IconTheme::Smart }
    }

    pub fn set_explorer_icons(&mut self, theme: IconTheme) {
        self.file_explorer_icon_theme = theme.name().to_string();
    }

    pub fn explorer_status_bar(&self) -> StatusBarStyle {
        if self.file_explorer_status_bar == "minimal" { StatusBarStyle::Minimal } else { StatusBarStyle::Detailed }
    }

    pub fn set_explorer_status_bar(&mut self, style: StatusBarStyle) {
        self.file_explorer_status_bar = style.name().to_string();
    }

    /// The column the panes are sorted by, and whether downwards.
    pub fn explorer_sort(&self) -> (SortKey, bool) {
        let key = match self.file_explorer_sort_key.as_str() {
            "size" => SortKey::Size,
            "modified" => SortKey::Modified,
            "type" => SortKey::Type,
            _ => SortKey::Name,
        };
        (key, self.file_explorer_sort_descending)
    }

    pub fn set_explorer_sort(&mut self, key: SortKey, descending: bool) {
        self.file_explorer_sort_key = key.name().to_string();
        self.file_explorer_sort_descending = descending;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{parse_settings, render_settings};

    #[test]
    fn the_defaults_are_darts() {
        let s = Settings::default();
        assert_eq!(s.explorer_density(), Density::Standard);
        assert_eq!(s.explorer_font(), ExplorerFont::Monospace);
        assert_eq!(s.explorer_icons(), IconTheme::Smart);
        assert_eq!(s.explorer_status_bar(), StatusBarStyle::Detailed);
        assert_eq!(s.explorer_sort(), (SortKey::Name, false));
    }

    #[test]
    fn a_density_has_darts_three_sizes_and_steps_stop_at_the_ends() {
        let sizes: Vec<_> = Density::ALL.iter().map(|d| (d.row_height(), d.font_size(), d.icon_size())).collect();
        assert_eq!(sizes, [(22.0, 11.5, 14.0), (28.0, 13.0, 18.0), (34.0, 15.0, 22.0)]);
        assert_eq!(Density::Compact.larger().larger().larger(), Density::Large);
        assert_eq!(Density::Large.smaller().smaller().smaller(), Density::Compact);
        assert_eq!(Density::Standard.larger(), Density::Large);
        assert_eq!(Density::Standard.smaller(), Density::Compact);
    }

    #[test]
    fn what_is_set_is_written_and_read_back() {
        let mut s = Settings::default();
        s.set_explorer_density(Density::Large);
        s.set_explorer_font(ExplorerFont::SansSerif);
        s.set_explorer_icons(IconTheme::Classic);
        s.set_explorer_status_bar(StatusBarStyle::Minimal);
        for key in SortKey::ALL {
            s.set_explorer_sort(key, false);
            assert_eq!(s.explorer_sort(), (key, false));
        }
        s.set_explorer_sort(SortKey::Modified, true);
        let text = render_settings(&s);
        for line in [
            "file_explorer_density: \"large\"",
            "file_explorer_font_family: \"sansSerif\"",
            "file_explorer_icon_theme: \"classic\"",
            "file_explorer_status_bar: \"minimal\"",
            "file_explorer_sort_key: \"modified\"",
            "file_explorer_sort_descending: true",
        ] {
            assert!(text.contains(line), "{line} in\n{text}");
        }
        let back = parse_settings(&text).unwrap();
        assert_eq!(back.explorer_density(), Density::Large);
        assert_eq!(back.explorer_font(), ExplorerFont::SansSerif);
        assert_eq!(back.explorer_icons(), IconTheme::Classic);
        assert_eq!(back.explorer_status_bar(), StatusBarStyle::Minimal);
        assert_eq!(back.explorer_sort(), (SortKey::Modified, true));
    }

    #[test]
    fn the_file_is_read_as_dart_reads_it() {
        // Density, font and icons without regard to case; the sort key
        // exactly; "descending" only for the word true.
        let s = parse_settings(
            "file_explorer_density: \" LARGE \"\nfile_explorer_font_family: SANSSERIF\nfile_explorer_icon_theme: Classic\n\
             file_explorer_status_bar: \" Minimal\"\nfile_explorer_sort_key: size\nfile_explorer_sort_descending: \"true\"\n",
        )
        .unwrap();
        assert_eq!(s.explorer_density(), Density::Large);
        assert_eq!(s.explorer_font(), ExplorerFont::SansSerif);
        assert_eq!(s.explorer_icons(), IconTheme::Classic);
        assert_eq!(s.explorer_status_bar(), StatusBarStyle::Minimal);
        assert_eq!(s.explorer_sort(), (SortKey::Size, true));
        // What is no name of Dart's leaves the default.
        let s = parse_settings(
            "file_explorer_density: huge\nfile_explorer_sort_key: Size\nfile_explorer_sort_descending: yes\n",
        )
        .unwrap();
        assert_eq!(s.explorer_density(), Density::Standard);
        assert_eq!(s.explorer_sort(), (SortKey::Name, false));
    }
}
