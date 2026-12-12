//! Bundled assets: the icons the shell uses, compiled into the binary.
//!
//! Material Icons SVGs come from github.com/google/material-design-icons
//! (`src/<category>/<name>/<style>/24px.svg`, Apache-2.0, see
//! `assets/icons/LICENSE`). `sidebar_left_on/off.svg` are not Material icons:
//! they redraw the geometry of Dart's `SidebarIconPainter`, and `split_screen.svg`
//! that of `_SplitIconPainter` (`nexus_screen.dart`).

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// An icon from `assets/icons`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum IconName { $($variant),* }

        impl IconName {
            pub const ALL: &[IconName] = &[$(IconName::$variant),*];

            /// The asset path gpui's `svg()` loads.
            pub fn path(self) -> SharedString {
                self.file_path().into()
            }

            /// The same path as a `&'static str` (menu items take one).
            pub fn file_path(self) -> &'static str {
                match self { $(IconName::$variant => concat!("icons/", $file)),* }
            }
        }

        fn icon_bytes(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file) => Some(include_bytes!(concat!("../assets/icons/", $file)))),*,
                _ => None,
            }
        }
    };
}

icons! {
    Add => "add.svg",
    ArrowDropDown => "arrow_drop_down.svg",
    ArrowUpward => "arrow_upward.svg",
    Bolt => "bolt.svg",
    ChevronRight => "chevron_right.svg",
    Clear => "clear.svg",
    ContentCut => "content_cut.svg",
    CopyOutlined => "copy_outlined.svg",
    CopyRounded => "copy_rounded.svg",
    GppBadOutlined => "gpp_bad_outlined.svg",
    VerifiedUserOutlined => "verified_user_outlined.svg",
    CreateNewFolderOutlined => "create_new_folder_outlined.svg",
    DeleteOutline => "delete_outline.svg",
    DnsOutlined => "dns_outlined.svg",
    DownloadOutlined => "download_outlined.svg",
    DriveFolderUpload => "drive_folder_upload.svg",
    Edit => "edit.svg",
    FileCopyOutlined => "file_copy_outlined.svg",
    Folder => "folder.svg",
    FolderOutlined => "folder_outlined.svg",
    FolderShared => "folder_shared.svg",
    FolderSpecialOutlined => "folder_special_outlined.svg",
    PasteOutlined => "paste_outlined.svg",
    PlayArrow => "play_arrow.svg",
    Refresh => "refresh.svg",
    Tune => "tune.svg",
    Key => "key.svg",
    KeyboardArrowDown => "keyboard_arrow_down.svg",
    Check => "check.svg",
    CloudQueue => "cloud_queue.svg",
    Close => "close.svg",
    CropSquare => "crop_square.svg",
    FilterNoneOutlined => "filter_none_outlined.svg",
    FolderOpen => "folder_open.svg",
    Fullscreen => "fullscreen.svg",
    FullscreenExit => "fullscreen_exit.svg",
    LightModeOutlined => "light_mode_outlined.svg",
    PaletteOutlined => "palette_outlined.svg",
    Remove => "remove.svg",
    Search => "search.svg",
    SettingsOutlined => "settings_outlined.svg",
    SidebarLeftOff => "sidebar_left_off.svg",
    SidebarLeftOn => "sidebar_left_on.svg",
    Terminal => "terminal.svg",
    VerticalSplitOutlined => "vertical_split_outlined.svg",
    AltRoute => "alt_route.svg",
    Cable => "cable.svg",
    DescriptionOutlined => "description_outlined.svg",
    ArticleOutlined => "article_outlined.svg",
    DriveFileMoveOutlined => "drive_file_move_outlined.svg",
    StopCircleOutlined => "stop_circle_outlined.svg",
    ErrorOutline => "error_outline.svg",
    LockOutline => "lock_outline.svg",
    SettingsEthernet => "settings_ethernet.svg",
    Visibility => "visibility.svg",
    VisibilityOff => "visibility_off.svg",
    ClearAll => "clear_all.svg",
    ControlPointDuplicate => "control_point_duplicate.svg",
    DeleteOutlineRounded => "delete_outline_rounded.svg",
    SplitscreenOutlined => "splitscreen_outlined.svg",
    SplitScreen => "split_screen.svg",
    TabUnselected => "tab_unselected.svg",
    Copy => "copy.svg",
    Paste => "paste.svg",
    ContentPasteGo => "content_paste_go.svg",
    SelectAll => "select_all.svg",
    SaveAlt => "save_alt.svg",
    ZoomIn => "zoom_in.svg",
    ZoomOut => "zoom_out.svg",
    RestartAlt => "restart_alt.svg",
    HelpOutline => "help_outline.svg",
    Logout => "logout.svg",
    WarningAmberRounded => "warning_amber_rounded.svg",
    FileUploadOutlined => "file_upload_outlined.svg",
    FileDownloadOutlined => "file_download_outlined.svg",
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(icon_bytes(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(IconName::ALL.iter().map(|i| i.path()).filter(|p| p.starts_with(path)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_bundled_svg() {
        for icon in IconName::ALL {
            let bytes = Assets.load(&icon.path()).unwrap().unwrap_or_else(|| panic!("{icon:?} missing"));
            assert!(std::str::from_utf8(&bytes).unwrap().starts_with("<svg"), "{icon:?}");
        }
    }
}
