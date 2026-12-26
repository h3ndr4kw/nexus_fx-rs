//! Bundled assets: the icons the shell uses, compiled into the binary.
//!
//! Material Icons SVGs come from github.com/google/material-design-icons
//! (`src/<category>/<name>/<style>/24px.svg`, Apache-2.0, see
//! `assets/icons/LICENSE`). `sidebar_left_on/off.svg` are not Material icons:
//! they redraw the geometry of Dart's `SidebarIconPainter`, and `split_screen.svg`
//! that of `_SplitIconPainter` (`nexus_screen.dart`). `fullscreen.svg`,
//! `fullscreen_exit.svg` and `terminal_prompt.svg` are drawn for this app, in the
//! line weight of the sidebar icons. `agent_claude.svg`,
//! `agent_antigravity.svg` and `agent_opencode.svg` are drawn for this app too:
//! they are not the logos of Claude, Antigravity and OpenCode. So is
//! `progress_ring.svg`.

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

            /// The path of the icon turned clockwise. It is drawn turned:
            /// turning the picture instead (gpui's `Transformation`) shows a
            /// line of whatever lies beside it in the texture atlas.
            pub fn turned_path(self, degrees: u16) -> SharedString {
                match degrees % 360 {
                    0 => self.path(),
                    degrees => format!("{}{TURN}{degrees}", self.file_path()).into(),
                }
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
    AgentAntigravity => "agent_antigravity.svg",
    AgentClaude => "agent_claude.svg",
    AgentOpenCode => "agent_opencode.svg",
    Block => "block.svg",
    CheckBox => "check_box.svg",
    CheckBoxOutlineBlank => "check_box_outline_blank.svg",
    CheckCircle => "check_circle.svg",
    ErrorFilled => "error.svg",
    ExpandLess => "expand_less.svg",
    ExpandMore => "expand_more.svg",
    Pause => "pause.svg",
    PauseCircle => "pause_circle.svg",
    Schedule => "schedule.svg",
    LayersOutlined => "layers_outlined.svg",
    SwapHoriz => "swap_horiz.svg",
    OpenInNew => "open_in_new.svg",
    EditNote => "edit_note.svg",
    Save => "save.svg",
    CompareArrows => "compare_arrows.svg",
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
    ProgressRing => "progress_ring.svg",
    Refresh => "refresh.svg",
    Tune => "tune.svg",
    Key => "key.svg",
    KeyboardArrowDown => "keyboard_arrow_down.svg",
    KeyboardArrowUp => "keyboard_arrow_up.svg",
    Check => "check.svg",
    CloudQueue => "cloud_queue.svg",
    Close => "close.svg",
    CropSquare => "crop_square.svg",
    FilterNoneOutlined => "filter_none_outlined.svg",
    FolderOpen => "folder_open.svg",
    TerminalPrompt => "terminal_prompt.svg",
    Fullscreen => "fullscreen.svg",
    FullscreenExit => "fullscreen_exit.svg",
    LightModeOutlined => "light_mode_outlined.svg",
    PaletteOutlined => "palette_outlined.svg",
    Remove => "remove.svg",
    Search => "search.svg",
    SettingsOutlined => "settings_outlined.svg",
    SidebarLeftOff => "sidebar_left_off.svg",
    SidebarLeftOn => "sidebar_left_on.svg",
    SidebarRightOff => "sidebar_right_off.svg",
    SidebarRightOn => "sidebar_right_on.svg",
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
    CloudOutlined => "cloud_outlined.svg",
    ComputerRounded => "computer_rounded.svg",
    StorageRounded => "storage_rounded.svg",
    EditOutlined => "edit_outlined.svg",
    ArrowDownward => "arrow_downward.svg",
    InsertDriveFileOutlined => "insert_drive_file_outlined.svg",
    CodeRounded => "code_rounded.svg",
    ArchiveOutlined => "archive_outlined.svg",
    ImageOutlined => "image_outlined.svg",
    NetworkCheckRounded => "network_check_rounded.svg",
    SettingsApplicationsOutlined => "settings_applications_outlined.svg",
    Sync => "sync.svg",
    CheckCircleOutline => "check_circle_outline.svg",
    RadioButtonUnchecked => "radio_button_unchecked.svg",
    ViewColumn => "view_column.svg",
    ViewAgenda => "view_agenda.svg",
    FolderRounded => "folder_rounded.svg",
    FormatSizeRounded => "format_size_rounded.svg",
    FontDownloadOutlined => "font_download_outlined.svg",
    InfoOutline => "info_outline.svg",
    RemoveRedEyeOutlined => "remove_red_eye_outlined.svg",
    RadioButtonChecked => "radio_button_checked.svg",
    Computer => "computer.svg",
    AddLink => "add_link.svg",
    KeyboardOutlined => "keyboard_outlined.svg",
    Keyboard => "keyboard.svg",
    FilterList => "filter_list.svg",
    NoteAddOutlined => "note_add_outlined.svg",
    UnfoldLessRounded => "unfold_less_rounded.svg",
    MenuBookRounded => "menu_book_rounded.svg",
    LightbulbOutline => "lightbulb_outline.svg",
    CampaignOutlined => "campaign_outlined.svg",
    ReportOutlined => "report_outlined.svg",
    BrokenImageOutlined => "broken_image_outlined.svg",
    KeyboardArrowRight => "keyboard_arrow_right.svg",
    HomeOutlined => "home_outlined.svg",
    PushPinOutlined => "push_pin_outlined.svg",
    DesktopWindowsOutlined => "desktop_windows_outlined.svg",
    MusicNote => "music_note.svg",
    MovieOutlined => "movie_outlined.svg",
}

/// Between an icon's path and its turn in degrees.
const TURN: &str = "?turn=";

/// `svg` turned clockwise around the middle of its viewBox.
fn turned_svg(svg: &str, degrees: u16) -> Option<String> {
    let view_box = svg.split_once("viewBox=\"")?.1.split_once('"')?.0;
    let numbers: Vec<f32> = view_box.split_whitespace().map_while(|n| n.parse().ok()).collect();
    let [x, y, width, height] = numbers[..] else { return None };
    let (open, rest) = svg.split_at(svg.find('>')? + 1);
    let (body, close) = rest.split_at(rest.rfind("</svg>")?);
    Some(format!("{open}<g transform=\"rotate({degrees} {} {})\">{body}</g>{close}", x + width / 2.0, y + height / 2.0))
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let Some((file, degrees)) = path.split_once(TURN) else { return Ok(icon_bytes(path).map(Cow::Borrowed)) };
        let turned = || turned_svg(std::str::from_utf8(icon_bytes(file)?).ok()?, degrees.parse().ok()?);
        Ok(turned().map(|svg| Cow::Owned(svg.into_bytes())))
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

    #[test]
    fn a_turned_icon_is_the_same_drawing_around_its_middle() {
        let icon = IconName::AgentClaude;
        assert_eq!(icon.turned_path(0), icon.path());
        let load = |path: SharedString| String::from_utf8(Assets.load(&path).unwrap().expect("bundled").into_owned()).unwrap();
        let (plain, turned) = (load(icon.path()), load(icon.turned_path(135)));
        assert!(turned.starts_with("<svg") && turned.trim_end().ends_with("</g></svg>"), "{turned}");
        assert_eq!(turned.replacen("<g transform=\"rotate(135 12 12)\">", "", 1).replacen("</g>", "", 1), plain);
        // The middle comes from the viewBox (Material icons begin above 0).
        assert_eq!(turned_svg("<svg viewBox=\"0 -960 960 960\"><path/></svg>", 45).unwrap(),
            "<svg viewBox=\"0 -960 960 960\"><g transform=\"rotate(45 480 -480)\"><path/></g></svg>");
        assert!(Assets.load("icons/none.svg?turn=45").unwrap().is_none());
        assert!(Assets.load("icons/agent_claude.svg?turn=x").unwrap().is_none());
    }
}
