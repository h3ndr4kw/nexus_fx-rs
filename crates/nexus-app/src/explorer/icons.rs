//! The icon of a row (`_fileIcon` in `file_explorer_view.dart`).

use nexus_core::files::{FileEntry, IconTheme};

use crate::assets::IconName;
use crate::theme::palette::{AppPalette, Rgba8};

/// What an icon is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Primary,
    Success,
    Warning,
    Error,
    /// `textColor`.
    Text,
    Muted,
    /// One of Dart's fixed colours, made readable on a light theme.
    Adaptive(u32),
}

impl Tint {
    pub fn color(self, p: &AppPalette) -> Rgba8 {
        match self {
            Tint::Primary => p.primary,
            Tint::Success => p.success,
            Tint::Warning => p.warning,
            Tint::Error => p.error,
            Tint::Text => p.text,
            Tint::Muted => p.muted(),
            Tint::Adaptive(hex) => p.adaptive(Rgba8::hex(hex)),
        }
    }
}

/// The text after the last dot, in lower case: `.gitignore` is
/// `gitignore`, and a name without a dot has none.
pub fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).unwrap_or_default()
}

/// The icon of `entry` and its colour. A marked row draws it in the
/// success colour; that is the caller's.
pub fn entry_icon(entry: &FileEntry, theme: IconTheme) -> (IconName, Tint) {
    if entry.is_parent() {
        return (IconName::ArrowUpward, Tint::Primary);
    }
    if entry.is_dir {
        return (IconName::FolderRounded, Tint::Warning);
    }
    if theme == IconTheme::Classic {
        return (IconName::InsertDriveFileOutlined, Tint::Text);
    }
    match extension(&entry.name).as_str() {
        "dart" | "py" | "js" | "ts" | "html" | "css" | "c" | "cpp" | "h" | "go" | "rs" | "java" | "kt" | "php" | "rb" | "sql" => {
            (IconName::CodeRounded, Tint::Adaptive(0x56B6C2))
        }
        "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" => (IconName::Terminal, Tint::Success),
        "yaml" | "yml" | "json" | "xml" | "toml" | "ini" | "conf" | "cfg" | "env" | "properties" => (IconName::Tune, Tint::Warning),
        "gitignore" | "gitattributes" | "lock" => (IconName::LockOutline, Tint::Muted),
        "zip" | "tar" | "gz" | "tgz" | "7z" | "rar" | "bz2" | "xz" => (IconName::ArchiveOutlined, Tint::Adaptive(0xD19A66)),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "ico" | "webp" | "bmp" => (IconName::ImageOutlined, Tint::Adaptive(0xC678DD)),
        "txt" | "md" | "markdown" | "doc" | "docx" | "pdf" | "rtf" => (IconName::DescriptionOutlined, Tint::Primary),
        "log" | "out" | "err" => (IconName::ArticleOutlined, Tint::Error),
        "pcap" | "pcapng" | "cap" => (IconName::NetworkCheckRounded, Tint::Success),
        "exe" | "dll" | "so" | "dylib" | "bin" | "msi" | "apk" => (IconName::SettingsApplicationsOutlined, Tint::Success),
        "pem" | "crt" | "cer" | "key" | "pub" | "pfx" | "p12" => (IconName::Key, Tint::Warning),
        _ => (IconName::InsertDriveFileOutlined, Tint::Text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> FileEntry {
        FileEntry { name: name.into(), path: name.into(), is_dir: false, size: 0, modified: None, modified_text: None }
    }

    #[test]
    fn the_extension_is_what_follows_the_last_dot_in_lower_case() {
        assert_eq!(extension("a.tar.GZ"), "gz");
        assert_eq!(extension(".gitignore"), "gitignore");
        assert_eq!(extension("Makefile"), "");
        assert_eq!(extension("trailing."), "");
    }

    #[test]
    fn smart_icons_go_by_extension_and_classic_ones_do_not() {
        let smart = |name: &str| entry_icon(&file(name), IconTheme::Smart);
        assert_eq!(smart("main.RS"), (IconName::CodeRounded, Tint::Adaptive(0x56B6C2)));
        assert_eq!(smart("run.ps1"), (IconName::Terminal, Tint::Success));
        assert_eq!(smart("server_config.yaml"), (IconName::Tune, Tint::Warning));
        assert_eq!(smart(".gitignore"), (IconName::LockOutline, Tint::Muted));
        assert_eq!(smart("x.tgz"), (IconName::ArchiveOutlined, Tint::Adaptive(0xD19A66)));
        assert_eq!(smart("x.webp"), (IconName::ImageOutlined, Tint::Adaptive(0xC678DD)));
        assert_eq!(smart("notes.md"), (IconName::DescriptionOutlined, Tint::Primary));
        assert_eq!(smart("sys.log"), (IconName::ArticleOutlined, Tint::Error));
        assert_eq!(smart("a.pcapng"), (IconName::NetworkCheckRounded, Tint::Success));
        assert_eq!(smart("a.dll"), (IconName::SettingsApplicationsOutlined, Tint::Success));
        assert_eq!(smart("id.pub"), (IconName::Key, Tint::Warning));
        assert_eq!(smart("README"), (IconName::InsertDriveFileOutlined, Tint::Text));
        assert_eq!(entry_icon(&file("main.rs"), IconTheme::Classic), (IconName::InsertDriveFileOutlined, Tint::Text));
    }

    #[test]
    fn a_folder_and_the_parent_entry_have_their_own_icons_in_both_themes() {
        let dir = FileEntry { is_dir: true, ..file("src.rs") };
        for theme in [IconTheme::Smart, IconTheme::Classic] {
            assert_eq!(entry_icon(&dir, theme), (IconName::FolderRounded, Tint::Warning));
            assert_eq!(entry_icon(&FileEntry::parent("/"), theme), (IconName::ArrowUpward, Tint::Primary));
        }
    }
}
