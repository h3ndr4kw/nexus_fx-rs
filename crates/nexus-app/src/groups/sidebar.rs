//! The session groups under `Terminal` in the sidebar (design §5).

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
use crate::groups::model::{GroupRow, TabFilter, Membership, TabRow, changes_blocked, members_to_open, membership, notice, sidebar_model, toggle_ops, member_counts, member_names};
use crate::groups::report;
use crate::sessions::dialog::open_many_prompt;
use crate::nexus::tab_strip::status_dot_color;
use crate::shell::root::Root;
use crate::shell::sidebar::nav_item_look;
use crate::shell::title_bar::dart_tooltip;
use crate::shell::toast::ToastKind;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};
use crate::widgets::menu::{MenuItem, show_popup_menu};

/// The id `Lainnya` is folded under.
pub const OTHERS_ID: &str = "__others";

const OTHERS_LABEL: &str = "Lainnya";

/// What the sidebar shows of the groups: the `+` at the right end of the
/// `Terminal` row (none while groups are off) and the section under it.
pub struct GroupSection {
    pub add: Option<AnyElement>,
    pub body: AnyElement,
}

/// The section: a notice line when there is one; unless groups are off, the
/// groups with their open tabs and `Lainnya`, and the `+` for a new group.
pub fn render_group_section(root: &Root, p: &AppPalette, cx: &mut Context<Root>) -> GroupSection {
    let ws = root.workspace().clone();
    let groups = ws.groups();
    let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
    let nexus = root.nexus().read(cx);
    let strip = nexus.strip_tabs();
    let active = nexus.tabs().front_tab().map(|t| t.session);
    let model = sidebar_model(&groups.groups(), &strip);
    // Per group: the members with no tab yet and `(open, total)`.
    let (line, off, blocked, members) = {
        let sessions = ws.sessions();
        let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
        let members: HashMap<String, Members> = groups
            .groups()
            .into_iter()
            .map(|g| (g.id.clone(), (member_names(g, &sessions, &strip), member_counts(g, &sessions, &strip))))
            .collect();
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
        return GroupSection { add: None, body: section.into_any_element() };
    }
    for group in &model.groups {
        section = section.child(group_block(root, group, members.get(&group.id), active, blocked, p, cx));
    }
    if !model.others.is_empty() {
        let others = GroupRow { id: OTHERS_ID.into(), name: OTHERS_LABEL.into(), tabs: model.others.clone() };
        section = section.child(group_block(root, &others, None, active, blocked, p, cx));
    }
    GroupSection { add: Some(add_button(blocked, p, cx)), body: section.into_any_element() }
}

/// The `+` in the `Terminal` row: a click opens `New Group`, a right-click
/// offers `Save open tabs as group…` too. Neither reaches the row.
fn add_button(blocked: bool, p: &AppPalette, cx: &mut Context<Root>) -> AnyElement {
    let hover = p.text.with_alpha(0.08);
    div()
        .id("group-new")
        .debug_selector(|| "group-new".into())
        .size(px(22.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover.hsla()))
        .tooltip(dart_tooltip("New Group"))
        .tooltip_show_delay(Duration::from_millis(300))
        .child(svg().path(IconName::Add.path()).size(px(16.0)).text_color(p.primary.hsla()))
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
    p: &AppPalette,
    cx: &mut Context<Root>,
) -> AnyElement {
    let folded = root.group_collapsed(&group.id);
    let real = group.id != OTHERS_ID;
    // A selected member is then the only selection (owner, 2026-12-22).
    let picked = root.selected_member().is_none() && *root.nexus().read(cx).filter() == filter_for(&group.id);
    let (id, menu_id, name, fold_id) = (group.id.clone(), group.id.clone(), group.name.clone(), group.id.clone());
    let fold_selector = format!("group-fold-{}", group.id);
    let picked_fill = nav_item_look(true, false, false, p).fill;
    let picked_selector = format!("group-row-{}-picked", group.id);
    let header = row_base(format!("group-row-{}", group.id), 14.0, p)
        .when(picked, |d| d.child(div().debug_selector(move || picked_selector.clone())))
        .when_some(picked_fill.filter(|_| picked), |d, fill| d.bg(fill.hsla()))
        .when(picked, |d| d.text_color(p.primary.hsla()))
        // The chevron alone folds and unfolds.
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
                        this.toggle_group(&fold_id, cx);
                    }),
                )
                .child(
                    svg()
                        .path(if folded { IconName::ChevronRight.path() } else { IconName::ExpandMore.path() })
                        .size(px(14.0))
                        .text_color(p.dim_text(0.8).hsla()),
                ),
        )
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(group.name.clone()))
        .child(div().text_size(px(11.0)).text_color(p.dim_text(0.7).hsla()).child(match members {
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
        .when(real, |d| {
            d.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    group_menu(this, &menu_id, &name, e.position, blocked, window, cx);
                }),
            )
        });
    let mut block = div().flex().flex_col().child(header);
    if !folded {
        for tab in &group.tabs {
            let remove = real.then(|| group.id.clone());
            let dot = status_dot_color(root.workspace().status(tab.session).as_ref(), p);
            block = block.child(tab_row(&group.id, tab, dot, active == Some(tab.session), remove, blocked, p, cx));
        }
        for (profile, name) in members.map(|m| m.0.as_slice()).unwrap_or_default() {
            let selected = root.selected_member().is_some_and(|(g, s)| *g == group.id && s == profile);
            block = block.child(member_row(&group.id, profile, name, selected, p, cx));
        }
    }
    block.into_any_element()
}

/// A member with no tab yet, dimmed. One click selects it; a double-click
/// (or `Connect` on the right button) picks the group and opens it (owner,
/// 2026-12-22).
fn member_row(group: &str, profile: &str, name: &str, selected: bool, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let (owner, profile_id) = (group.to_string(), profile.to_string());
    let (menu_owner, menu_profile) = (owner.clone(), profile_id.clone());
    let look = nav_item_look(selected, false, false, p);
    row_base(format!("group-member-{group}-{profile}"), 34.0, p)
        .text_color(if selected { p.primary_text().hsla() } else { p.dim_text(0.5).hsla() })
        .when_some(look.fill.filter(|_| selected), |d, fill| d.bg(fill.hsla()))
        .child(div().size(px(6.0)).flex_none().rounded_full().border_1().border_color(p.dim_text(0.4).hsla()))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.to_string()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                if e.click_count >= 2 {
                    connect_member(this, &owner, &profile_id, cx);
                } else {
                    this.select_member(Some((owner.clone(), profile_id.clone())), cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                this.select_member(Some((menu_owner.clone(), menu_profile.clone())), cx);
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
/// its session out of (`None` under `Lainnya`).
#[allow(clippy::too_many_arguments)]
fn tab_row(
    group: &str,
    tab: &TabRow,
    dot: Rgba8,
    active: bool,
    remove_from: Option<String>,
    blocked: bool,
    p: &AppPalette,
    cx: &mut Context<Root>,
) -> impl IntoElement + use<> {
    let session = tab.session;
    let profile = tab.profile_id.clone();
    let owner = group.to_string();
    let look = nav_item_look(active, false, false, p);
    row_base(format!("group-tab-{group}-{}", tab.session.0), 34.0, p)
        .when_some(look.fill.filter(|_| active), |d, fill| d.bg(fill.hsla()))
        .child(div().size(px(6.0)).flex_none().rounded_full().bg(dot.hsla()))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(tab.title.clone()))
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

/// Picks the group `id` (or `Lainnya`) in the sidebar.
fn pick(root: &mut Root, id: &str, cx: &mut Context<Root>) {
    root.select_member(None, cx);
    let filter = filter_for(id);
    root.nexus().clone().update(cx, |view, cx| view.set_filter(filter, cx));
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

fn action(label: &str, icon: IconName, enabled: bool, danger: bool, on_click: Click) -> MenuItem {
    MenuItem::Action { label: SharedString::from(label.to_string()), icon: Some(icon.file_path()), shortcut: None, enabled, danger, on_click }
}

/// A menu click that runs `f` on the root.
fn on_root(cx: &mut Context<Root>, f: impl Fn(&mut Root, &mut Window, &mut Context<Root>) + 'static) -> Click {
    let root: WeakEntity<Root> = cx.entity().downgrade();
    Rc::new(move |window, cx| {
        let _ = root.update(cx, |r, cx| f(r, window, cx));
    })
}

fn show_menu(position: Point<Pixels>, items: Vec<MenuItem>, window: &mut Window, cx: &mut Context<Root>) {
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
        for id in ids {
            view.open_profile(id, cx);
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

/// Right-click on a group: `Open all`, `Rename…`, `Edit sessions…`, `Delete…`.
fn group_menu(root: &mut Root, id: &str, name: &str, at: Point<Pixels>, blocked: bool, window: &mut Window, cx: &mut Context<Root>) {
    let openable = can_open(root, id, cx);
    let (open_id, delete_id, delete_name) = (id.to_string(), id.to_string(), name.to_string());
    let edit = |focus_name: bool| dialog(GroupDialogMode::Edit { id: id.to_string(), focus_name });
    let items = vec![
        action("Open all", IconName::PlayArrow, openable, false, on_root(cx, move |r, window, cx| open_members(r, &open_id, window, cx))),
        action("Rename…", IconName::EditOutlined, !blocked, false, on_root(cx, edit(true))),
        action("Edit sessions…", IconName::Edit, !blocked, false, on_root(cx, edit(false))),
        MenuItem::Divider,
        action(
            "Delete…",
            IconName::DeleteOutline,
            !blocked,
            true,
            on_root(cx, move |_, window, cx| ask_delete(&delete_id, &delete_name, window, cx)),
        ),
    ];
    show_menu(at, items, window, cx);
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

/// Right-click on `+ New Group`: `New group…`, `Save open tabs as group…`.
fn new_group_menu(root: &mut Root, at: Point<Pixels>, blocked: bool, window: &mut Window, cx: &mut Context<Root>) {
    let mut seen = HashSet::new();
    let open: Vec<String> =
        root.nexus().read(cx).strip_tabs().into_iter().map(|t| t.profile_id).filter(|id| seen.insert(id.clone())).collect();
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
    use nexus_core::connection::ConnectionStatus;
    use nexus_core::workspace::{SessionId, Workspace};

    use crate::groups::model::TabFilter;
    use crate::nexus::view::NexusView;
    use crate::shell::root::Page;
    use crate::shell::root::test_support::{modal_count, root_window, root_window_with};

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
        assert!(!shown("Terminal-selected".into(), cx));
        click(format!("group-row-{kng}"), cx);
        assert!(shown(format!("group-row-{kng}-picked"), cx));
        click(format!("group-member-{dps}-{d1}"), cx);
        assert!(!shown(format!("group-row-{kng}-picked"), cx), "the earlier group is no longer selected");
        assert!(!shown(format!("group-row-{dps}-picked"), cx));
        click(format!("group-row-{dps}"), cx);
        assert!(shown(format!("group-row-{dps}-picked"), cx), "a group click selects the group again");
        click(format!("group-member-{dps}-{d1}"), cx);
        click("Terminal".into(), cx);
        assert!(shown("Terminal-selected".into(), cx), "Terminal is the selection again");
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
        let (root, _ws, _view, cx) = setup(cx);
        assert!(shown("group-new".into(), cx));
        let terminal = cx.debug_bounds("Terminal").expect("the Terminal row");
        let plus = cx.debug_bounds("group-new").expect("the + button");
        assert!(terminal.contains(&plus.origin) && terminal.contains(&plus.bottom_right()), "+ sits in the Terminal row");
        assert!(plus.size.width < px(30.0), "only the + icon");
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
        assert!(shown("Terminal-selected".into(), cx), "every tab: Terminal is the pick");
        click(format!("group-row-{id}"), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()));
        assert!(!shown("Terminal-selected".into(), cx), "the group is the pick, not Terminal");
        assert!(view.read_with(cx, |v, _| v.tabs().is_hidden(t2)), "b1 leaves the strip");
        assert!(shown(format!("group-tab-{id}-{}", t1.0), cx));
        click(format!("group-fold-{id}"), cx);
        assert!(!shown(format!("group-tab-{id}-{}", t1.0), cx), "folded");
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()), "folding does not pick");
        click("Terminal".into(), cx);
        assert_eq!(filter_of(&view, cx), TabFilter::All);
        assert!(shown("Terminal-selected".into(), cx));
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
        let (root, ws, view, cx) = setup(cx);
        let (s1, s2) = (session(&ws, "a1"), session(&ws, "a2"));
        let t1 = open(&view, &s1, cx);
        let id = group(&ws, "app", &[&s1, &s2]);
        assert!(shown(format!("group-tab-{id}-{}", t1.0), cx));
        assert!(shown(format!("group-member-{id}-{s2}"), cx), "a2 is listed though not open");
        assert!(!shown(format!("group-member-{id}-{s1}"), cx), "a1 shows as its tab");
        click(format!("group-member-{id}-{s2}"), cx);
        assert_eq!(tab_count(&view, cx), 1, "one click only selects");
        assert_eq!(filter_of(&view, cx), TabFilter::All);
        assert_eq!(root.read_with(cx, |r, _| r.selected_member().cloned()), Some((id.clone(), s2.clone())));
        double_click(format!("group-member-{id}-{s2}"), cx);
        assert_eq!(tab_count(&view, cx), 2);
        assert_eq!(filter_of(&view, cx), TabFilter::Group(id.clone()));
        assert_eq!(root.read_with(cx, |r, _| r.selected_member().cloned()), None);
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
}
