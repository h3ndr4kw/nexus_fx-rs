//! The Agents panel at the bottom of the sidebar: every tab with an agent,
//! by what the agent is doing (design §6.3).

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px, relative,
};
use nexus_core::agents::AgentState;

use crate::agents::look::{agent_icon, agent_label, agent_look, agent_status, agent_tooltip, state_label, time_text};
use crate::agents::model::{AgentRow, sections};
use crate::groups::sidebar::row_base;
use crate::shell::root::Root;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::AppPalette;

/// The part of the sidebar the panel may take before it scrolls.
const MAX_SHARE: f32 = 0.45;

/// The panel; `None` while no tab has an agent.
pub fn render_agents_panel(root: &Root, p: &AppPalette, cx: &mut Context<Root>) -> Option<AnyElement> {
    let (rows, step) = {
        let nexus = root.nexus().read(cx);
        (nexus.agent_rows(), nexus.spin_step())
    };
    if rows.is_empty() {
        return None;
    }
    let header = counted("Agents", rows.len(), p)
        .pt(px(8.0))
        .pb(px(4.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.primary_text().hsla());
    let mut list = div().id("agents-list").flex_shrink_1().min_h_0().overflow_y_scroll().pb(px(6.0));
    for section in sections(rows) {
        list = list.child(
            counted(state_label(section.state), section.rows.len(), p)
                .debug_selector(move || section_selector(section.state).to_string())
                .py(px(3.0))
                .text_size(px(11.0))
                .text_color(p.dim_text(0.6).hsla()),
        );
        for row in section.rows {
            list = list.child(agent_row(row, step, p, cx));
        }
    }
    Some(
        div()
            .debug_selector(|| "agents-panel".to_string())
            .flex_none()
            .max_h(relative(MAX_SHARE))
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(p.input_border.with_alpha(0.6).hsla())
            .child(header)
            .child(list)
            .into_any_element(),
    )
}

fn section_selector(state: AgentState) -> &'static str {
    match state {
        AgentState::Waiting => "agents-section-waiting",
        AgentState::Working => "agents-section-working",
        AgentState::Idle => "agents-section-idle",
    }
}

/// A line with `label` at its left end and `count` at its right.
fn counted(label: &'static str, count: usize, p: &AppPalette) -> gpui::Div {
    div()
        .flex_none()
        .px(px(16.0))
        .flex()
        .flex_row()
        .justify_between()
        .child(label)
        .child(div().text_color(p.dim_text(0.6).hsla()).child(count.to_string()))
}

fn agent_row(row: AgentRow, step: u8, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let session = row.session;
    // Only here: the turning ring draws it anew. An agent at rest has nothing
    // that would move its time on.
    let time = (row.info.state == AgentState::Working).then(|| time_text(row.since.elapsed()));
    row_base(format!("agent-row-{}", session.0), 8.0, false, p)
        .child(agent_icon(format!("agent-row-icon-{}", session.0), &agent_look(&row.info, p)))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(agent_label(&row.info)))
        .when_some(time, |d, time| {
            d.child(
                div()
                    .debug_selector(move || format!("agent-row-time-{}", session.0))
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(p.dim_text(0.6).hsla())
                    .child(time),
            )
        })
        .child(agent_status("agent-row", session, row.info.state, step, p))
        .tooltip(dart_tooltip(agent_tooltip(&row.session_name, &row.info)))
        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            this.nexus().clone().update(cx, |view, cx| view.show_tab(session, window, cx));
        }))
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use nexus_core::agents::{AgentInfo, AgentKind};
    use nexus_core::connection::ConnectionStatus;
    use nexus_core::groups::GroupOp;
    use nexus_core::sessions::model::{SessionProfile, SessionProtocol};
    use nexus_core::workspace::{SessionId, Workspace};

    use super::*;
    use crate::groups::model::TabFilter;
    use crate::nexus::view::NexusView;
    use crate::shell::root::Page;
    use crate::shell::root::test_support::root_window;
    use crate::shell::sidebar::{DEFAULT_WIDTH, MIN_COMPACT_WIDTH};

    const LOCAL: &str = "sess_local_default";

    fn setup(cx: &mut TestAppContext) -> (Entity<Root>, Workspace, Entity<NexusView>, &mut VisualTestContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        root.update(cx, |r, cx| r.toggle_sidebar(cx));
        let (ws, view) = root.read_with(cx, |r, _| (r.workspace().clone(), r.nexus().clone()));
        (root, ws, view, cx)
    }

    /// A session of this computer's shell, opened and connected.
    fn connected(ws: &Workspace, view: &Entity<NexusView>, name: &str, cx: &mut VisualTestContext) -> (String, SessionId) {
        let mut p = SessionProfile::new(format!("sess_{name}"), name.into(), chrono::Local::now().naive_local());
        p.protocol = SessionProtocol::Local;
        let profile = ws.sessions().lock().unwrap().create_session(p).unwrap().id;
        let id = open(view, &profile, cx);
        for _ in 0..400 {
            cx.run_until_parked();
            if matches!(ws.status(id), Some(ConnectionStatus::Connected { .. })) {
                return (profile, id);
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("{name} never connected: {:?}", ws.status(id));
    }

    fn open(view: &Entity<NexusView>, profile: &str, cx: &mut VisualTestContext) -> SessionId {
        let id = view.update(cx, |v, cx| v.open_profile(profile, cx)).expect("the tab opens");
        cx.run_until_parked();
        id
    }

    fn agent(state: AgentState) -> Option<AgentInfo> {
        Some(AgentInfo { kind: AgentKind::Claude, state, title: Some("Fix login".into()) })
    }

    fn bounds(selector: &str, cx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
        cx.run_until_parked();
        cx.refresh().unwrap();
        cx.update(|_, _| {});
        cx.run_until_parked();
        cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
    }

    fn shown(selector: &str, cx: &mut VisualTestContext) -> bool {
        bounds(selector, cx).is_some()
    }

    fn done(view: &Entity<NexusView>, cx: &mut VisualTestContext) {
        view.update(cx, |v, cx| v.close_all(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_panel_lists_agents_and_goes_with_the_last_one(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let id = open(&view, LOCAL, cx);
        assert!(!shown("agents-panel", cx));
        ws.pin_agent(id, agent(AgentState::Waiting));
        assert!(shown("agents-panel", cx));
        assert!(shown("agents-section-waiting", cx));
        assert!(!shown("agents-section-working", cx) && !shown("agents-section-idle", cx));
        assert!(shown(&format!("agent-row-{}", id.0), cx));
        assert!(shown(&format!("agent-row-icon-{}", id.0), cx));
        ws.pin_agent(id, agent(AgentState::Working));
        assert!(shown("agents-section-working", cx) && !shown("agents-section-waiting", cx));
        ws.pin_agent(id, None);
        assert!(!shown("agents-panel", cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn a_working_agents_row_ends_with_its_time_and_the_ring(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let id = open(&view, LOCAL, cx);
        let at = |part: &str, cx: &mut VisualTestContext| bounds(&format!("agent-row-{part}{}", id.0), cx);
        ws.pin_agent(id, agent(AgentState::Working));
        let row = at("", cx).expect("the row");
        let (time, ring) = (at("time-", cx).expect("the time"), at("ring-", cx).expect("the ring"));
        assert!(time.right() < ring.left() && ring.right() <= row.right(), "{time:?} {ring:?} in {row:?}");
        assert!(row.right() - ring.right() <= px(10.0), "at the end: {ring:?} in {row:?}");
        assert!(at("dot-", cx).is_none());
        // A time that nothing moves on is not shown.
        ws.pin_agent(id, agent(AgentState::Waiting));
        assert!(at("time-", cx).is_none() && at("ring-", cx).is_none());
        assert!(at("dot-", cx).is_some());
        ws.pin_agent(id, agent(AgentState::Idle));
        assert!(at("time-", cx).is_none() && at("ring-", cx).is_none() && at("dot-", cx).is_none());
        done(&view, cx);
    }

    #[gpui::test]
    fn the_panel_is_only_in_the_wide_terminal_sidebar(cx: &mut TestAppContext) {
        let (root, ws, view, cx) = setup(cx);
        let id = open(&view, LOCAL, cx);
        ws.pin_agent(id, agent(AgentState::Idle));
        assert!(shown("agents-panel", cx));
        root.update(cx, |r, cx| r.select_page(Page::Settings, cx));
        assert!(!shown("agents-panel", cx));
        root.update(cx, |r, cx| r.select_page(Page::Nexus, cx));
        root.update(cx, |r, cx| r.set_sidebar_width(MIN_COMPACT_WIDTH, cx));
        assert!(!shown("agents-panel", cx));
        root.update(cx, |r, cx| r.set_sidebar_width(DEFAULT_WIDTH, cx));
        assert!(shown("agents-panel", cx));
        done(&view, cx);
    }

    #[gpui::test]
    fn a_click_on_a_hidden_tabs_agent_shows_it_and_keeps_the_target(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let (profile, a) = connected(&ws, &view, "a", cx);
        let (_, b) = connected(&ws, &view, "b", cx);
        let group = ws.apply_group_ops(&[GroupOp::Create { name: "app".into(), sessions: vec![profile] }]).unwrap()[0].clone();
        ws.pin_agent(b, agent(AgentState::Waiting));
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(group), cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| (v.front_session(), v.command_targets())), (Some(a), vec![a]));

        let row = bounds(&format!("agent-row-{}", b.0), cx).expect("hidden tabs are listed too");
        cx.simulate_click(row.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.filter().clone()), TabFilter::All);
        assert_eq!(view.read_with(cx, |v, _| v.front_session()), Some(b));
        assert_eq!(view.read_with(cx, |v, _| v.command_targets()), [a]);

        // A tab the filter shows leaves the filter alone.
        let group = ws.groups().lock().unwrap().groups()[0].id.clone();
        ws.pin_agent(a, agent(AgentState::Idle));
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(group.clone()), cx));
        let row = bounds(&format!("agent-row-{}", a.0), cx).expect("the row");
        cx.simulate_click(row.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| (v.filter().clone(), v.front_session())), (TabFilter::Group(group), Some(a)));
        done(&view, cx);
    }

    #[gpui::test]
    fn many_agents_leave_the_groups_in_view(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        // Nothing listens there: 30 tabs without 30 shells.
        let mut p = SessionProfile::new("sess_far".into(), "far".into(), chrono::Local::now().naive_local());
        p.host = "127.0.0.1".into();
        p.port = 1;
        p.username = "root".into();
        let far = ws.sessions().lock().unwrap().create_session(p).unwrap().id;
        for _ in 0..30 {
            let id = view.update(cx, |v, cx| v.open_profile(&far, cx)).unwrap();
            ws.pin_agent(id, agent(AgentState::Working));
        }
        let panel = bounds("agents-panel", cx).expect("the panel");
        let sidebar = bounds("sidebar", cx).expect("the sidebar");
        assert!(panel.size.height <= sidebar.size.height * 0.45 + px(1.0), "{panel:?} in {sidebar:?}");
        assert!(panel.size.height >= sidebar.size.height * 0.4, "it uses the room it has: {panel:?} in {sidebar:?}");
        assert!(panel.bottom() <= sidebar.bottom(), "{panel:?} in {sidebar:?}");
        let terminal = bounds("Terminal", cx).expect("the Terminal row");
        assert_eq!(f32::from(terminal.size.height), 36.0);
        assert!(terminal.bottom() < panel.top());
        done(&view, cx);
    }

    #[gpui::test]
    fn a_short_panel_sits_at_the_bottom(cx: &mut TestAppContext) {
        let (_root, ws, view, cx) = setup(cx);
        let id = open(&view, LOCAL, cx);
        ws.pin_agent(id, agent(AgentState::Idle));
        let panel = bounds("agents-panel", cx).expect("the panel");
        let sidebar = bounds("sidebar", cx).expect("the sidebar");
        assert!(sidebar.bottom() - panel.bottom() <= px(1.0), "{panel:?} in {sidebar:?}");
        assert!(panel.size.height < px(120.0), "{panel:?}");
        let row = bounds(&format!("agent-row-{}", id.0), cx).expect("the row");
        assert_eq!(f32::from(row.size.height), 26.0);
        assert!(panel.contains(&row.origin) && row.bottom() <= panel.bottom(), "{row:?} in {panel:?}");
        done(&view, cx);
    }
}
