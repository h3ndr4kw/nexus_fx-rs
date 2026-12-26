//! The sidebar beside a single pane of this computer: Home, the folders of
//! the user, the folders pinned, OneDrive, and the drives with how full they
//! are. Not in Dart (owner, 2026-12-26). The drawing is in `places_view.rs`.
//!
//! A drive on another computer can keep its answer for a minute. Each is
//! asked on a thread of its own, so neither the page nor another drive waits.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, MouseDownEvent, Pixels, Point, ScrollHandle, Task, Window};
use nexus_core::files::{DriveInfo, LocalDrive, UserFolder, cloud_folders, drive_info, local_drives, user_folders};
use nexus_core::settings::{PLACES_WIDTH_DEFAULT, PLACES_WIDTH_MAX, PLACES_WIDTH_MIN, SettingsStore};
use tokio::sync::oneshot;

use crate::explorer::model::Side;
use crate::assets::IconName;
use crate::explorer::ops::{leaf, same_dir};
use crate::explorer::page::{ExplorerPage, Tone};
use crate::widgets::menu::show_popup_menu;

/// While the sidebar is shown, the drives are asked again after this long.
const EVERY: Duration = Duration::from_secs(10);

/// Where the places come from: the system, or a test.
pub(crate) trait PlacesSource: Send + Sync {
    /// Asks no drive: the page may wait for it.
    fn drives(&self) -> Vec<LocalDrive>;
    /// These may take their time.
    fn drive_info(&self, drive: LocalDrive) -> DriveInfo;
    fn folders(&self) -> Vec<(UserFolder, String)>;
    fn clouds(&self) -> Vec<String>;
}

struct SystemPlaces;

impl PlacesSource for SystemPlaces {
    fn drives(&self) -> Vec<LocalDrive> {
        local_drives()
    }
    fn drive_info(&self, drive: LocalDrive) -> DriveInfo {
        drive_info(drive)
    }
    fn folders(&self) -> Vec<(UserFolder, String)> {
        user_folders()
    }
    fn clouds(&self) -> Vec<String> {
        cloud_folders(|name| std::env::var(name).ok())
    }
}

/// What a folder is called in the sidebar: its name, or `D:\\` for a drive.
pub(super) fn place_name(path: &str) -> &str {
    let name = leaf(path.trim_end_matches(['/', '\\']), true);
    if name.is_empty() || name.ends_with(':') { path } else { name }
}

/// One row (or tile) of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlaceId {
    Home,
    Folder(UserFolder),
    /// By their place in the settings.
    Pin(usize),
    Cloud(usize),
    Drive(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Question {
    Folders,
    Drive(char),
}

/// What the sidebar shows, as last answered.
pub(super) struct Places {
    pub(super) folders: Vec<(UserFolder, String)>,
    pub(super) clouds: Vec<String>,
    pub(super) drives: Vec<LocalDrive>,
    pub(super) info: HashMap<char, DriveInfo>,
    asking: HashMap<Question, Task<()>>,
    asked: Option<Instant>,
    again: Option<Task<()>>,
    source: Arc<dyn PlacesSource>,
    pub(super) scroll: ScrollHandle,
    /// The width since it was changed here; before that, the stored one.
    pub(super) width: Option<f32>,
    /// The handle being dragged: where the pointer took it, and the width then.
    drag: Option<(f32, f32)>,
    pub(super) handle_hover: bool,
}

impl Default for Places {
    fn default() -> Self {
        Places {
            folders: Vec::new(),
            clouds: Vec::new(),
            drives: Vec::new(),
            info: HashMap::new(),
            asking: HashMap::new(),
            asked: None,
            again: None,
            source: Arc::new(SystemPlaces),
            scroll: ScrollHandle::new(),
            width: None,
            drag: None,
            handle_hover: false,
        }
    }
}

impl Places {
    /// The place that the folder `path` is, else the drive it is on.
    pub(super) fn lit(&self, home: &str, pins: &[String], path: &str) -> Option<PlaceId> {
        let here = |place: &str| same_dir(place, path, true);
        if here(home) {
            return Some(PlaceId::Home);
        }
        let folder = self.folders.iter().find(|(_, place)| here(place)).map(|(folder, _)| PlaceId::Folder(*folder));
        folder
            .or_else(|| pins.iter().position(|place| here(place)).map(PlaceId::Pin))
            .or_else(|| self.clouds.iter().position(|place| here(place)).map(PlaceId::Cloud))
            .or_else(|| self.drives.iter().find(|drive| drive.holds(path)).map(|drive| PlaceId::Drive(drive.letter)))
    }

    /// The drives are asked again when the sidebar is drawn next.
    pub(super) fn outdated(&mut self) {
        self.asked = None;
    }

    /// Whether the handle shows its line.
    pub(super) fn handle_lit(&self) -> bool {
        self.handle_hover || self.drag.is_some()
    }
}

impl ExplorerPage {
    /// The pane the sidebar stands beside: the only one, on this computer.
    pub(super) fn places_side(&self) -> Option<Side> {
        let tab = self.tab();
        (!tab.dual && tab.active_pane().target.is_local()).then_some(tab.active)
    }

    /// Asks for what the sidebar shows, when it is due. Called whenever the
    /// sidebar is painted, which it is not while another page is in front.
    pub(super) fn want_places(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.places.asked.is_some_and(|at| now.saturating_duration_since(at) < EVERY) {
            return;
        }
        self.places.asked = Some(now);
        let drives = self.places.source.drives();
        self.places.info.retain(|letter, _| drives.iter().any(|drive| drive.letter == *letter));
        for drive in drives.iter().copied() {
            self.ask_places(
                Question::Drive(drive.letter),
                move |source| source.drive_info(drive),
                move |places, info| drop(places.info.insert(drive.letter, info)),
                cx,
            );
        }
        self.places.drives = drives;
        self.ask_places(
            Question::Folders,
            |source| (source.folders(), source.clouds()),
            |places, (folders, clouds)| (places.folders, places.clouds) = (folders, clouds),
            cx,
        );
        // Painted again then, it asks again. The timer decides that it is due:
        // it may ring a little before `asked` is as old as that.
        self.places.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EVERY).await;
            let _ = this.update(cx, |this, cx| {
                this.places.outdated();
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Has a thread answer `question`, unless one is still at it.
    fn ask_places<T: Send + 'static>(
        &mut self,
        question: Question,
        work: impl FnOnce(&dyn PlacesSource) -> T + Send + 'static,
        keep: impl FnOnce(&mut Places, T) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.places.asking.contains_key(&question) {
            return;
        }
        let (answer, answered) = oneshot::channel();
        let source = self.places.source.clone();
        // Not a thread of the app's pool: a dead drive would keep it.
        let _ = std::thread::Builder::new().name("places".into()).spawn(move || answer.send(work(&*source)));
        let task = cx.spawn(async move |this, cx| {
            let answer = answered.await;
            let _ = this.update(cx, |this, cx| {
                this.places.asking.remove(&question);
                if let Ok(answer) = answer {
                    keep(&mut this.places, answer);
                    cx.notify();
                }
            });
        });
        self.places.asking.insert(question, task);
    }

    /// A place was clicked: its folder, in the pane beside the sidebar. One
    /// that could not be shown is tried again.
    pub(super) fn open_place(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.places_side() else { return };
        self.close_filter(side, window, cx);
        window.focus(&self.focus, cx);
        let pane = self.tab().pane(side);
        if pane.error.is_some() || !same_dir(&pane.path, &path, true) {
            self.go_to(side, path, cx);
        }
    }

    /// The folders pinned to the sidebar.
    pub(super) fn pins(&self) -> Vec<String> {
        let settings = self.workspace.settings();
        let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
        settings.get().file_explorer_pins.clone()
    }

    pub(super) fn is_pinned(&self, path: &str) -> bool {
        self.pins().iter().any(|pin| same_dir(pin, path, true))
    }

    /// Pins the folder `path`, or lets go of it.
    pub(super) fn set_pin(&mut self, path: String, on: bool, cx: &mut Context<Self>) {
        let store = self.workspace.settings();
        let name = place_name(&path).to_string();
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move {
                    SettingsStore::update_blocking(&store, move |s| {
                        let pins = &mut s.file_explorer_pins;
                        if !on {
                            pins.retain(|pin| !same_dir(pin, &path, true));
                        } else if !pins.iter().any(|pin| same_dir(pin, &path, true)) {
                            pins.push(path.clone());
                        }
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (text, tone) = match saved {
                    // Pinned from two panes, there is no sidebar to see it in.
                    Ok(()) if on && this.places_side().is_none() => {
                        (format!("Pinned '{name}' to the sidebar, which shows with one pane (Ctrl+D)."), Tone::Success)
                    }
                    Ok(()) if on => (format!("Pinned '{name}' to the sidebar."), Tone::Success),
                    Ok(()) => (format!("Unpinned '{name}' from the sidebar."), Tone::Success),
                    Err(error) => (format!("Could not save the pinned folders: {error}"), Tone::Error),
                };
                this.set_status(text, tone, cx);
            });
        })
        .detach();
    }

    /// The right button on a pinned folder.
    pub(super) fn pin_menu(&mut self, path: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let opened = path.clone();
        let items = vec![
            self.menu_item(cx, "Open", Some(IconName::Folder), None, true, move |this, window, cx| {
                this.open_place(opened.clone(), window, cx)
            }),
            self.menu_item(cx, "Unpin from Sidebar", Some(IconName::PushPinOutlined), None, true, move |this, _, cx| {
                this.set_pin(path.clone(), false, cx)
            }),
        ];
        show_popup_menu(window, cx, at, items);
    }

    /// How wide the sidebar is.
    pub(super) fn places_width(&self) -> f32 {
        self.places.width.unwrap_or_else(|| {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            settings.get().file_explorer_places_width as f32
        })
    }

    /// A press on the handle; the second of two gives the first width back.
    pub(super) fn places_handle_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if e.click_count >= 2 {
            self.places.drag = None;
            self.places.width = Some(PLACES_WIDTH_DEFAULT as f32);
            self.save_places_width(cx);
        } else {
            self.places.drag = Some((f32::from(e.position.x), self.places_width()));
        }
        cx.notify();
    }

    pub(super) fn places_dragged(&mut self, x: f32, pressed: bool, cx: &mut Context<Self>) {
        let Some((from, width)) = self.places.drag else { return };
        // The release was missed: it was outside of the window.
        if !pressed {
            return self.places_drag_ended(cx);
        }
        self.places.width = Some((width + x - from).clamp(PLACES_WIDTH_MIN as f32, PLACES_WIDTH_MAX as f32));
        cx.notify();
    }

    pub(super) fn places_drag_ended(&mut self, cx: &mut Context<Self>) {
        if let Some((_, before)) = self.places.drag.take() {
            if self.places_width() != before {
                self.save_places_width(cx);
            }
            cx.notify();
        }
    }

    fn save_places_width(&self, cx: &mut Context<Self>) {
        let store = self.workspace.settings();
        let width = f64::from(self.places_width());
        cx.background_executor()
            .spawn(async move {
                // A store that failed to load is read-only; its banner says so.
                let _ = SettingsStore::update_blocking(&store, move |s| s.file_explorer_places_width = width);
            })
            .detach();
    }

    #[cfg(test)]
    pub(crate) fn set_places(&mut self, source: Arc<dyn PlacesSource>) {
        self.places = Places { source, ..Places::default() };
    }
}

#[cfg(test)]
mod tests {
    use nexus_core::files::DriveKind;

    use super::*;

    #[test]
    fn a_folder_goes_by_its_name_and_a_drive_by_its_root() {
        assert_eq!(place_name(r"D:\Work\Lib"), "Lib");
        assert_eq!(place_name("D:/Work/"), "Work");
        assert_eq!(place_name(r"D:\"), r"D:\");
        assert_eq!(place_name("/"), "/");
    }

    #[cfg(windows)]
    #[test]
    fn the_place_that_is_open_is_lit_else_its_drive() {
        let disk = |letter| LocalDrive { letter, kind: DriveKind::Disk };
        let places = Places {
            folders: vec![(UserFolder::Desktop, r"C:\Users\me\Desktop".into())],
            clouds: vec![r"C:\Users\me\OneDrive".into()],
            drives: vec![disk('C'), disk('D')],
            ..Places::default()
        };
        let pins = [r"D:\Work".to_string(), r"C:\Users\me\Desktop".to_string()];
        let lit = |path: &str| places.lit(r"C:\Users\me", &pins, path);
        assert_eq!(lit(r"C:\Users\me"), Some(PlaceId::Home));
        assert_eq!(lit("c:/users/ME/"), Some(PlaceId::Home), "however it is written");
        // The first of two rows for one folder.
        assert_eq!(lit(r"C:\Users\me\Desktop"), Some(PlaceId::Folder(UserFolder::Desktop)));
        assert_eq!(lit(r"D:\Work"), Some(PlaceId::Pin(0)));
        assert_eq!(lit(r"C:\Users\me\OneDrive"), Some(PlaceId::Cloud(0)));
        assert_eq!(lit(r"D:\"), Some(PlaceId::Drive('D')));
        // Inside of a place, or beside one with a name that begins the same.
        assert_eq!(lit(r"D:\Work\deep"), Some(PlaceId::Drive('D')));
        assert_eq!(lit(r"C:\Users\me2"), Some(PlaceId::Drive('C')));
        assert_eq!(lit(r"\\server\share"), None);
        assert_eq!(lit(r"E:\"), None);
    }
}
