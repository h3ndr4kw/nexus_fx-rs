//! How the sidebar of places is drawn. It has no sheet: like the sidebar of
//! the Terminal page it lies on what is behind the panes.

use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, canvas, div, prelude::FluentBuilder, px, relative,
};
use nexus_core::files::{DriveInfo, LocalDrive, UserFolder, drive_title, format_size_column};

use crate::assets::IconName;
use crate::explorer::icons::Tint;
use crate::explorer::look::{Look, row_radius};
use crate::explorer::page::ExplorerPage;
use crate::explorer::places::{PlaceId, place_name};
use crate::explorer::view::icon;
use crate::shell::resize_handle::{HANDLE_WIDTH, handle_line, line_color};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::AppPalette;
use crate::widgets::scroll_list::scroll_list;

/// Both sides of a row, and between its icon and its text.
const PAD: f32 = 10.0;
const ICON_GAP: f32 = 8.0;
/// How far the rows of a section stand in from its heading.
const INDENT: f32 = 12.0;
const HEADING_ICON: f32 = 16.0;
const BAR: f32 = 3.0;
/// The folders of the user stand in rows of this many.
const TILES: f32 = 3.0;

fn folder_icon(folder: UserFolder) -> (IconName, Tint) {
    match folder {
        UserFolder::Desktop => (IconName::DesktopWindowsOutlined, Tint::Adaptive(0x64B5F6)),
        UserFolder::Downloads => (IconName::FileDownloadOutlined, Tint::Success),
        UserFolder::Documents => (IconName::DescriptionOutlined, Tint::Adaptive(0x64B5F6)),
        UserFolder::Pictures => (IconName::ImageOutlined, Tint::Adaptive(0xC678DD)),
        UserFolder::Music => (IconName::MusicNote, Tint::Adaptive(0x56B6C2)),
        UserFolder::Videos => (IconName::MovieOutlined, Tint::Adaptive(0xE06C75)),
    }
}

/// The end of a place's ids: `home`, `desktop`, `pin-0`, `drive-C`.
fn key(id: PlaceId) -> String {
    match id {
        PlaceId::Home => "home".into(),
        PlaceId::Folder(folder) => folder.name().to_lowercase(),
        PlaceId::Pin(i) => format!("pin-{i}"),
        PlaceId::Cloud(i) => format!("cloud-{i}"),
        PlaceId::Drive(letter) => format!("drive-{letter}"),
    }
}

/// What every place is drawn with.
struct Pen {
    p: &'static AppPalette,
    look: Look,
    lit: Option<PlaceId>,
}

impl ExplorerPage {
    /// The sidebar and the handle at its right edge.
    pub(super) fn places_bar(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let home = self.workspace.default_local_dir();
        let pins = self.pins();
        let places = &self.places;
        let pen = Pen { p, look: Look::of(p), lit: places.lit(&home, &pins, &self.tab().active_pane().path) };
        let mut rows = vec![
            self.place_box(PlaceId::Home, home.clone(), home, &pen, cx)
                .child(icon(IconName::HomeOutlined, HEADING_ICON, p.muted()))
                .child(self.heading("Home", p))
                .into_any_element(),
            self.section(IconName::PushPinOutlined, "Favorites", p),
        ];
        let tiles: Vec<AnyElement> = places.folders.iter().map(|(folder, path)| self.tile(*folder, path, &pen, cx)).collect();
        rows.push(div().flex().flex_row().flex_wrap().children(tiles).into_any_element());
        for (i, path) in pins.into_iter().enumerate() {
            let name = place_name(&path).to_string();
            let pinned = path.clone();
            let row = self.folder_row(PlaceId::Pin(i), path, name, (IconName::FolderRounded, Tint::Warning), &pen, cx);
            rows.push(
                row.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.pin_menu(pinned.clone(), e.position, window, cx);
                    }),
                )
                .into_any_element(),
            );
        }
        // Linux has neither OneDrive nor drives.
        if !places.clouds.is_empty() || !places.drives.is_empty() {
            rows.push(self.section(IconName::Computer, "This PC", p));
        }
        for (i, path) in places.clouds.iter().enumerate() {
            let (name, look) = (place_name(path).to_string(), (IconName::CloudOutlined, Tint::Adaptive(0x64B5F6)));
            rows.push(self.folder_row(PlaceId::Cloud(i), path.clone(), name, look, &pen, cx).into_any_element());
        }
        let unknown = DriveInfo::default();
        for drive in &places.drives {
            rows.push(self.drive_row(*drive, places.info.get(&drive.letter).unwrap_or(&unknown), &pen, cx));
        }
        let page = cx.entity().downgrade();
        let painted = canvas(
            move |_, _, cx| {
                cx.defer(move |cx| {
                    let _ = page.update(cx, |page, cx| page.want_places(cx));
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let sidebar = div()
            .debug_selector(|| "fe-places".to_string())
            .w(px(self.places_width()))
            .h_full()
            .flex_shrink_0()
            .relative()
            .flex()
            .flex_col()
            .child(painted)
            .child(scroll_list("fe-places-list", &places.scroll).children(rows));
        div().h_full().flex_shrink_0().flex().flex_row().child(sidebar).child(self.places_handle(p, cx)).into_any_element()
    }

    fn places_handle(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("fe-places-handle")
            .debug_selector(|| "fe-places-handle".to_string())
            .w(px(HANDLE_WIDTH))
            .h_full()
            .flex_shrink_0()
            .relative()
            .cursor_col_resize()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.places.handle_hover = *hovered;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.places_handle_down(e, cx);
                }),
            )
            .when(self.places.handle_lit(), |d| d.child(handle_line().bg(line_color(p).hsla())))
    }

    fn place_height(&self) -> f32 {
        self.prefs.density.row_height() + 2.0
    }

    fn heading(&self, text: &'static str, p: &AppPalette) -> Div {
        self.text(self.prefs.density.font_size()).font_weight(FontWeight::SEMIBOLD).text_color(p.primary_text().hsla()).child(text)
    }

    /// The heading of a section, which is not a place.
    fn section(&self, glyph: IconName, text: &'static str, p: &AppPalette) -> AnyElement {
        div()
            .mt(px(6.0))
            .h(px(self.place_height()))
            .flex_shrink_0()
            .px(px(PAD))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ICON_GAP))
            .child(icon(glyph, HEADING_ICON, p.muted()))
            .child(self.heading(text, p))
            .into_any_element()
    }

    /// The box of a place: lit while it is open, and a click opens it.
    fn place_box(&self, id: PlaceId, path: String, tip: String, pen: &Pen, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = SharedString::from(format!("fe-place-{}", key(id)));
        let (selector, hover) = (name.to_string(), pen.look.hover);
        div()
            .id(ElementId::Name(name))
            .debug_selector(move || selector)
            .h(px(self.place_height()))
            .flex_shrink_0()
            .px(px(PAD))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(ICON_GAP))
            .rounded(px(row_radius(self.prefs.density)))
            .cursor_pointer()
            .map(|d| if pen.lit == Some(id) { d.bg(pen.look.place.hsla()) } else { d.hover(move |s| s.bg(hover.hsla())) })
            .tooltip(dart_tooltip(tip))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_place(path.clone(), window, cx)))
    }

    fn place_label(&self, name: String, p: &AppPalette) -> Div {
        self.text(self.prefs.density.font_size()).flex_1().min_w_0().truncate().text_color(p.primary_text().hsla()).child(name)
    }

    fn tile(&self, folder: UserFolder, path: &str, pen: &Pen, cx: &mut Context<Self>) -> AnyElement {
        let density = self.prefs.density;
        let (glyph, tint) = folder_icon(folder);
        let label = self
            .text((density.font_size() - 2.0).max(10.5))
            .w_full()
            .truncate()
            .text_center()
            .text_color(pen.p.text.hsla())
            .child(folder.name());
        self.place_box(PlaceId::Folder(folder), path.to_string(), path.to_string(), pen, cx)
            .w(relative(1.0 / TILES))
            .h_auto()
            .px(px(2.0))
            .py(px(7.0))
            .flex_col()
            .gap(px(5.0))
            .child(icon(glyph, density.icon_size() + 2.0, tint.color(pen.p)))
            .child(label)
            .into_any_element()
    }

    fn folder_row(
        &self,
        id: PlaceId,
        path: String,
        name: String,
        (glyph, tint): (IconName, Tint),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.place_box(id, path.clone(), path, pen, cx)
            .pl(px(PAD + INDENT))
            .child(icon(glyph, self.prefs.density.icon_size(), tint.color(pen.p)))
            .child(self.place_label(name, pen.p))
    }

    /// A drive: its name, what is free, and a bar as long as what is taken.
    fn drive_row(&self, drive: LocalDrive, info: &DriveInfo, pen: &Pen, cx: &mut Context<Self>) -> AnyElement {
        let (p, letter, size) = (pen.p, drive.letter, self.prefs.density.icon_size());
        let tip = match info.space {
            Some(space) => format!("{} · {} free of {}", drive.root(), format_size_column(space.free), format_size_column(space.total)),
            None => format!("{} · {}", drive.root(), drive.kind.label()),
        };
        let free = info.space.map(|space| {
            self.text(self.prefs.density.font_size() - 1.0)
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_color(p.text.hsla())
                .child(format_size_column(space.free))
        });
        let bar = info.space.map(|space| {
            let used = space.used();
            div()
                .debug_selector(move || format!("fe-place-track-{letter}"))
                .w_full()
                .h(px(BAR))
                .rounded(px(BAR / 2.0))
                .bg(pen.look.track.hsla())
                .child(
                    div()
                        .debug_selector(move || format!("fe-place-bar-{letter}"))
                        .w(relative(used))
                        .h_full()
                        .rounded(px(BAR / 2.0))
                        .bg(pen.look.bar(p, used).hsla()),
                )
        });
        self.place_box(PlaceId::Drive(letter), drive.root(), tip, pen, cx)
            .h(px(self.place_height() + 8.0))
            .pl(px(PAD + INDENT))
            .child(icon(IconName::StorageRounded, size, Tint::Muted.color(p)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(ICON_GAP))
                            .child(self.place_label(drive_title(drive, info), p))
                            .children(free),
                    )
                    .children(bar),
            )
            .into_any_element()
    }
}
