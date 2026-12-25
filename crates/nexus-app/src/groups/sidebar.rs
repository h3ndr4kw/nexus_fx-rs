//! The session groups under `Sessions` in the sidebar (design §5).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels, Point,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder, px, svg,
};
use nexus_core::connection::ConnectionStatus;
use nexus_core::groups::{GroupOp, GroupsError};
use nexus_core::workspace::{SessionId, Workspace};

use crate::assets::IconName;
use crate::groups::dialog::{GroupDialog, GroupDialogMode};
use crate::groups::model::{GroupRow, TabFilter, Membership, SidebarPick, TabRow, changes_blocked, members_to_open, membership, notice, sidebar_model, tab_sessions, toggle_ops, member_counts, member_names};
use crate::groups::report;
use crate::groups::search::{LitMark, search_button, search_field};
use crate::sessions::dialog::open_many_prompt;
use crate::nexus::tab_strip::status_dot_color;
use crate::shell::root::Root;
use crate::shell::sidebar::{heading_color, nav_item_look};
use crate::shell::title_bar::dart_tooltip;
use crate::shell::toast::ToastKind;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};
use crate::widgets::menu::{MenuItem, show_popup_menu};

/// The id `Other` is folded under.
pub const OTHERS_ID: &str = "__others";

pub(crate) const OTHERS_LABEL: &str = "Other";

/// What the sidebar shows of the groups: the magnifier and the `+` at the
/// right end of the `Sessions` heading (none while groups are off), the open
/// search field and the section under it.
pub struct GroupSection {
    pub buttons: Option<AnyElement>,
    pub search: Option<AnyElement>,
    pub body: AnyElement,
}

/// The section: a notice line when there is one; unless groups are off, the
/// groups with their open tabs and `Other`, and the `+` for a new group.
pub fn render_group_section(root: &Root, p: &AppPalette, cx: &mut Context<Root>) -> GroupSection {
    let ws = root.workspace().clone();
    let groups = ws.groups();
    let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
    let nexus = root.nexus().read(cx);
    let strip = nexus.strip_tabs();
    let active = nexus.tabs().front_tab().map(|t| t.session);
    let mut model = sidebar_model(&groups.groups(), &strip);
    let lit = root.group_list.lit_mark(nexus.sidebar_pick(), nexus.filter(), active);
    let query = root.group_list.query(cx);
    // Per group: the members with no tab yet and `(open, total)`.
    let (line, off, blocked, members) = {
        let sessions = ws.sessions();
        let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
        let mut members: HashMap<String, Members> = groups
            .groups()
            .into_iter()
            .map(|g| (g.id.clone(), (member_names(g, &sessions, &strip), member_counts(g, &sessions, &strip))))
            .collect();
        // A search leaves the groups whose name matches, whole, and of the
        // others the sessions whose name or host does.
        if let Some(query) = &query {
            let hit = |profile: &str, name: &str| {
                query.matches(name) || sessions.session(profile).is_some_and(|s| query.matches(&s.host))
            };
            model.groups.retain_mut(|group| {
                if query.matches(&group.name) {
                    return true;
                }
                group.tabs.retain(|tab| hit(&tab.profile_id, &tab.title));
                let closed = members.get_mut(&group.id).map_or(0, |(closed, _)| {
                    closed.retain(|(profile, name)| hit(profile, name));
                    closed.len()
                });
                closed + group.tabs.len() > 0
            });
            model.others.retain(|tab| hit(&tab.profile_id, &tab.title));
        }
        (notice(&sessions, &groups), !groups.is_on(), changes_blocked(&sessions, &groups), members)
    };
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
        return GroupSection { buttons: None, search: None, body: section.into_any_element() };
    }
    let searching = query.is_some();
    if searching && model.groups.is_empty() && model.others.is_empty() {
        section = section.child(
            div()
                .debug_selector(|| "groups-nothing-found".into())
                .mx(px(20.0))
                .my(px(4.0))
                .text_size(px(11.0))
                .text_color(p.dim_text(0.6).hsla())
                .child("Nothing found here.")
                // The key stays in one piece in a narrow sidebar.
                .child(div().whitespace_nowrap().child("Try Ctrl+Space")),
        );
    }
    for group in &model.groups {
        section = section.child(group_block(root, group, members.get(&group.id), active, blocked, searching, &lit, p, cx));
    }
    if !model.others.is_empty() {
        let others = GroupRow { id: OTHERS_ID.into(), name: OTHERS_LABEL.into(), color: None, tabs: model.others.clone() };
        section = section.child(group_block(root, &others, None, active, blocked, searching, &lit, p, cx));
    }
    let buttons = div()
        .flex_none()
        .flex()
        .flex_row()
        .gap(px(2.0))
        .child(search_button(root, p, cx))
        .child(add_button(blocked, p, cx));
    GroupSection { buttons: Some(buttons.into_any_element()), search: search_field(root, cx), body: section.into_any_element() }
}

/// The `+` in the `Sessions` heading, in the colour of its text: a click opens
/// `New Session Group`, a right-click offers `Save open tabs as group…` too.
fn add_button(blocked: bool, p: &AppPalette, cx: &mut Context<Root>) -> AnyElement {
    let hover = p.text.with_alpha(0.08);
    div()
        .id("group-new")
        .debug_selector(|| "group-new".into())
        .size(px(20.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover.hsla()))
        .tooltip(dart_tooltip("New Session Group"))
        .tooltip_show_delay(Duration::from_millis(300))
        .child(
            svg()
                .debug_selector(|| "group-new-icon".into())
                .path(IconName::Add.path())
                .size(px(12.0))
                .text_color(heading_color(p).hsla()),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                dialog(GroupDialogMode::New { preset: Vec::new() })(this, window, cx)
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                new_group_menu(this, e.position, blocked, window, cx)
            }),
        )
        .into_any_element()
}

/// A group's header row and, unless folded, its tab rows.
/// The members of a group with no tab yet (id, name) and `(open, total)`.
type Members = (Vec<(String, String)>, (usize, usize));

#[allow(clippy::too_many_arguments)]
fn group_block(
    root: &Root,
    group: &GroupRow,
    members: Option<&Members>,
    active: Option<nexus_core::workspace::SessionId>,
    blocked: bool,
    searching: bool,
    lit: &LitMark,
    p: &AppPalette,
    cx: &mut Context<Root>,
) -> AnyElement {
    // What a search found is shown, folded or not.
    let folded = !searching && root.group_collapsed(&group.id);
    let real = group.id != OTHERS_ID;
    let nexus = root.nexus().read(cx);
    let (filter, last_pick) = (nexus.filter().clone(), nexus.sidebar_pick().clone());
    let filtered = filter == filter_for(&group.id);
    // A tab in two groups is lit in the one it was picked in.
    let tab_lit = |tab: &TabRow| {
        last_pick == SidebarPick::Tab && active == Some(tab.session) && (filtered || filter == TabFilter::All)
    };
    let picked = filtered
        && match &last_pick {
            SidebarPick::Filter => true,
            // Its tab is lit instead, unless that row is not drawn.
            SidebarPick::Tab => folded || !group.tabs.iter().any(tab_lit),
            SidebarPick::Member { .. } => false,
        };
    let (id, menu_id, name, fold_id) = (group.id.clone(), group.id.clone(), group.name.clone(), group.id.clone());
    let fold_selector = format!("group-fold-{}", group.id);
    let selector = format!("group-row-{}", group.id);
    let count_selector = format!("group-count-{}", group.id);
    let mark_selector = format!("group-mark-{}", group.id);
    let mark = group.color.map_or(heading_color(p), |c| p.group_color(c));
    let header = row_base(selector.clone(), 14.0, picked, p)
        .when(picked, |d| d.text_color(p.primary.hsla()).child(lit.element()))
        // herdr's coloured square in place of a chevron (owner, 2026-12-25).
        // It alone folds and unfolds.
        .child(
            div()
                .id(gpui::ElementId::Name(fold_selector.clone().into()))
                .debug_selector(move || fold_selector.clone())
                .size(px(18.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.0))
                .hover(|s| s.bg(p.text.with_alpha(0.08).hsla()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if !searching {
                            this.toggle_group(&fold_id, cx);
                        }
                    }),
                )
                .tooltip(dart_tooltip(if folded { "Expand" } else { "Collapse" }))
                .child(
                    div()
                        .debug_selector(move || mark_selector.clone())
                        .size(px(10.0))
                        .rounded(px(3.0))
                        .bg(mark.hsla()),
                ),
        )
        .child(row_name(selector, picked, group.name.clone()))
        .child(div().debug_selector(move || count_selector.clone()).text_size(px(11.0)).text_color(p.dim_text(0.7).hsla()).child(match members {
            // Open members of the members this PC knows: never "empty" for a
            // group nobody opened yet.
            Some((_, (open, total))) => format!("{open}/{total}"),
            None => group.tabs.len().to_string(),
        }))
        // A press picks the group: the strip shows its tabs and it is the
        // broadcast target (design §5.1). The second press of a double-click
        // also unfolds it and opens the members not open yet.
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                pick(this, &id, cx);
                if e.click_count >= 2 {
                    this.unfold_group(&id, cx);
                    if id != OTHERS_ID {
                        open_members(this, &id, window, cx);
                    }
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                group_menu(this, &menu_id, &name, e.position, blocked, window, cx);
            }),
        );
    let mut block = div().flex().flex_col().child(header);
    if !folded {
        for tab in &group.tabs {
            let remove = real.then(|| group.id.clone());
            let dot = status_dot_color(root.workspace().status(tab.session).as_ref(), p);
            let row = tab_row(&group.id, tab, dot, tab_lit(tab), remove, blocked, p, cx);
            block = block.child(row.when(tab_lit(tab), |d| d.child(lit.element())));
        }
        for (profile, name) in members.map(|m| m.0.as_slice()).unwrap_or_default() {
            let selected = matches!(&last_pick, SidebarPick::Member { group: g, profile: s } if *g == group.id && s == profile);
            let row = member_row(&group.id, profile, name, selected, p, cx);
            block = block.child(row.when(selected, |d| d.child(lit.element())));
        }
    }
    block.into_any_element()
}

/// A member with no tab yet, dimmed. One click selects it; a double-click
/// (or `Connect` on the right button) picks the group and opens it (owner,
/// 2026-12-22).
fn member_row(
    group: &str,
    profile: &str,
    name: &str,
    selected: bool,
    p: &AppPalette,
    cx: &mut Context<Root>,
) -> gpui::Stateful<gpui::Div> {
    let (owner, profile_id) = (group.to_string(), profile.to_string());
    let (menu_owner, menu_profile) = (owner.clone(), profile_id.clone());
    let selector = format!("group-member-{group}-{profile}");
    row_base(selector.clone(), 34.0, selected, p)
        .text_color(if selected { p.primary_text().hsla() } else { p.dim_text(0.5).hsla() })
        .child(div().size(px(6.0)).flex_none().rounded_full().border_1().border_color(p.dim_text(0.4).hsla()))
        .child(row_name(selector, selected, name.to_string()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                if e.click_count >= 2 {
                    connect_member(this, &owner, &profile_id, cx);
                } else {
                    pick_member(this, &owner, &profile_id, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                pick_member(this, &menu_owner, &menu_profile, cx);
                let (owner, profile) = (menu_owner.clone(), menu_profile.clone());
                let connect = on_root(cx, move |r, _, cx| connect_member(r, &owner, &profile, cx));
                show_menu(e.position, vec![action("Connect", IconName::PlayArrow, true, false, connect)], window, cx);
            }),
        )
}

/// Opens a member's session as a tab under its group, picked.
fn connect_member(root: &mut Root, group: &str, profile: &str, cx: &mut Context<Root>) {
    pick(root, group, cx);
    root.nexus().clone().update(cx, |view, cx| view.open_profile(profile, cx));
    cx.notify();
}

/// `Connect` or `Disconnect` for a tab, as its session is now: a session that
/// is connected or connecting can be disconnected (the tab stays), any other
/// connects again.
fn connection_item(root: &Root, session: SessionId, cx: &mut Context<Root>) -> MenuItem {
    let live = matches!(root.workspace().status(session), Some(ConnectionStatus::Connected { .. } | ConnectionStatus::Connecting));
    if live {
        let click = on_root(cx, move |r, _, _| {
            let _ = r.workspace().disconnect_session(session);
        });
        action("Disconnect", IconName::Logout, true, false, click)
    } else {
        let click = on_root(cx, move |r, _, cx| r.nexus().clone().update(cx, |view, cx| view.restart_session(session, cx)));
        action("Connect", IconName::PlayArrow, true, false, click)
    }
}

/// A tab under a group; `remove_from` is the group a right-click takes
/// its session out of (`None` under `Other`).
#[allow(clippy::too_many_arguments)]
fn tab_row(
    group: &str,
    tab: &TabRow,
    dot: Rgba8,
    lit: bool,
    remove_from: Option<String>,
    blocked: bool,
    p: &AppPalette,
    cx: &mut Context<Root>,
) -> gpui::Stateful<gpui::Div> {
    let session = tab.session;
    let profile = tab.profile_id.clone();
    let owner = group.to_string();
    let selector = format!("group-tab-{group}-{}", tab.session.0);
    row_base(selector.clone(), 34.0, lit, p)
        .child(div().size(px(6.0)).flex_none().rounded_full().bg(dot.hsla()))
        .child(row_name(selector, lit, tab.title.clone()))
        // Picks the group it is listed under, then shows the tab.
        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            pick(this, &owner, cx);
            this.nexus().clone().update(cx, |view, cx| view.activate(session, window, cx));
        }))
        // `Connect` or `Disconnect`, then `Remove from group` in a group.
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                let mut items = vec![connection_item(this, session, cx)];
                if let Some(group) = remove_from.clone() {
                    let ops = vec![GroupOp::RemoveMembers { id: group, sessions: vec![profile.clone()] }];
                    let click = on_root(cx, move |r, _, cx| change(r, &ops, cx));
                    items.push(action("Remove from group", IconName::Remove, !blocked, false, click));
                }
                show_menu(e.position, items, window, cx);
            }),
        )
}

/// The sidebar choice a group row stands for.
fn filter_for(id: &str) -> TabFilter {
    if id == OTHERS_ID { TabFilter::Others } else { TabFilter::Group(id.to_string()) }
}

/// Picks the group `id` (or `Other`) in the sidebar.
fn pick(root: &mut Root, id: &str, cx: &mut Context<Root>) {
    let filter = filter_for(id);
    root.nexus().clone().update(cx, |view, cx| view.set_filter(filter, cx));
    cx.notify();
}

/// Picks a member with no tab yet; the tabs shown stay as they are.
fn pick_member(root: &mut Root, group: &str, profile: &str, cx: &mut Context<Root>) {
    let pick = SidebarPick::Member { group: group.to_string(), profile: profile.to_string() };
    root.nexus().clone().update(cx, |view, cx| view.set_sidebar_pick(pick, cx));
    cx.notify();
}

/// The second menu of `Add to group…` (tab menu, Session Manager): one
/// entry per group, ticked when it holds every one of `sessions` (a click
/// takes them out) and otherwise adding the ones it lacks; then
/// `New group…` with `sessions` ticked.
pub fn add_to_group_items(workspace: &Workspace, sessions: Vec<String>) -> Vec<MenuItem> {
    let groups = workspace.groups();
    let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
    let blocked = changes_blocked(&workspace.sessions().lock().unwrap_or_else(|e| e.into_inner()), &groups);
    let mut items: Vec<MenuItem> = groups
        .groups()
        .into_iter()
        .map(|g| {
            let ops = toggle_ops(g, &sessions);
            let ws = workspace.clone();
            MenuItem::Action {
                label: SharedString::from(g.name.clone()),
                icon: (membership(g, &sessions) == Membership::All).then(|| IconName::Check.file_path()),
                shortcut: None,
                enabled: !blocked,
                danger: false,
                on_click: Rc::new(move |window, cx| {
                    if let Err(e) = ws.apply_group_ops(&ops) {
                        report(&e, window, cx);
                    }
                    window.refresh();
                }),
            }
        })
        .collect();
    if !items.is_empty() {
        items.push(MenuItem::Divider);
    }
    let ws = workspace.clone();
    let mode = GroupDialogMode::New { preset: sessions };
    items.push(action(
        "New group…",
        IconName::Add,
        !blocked,
        false,
        Rc::new(move |window, cx| {
            let (ws, mode) = (ws.clone(), mode.clone());
            window.defer(cx, move |window, cx| GroupDialog::open(&ws, mode, window, cx));
        }),
    ));
    items
}

/// `Add to group…`, which opens the group menu at `position`, or `None`
/// while the sessions are still in the old single file (design §4.2).
pub fn add_to_group_entry(workspace: &Workspace, sessions: Vec<String>, position: Point<Pixels>) -> Option<MenuItem> {
    if !workspace.sessions().lock().unwrap_or_else(|e| e.into_inner()).uses_folder() {
        return None;
    }
    let ws = workspace.clone();
    Some(action(
        "Add to group…",
        IconName::FolderSpecialOutlined,
        true,
        false,
        Rc::new(move |window, cx| {
            let items = add_to_group_items(&ws, sessions.clone());
            window.defer(cx, move |window, cx| show_popup_menu(window, cx, position, items));
        }),
    ))
}

type Click = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn action(label: &str, icon: IconName, enabled: bool, danger: bool, on_click: Click) -> MenuItem {
    MenuItem::Action { label: SharedString::from(label.to_string()), icon: Some(icon.file_path()), shortcut: None, enabled, danger, on_click }
}

/// A menu click that runs `f` on the root.
pub(crate) fn on_root(cx: &mut Context<Root>, f: impl Fn(&mut Root, &mut Window, &mut Context<Root>) + 'static) -> Click {
    let root: WeakEntity<Root> = cx.entity().downgrade();
    Rc::new(move |window, cx| {
        let _ = root.update(cx, |r, cx| f(r, window, cx));
    })
}

pub(crate) fn show_menu(position: Point<Pixels>, items: Vec<MenuItem>, window: &mut Window, cx: &mut Context<Root>) {
    window.defer(cx, move |window, cx| show_popup_menu(window, cx, position, items));
}

/// Applies `ops`; a failure (a group deleted elsewhere, an unreadable file)
/// is an error toast. The sidebar then draws the groups as they are now.
fn change(root: &mut Root, ops: &[GroupOp], cx: &mut Context<Root>) {
    if let Err(e) = root.workspace().apply_group_ops(ops) {
        root.show_toast(e.to_string().into(), ToastKind::Error, Duration::from_secs(4), cx);
    }
    cx.notify();
}

/// The members of `group_id` not open yet, as tabs in the left pane; more
/// than ten ask first.
fn open_members(root: &mut Root, group_id: &str, window: &mut Window, cx: &mut Context<Root>) {
    if !still_there(root, group_id, cx) {
        return;
    }
    let ids = {
        let ws = root.workspace().clone();
        let groups = ws.groups();
        let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
        let Some(group) = groups.get(group_id) else { return };
        let strip = root.nexus().read(cx).strip_tabs();
        let sessions = ws.sessions();
        let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
        members_to_open(group, &sessions, &strip)
    };
    open_sessions(root, ids, window, cx);
}

/// Opens the sessions of `ids` that have no tab yet, after asking when they
/// are many (a new group's members, design §5).
pub fn open_new_members(root: &mut Root, ids: Vec<String>, window: &mut Window, cx: &mut Context<Root>) {
    let open: HashSet<String> = root.nexus().read(cx).strip_tabs().into_iter().map(|t| t.profile_id).collect();
    let ids = ids.into_iter().filter(|id| !open.contains(id)).collect();
    open_sessions(root, ids, window, cx);
}

fn open_sessions(root: &mut Root, ids: Vec<String>, window: &mut Window, cx: &mut Context<Root>) {
    if ids.is_empty() {
        return;
    }
    let Some((title, message)) = open_many_prompt(ids.len()) else {
        return open_all(root, &ids, cx);
    };
    let this = cx.entity().downgrade();
    let spec = ConfirmSpec::new(title, message).confirm_label("Open").icon(IconName::PlayArrow);
    window.defer(cx, move |window, cx| {
        app_confirm(window, cx, spec, move |open, _, cx| {
            if open {
                let _ = this.update(cx, |r, cx| open_all(r, &ids, cx));
            }
        });
    });
}

/// Reads the groups again; a group deleted on another PC meanwhile is an
/// error toast (`The group "<name>" was deleted elsewhere.`) and leaves the
/// sidebar.
fn still_there(root: &mut Root, group_id: &str, cx: &mut Context<Root>) -> bool {
    let gone = {
        let groups = root.workspace().groups();
        let mut groups = groups.lock().unwrap_or_else(|e| e.into_inner());
        let name = groups.get(group_id).map_or_else(|| group_id.to_string(), |g| g.name.clone());
        groups.reload();
        groups.get(group_id).is_none().then_some(name)
    };
    if let Some(name) = gone {
        root.show_toast(GroupsError::Gone(name).to_string().into(), ToastKind::Error, Duration::from_secs(4), cx);
        cx.notify();
        return false;
    }
    true
}

fn open_all(root: &mut Root, ids: &[String], cx: &mut Context<Root>) {
    let nexus = root.nexus().clone();
    nexus.update(cx, |view, cx| {
        // The sessions of a group that is the pick open under it: it stays
        // the pick (design §5.1), not the last tab.
        let whole = *view.sidebar_pick() == SidebarPick::Filter;
        for id in ids {
            view.open_profile(id, cx);
        }
        if whole {
            view.set_sidebar_pick(SidebarPick::Filter, cx);
        }
    });
    cx.notify();
}

/// Whether `id` has members that are not open yet.
fn can_open(root: &Root, id: &str, cx: &App) -> bool {
    let ws = root.workspace().clone();
    let groups = ws.groups();
    let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
    let strip = root.nexus().read(cx).strip_tabs();
    let sessions = ws.sessions();
    let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
    groups.get(id).is_some_and(|g| !members_to_open(g, &sessions, &strip).is_empty())
}

/// Opens the group dialog once the menu has closed.
fn dialog(mode: GroupDialogMode) -> impl Fn(&mut Root, &mut Window, &mut Context<Root>) + 'static {
    move |r, window, cx| {
        let ws = r.workspace().clone();
        let mode = mode.clone();
        window.defer(cx, move |window, cx| GroupDialog::open(&ws, mode, window, cx));
    }
}

/// The tabs in no group, as `Other` lists them.
fn other_tabs(root: &Root, cx: &App) -> Vec<TabRow> {
    let groups = root.workspace().groups();
    let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
    sidebar_model(&groups.groups(), &root.nexus().read(cx).strip_tabs()).others
}

/// Right-click on a group: `Open all`, `Rename`, `Edit`, `Delete`.
/// `Other` has the same menu (owner, 2026-12-24) but is no group yet: a
/// name or other sessions make a new group of it, and since it is there while
/// a tab is in no group, deleting it closes those tabs.
fn group_menu(root: &mut Root, id: &str, name: &str, at: Point<Pixels>, blocked: bool, window: &mut Window, cx: &mut Context<Root>) {
    let openable = can_open(root, id, cx);
    let others = (id == OTHERS_ID).then(|| other_tabs(root, cx));
    let (open_id, delete_id, delete_name) = (id.to_string(), id.to_string(), name.to_string());
    let edit = |focus_name: bool| {
        dialog(match &others {
            Some(tabs) => GroupDialogMode::New { preset: tab_sessions(tabs) },
            None => GroupDialogMode::Edit { id: id.to_string(), focus_name },
        })
    };
    let items = vec![
        action("Open all", IconName::PlayArrow, openable, false, on_root(cx, move |r, window, cx| open_members(r, &open_id, window, cx))),
        action("Rename", IconName::EditOutlined, !blocked, false, on_root(cx, edit(true))),
        action("Edit", IconName::Edit, !blocked, false, on_root(cx, edit(false))),
        MenuItem::Divider,
        action(
            "Delete",
            IconName::DeleteOutline,
            !blocked,
            true,
            on_root(cx, move |r, window, cx| match &others {
                Some(tabs) => ask_close_tabs(r, tabs, window, cx),
                None => ask_delete(&delete_id, &delete_name, window, cx),
            }),
        ),
    ];
    show_menu(at, items, window, cx);
}

/// `Delete` on `Other`: asks, then closes its `tabs`; their sessions stay.
fn ask_close_tabs(root: &Root, tabs: &[TabRow], window: &mut Window, cx: &mut Context<Root>) {
    let question = match tabs.len() {
        1 => format!("Close the tab in \"{OTHERS_LABEL}\"? Its session is not deleted."),
        n => format!("Close the {n} tabs in \"{OTHERS_LABEL}\"? Their sessions are not deleted."),
    };
    let spec = ConfirmSpec::new("Close Tabs", question).confirm_label("Close").icon(IconName::DeleteOutline).danger();
    let nexus = root.nexus().downgrade();
    let sessions: Vec<SessionId> = tabs.iter().map(|t| t.session).collect();
    window.defer(cx, move |window, cx| {
        app_confirm(window, cx, spec, move |close, _, cx| {
            if close {
                let _ = nexus.update(cx, |view, cx| {
                    for session in &sessions {
                        view.close_tab(*session, cx);
                    }
                });
            }
        });
    });
}

fn ask_delete(id: &str, name: &str, window: &mut Window, cx: &mut Context<Root>) {
    let spec = ConfirmSpec::new("Delete Group", format!("Delete group \"{name}\"? Its sessions are not deleted."))
        .confirm_label("Delete")
        .icon(IconName::DeleteOutline)
        .danger();
    let this = cx.entity().downgrade();
    let ops = vec![GroupOp::Delete { id: id.to_string() }];
    let id = id.to_string();
    window.defer(cx, move |window, cx| {
        app_confirm(window, cx, spec, move |delete, _, cx| {
            if delete {
                let _ = this.update(cx, |r, cx| {
                    if still_there(r, &id, cx) {
                        change(r, &ops, cx);
                    }
                });
            }
        });
    });
}

/// Right-click on the `+`: `New group…`, `Save open tabs as group…`.
fn new_group_menu(root: &mut Root, at: Point<Pixels>, blocked: bool, window: &mut Window, cx: &mut Context<Root>) {
    let open = tab_sessions(&root.nexus().read(cx).strip_tabs());
    let has_tabs = !open.is_empty();
    let items = vec![
        action("New group…", IconName::Add, !blocked, false, on_root(cx, dialog(GroupDialogMode::New { preset: Vec::new() }))),
        action(
            "Save open tabs as group…",
            IconName::Save,
            !blocked && has_tabs,
            false,
            on_root(cx, dialog(GroupDialogMode::New { preset: open })),
        ),
    ];
    show_menu(at, items, window, cx);
}

/// The name in the row `selector`; `<selector>-picked` finds it while lit.
fn row_name(selector: String, lit: bool, name: String) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .when(lit, |d| d.debug_selector(move || format!("{selector}-picked")))
        .child(name)
}

/// A sidebar line `indent` px in; `selector` is its id and debug selector.
/// A `lit` one looks the same under the mouse, as every sidebar item does.
pub(crate) fn row_base(selector: String, indent: f32, lit: bool, p: &AppPalette) -> gpui::Stateful<gpui::Div> {
    let (look, hover) = (nav_item_look(lit, false, false, p), nav_item_look(lit, true, false, p));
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
        .when_some(look.fill, |d, fill| d.bg(fill.hsla()))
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
    use nexus_core::connection::ConnectionStatus;
    use nexus_core::workspace::{SessionId, Workspace};

    use crate::groups::model::TabFilter;
    use crate::nexus::view::NexusView;
    use crate::shell::root::Page;
    use crate::shell::root::test_support::{modal_count, root_window, root_window_with};
    use crate::widgets::menu::top_menu_labels;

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
        click(format!("group-fold-{id}"), cx);
        assert!(!shown(tab.clone(), cx));
        click(format!("group-fold-{id}"), cx);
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
    fn the_item_of_the_compact_sidebar_gives_back_every_tab(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let id = group(&ws, "app", &[&session(&ws, "a1")]);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(id), cx));
        root.update(cx, |r, cx| r.set_sidebar_width(50.0, cx));
        assert!(!shown("sessions-heading".into(), cx));
        click("sidebar-compact-item".into(), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::All);
    }

    fn right_click(selector: String, cx: &mut VisualTestContext) {
        shown(selector.clone(), cx);
        let at = cx.debug_bounds(Box::leak(selector.clone().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn double_click(selector: String, cx: &mut VisualTestContext) {
        shown(selector.clone(), cx);
        let at = cx.debug_bounds(Box::leak(selector.clone().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: at,
            modifiers: gpui::Modifiers::default(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent { button: gpui::MouseButton::Left, position: at, modifiers: gpui::Modifiers::default(), click_count: 2 });
        cx.run_until_parked();
    }

    fn tab_count(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> usize {
        view.read_with(cx, |v, _| v.strip_tabs().len())
    }

    fn members(ws: &Workspace, id: &str) -> Vec<String> {
        ws.groups().lock().unwrap().get(id).map(|g| g.sessions.clone()).unwrap_or_default()
    }

    #[gpui::test]
    fn double_click_opens_unopened_members_in_the_left_pane(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2, s3) = (session(&ws, "a1"), session(&ws, "a2"), session(&ws, "a3"));
        open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1, &s2, &s3]);
        double_click(format!("group-row-{id}"), cx);
        assert_eq!(tab_count(&view, cx), 3);
        assert_eq!(view.read_with(cx, |v, _| v.tabs().left().len()), 3);
        assert!(shown(format!("group-tab-{id}-{}", view.read_with(cx, |v, _| v.tabs().left()[2].session.0)), cx), "the group stays unfolded");
        done(&view, cx);
    }

    #[gpui::test]
    fn opening_more_than_ten_asks_first(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let ids: Vec<String> = (0..11).map(|i| session(&ws, &format!("n{i:02}"))).collect();
        let id = group(&ws, "big", &ids.iter().collect::<Vec<_>>());
        let modals = modal_count(&root, cx);
        double_click(format!("group-row-{id}"), cx);
        assert_eq!(modal_count(&root, cx), modals + 1);
        assert_eq!(tab_count(&view, cx), 0);
        let ok = cx.debug_bounds("confirm-ok").expect("the question").center();
        cx.simulate_click(ok, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(tab_count(&view, cx), 11);
        done(&view, cx);
    }

    #[gpui::test]
    fn remove_from_group_keeps_the_tab(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let t1 = open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1, &s2]);
        right_click(format!("group-tab-{id}-{}", t1.0), cx);
        // Connect or Disconnect first, then Remove from group.
        click("popup-menu-row-1".into(), cx);
        assert_eq!(members(&ws, &id), [s2]);
        assert_eq!(tab_count(&view, cx), 1);
        assert!(shown(format!("group-tab-{OTHERS_ID}-{}", t1.0), cx));
        done(&view, cx);
    }

    fn local_session(ws: &Workspace, name: &str) -> String {
        let mut p = SessionProfile::new(format!("sess_{name}"), name.into(), chrono::Local::now().naive_local());
        p.protocol = nexus_core::sessions::model::SessionProtocol::Local;
        ws.sessions().lock().unwrap().create_session(p).unwrap().id
    }

    fn wait_status(ws: &Workspace, id: SessionId, what: &str, cx: &mut VisualTestContext, ok: impl Fn(&ConnectionStatus) -> bool) {
        for _ in 0..400 {
            cx.run_until_parked();
            if ws.status(id).as_ref().is_some_and(&ok) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("{what}: {:?}", ws.status(id));
    }

    #[gpui::test]
    fn selecting_a_member_is_the_only_selection(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (d1, k1) = (session(&ws, "d1"), session(&ws, "k1"));
        let dps = group(&ws, "dps", &[&d1]);
        let kng = group(&ws, "kng", &[&k1]);
        assert!(shown(format!("group-member-{kng}-{k1}"), cx));
        click(format!("group-member-{kng}-{k1}"), cx);
        assert!(!shown(format!("group-row-{kng}-picked"), cx), "its group is not selected");
        click(format!("group-row-{kng}"), cx);
        assert!(shown(format!("group-row-{kng}-picked"), cx));
        click(format!("group-member-{dps}-{d1}"), cx);
        assert!(!shown(format!("group-row-{kng}-picked"), cx), "the earlier group is no longer selected");
        assert!(!shown(format!("group-row-{dps}-picked"), cx));
        click(format!("group-row-{dps}"), cx);
        assert!(shown(format!("group-row-{dps}-picked"), cx), "a group click selects the group again");
        click(format!("group-member-{dps}-{d1}"), cx);
        click("title-terminal".into(), cx);
        assert!(!shown(format!("group-member-{dps}-{d1}-picked"), cx), "every tab: no row is selected");
        assert_eq!(pick_of(&view, cx), SidebarPick::Filter);
        done(&view, cx);
    }

    /// The ones of `rows` drawn as the pick.
    fn lit(rows: &[String], cx: &mut VisualTestContext) -> Vec<String> {
        rows.iter().filter(|r| shown(format!("{r}-picked"), cx)).cloned().collect()
    }

    fn pick_of(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> SidebarPick {
        view.read_with(cx, |v, _| v.sidebar_pick().clone())
    }

    /// Two tabs in no group: the row of `Other`, then the rows of the tabs.
    fn two_in_other(ws: &Workspace, view: &Entity<NexusView>, cx: &mut VisualTestContext) -> [String; 3] {
        let (s1, s2) = (session(ws, "a1"), session(ws, "a2"));
        let (t1, t2) = (open(view, &s1, cx), open(view, &s2, cx));
        let rows = [
            format!("group-row-{OTHERS_ID}"),
            format!("group-tab-{OTHERS_ID}-{}", t1.0),
            format!("group-tab-{OTHERS_ID}-{}", t2.0),
        ];
        assert!(rows.iter().all(|r| shown(r.clone(), cx)));
        rows
    }

    // The owner, 2026-12-24: a session picked in a group left the group lit.
    #[gpui::test]
    fn the_row_clicked_last_is_the_only_one_lit(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let [others, tab1, tab2] = two_in_other(&ws, &view, cx);
        let s3 = session(&ws, "b1");
        let t3 = open(&view, &s3, cx);
        let app = group(&ws, "app", &[&s3]);
        let (app, tab3) = (format!("group-row-{app}"), format!("group-tab-{app}-{}", t3.0));
        let rows = [others.clone(), tab1.clone(), tab2.clone(), app.clone(), tab3.clone()];
        assert!(shown(tab3.clone(), cx));
        for row in [&others, &tab2, &tab1, &others, &tab3, &app, &tab2] {
            click(row.clone(), cx);
            assert_eq!(lit(&rows, cx), std::slice::from_ref(row));
        }
        done(&view, cx);
    }

    #[gpui::test]
    fn a_tab_picked_in_the_strip_or_by_key_takes_the_highlight(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let rows = two_in_other(&ws, &view, cx);
        let [others, tab1, tab2] = rows.clone();
        // The second tab is in front already: a press on it picks it too.
        for (strip, row) in [("nexus-tab-1", &tab2), ("nexus-tab-0", &tab1)] {
            click(others.clone(), cx);
            assert_eq!(lit(&rows, cx), std::slice::from_ref(&others));
            click(strip.into(), cx);
            assert_eq!(lit(&rows, cx), std::slice::from_ref(row), "{strip}");
        }
        type Key = fn(&mut NexusView, &mut Context<NexusView>);
        let keys: [(Key, &String); 3] =
            [(|v, cx| v.next_tab(cx), &tab2), (|v, cx| v.prev_tab(cx), &tab1), (|v, cx| v.select_number(2, cx), &tab2)];
        for (key, row) in keys {
            click(others.clone(), cx);
            view.update(cx, key);
            assert_eq!(lit(&rows, cx), std::slice::from_ref(row));
        }
        done(&view, cx);
    }

    #[gpui::test]
    fn a_folded_group_is_lit_for_the_tab_it_hides(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let rows = two_in_other(&ws, &view, cx);
        click(rows[1].clone(), cx);
        click(format!("group-fold-{OTHERS_ID}"), cx);
        assert_eq!(lit(&rows, cx), std::slice::from_ref(&rows[0]));
        click(format!("group-fold-{OTHERS_ID}"), cx);
        assert_eq!(lit(&rows, cx), std::slice::from_ref(&rows[1]));
        done(&view, cx);
    }

    #[gpui::test]
    fn a_double_click_lights_the_member_it_opens_or_the_group(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let id = group(&ws, "app", &[&s1, &s2]);
        double_click(format!("group-member-{id}-{s1}"), cx);
        let t1 = view.read_with(cx, |v, _| v.front_session()).expect("the member opened");
        let (header, tab1) = (format!("group-row-{id}"), format!("group-tab-{id}-{}", t1.0));
        assert_eq!(lit(&[header.clone(), tab1.clone()], cx), std::slice::from_ref(&tab1));
        double_click(header.clone(), cx);
        let t2 = view.read_with(cx, |v, _| v.front_session()).expect("the other member opened");
        assert_ne!(t1, t2);
        assert_eq!(lit(&[header.clone(), tab1, format!("group-tab-{id}-{}", t2.0)], cx), [header]);
        done(&view, cx);
    }

    #[gpui::test]
    fn a_member_picked_beside_an_open_tab_is_lit_alone(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let t1 = open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1, &s2]);
        let rows = [format!("group-row-{id}"), format!("group-tab-{id}-{}", t1.0), format!("group-member-{id}-{s2}")];
        assert!(shown(rows[2].clone(), cx));
        click(rows[2].clone(), cx);
        assert_eq!(lit(&rows, cx), std::slice::from_ref(&rows[2]));
        // The strip takes the highlight from a member as from a group.
        click("nexus-tab-0".into(), cx);
        assert_eq!(lit(&rows, cx), std::slice::from_ref(&rows[1]));
        done(&view, cx);
    }

    // A session may be in two groups: its tab then has a row in each.
    #[gpui::test]
    fn a_tab_in_two_groups_is_lit_where_it_was_picked(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let s1 = session(&ws, "a1");
        let t1 = open(&view, &s1, cx);
        let rows = [group(&ws, "a", &[&s1]), group(&ws, "b", &[&s1])].map(|id| format!("group-tab-{id}-{}", t1.0));
        assert!(rows.iter().all(|r| shown(r.clone(), cx)));
        for row in &rows {
            click(row.clone(), cx);
            assert_eq!(lit(&rows, cx), std::slice::from_ref(row));
        }
        done(&view, cx);
    }

    #[gpui::test]
    fn a_picked_member_that_leaves_the_sidebar_is_no_longer_the_pick(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let id = group(&ws, "app", &[&s1, &s2]);
        let (member1, member2) = (format!("group-member-{id}-{s1}"), format!("group-member-{id}-{s2}"));
        assert!(shown(member2.clone(), cx));
        click(member2.clone(), cx);
        assert!(matches!(pick_of(&view, cx), SidebarPick::Member { .. }));
        ws.apply_group_ops(&[GroupOp::RemoveMembers { id, sessions: vec![s2] }]).unwrap();
        assert!(!shown(member2, cx));
        assert_eq!(pick_of(&view, cx), SidebarPick::Filter, "taken out of its group");
        click(member1.clone(), cx);
        assert!(matches!(pick_of(&view, cx), SidebarPick::Member { .. }));
        ws.sessions().lock().unwrap().delete_session(&s1).unwrap();
        assert!(!shown(member1, cx));
        assert_eq!(pick_of(&view, cx), SidebarPick::Filter, "its session is deleted");
    }

    #[gpui::test]
    fn the_tab_in_front_is_lit_alone_while_every_tab_shows(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let rows = two_in_other(&ws, &view, cx);
        assert_eq!(lit(&rows, cx), std::slice::from_ref(&rows[2]));
        click("title-terminal".into(), cx);
        assert!(lit(&rows, cx).is_empty());
        click("nexus-tab-0".into(), cx);
        assert_eq!(lit(&rows, cx), std::slice::from_ref(&rows[1]));
        done(&view, cx);
    }

    /// The fill drawn behind `row`, if any.
    fn fill(row: &str, cx: &mut VisualTestContext) -> Option<gpui::Hsla> {
        assert!(shown(row.into(), cx));
        let bounds = cx.debug_bounds(Box::leak(row.to_string().into_boxed_str())).expect("the row");
        cx.update(|window, _| {
            let at = bounds.scale(window.scale_factor());
            window.painted_quads().into_iter().find(|q| q.bounds == at).and_then(|q| q.background.as_solid())
        })
    }

    // A click leaves the mouse on the row: the pick must be seen at once.
    #[gpui::test]
    fn a_lit_row_keeps_its_fill_under_the_mouse(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let [others, tab1, _] = two_in_other(&ws, &view, cx);
        let s3 = session(&ws, "b1");
        let member = format!("group-member-{}-{s3}", group(&ws, "app", &[&s3]));
        assert!(shown(member.clone(), cx));
        for row in [others, tab1, member] {
            click(row.clone(), cx);
            let under = fill(&row, cx);
            cx.simulate_mouse_move(gpui::point(px(600.0), px(400.0)), None, gpui::Modifiers::default());
            let away = fill(&row, cx);
            assert!(away.is_some(), "{row} is lit");
            assert_eq!(under, away, "{row}");
        }
        done(&view, cx);
    }

    #[gpui::test]
    fn a_group_that_lights_up_does_not_shift(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let rows = two_in_other(&ws, &view, cx);
        let square = |cx: &mut VisualTestContext| cx.debug_bounds("group-mark-__others").expect("the square").left();
        let before = square(cx);
        click(rows[0].clone(), cx);
        assert!(shown(format!("{}-picked", rows[0]), cx));
        assert_eq!(square(cx), before);
        done(&view, cx);
    }

    // The owner, 2026-12-24: the right button on `Other` is the menu of a group.
    #[gpui::test]
    fn other_has_the_menu_of_a_group(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "b1"));
        for s in [&s1, &s2] {
            open(&view, s, cx);
        }
        let id = group(&ws, "app", &[&s1]);
        for row in [format!("group-row-{id}"), format!("group-row-{OTHERS_ID}")] {
            right_click(row.clone(), cx);
            assert_eq!(top_menu_labels(&root, cx), ["Open all", "Rename", "Edit", "---", "Delete"], "{row}");
            // Every session under it is open: `Open all` is disabled.
            click("popup-menu-row-0".into(), cx);
            assert_eq!(tab_count(&view, cx), 2, "{row}");
            assert!(shown("popup-menu-row-0".into(), cx), "a disabled entry leaves the menu open");
            cx.simulate_keystrokes("escape");
            assert!(!shown("popup-menu-row-0".into(), cx));
        }
        done(&view, cx);
    }

    #[gpui::test]
    fn rename_and_edit_sessions_on_other_make_a_group_of_its_tabs(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2, s3) = (session(&ws, "a1"), session(&ws, "b1"), session(&ws, "b2"));
        group(&ws, "app", &[&s1]);
        open(&view, &s1, cx);
        for (entry, name, sessions) in [("popup-menu-row-1", "renamed", vec![&s2, &s2]), ("popup-menu-row-2", "edited", vec![&s3])] {
            for s in &sessions {
                open(&view, s, cx);
            }
            let tabs = tab_count(&view, cx);
            right_click(format!("group-row-{OTHERS_ID}"), cx);
            click(entry.into(), cx);
            // The name field has the keyboard.
            cx.simulate_input(name);
            cx.run_until_parked();
            click("group-dialog-ok".into(), cx);
            let made = ws.groups().lock().unwrap().groups().iter().find(|g| g.name == name).map(|g| g.sessions.clone());
            assert_eq!(made, Some(vec![sessions[0].clone()]), "{name}: the sessions in no group, each once");
            assert_eq!(tab_count(&view, cx), tabs, "{name}: no tab opens or closes");
            assert!(!shown(format!("group-row-{OTHERS_ID}"), cx));
        }
        done(&view, cx);
    }

    #[gpui::test]
    fn delete_on_other_asks_and_closes_its_tabs_alone(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "b1"));
        let t1 = open(&view, &s1, cx);
        for s in [&s2, &s2] {
            open(&view, s, cx);
        }
        group(&ws, "app", &[&s1]);
        let known = ws.sessions().lock().unwrap().sessions().len();
        for (button, left) in [("confirm-cancel", 3), ("confirm-ok", 1)] {
            right_click(format!("group-row-{OTHERS_ID}"), cx);
            click("popup-menu-row-4".into(), cx);
            assert_eq!(tab_count(&view, cx), 3, "it asks first");
            click(button.into(), cx);
            assert_eq!(tab_count(&view, cx), left, "{button}");
        }
        assert_eq!(view.read_with(cx, |v, _| v.strip_tabs()[0].session), t1, "the tab in a group stays");
        assert_eq!(ws.sessions().lock().unwrap().sessions().len(), known, "no session is deleted");
        assert!(!shown(format!("group-row-{OTHERS_ID}"), cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn the_right_button_on_a_tab_in_no_group_offers_disconnect_alone(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let s1 = local_session(&ws, "l1");
        let t1 = open(&view, &s1, cx);
        wait_status(&ws, t1, "connected", cx, |s| matches!(s, ConnectionStatus::Connected { .. }));
        right_click(format!("group-tab-{OTHERS_ID}-{}", t1.0), cx);
        assert!(!shown("popup-menu-row-1".into(), cx), "no group to remove it from");
        click("popup-menu-row-0".into(), cx);
        wait_status(&ws, t1, "stopped", cx, |s| matches!(s, ConnectionStatus::Stopped { .. }));
        done(&view, cx);
    }

    #[gpui::test]
    fn the_right_button_connects_or_disconnects_as_the_session_is(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let s1 = local_session(&ws, "l1");
        let id = group(&ws, "app", &[&s1]);
        // Not open: Connect opens it.
        right_click(format!("group-member-{id}-{s1}"), cx);
        click("popup-menu-row-0".into(), cx);
        assert_eq!(tab_count(&view, cx), 1);
        let t1 = view.read_with(cx, |v, _| v.tabs().front_tab().map(|t| t.session)).unwrap();
        wait_status(&ws, t1, "connected", cx, |s| matches!(s, ConnectionStatus::Connected { .. }));
        // Connected: Disconnect ends it and keeps the tab.
        right_click(format!("group-tab-{id}-{}", t1.0), cx);
        click("popup-menu-row-0".into(), cx);
        wait_status(&ws, t1, "stopped", cx, |s| matches!(s, ConnectionStatus::Stopped { .. }));
        assert_eq!(tab_count(&view, cx), 1, "the tab stays");
        // Stopped: Connect starts it again.
        right_click(format!("group-tab-{id}-{}", t1.0), cx);
        click("popup-menu-row-0".into(), cx);
        wait_status(&ws, t1, "connected again", cx, |s| matches!(s, ConnectionStatus::Connected { .. }));
        done(&view, cx);
    }

    #[gpui::test]
    fn delete_asks_and_keeps_sessions(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let s1 = session(&ws, "a1");
        let id = group(&ws, "app", &[&s1]);
        let before = ws.sessions().lock().unwrap().sessions().len();
        right_click(format!("group-row-{id}"), cx);
        click("popup-menu-row-4".into(), cx);
        click("confirm-ok".into(), cx);
        assert!(ws.groups().lock().unwrap().get(&id).is_none());
        assert_eq!(ws.sessions().lock().unwrap().sessions().len(), before);
        assert!(!shown(format!("group-row-{id}"), cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn a_group_deleted_elsewhere_is_reported_and_dropped(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let s1 = session(&ws, "a1");
        let t1 = open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1]);
        assert!(shown(format!("group-row-{id}"), cx));
        let file = ws.groups().lock().unwrap().folder().join(nexus_core::groups::GROUPS_FILE);
        std::fs::write(&file, r#"{"format":"nxgroups","version":1,"groups":[]}"#).unwrap();
        right_click(format!("group-tab-{id}-{}", t1.0), cx);
        click("popup-menu-row-1".into(), cx);
        let toast = root.read_with(cx, |r, _| r.toast_text()).map(|t| t.to_string()).unwrap_or_default();
        assert!(toast.contains("was deleted elsewhere."), "{toast}");
        assert!(!shown(format!("group-row-{id}"), cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn clicking_new_group_opens_the_dialog(cx: &mut TestAppContext) {
        let (root, ws, _view, cx) = setup(cx);
        assert!(shown("group-new".into(), cx));
        let heading = cx.debug_bounds("sessions-heading").expect("the heading");
        let plus = cx.debug_bounds("group-new").expect("the + button");
        assert!(heading.contains(&plus.origin) && heading.contains(&plus.bottom_right()), "+ sits in the heading");
        assert!(plus.size.width < px(30.0), "only the + icon");
        // The owner, 2026-12-25: a small + at the right end, in line with the
        // open/total counts of the groups under it.
        let glyph = cx.debug_bounds("group-new-icon").expect("the + icon");
        assert_eq!(glyph.size.width, px(12.0));
        let id = group(&ws, "app", &[]);
        assert!(shown(format!("group-row-{id}"), cx));
        let count = cx.debug_bounds(Box::leak(format!("group-count-{id}").into_boxed_str())).expect("the count");
        // The plus fills 5..19 of its 24 px view box; a digit ends 1 to 3 px
        // before its box does.
        let drawn_right = f32::from(glyph.right()) - 12.0 * 5.0 / 24.0;
        assert!((1.0..=3.0).contains(&(f32::from(count.right()) - drawn_right)), "+ ends at {drawn_right}, the count at {:?}", count.right());
        click("group-new".into(), cx);
        assert!(crate::shell::root::test_support::top_modal::<GroupDialog>(&root, cx).is_some());
    }

    fn toast(root: &Entity<Root>, cx: &mut VisualTestContext) -> String {
        root.read_with(cx, |r, _| r.toast_text()).map(|t| t.to_string()).unwrap_or_default()
    }

    fn delete_elsewhere(ws: &Workspace) {
        let file = ws.groups().lock().unwrap().folder().join(nexus_core::groups::GROUPS_FILE);
        std::fs::write(&file, r#"{"format":"nxgroups","version":1,"groups":[]}"#).unwrap();
    }

    #[gpui::test]
    fn opening_a_group_deleted_elsewhere_reports_it(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let id = group(&ws, "app", &[&s1, &s2]);
        assert!(shown(format!("group-row-{id}"), cx));
        delete_elsewhere(&ws);
        double_click(format!("group-row-{id}"), cx);
        assert_eq!(tab_count(&view, cx), 0);
        assert!(toast(&root, cx).contains("was deleted elsewhere."), "{}", toast(&root, cx));
        assert!(!shown(format!("group-row-{id}"), cx));
    }

    #[gpui::test]
    fn deleting_a_group_deleted_elsewhere_reports_it(cx: &mut TestAppContext) {
        let (root, ws, _view, cx) = setup(cx);
        let s1 = session(&ws, "a1");
        let id = group(&ws, "app", &[&s1]);
        assert!(shown(format!("group-row-{id}"), cx));
        delete_elsewhere(&ws);
        right_click(format!("group-row-{id}"), cx);
        click("popup-menu-row-4".into(), cx);
        click("confirm-ok".into(), cx);
        assert!(toast(&root, cx).contains("was deleted elsewhere."), "{}", toast(&root, cx));
        assert!(!shown(format!("group-row-{id}"), cx));
    }

    #[gpui::test]
    fn double_clicking_a_folded_group_leaves_it_open(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let t1 = open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1, &s2]);
        assert!(shown(format!("group-row-{id}"), cx));
        click(format!("group-fold-{id}"), cx);
        assert!(!shown(format!("group-tab-{id}-{}", t1.0), cx), "folded");
        double_click(format!("group-row-{id}"), cx);
        assert_eq!(tab_count(&view, cx), 2);
        assert!(shown(format!("group-tab-{id}-{}", t1.0), cx), "unfolded after the double-click");
        done(&view, cx);
    }

    fn filter_of(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> TabFilter {
        view.read_with(cx, |v, _| v.filter().clone())
    }

    #[gpui::test]
    fn clicking_a_group_name_filters_and_the_chevron_only_folds(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "b1"));
        let (t1, t2) = (open(&view, &s1, cx), open(&view, &s2, cx));
        let id = group(&ws, "app", &[&s1]);
        assert!(shown(format!("group-row-{id}"), cx));
        click(format!("group-row-{id}"), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()));
        assert!(view.read_with(cx, |v, _| v.tabs().is_hidden(t2)), "b1 leaves the strip");
        assert!(shown(format!("group-tab-{id}-{}", t1.0), cx));
        click(format!("group-fold-{id}"), cx);
        assert!(!shown(format!("group-tab-{id}-{}", t1.0), cx), "folded");
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()), "folding does not pick");
        // The owner, 2026-12-25: `Sessions` is a heading, not a button.
        click("sessions-heading".into(), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()), "the heading picks nothing");
        cx.simulate_keystrokes("alt-2");
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()), "the shortcut only shows the page");
        // Back from another page the group is still the pick; then every tab.
        click("title-settings".into(), cx);
        click("title-terminal".into(), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()));
        click("title-terminal".into(), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::All);
        assert!(!shown(format!("group-row-{id}-picked"), cx));
        assert!(!view.read_with(cx, |v, _| v.tabs().is_hidden(t2)));
        done(&view, cx);
    }

    #[gpui::test]
    fn clicking_a_tab_row_picks_its_group(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2, s3) = (session(&ws, "a1"), session(&ws, "a2"), session(&ws, "b1"));
        let (_t1, t2, _t3) = (open(&view, &s1, cx), open(&view, &s2, cx), open(&view, &s3, cx));
        let id = group(&ws, "app", &[&s1, &s2]);
        assert!(shown(format!("group-tab-{id}-{}", t2.0), cx));
        click(format!("group-tab-{id}-{}", t2.0), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id));
        assert_eq!(view.read_with(cx, |v, _| v.tabs().active_tab().map(|t| t.session)), Some(t2));
        done(&view, cx);
    }

    #[gpui::test]
    fn a_member_not_open_is_selected_by_a_click_and_opened_by_a_double_click(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let t1 = open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1, &s2]);
        assert!(shown(format!("group-tab-{id}-{}", t1.0), cx));
        assert!(shown(format!("group-member-{id}-{s2}"), cx), "a2 is listed though not open");
        assert!(!shown(format!("group-member-{id}-{s1}"), cx), "a1 shows as its tab");
        click(format!("group-member-{id}-{s2}"), cx);
        assert_eq!(tab_count(&view, cx), 1, "one click only selects");
        assert_eq!(filter_of(&view, cx), TabFilter::All);
        assert_eq!(view.read_with(cx, |v, _| v.sidebar_pick().clone()), SidebarPick::Member { group: id.clone(), profile: s2.clone() });
        double_click(format!("group-member-{id}-{s2}"), cx);
        assert_eq!(tab_count(&view, cx), 2);
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()));
        assert_eq!(view.read_with(cx, |v, _| v.sidebar_pick().clone()), SidebarPick::Tab);
        assert_eq!(view.read_with(cx, |v, _| v.tabs().front_tab().map(|t| t.profile_id.clone())), Some(s2.clone()));
        assert!(!shown(format!("group-member-{id}-{s2}"), cx), "now a tab row");
        done(&view, cx);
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

    /// 60 groups: more than the sidebar has room for.
    fn many_groups(ws: &Workspace) -> Vec<String> {
        let create = |i| GroupOp::Create { name: format!("m{i:02}"), sessions: Vec::new() };
        ws.apply_group_ops(&(0..60).map(create).collect::<Vec<_>>()).unwrap()
    }

    fn bounds(selector: &str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
        assert!(shown(selector.to_string(), cx), "{selector} is drawn");
        cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).unwrap()
    }

    /// Whether the row is inside the part of the list on screen.
    fn in_view(selector: &str, cx: &mut VisualTestContext) -> bool {
        let (row, list) = (bounds(selector, cx), bounds("sidebar-groups", cx));
        row.top() >= list.top() && row.bottom() <= list.bottom()
    }

    fn wheel(by: f32, cx: &mut VisualTestContext) {
        let position = bounds("sidebar-groups", cx).center();
        let delta = gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(by)));
        cx.simulate_event(gpui::ScrollEvent { position, delta, ..Default::default() });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_long_list_has_a_bar_that_can_be_dragged(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let ids = many_groups(&ws);
        let (first, last) = (format!("group-row-{}", ids[0]), format!("group-row-{}", ids[59]));
        assert!(in_view(&first, cx) && !in_view(&last, cx));
        let list = bounds("sidebar-groups", cx);
        // The thumb is at the top of the strip at the right edge.
        let thumb = gpui::point(list.right() - px(5.0), list.top() + px(12.0));
        let none = gpui::Modifiers::default();
        cx.simulate_mouse_move(thumb, None, none);
        cx.run_until_parked();
        cx.simulate_mouse_down(thumb, MouseButton::Left, none);
        cx.simulate_mouse_move(gpui::point(thumb.x, list.bottom()), MouseButton::Left, none);
        cx.simulate_mouse_up(gpui::point(thumb.x, list.bottom()), MouseButton::Left, none);
        assert!(in_view(&last, cx) && !in_view(&first, cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn the_list_follows_the_tab_in_front_and_nothing_else(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        many_groups(&ws);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "z1"));
        let (top, end) = (group(&ws, "aa", &[&s1]), group(&ws, "zz", &[&s2]));
        let t1 = open(&view, &s1, cx);
        let first = format!("group-tab-{top}-{}", t1.0);
        assert!(in_view(&first, cx));
        // A tab opened under the last group, far below.
        let t2 = open(&view, &s2, cx);
        let last = format!("group-tab-{end}-{}", t2.0);
        assert!(in_view(&last, cx) && !in_view(&first, cx));
        // The other tab picked in the strip.
        cx.update(|window, cx| view.update(cx, |v, cx| v.activate(t1, window, cx)));
        assert!(in_view(&first, cx) && !in_view(&last, cx));
        // The person scrolls away: the list stays there.
        wheel(-5000.0, cx);
        assert!(!in_view(&first, cx));
        cx.refresh().unwrap();
        assert!(!in_view(&first, cx), "no pulling back");
        done(&view, cx);
    }

    // The Agents panel comes a moment after the tab it is for.
    #[gpui::test]
    fn a_list_that_gets_shorter_keeps_the_lit_row_in_view(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        many_groups(&ws);
        let s = session(&ws, "z1");
        let id = group(&ws, "zz", &[&s]);
        let t = open(&view, &s, cx);
        let row = format!("group-tab-{id}-{}", t.0);
        assert!(in_view(&row, cx));
        let size = cx.update(|window, _| window.viewport_size());
        cx.simulate_resize(gpui::size(size.width, size.height - px(150.0)));
        assert!(in_view(&row, cx));
        // Not when the person has scrolled away from it.
        wheel(5000.0, cx);
        assert!(!in_view(&row, cx));
        cx.simulate_resize(gpui::size(size.width, size.height - px(200.0)));
        assert!(!in_view(&row, cx));
        done(&view, cx);
    }

    /// Opens the search with the magnifier and types `text`.
    fn search(text: &str, cx: &mut VisualTestContext) {
        assert!(shown("group-search".into(), cx));
        click("group-search".into(), cx);
        assert!(shown("group-search-field".into(), cx));
        cx.simulate_input(text);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_search_leaves_what_matches_by_group_session_or_host(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let (web1, web2, db, lone) = (session(&ws, "web1"), session(&ws, "web2"), session(&ws, "db"), session(&ws, "lone"));
        {
            let sessions = ws.sessions();
            let mut m = sessions.lock().unwrap();
            let mut p = m.session(&db).unwrap().clone();
            p.host = "10.9.8.7".into();
            m.update_session(p).unwrap();
        }
        let (front, back) = (group(&ws, "front", &[&web1, &db]), group(&ws, "back", &[&web2]));
        let t = open(&view, &web1, cx);
        let l = open(&view, &lone, cx);
        root.update(cx, |r, cx| r.toggle_group(&front, cx));
        let rows = [
            format!("group-row-{front}"),
            format!("group-tab-{front}-{}", t.0),
            format!("group-member-{front}-{db}"),
            format!("group-row-{back}"),
            format!("group-member-{back}-{web2}"),
            format!("group-tab-{OTHERS_ID}-{}", l.0),
            "groups-nothing-found".to_string(),
        ];
        let now = |cx: &mut VisualTestContext| rows.clone().map(|r| shown(r, cx));
        assert_eq!(now(cx), [true, false, false, true, true, true, false], "front is folded");
        // By session name, open or not; the folded group shows what was found.
        search("WEB", cx);
        assert_eq!(now(cx), [true, true, false, true, true, false, false]);
        click("group-search".into(), cx);
        assert!(!shown("group-search-field".into(), cx));
        assert_eq!(now(cx), [true, false, false, true, true, true, false], "all again, folded as it was");
        // By host.
        search("10.9", cx);
        assert_eq!(now(cx), [true, false, true, false, false, false, false]);
        click("group-search".into(), cx);
        // By the name of the group: all of it.
        search("fron", cx);
        assert_eq!(now(cx), [true, true, true, false, false, false, false]);
        click("group-search".into(), cx);
        search("lon", cx);
        assert_eq!(now(cx), [false, false, false, false, false, true, false]);
        click("group-search".into(), cx);
        search("nowhere", cx);
        assert_eq!(now(cx), [false, false, false, false, false, false, true]);
        done(&view, cx);
    }

    #[gpui::test]
    fn escape_ends_the_search_and_gives_the_terminal_the_keyboard(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let s1 = session(&ws, "a1");
        open(&view, &s1, cx);
        let typing = |cx: &mut VisualTestContext| cx.update(|window, cx| root.read(cx).group_list.holds_focus(window, cx));
        search("a", cx);
        assert!(typing(cx));
        cx.simulate_keystrokes("escape");
        assert!(!shown("group-search-field".into(), cx) && !typing(cx));
        let terminal = view.read_with(cx, |v, cx| v.active_terminal().unwrap().read(cx).focus_handle().clone());
        assert!(cx.update(|window, _| terminal.is_focused(window)));
        // A sidebar that is not drawn does not keep the keyboard.
        search("a", cx);
        assert!(typing(cx));
        root.update(cx, |r, cx| r.toggle_sidebar(cx));
        cx.run_until_parked();
        assert!(!typing(cx));
        done(&view, cx);
    }
}
