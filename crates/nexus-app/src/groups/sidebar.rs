//! The session groups under `Terminal` in the sidebar (design §5).

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px, svg,
};

use crate::assets::IconName;
use crate::groups::dialog::{GroupDialog, GroupDialogMode};
use crate::groups::model::{GroupRow, TabRow, notice, sidebar_model};
use crate::shell::root::Root;
use crate::shell::sidebar::nav_item_look;
use crate::theme::palette::AppPalette;

/// The id `Lainnya` is folded under.
pub const OTHERS_ID: &str = "__others";

const OTHERS_LABEL: &str = "Lainnya";

/// The section: a notice line when there is one; unless groups are off, the
/// groups with their open tabs, `Lainnya` and `+ New Group`.
pub fn render_group_section(root: &Root, p: &AppPalette, cx: &mut Context<Root>) -> AnyElement {
    let ws = root.workspace().clone();
    let groups = ws.groups();
    let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
    let (line, off) = {
        let sessions = ws.sessions();
        let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
        (notice(&sessions, &groups), !groups.is_on())
    };
    let nexus = root.nexus().read(cx);
    let strip = nexus.strip_tabs();
    let active = nexus.tabs().active_tab().map(|t| t.session);
    let model = sidebar_model(&groups.groups(), &strip);
    drop(groups);

    let mut section = div().flex().flex_col().pb(px(4.0));
    if let Some(line) = line {
        section = section.child(
            div()
                .debug_selector(|| "groups-notice".into())
                .mx(px(12.0))
                .my(px(4.0))
                .text_size(px(11.0))
                .text_color(p.error.with_alpha(0.9).hsla())
                .child(line),
        );
    }
    if off {
        return section.into_any_element();
    }
    for group in &model.groups {
        section = section.child(group_block(root, group, &group.name, active, p, cx));
    }
    if !model.others.is_empty() {
        let others = GroupRow { id: OTHERS_ID.into(), name: OTHERS_LABEL.into(), tabs: model.others.clone() };
        section = section.child(group_block(root, &others, OTHERS_LABEL, active, p, cx));
    }
    section
        .child(
            row_base("group-new".into(), 22.0, p)
                .text_color(p.primary.hsla())
                .child(svg().path(IconName::Add.path()).size(px(14.0)).text_color(p.primary.hsla()))
                .child("New Group")
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                    let ws = this.workspace().clone();
                    GroupDialog::open(&ws, GroupDialogMode::New { preset: Vec::new() }, window, cx);
                })),
        )
        .into_any_element()
}

/// A group's header row and, unless folded, its tab rows.
fn group_block(root: &Root, group: &GroupRow, label: &str, active: Option<nexus_core::workspace::SessionId>, p: &AppPalette, cx: &mut Context<Root>) -> AnyElement {
    let folded = root.group_collapsed(&group.id);
    let id = group.id.clone();
    let header = row_base(format!("group-row-{}", group.id), 14.0, p)
        .child(
            svg()
                .path(if folded { IconName::ChevronRight.path() } else { IconName::ExpandMore.path() })
                .size(px(14.0))
                .flex_shrink_0()
                .text_color(p.dim_text(0.8).hsla()),
        )
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label.to_string()))
        .child(div().text_size(px(11.0)).text_color(p.dim_text(0.7).hsla()).child(group.tabs.len().to_string()))
        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.toggle_group(&id, cx)));
    let mut block = div().flex().flex_col().child(header);
    if !folded {
        for tab in &group.tabs {
            block = block.child(tab_row(&group.id, tab, active == Some(tab.session), p, cx));
        }
    }
    block.into_any_element()
}

fn tab_row(group: &str, tab: &TabRow, active: bool, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let session = tab.session;
    let look = nav_item_look(active, false, false, p);
    row_base(format!("group-tab-{group}-{}", tab.session.0), 34.0, p)
        .when_some(look.fill.filter(|_| active), |d, fill| d.bg(fill.hsla()))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(tab.title.clone()))
        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            this.nexus().clone().update(cx, |view, cx| view.activate(session, window, cx));
        }))
}

/// A sidebar line `indent` px in; `selector` is its id and debug selector.
fn row_base(selector: String, indent: f32, p: &AppPalette) -> gpui::Stateful<gpui::Div> {
    let hover = nav_item_look(false, true, false, p);
    let debug = selector.clone();
    div()
        .id(gpui::ElementId::Name(selector.into()))
        .debug_selector(move || debug.clone())
        .h(px(26.0))
        .flex_none()
        .mx(px(8.0))
        .pl(px(indent))
        .pr(px(8.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .text_size(px(12.0))
        .text_color(p.primary_text().hsla())
        .hover(move |s| match hover.fill {
            Some(fill) => s.bg(fill.hsla()),
            None => s,
        })
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use nexus_core::groups::GroupOp;
    use nexus_core::sessions::manager::SessionManager;
    use nexus_core::sessions::model::SessionProfile;
    use nexus_core::workspace::{SessionId, Workspace};

    use crate::nexus::view::NexusView;
    use crate::shell::root::Page;
    use crate::shell::root::test_support::{root_window, root_window_with};

    use super::*;

    fn session(ws: &Workspace, name: &str) -> String {
        let mut p = SessionProfile::new(format!("sess_{name}"), name.into(), chrono::Local::now().naive_local());
        p.host = "127.0.0.1".into();
        p.port = 1;
        p.username = "root".into();
        ws.sessions().lock().unwrap().create_session(p).unwrap().id
    }

    fn setup(cx: &mut TestAppContext) -> (Entity<Root>, Workspace, Entity<NexusView>, &mut VisualTestContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        root.update(cx, |r, cx| r.toggle_sidebar(cx));
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let view = root.read_with(cx, |r, _| r.nexus().clone());
        (root, ws, view, cx)
    }

    fn open(view: &Entity<NexusView>, id: &str, cx: &mut VisualTestContext) -> SessionId {
        let s = view.update(cx, |v, cx| v.open_profile(id, cx)).expect("the tab opens");
        cx.run_until_parked();
        s
    }

    fn group(ws: &Workspace, name: &str, sessions: &[&String]) -> String {
        let sessions = sessions.iter().map(|s| s.to_string()).collect();
        ws.apply_group_ops(&[GroupOp::Create { name: name.into(), sessions }]).unwrap()[0].clone()
    }

    /// Whether `selector` is drawn. The window draws when an update ends,
    /// so a change made outside the root (groups written through the
    /// workspace) is drawn by an empty update before the frame is read.
    fn shown(selector: String, cx: &mut VisualTestContext) -> bool {
        cx.run_until_parked();
        cx.refresh().unwrap();
        cx.update(|_, _| {});
        cx.run_until_parked();
        cx.debug_bounds(Box::leak(selector.into_boxed_str())).is_some()
    }

    fn click(selector: String, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(Box::leak(selector.clone().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn done(view: &Entity<NexusView>, cx: &mut VisualTestContext) {
        view.update(cx, |v, cx| v.close_all(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn groups_and_others_show_under_terminal(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2, s3) = (session(&ws, "a1"), session(&ws, "a2"), session(&ws, "b1"));
        let t1 = open(&view, &s1, cx);
        open(&view, &s2, cx);
        let t3 = open(&view, &s3, cx);
        let id = group(&ws, "app", &[&s1, &s2]);
        assert!(shown(format!("group-row-{id}"), cx));
        assert!(shown(format!("group-tab-{id}-{}", t1.0), cx));
        assert!(shown(format!("group-row-{OTHERS_ID}"), cx));
        assert!(shown(format!("group-tab-{OTHERS_ID}-{}", t3.0), cx));
        assert!(!shown(format!("group-tab-{id}-{}", t3.0), cx));
        assert!(shown("group-new".into(), cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn clicking_a_tab_row_switches_to_it(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let t1 = open(&view, &s1, cx);
        let t2 = open(&view, &s2, cx);
        let id = group(&ws, "app", &[&s1, &s2]);
        assert_eq!(view.read_with(cx, |v, _| v.tabs().active_tab().map(|t| t.session)), Some(t2));
        assert!(shown(format!("group-tab-{id}-{}", t1.0), cx));
        click(format!("group-tab-{id}-{}", t1.0), cx);
        assert_eq!(view.read_with(cx, |v, _| v.tabs().active_tab().map(|t| t.session)), Some(t1));
        done(&view, cx);
    }

    #[gpui::test]
    fn clicking_a_group_collapses_it(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let s1 = session(&ws, "a1");
        let t1 = open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1]);
        let tab = format!("group-tab-{id}-{}", t1.0);
        assert!(shown(tab.clone(), cx));
        click(format!("group-row-{id}"), cx);
        assert!(!shown(tab.clone(), cx));
        click(format!("group-row-{id}"), cx);
        assert!(shown(tab, cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn groups_are_hidden_off_the_terminal_page_and_when_compact(cx: &mut TestAppContext) {
        let (root, _ws, _view, cx) = setup(cx);
        assert!(shown("group-new".into(), cx));
        root.update(cx, |r, cx| r.select_page(Page::FileExplorer, cx));
        assert!(!shown("group-new".into(), cx));
        root.update(cx, |r, cx| {
            r.select_page(Page::Nexus, cx);
            r.set_sidebar_width(50.0, cx);
        });
        assert!(!shown("group-new".into(), cx));
    }

    #[gpui::test]
    fn the_old_sessions_file_shows_only_the_notice(cx: &mut TestAppContext) {
        let (root, cx) = root_window_with(cx, |paths| {
            let mut old = SessionManager::load(paths.legacy_sessions_file());
            old.create_session(SessionProfile::new("s1".into(), "web".into(), chrono::Local::now().naive_local())).unwrap();
        });
        root.update(cx, |r, cx| r.toggle_sidebar(cx));
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        assert!(!ws.sessions().lock().unwrap().uses_folder());
        assert!(shown("groups-notice".into(), cx));
        assert!(!shown("group-new".into(), cx));
    }
}
