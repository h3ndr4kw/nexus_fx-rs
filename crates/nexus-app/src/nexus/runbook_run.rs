//! Sending a script cell to terminal sessions (`_executeRunbookScript` and
//! `_resolveRunbookTargetConnections`).

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Entity, SharedString, Window};
use nexus_core::connection::ConnectionStatus;
use nexus_core::runbook::run::{self, ACTIVE_TAB, RunEvent, RunOptions, RunTarget, SYNCED_TARGET};
use nexus_core::workspace::{SessionId, Workspace};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::nexus::tabs::Tab;
use crate::nexus::view::{NexusEvent, NexusView};
use crate::runbook::RunbookSidebar;
use crate::runbook::progress::ProgressDialog;
use crate::runbook::running::{PickRequest, RunRequest};
use crate::runbook::target_picker::{PickerSpec, TargetOption, TargetPicker};
use crate::shell::toast::ToastKind;

/// The run going on. Dropping it stops it: no further line is sent.
pub struct Run {
    task: tokio::task::JoinHandle<()>,
    _events: gpui::Task<()>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Session {
    workspace: Workspace,
    id: SessionId,
    label: String,
    is_local: bool,
}

impl RunTarget for Session {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn is_local(&self) -> bool {
        self.is_local
    }
    fn is_connected(&self) -> bool {
        matches!(self.workspace.status(self.id), Some(ConnectionStatus::Connected { .. }))
    }
    fn is_connecting(&self) -> bool {
        matches!(self.workspace.status(self.id), Some(ConnectionStatus::Connecting))
    }
    fn send(&self, line: &str) {
        self.workspace.send_command(&[self.id], line);
    }
    fn output(&self) -> Option<UnboundedReceiver<String>> {
        self.workspace.subscribe_output(self.id)
    }
}

impl NexusView {
    fn connected(&self, id: SessionId) -> bool {
        matches!(self.workspace().status(id), Some(ConnectionStatus::Connected { .. }))
    }

    fn all_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs().left().iter().chain(self.tabs().right())
    }

    /// The connected sessions a target names. "Active Tab" is the active tab of
    /// the pane with the focus, and no other: a command never goes to a session
    /// that is not the one in front (Dart takes the left pane's first).
    fn resolve_sessions(&self, target: &str) -> Vec<Session> {
        let tabs = self.tabs();
        if target == SYNCED_TARGET {
            let ids = self.synced_sessions();
            return ids
                .into_iter()
                .filter_map(|id| self.all_tabs().find(|t| t.session == id))
                .map(|t| self.session_of(t))
                .collect();
        }
        let found: Vec<&Tab> = if target == ACTIVE_TAB {
            tabs.front_tab().filter(|t| self.connected(t.session)).into_iter().collect()
        } else {
            self.all_tabs()
                .filter(|t| self.connected(t.session))
                .filter(|t| t.title == target || self.workspace().session_target(t.session).is_some_and(|s| s.host == target && !s.is_local))
                .collect()
        };
        found.into_iter().map(|t| self.session_of(t)).collect()
    }

    fn session_of(&self, tab: &Tab) -> Session {
        Session {
            workspace: self.workspace().clone(),
            id: tab.session,
            label: tab.title.clone(),
            is_local: self.workspace().session_target(tab.session).is_some_and(|s| s.is_local),
        }
    }

    /// The titles of the tabs `Synced` would run on, for the sidebar's labels.
    pub(crate) fn synced_names(&self) -> Vec<String> {
        let ids = self.synced_sessions();
        ids.into_iter().filter_map(|id| self.all_tabs().find(|t| t.session == id).map(|t| t.title.clone())).collect()
    }

    /// The session as something lines are sent to.
    pub(crate) fn run_target(&self, id: SessionId) -> Arc<dyn RunTarget> {
        Arc::new(Session {
            workspace: self.workspace().clone(),
            id,
            label: self.workspace().session_label(id).unwrap_or_default(),
            is_local: self.workspace().session_target(id).is_some_and(|s| s.is_local),
        })
    }

    fn runbook_toast(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.emit(NexusEvent::Toast(text.into(), ToastKind::Error, Duration::from_secs(4)));
    }

    pub(crate) fn run_script(&mut self, sidebar: Entity<RunbookSidebar>, request: RunRequest, window: &mut Window, cx: &mut Context<Self>) {
        if self.runbook_run.is_some() {
            return self.runbook_toast("A script is still being sent. Wait for it, or stop it first.", cx);
        }
        let sessions = self.resolve_sessions(&request.target);
        if sessions.is_empty() && request.target == SYNCED_TARGET {
            return self.runbook_toast(self.no_synced_target_text(), cx);
        }
        if sessions.is_empty() {
            return self.runbook_toast(format!("No connected session for \"{}\". Open one and send again.", request.target), cx);
        }
        let display = match sessions.as_slice() {
            [one] => one.label.clone(),
            many if request.target == ACTIVE_TAB || request.target == SYNCED_TARGET => format!("{} hosts", many.len()),
            many => format!("{} ({} hosts)", request.target, many.len()),
        };
        let (show, auto_close) = {
            let settings = self.workspace().settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            let s = settings.get();
            (s.nexus_runbook_show_send_progress, s.nexus_runbook_auto_close.then_some(s.nexus_runbook_auto_close_delay.max(0) as u64))
        };
        let dialog = show.then(|| {
            let weak = cx.entity().downgrade();
            ProgressDialog::open(window, cx, display.clone(), request.lines.len(), auto_close, move |_, cx| {
                let _ = weak.update(cx, |v, cx| v.stop_run(cx));
            })
        });
        let targets: Vec<Arc<dyn RunTarget>> = sessions.into_iter().map(|s| Arc::new(s) as Arc<dyn RunTarget>).collect();
        let (events, mut received) = unbounded_channel();
        let task = self.workspace().runtime().spawn(run::run(targets, request.lines.clone(), RunOptions::default(), events));
        sidebar.update(cx, |s, cx| s.start_run(&request.file, &request.block, cx));
        let whole = request.whole;
        let follow = cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = received.recv().await {
                let over = !matches!(event, RunEvent::Line { .. });
                let _ = this.update_in(cx, |view, window, cx| match event {
                    RunEvent::Line { index, command, .. } => {
                        if let Some(dialog) = &dialog {
                            dialog.update(cx, |d, cx| {
                                d.index = index;
                                d.command = command;
                                cx.notify();
                            });
                        }
                    }
                    RunEvent::Done => {
                        let sent_to = whole.then(|| display.clone());
                        sidebar.update(cx, |s, cx| s.finish_run(sent_to, cx));
                        if let Some(dialog) = &dialog {
                            dialog.update(cx, |d, cx| d.done(window, cx));
                        }
                        view.runbook_run = None;
                    }
                    RunEvent::Disconnected(label) => {
                        let message = format!("Target SSH session disconnected ({label})");
                        sidebar.update(cx, |s, cx| s.finish_run(None, cx));
                        match &dialog {
                            Some(dialog) => dialog.update(cx, |d, cx| d.failed(message, cx)),
                            None => view.runbook_toast(message, cx),
                        }
                        view.runbook_run = None;
                    }
                });
                if over {
                    break;
                }
            }
        });
        self.runbook_run = Some(Run { task, _events: follow });
    }

    /// Cancel: no further line is sent.
    pub(crate) fn stop_run(&mut self, cx: &mut Context<Self>) {
        if self.runbook_run.take().is_some()
            && let Some(sidebar) = self.runbook().cloned()
        {
            sidebar.update(cx, |s, cx| s.finish_run(None, cx));
        }
    }

    pub(crate) fn pick_target(&mut self, sidebar: Entity<RunbookSidebar>, request: PickRequest, window: &mut Window, cx: &mut Context<Self>) {
        let mut sessions: Vec<TargetOption> = Vec::new();
        for tab in self.all_tabs() {
            match sessions.iter_mut().find(|s| s.label == tab.title) {
                Some(seen) => seen.connected |= self.connected(tab.session),
                None => sessions.push(TargetOption { label: tab.title.clone(), connected: self.connected(tab.session) }),
            }
        }
        let spec = PickerSpec {
            synced: self.synced_names(),
            title: if request.cell.is_some() { "Run this cell on" } else { "Run notebook on" },
            sessions,
            current: request.current,
            inherit: request.cell.as_ref().map(|_| (request.notebook, request.follows_notebook)),
        };
        let (file, cell) = (request.file, request.cell);
        TargetPicker::open(window, cx, spec, move |picked, window, cx| {
            sidebar.update(cx, |s, cx| {
                s.set_target(&file, cell.as_deref(), picked, cx);
                window.focus(&s.focus, cx);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use nexus_core::agents::{AgentInfo, AgentKind, AgentState};

    use crate::shell::root::test_support::root_window;

    #[gpui::test]
    fn a_runbook_target_is_still_found_by_the_session_name(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        let (ws, view) = root.read_with(cx, |r, _| (r.workspace().clone(), r.nexus().clone()));
        let id = view.update(cx, |v, cx| v.open_profile("sess_local_default", cx)).unwrap();
        for _ in 0..400 {
            cx.run_until_parked();
            if view.read_with(cx, |v, _| v.connected(id)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let title = Some("Release build".to_string());
        ws.pin_agent(id, Some(AgentInfo { kind: AgentKind::Claude, state: AgentState::Working, title }));
        cx.run_until_parked();
        let found = |target: &str, cx: &mut gpui::VisualTestContext| {
            view.read_with(cx, |v, _| v.resolve_sessions(target).into_iter().map(|s| (s.id, s.label)).collect::<Vec<_>>())
        };
        assert_eq!(found("LOCAL", cx), [(id, "LOCAL".to_string())]);
        assert!(found("Release build", cx).is_empty());
        view.update(cx, |v, cx| v.close_all(cx));
        cx.run_until_parked();
    }
}
