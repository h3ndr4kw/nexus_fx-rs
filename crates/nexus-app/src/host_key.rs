//! The host-key dialog (`host_key_dialog.dart`) and the UI prompter.
//!
//! `UiPrompter` is made before the window: the core calls it while holding
//! its in-flight lock, so it only sends the prompt down a channel and returns
//! the reply receiver. `Root` drains the channel once it exists (prompts
//! sent earlier wait there) and shows one dialog at a time. Dialogs are
//! keyed by `request`: a prompt joined by a second tab keeps the first tab's
//! session, so the session never identifies the dialog.

use std::collections::VecDeque;

use gpui::{
    AnyView, App, AppContext, ClipboardItem, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledText, Window, div, prelude::FluentBuilder, px,
    relative, svg,
};
use nexus_core::known_hosts::{HostKeyDecision, HostKeyPrompt, HostKeyStatus, Prompter};
use tokio::sync::{mpsc, oneshot};

use crate::assets::IconName;
use crate::shell::root::Root;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppButtonKind, AppDialogSpec, app_button, app_dialog, dialog_layer};

/// What `UiPrompter` sends to the UI thread.
pub enum PromptEvent {
    Ask(HostKeyPrompt, oneshot::Sender<HostKeyDecision>),
    Cancel(u64),
}

pub type PromptReceiver = mpsc::UnboundedReceiver<PromptEvent>;

/// The app's `Prompter`: never blocks, never answers by itself.
pub struct UiPrompter {
    tx: mpsc::UnboundedSender<PromptEvent>,
}

impl UiPrompter {
    /// The prompter for the core and the receiver for `Root`.
    pub fn new() -> (UiPrompter, PromptReceiver) {
        let (tx, rx) = mpsc::unbounded_channel();
        (UiPrompter { tx }, rx)
    }
}

impl Prompter for UiPrompter {
    fn host_key(&self, prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        let (reply, rx) = oneshot::channel();
        // With the UI gone the reply sender drops here: the core reads Reject.
        let _ = self.tx.send(PromptEvent::Ask(prompt, reply));
        rx
    }

    fn cancel(&self, request: u64) {
        // The core prints the rejection line itself.
        let _ = self.tx.send(PromptEvent::Cancel(request));
    }
}

/// The buttons of each variant, left to right (`_unknownActions`,
/// `_changedActions`).
pub fn buttons(status: HostKeyStatus) -> &'static [(&'static str, HostKeyDecision)] {
    match status {
        HostKeyStatus::Changed => {
            &[("Replace key & connect", HostKeyDecision::TrustAlways), ("Cancel connection", HostKeyDecision::Reject)]
        }
        _ => &[
            ("Cancel", HostKeyDecision::Reject),
            ("Connect once", HostKeyDecision::TrustOnce),
            ("Trust & connect", HostKeyDecision::TrustAlways),
        ],
    }
}

/// The `autofocus` button, which Enter takes.
pub fn default_decision(status: HostKeyStatus) -> HostKeyDecision {
    match status {
        HostKeyStatus::Changed => HostKeyDecision::Reject,
        _ => HostKeyDecision::TrustAlways,
    }
}

/// One `_FingerprintBox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FingerprintBox {
    /// `'$label · $keyType'`.
    pub label: String,
    pub fingerprint: String,
    /// Struck through in the plain text colour (the old key).
    pub muted: bool,
    /// Border in the error colour (the new key).
    pub accent: bool,
}

/// Every string the dialog shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogText {
    pub title: &'static str,
    pub lead: &'static str,
    /// `host`, or `host:port` off port 22; drawn bold in the title colour.
    pub target: String,
    /// `' (via …)'` when reached through a jump host.
    pub via: Option<String>,
    pub tail: &'static str,
    pub boxes: Vec<FingerprintBox>,
}

impl DialogText {
    pub fn sentence(&self) -> String {
        format!("{}{}{}{}", self.lead, self.target, self.via.as_deref().unwrap_or(""), self.tail)
    }
}

pub fn dialog_text(p: &HostKeyPrompt) -> DialogText {
    let changed = p.status == HostKeyStatus::Changed;
    let target = if p.port == 22 { p.host.clone() } else { format!("{}:{}", p.host, p.port) };
    let mut boxes = Vec::new();
    if changed && let Some(old) = &p.previous_fingerprint {
        boxes.push(FingerprintBox {
            label: format!("Previously trusted · {}", p.key_type),
            fingerprint: old.clone(),
            muted: true,
            accent: false,
        });
    }
    boxes.push(FingerprintBox {
        label: format!("{} · {}", if changed { "Presented now" } else { "Fingerprint" }, p.key_type),
        fingerprint: p.fingerprint.clone(),
        muted: false,
        accent: changed,
    });
    DialogText {
        title: if changed { "Host key has changed" } else { "Verify host identity" },
        lead: if changed { "The key presented by " } else { "This is the first connection to " },
        target,
        via: p.via.as_ref().map(|v| format!(" (via {v})")),
        tail: if changed {
            " does not match the one you trusted. The server may have been reinstalled, or someone may be \
             intercepting the connection. Do not continue unless you know why it changed."
        } else {
            ". Before your password is sent, confirm this fingerprint matches the server (ask its admin, or run \
             ssh-keygen -lf on its host key)."
        },
        boxes,
    }
}

struct Pending {
    prompt: HostKeyPrompt,
    reply: oneshot::Sender<HostKeyDecision>,
}

/// What the UI must do after a queue change.
#[derive(Default)]
pub struct QueueStep {
    /// Close the open dialog.
    pub close: bool,
    /// Open a dialog for this prompt (after closing, if both).
    pub show: Option<HostKeyPrompt>,
}

/// The open prompt and those waiting behind it, keyed by `request`.
#[derive(Default)]
pub struct HostKeyQueue {
    open: Option<Pending>,
    waiting: VecDeque<Pending>,
}

impl HostKeyQueue {
    pub fn ask(&mut self, prompt: HostKeyPrompt, reply: oneshot::Sender<HostKeyDecision>) -> QueueStep {
        let pending = Pending { prompt, reply };
        if self.open.is_some() {
            self.waiting.push_back(pending);
            return QueueStep::default();
        }
        let show = Some(pending.prompt.clone());
        self.open = Some(pending);
        QueueStep { close: false, show }
    }

    /// The prompt is withdrawn: drop it unanswered.
    pub fn cancel(&mut self, request: u64) -> QueueStep {
        if self.open_request() == Some(request) {
            self.open = None;
            return QueueStep { close: true, show: self.advance() };
        }
        self.waiting.retain(|p| p.prompt.request != request);
        QueueStep::default()
    }

    /// The user answered the open dialog; stale answers are ignored.
    pub fn answer(&mut self, request: u64, decision: HostKeyDecision) -> QueueStep {
        if self.open_request() != Some(request) {
            return QueueStep::default();
        }
        if let Some(open) = self.open.take() {
            let _ = open.reply.send(decision);
        }
        QueueStep { close: true, show: self.advance() }
    }

    pub fn open_request(&self) -> Option<u64> {
        self.open.as_ref().map(|p| p.prompt.request)
    }

    fn advance(&mut self) -> Option<HostKeyPrompt> {
        self.open = self.waiting.pop_front();
        self.open.as_ref().map(|p| p.prompt.clone())
    }
}

/// The dialog view for `prompt` and the handle to focus: the `autofocus`
/// button.
pub fn new_dialog(prompt: HostKeyPrompt, cx: &mut App) -> (AnyView, FocusHandle) {
    let status = prompt.status;
    let focuses: Vec<FocusHandle> = buttons(status).iter().map(|_| cx.focus_handle().tab_stop(true)).collect();
    let default = buttons(status).iter().position(|&(_, d)| d == default_decision(status)).unwrap_or(0);
    let focus = focuses[default].clone();
    let view = cx.new(|_| HostKeyDialog { prompt, focuses });
    (view.into(), focus)
}

fn answer(request: u64, decision: HostKeyDecision, window: &mut Window, cx: &mut App) {
    if let Some(Some(root)) = window.root::<Root>() {
        root.update(cx, |root, cx| root.answer_host_key(request, decision, cx));
    }
}

/// The dialog header: a changed key is presented as a possible attack.
pub fn header(status: HostKeyStatus) -> AppDialogSpec {
    let changed = status == HostKeyStatus::Changed;
    AppDialogSpec {
        title: if changed { "Host key has changed" } else { "Verify host identity" }.into(),
        icon: if changed { IconName::GppBadOutlined } else { IconName::VerifiedUserOutlined },
        danger: changed,
        width: 520.0,
    }
}

/// Dart's buttons: the autofocus button is primary, Replace is danger, the
/// rest are plain.
fn button_kind(status: HostKeyStatus, decision: HostKeyDecision) -> AppButtonKind {
    match (status == HostKeyStatus::Changed, decision) {
        (_, d) if d == default_decision(status) => AppButtonKind::Primary,
        (true, _) => AppButtonKind::Danger,
        (false, _) => AppButtonKind::Plain,
    }
}

/// The button the focus moves to from `from` for `key` (`shift` with Tab
/// goes back). The arrows stop at the ends, Tab goes round.
fn focus_step(from: usize, count: usize, key: &str, shift: bool) -> Option<usize> {
    match (key, shift) {
        ("left", _) => Some(from.saturating_sub(1)),
        ("right", _) => Some((from + 1).min(count - 1)),
        ("tab", false) => Some((from + 1) % count),
        ("tab", true) => Some((from + count - 1) % count),
        _ => None,
    }
}

struct HostKeyDialog {
    prompt: HostKeyPrompt,
    /// One per button, in the order of [`buttons`].
    focuses: Vec<FocusHandle>,
}

impl Render for HostKeyDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let status = self.prompt.status;
        let request = self.prompt.request;
        let text = dialog_text(&self.prompt);

        // The sentence with the target bold in the title colour.
        let sentence = text.sentence();
        let start = text.lead.len();
        let target_style =
            gpui::HighlightStyle { color: Some(p.title.hsla()), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let rich = StyledText::new(sentence).with_highlights([(start..start + text.target.len(), target_style)]);

        let actions = buttons(status)
            .iter()
            .enumerate()
            .map(|(i, &(label, decision))| {
                app_button(("host-key-button", i), label, move |window, cx| answer(request, decision, window, cx))
                    .kind(button_kind(status, decision))
                    .focus(&self.focuses[i])
                    .into_any_element()
            })
            .collect();

        let content = div()
            .flex()
            .flex_col()
            .child(div().text_size(px(13.0)).line_height(relative(1.45)).text_color(p.text.hsla()).child(rich))
            .child(div().h(px(14.0)))
            .children(text.boxes.into_iter().enumerate().map(|(i, b)| {
                let border = if b.accent { p.error.with_alpha(0.5) } else { p.input_border };
                let fingerprint: SharedString = b.fingerprint.into();
                let copy = fingerprint.clone();
                div()
                    .when(i > 0, |d| d.mt(px(8.0)))
                    .pl(px(12.0))
                    .pr(px(4.0))
                    .py(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(border.hsla())
                    .bg(p.background.hsla())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(div().text_size(px(11.0)).text_color(p.text.hsla()).child(b.label))
                            .child(
                                div()
                                    .font_family(crate::theme::MESSAGE_MONO)
                                    .text_size(px(12.5))
                                    .text_color(if b.muted { p.text } else { p.title }.hsla())
                                    .when(b.muted, |d| d.line_through())
                                    .child(fingerprint),
                            ),
                    )
                    .child(
                        div()
                            .id(("host-key-copy", i))
                            .size(px(32.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.bg(p.text.with_alpha(0.08).hsla()))
                            .tooltip(dart_tooltip("Copy fingerprint"))
                            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.to_string())))
                            .child(svg().path(IconName::CopyRounded.path()).size(px(16.0)).text_color(p.text.hsla())),
                    )
            }));

        let focuses = self.focuses.clone();
        dialog_layer(app_dialog(header(status), content, actions, None, cx).on_key_down(
            move |e: &KeyDownEvent, window, cx| {
                // Enter is the focused button's alone: nothing here trusts a
                // key the user did not choose.
                let key = e.keystroke.key.as_str();
                let mods = e.keystroke.modifiers;
                if key == "escape" {
                    cx.stop_propagation();
                    answer(request, HostKeyDecision::Reject, window, cx);
                } else if !(mods.control || mods.alt || mods.platform) {
                    let focused = focuses.iter().position(|f| f.is_focused(window)).unwrap_or(0);
                    if let Some(next) = focus_step(focused, focuses.len(), key, mods.shift) {
                        window.focus(&focuses[next], cx);
                        cx.stop_propagation();
                    }
                }
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use nexus_core::known_hosts::{HostKeyDecision, HostKeyPrompt, HostKeyStatus, Prompter};
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::{AppTheme, TerminalThemeMode};
    use nexus_core::workspace::{Workspace, WorkspaceConfig};
    use tokio::sync::oneshot::error::TryRecvError;

    use super::*;
    use crate::shell::root::Root;
    use crate::theme::Theme;

    const FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const OLD: &str = "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

    fn unknown(request: u64) -> HostKeyPrompt {
        HostKeyPrompt {
            host: "10.0.0.5".into(),
            port: 22,
            key_type: "ssh-ed25519".into(),
            fingerprint: FP.into(),
            status: HostKeyStatus::Unknown,
            previous_fingerprint: None,
            via: None,
            request,
            session: Some(7),
        }
    }

    fn changed(request: u64) -> HostKeyPrompt {
        HostKeyPrompt { port: 2222, status: HostKeyStatus::Changed, previous_fingerprint: Some(OLD.into()), ..unknown(request) }
    }

    #[test]
    fn first_contact_offers_cancel_connect_once_and_trust() {
        assert_eq!(
            buttons(HostKeyStatus::Unknown),
            &[
                ("Cancel", HostKeyDecision::Reject),
                ("Connect once", HostKeyDecision::TrustOnce),
                ("Trust & connect", HostKeyDecision::TrustAlways),
            ]
        );
        assert_eq!(default_decision(HostKeyStatus::Unknown), HostKeyDecision::TrustAlways);
    }

    #[test]
    fn a_changed_key_offers_replace_or_cancel_and_defaults_to_cancel() {
        assert_eq!(
            buttons(HostKeyStatus::Changed),
            &[("Replace key & connect", HostKeyDecision::TrustAlways), ("Cancel connection", HostKeyDecision::Reject)]
        );
        assert_eq!(default_decision(HostKeyStatus::Changed), HostKeyDecision::Reject);
    }

    #[test]
    fn button_kinds_follow_the_dart_styles() {
        let kinds = |s| buttons(s).iter().map(|&(_, d)| button_kind(s, d)).collect::<Vec<_>>();
        assert_eq!(kinds(HostKeyStatus::Unknown), [AppButtonKind::Plain, AppButtonKind::Plain, AppButtonKind::Primary]);
        assert_eq!(kinds(HostKeyStatus::Changed), [AppButtonKind::Danger, AppButtonKind::Primary]);
    }

    #[test]
    fn titles_and_icons_follow_the_key_status() {
        let first = header(HostKeyStatus::Unknown);
        assert_eq!((first.title.as_ref(), first.icon, first.danger, first.width), ("Verify host identity", IconName::VerifiedUserOutlined, false, 520.0));
        let changed = header(HostKeyStatus::Changed);
        assert_eq!((changed.title.as_ref(), changed.icon, changed.danger, changed.width), ("Host key has changed", IconName::GppBadOutlined, true, 520.0));
    }

    #[gpui::test]
    fn the_initial_focus_is_trust_for_a_new_key_and_cancel_for_a_changed_one(cx: &mut TestAppContext) {
        let (root, prompter, cx) = root_window(cx);
        // One step left of the focused button, then Enter: that tells where
        // the focus started.
        let mut rx = prompter.host_key(unknown(1));
        cx.run_until_parked();
        cx.simulate_keystrokes("left enter");
        cx.run_until_parked();
        assert_eq!(rx.try_recv(), Ok(HostKeyDecision::TrustOnce), "Trust & connect had the focus");
        let mut rx = prompter.host_key(changed(2));
        cx.run_until_parked();
        cx.simulate_keystrokes("space");
        cx.run_until_parked();
        assert_eq!(rx.try_recv(), Ok(HostKeyDecision::Reject), "Cancel connection had the focus");
        let mut rx = prompter.host_key(changed(4));
        cx.run_until_parked();
        cx.simulate_keystrokes("left space");
        cx.run_until_parked();
        assert_eq!(rx.try_recv(), Ok(HostKeyDecision::TrustAlways), "Left reaches Replace");
        // The ends do not wrap with the arrows; Tab goes round.
        let mut rx = prompter.host_key(unknown(3));
        cx.run_until_parked();
        cx.simulate_keystrokes("right right tab enter");
        cx.run_until_parked();
        assert_eq!(rx.try_recv(), Ok(HostKeyDecision::Reject), "Tab from the last button reaches Cancel");
        assert_eq!(modals(&root, cx), 0);
    }

    #[gpui::test]
    fn the_buttons_answer_when_clicked(cx: &mut TestAppContext) {
        let (root, prompter, cx) = root_window(cx);
        let mut rx = prompter.host_key(unknown(1));
        cx.run_until_parked();
        let once = cx.debug_bounds("host-key-button-1").expect("Connect once").center();
        cx.simulate_click(once, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(rx.try_recv(), Ok(HostKeyDecision::TrustOnce));
        assert_eq!(modals(&root, cx), 0);
    }

    #[test]
    fn first_contact_text() {
        let t = dialog_text(&unknown(1));
        assert_eq!(t.title, "Verify host identity");
        assert_eq!(t.target, "10.0.0.5");
        assert_eq!(
            t.sentence(),
            "This is the first connection to 10.0.0.5. Before your password is sent, confirm this fingerprint \
             matches the server (ask its admin, or run ssh-keygen -lf on its host key)."
        );
        assert_eq!(t.boxes.len(), 1);
        assert_eq!(t.boxes[0].label, "Fingerprint · ssh-ed25519");
        assert_eq!(t.boxes[0].fingerprint, FP);
        assert!(!t.boxes[0].muted && !t.boxes[0].accent);
    }

    #[test]
    fn a_changed_key_lists_the_previously_trusted_fingerprint() {
        let t = dialog_text(&HostKeyPrompt { via: Some("jump".into()), ..changed(1) });
        assert_eq!(t.title, "Host key has changed");
        assert_eq!(t.target, "10.0.0.5:2222");
        assert!(t.sentence().starts_with("The key presented by 10.0.0.5:2222 (via jump) does not match"));
        assert_eq!(t.boxes.len(), 2);
        assert_eq!(
            (t.boxes[0].label.as_str(), t.boxes[0].fingerprint.as_str(), t.boxes[0].muted),
            ("Previously trusted · ssh-ed25519", OLD, true)
        );
        assert_eq!(
            (t.boxes[1].label.as_str(), t.boxes[1].fingerprint.as_str(), t.boxes[1].accent),
            ("Presented now · ssh-ed25519", FP, true)
        );
    }

    #[test]
    fn prompts_queue_one_dialog_at_a_time() {
        let mut q = HostKeyQueue::default();
        let (tx1, mut rx1) = tokio::sync::oneshot::channel();
        let (tx2, mut rx2) = tokio::sync::oneshot::channel();
        assert_eq!(q.ask(unknown(1), tx1).show.map(|p| p.request), Some(1));
        assert!(q.ask(unknown(2), tx2).show.is_none(), "the second waits");
        // An answer for a prompt that is not open is ignored.
        let step = q.answer(2, HostKeyDecision::TrustOnce);
        assert!(!step.close && step.show.is_none());
        let step = q.answer(1, HostKeyDecision::TrustOnce);
        assert!(step.close);
        assert_eq!(step.show.map(|p| p.request), Some(2));
        assert_eq!(rx1.try_recv(), Ok(HostKeyDecision::TrustOnce));
        assert_eq!(rx2.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn cancel_removes_a_queued_prompt() {
        let mut q = HostKeyQueue::default();
        let (tx1, _rx1) = tokio::sync::oneshot::channel();
        let (tx2, mut rx2) = tokio::sync::oneshot::channel();
        q.ask(unknown(1), tx1);
        q.ask(unknown(2), tx2);
        let step = q.cancel(2);
        assert!(!step.close && step.show.is_none(), "the open dialog stays");
        assert_eq!(q.open_request(), Some(1));
        assert_eq!(rx2.try_recv(), Err(TryRecvError::Closed));
        let step = q.answer(1, HostKeyDecision::Reject);
        assert!(step.close && step.show.is_none(), "nothing left to show");
    }

    #[test]
    fn cancel_closes_the_open_dialog_and_answers_nothing() {
        let mut q = HostKeyQueue::default();
        let (tx1, mut rx1) = tokio::sync::oneshot::channel();
        let (tx2, _rx2) = tokio::sync::oneshot::channel();
        q.ask(unknown(1), tx1);
        q.ask(changed(2), tx2);
        let step = q.cancel(1);
        assert!(step.close);
        assert_eq!(step.show.map(|p| p.request), Some(2));
        assert_eq!(rx1.try_recv(), Err(TryRecvError::Closed), "no decision is sent");
        // A late answer to the cancelled prompt does nothing.
        let step = q.answer(1, HostKeyDecision::TrustAlways);
        assert!(!step.close && step.show.is_none());
        assert_eq!(q.open_request(), Some(2));
    }

    fn root_window(cx: &mut TestAppContext) -> (Entity<Root>, UiPrompter, &mut VisualTestContext) {
        // One home per test: tests run in parallel.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("nexus-host-key-test-{}-{n}", std::process::id()));
        let (prompter, prompts) = UiPrompter::new();
        let workspace = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(&home, &home.join("Documents")),
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme });
        });
        let (root, cx) = cx.add_window_view(|window, cx| Root::new(workspace, "Test".into(), window, cx));
        root.update(cx, |r, cx| r.attach_host_key_prompts(prompts, cx));
        (root, prompter, cx)
    }

    fn modals(root: &Entity<Root>, cx: &mut VisualTestContext) -> usize {
        root.read_with(cx, |r, _| r.modal_count())
    }

    #[gpui::test]
    fn a_prompt_is_shown_and_escape_rejects(cx: &mut TestAppContext) {
        let (root, prompter, cx) = root_window(cx);
        let mut rx = prompter.host_key(unknown(1));
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(rx.try_recv(), Ok(HostKeyDecision::Reject));
        assert_eq!(modals(&root, cx), 0);
    }

    #[gpui::test]
    fn enter_takes_the_default_button(cx: &mut TestAppContext) {
        let (root, prompter, cx) = root_window(cx);
        let mut rx = prompter.host_key(unknown(1));
        let mut rx2 = prompter.host_key(changed(2));
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1, "one dialog at a time");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(rx.try_recv(), Ok(HostKeyDecision::TrustAlways));
        assert_eq!(modals(&root, cx), 1, "the queued prompt opens");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(rx2.try_recv(), Ok(HostKeyDecision::Reject));
        assert_eq!(modals(&root, cx), 0);
    }

    #[gpui::test]
    fn cancel_closes_the_open_dialog_by_request(cx: &mut TestAppContext) {
        let (root, prompter, cx) = root_window(cx);
        let mut rx = prompter.host_key(unknown(5));
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1);
        prompter.cancel(4);
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1, "another request's cancel leaves it open");
        prompter.cancel(5);
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 0);
        assert_eq!(rx.try_recv(), Err(TryRecvError::Closed));
    }
}
