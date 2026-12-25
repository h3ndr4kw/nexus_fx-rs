//! The strip at the bottom of the window that shows the copy and move jobs
//! (`transfer_status_bar.dart`, commit eec7d17). It never blocks a page:
//! collapsed it is one line with a bar; with more than one job it opens
//! into a list with a button for each.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    ClickEvent, Context, ElementId, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Task, Window, div, prelude::FluentBuilder, px, relative, svg,
};
use nexus_core::files::transfer::{ConflictChoice, TransferSnapshot, TransferStatus};
use nexus_core::workspace::Workspace;

use crate::assets::IconName;
use crate::explorer::view::MONO;
use crate::shell::resize_handle::PANEL_GAP;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};

/// `_pct`.
pub fn pct(progress: f64) -> String {
    format!("{}%", (progress * 100.0).clamp(0.0, 100.0) as i64)
}

/// `_fmtDuration`.
pub fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}h {}m", s / 3600, (s / 60) % 60)
    } else if s >= 60 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

/// `_activeDetail`: what a job under way is doing.
pub fn active_detail(job: &TransferSnapshot) -> String {
    if job.cancel_requested {
        return "Cancelling…".to_string();
    }
    if job.is_paused() {
        // A copy the node makes and a file in flight cannot stop half-way.
        return if job.halted {
            format!("Paused · {}", pct(job.progress))
        } else {
            format!("Pausing after the current file ({})…", job.current_file)
        };
    }
    if let Some(conflict) = job.conflict.as_ref().filter(|_| job.needs_attention()) {
        return format!("Waiting for your decision: '{}' already exists", conflict.item_name);
    }
    if job.status == TransferStatus::Queued {
        return "Queued (waiting for a free slot or same host)".to_string();
    }
    let mut parts = Vec::new();
    if job.total_items() > 1 {
        parts.push(format!("{}/{}", (job.completed_items + 1).clamp(1, job.total_items()), job.total_items()));
    }
    parts.push(job.current_file.clone());
    parts.push(pct(job.progress));
    if let Some(eta) = job.eta {
        parts.push(format!("~{} left", fmt_duration(eta)));
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

/// `_activeLine`.
pub fn active_line(job: &TransferSnapshot) -> String {
    if job.status == TransferStatus::Queued {
        return format!("Queued: {} → {}", job.title(), job.dest_label());
    }
    format!("{} → {} · {}", job.title(), job.dest_label(), active_detail(job))
}

/// The one line of the collapsed bar, for jobs of which more than one is
/// under way.
pub fn many_line(active: &[&TransferSnapshot], aggregate: f64) -> String {
    let paused = active.iter().filter(|j| j.is_paused()).count();
    let queued = active.iter().filter(|j| j.status == TransferStatus::Queued).count();
    let mut text = format!("{} transfers", active.len());
    if paused > 0 {
        text.push_str(&format!(" · {paused} paused"));
    }
    if queued > 0 {
        text.push_str(&format!(" · {queued} queued"));
    }
    text.push_str(&format!(" · {}", pct(aggregate)));
    text
}

pub struct TransferBar {
    workspace: Workspace,
    jobs: Vec<TransferSnapshot>,
    expanded: bool,
    /// "Apply to all" ticked, by job.
    apply_all: HashSet<u64>,
    /// The percent last put on the taskbar button.
    on_taskbar: Option<u32>,
    _events: Task<()>,
}

impl TransferBar {
    pub fn new(workspace: Workspace, cx: &mut Context<Self>) -> Self {
        let mut events = workspace.subscribe_transfers();
        let task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                // The page tells of what ended; the strip only draws the list.
                drop(event);
                if this.update(cx, |bar, cx| bar.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        TransferBar { jobs: workspace.transfers(), workspace, expanded: false, apply_all: HashSet::new(), on_taskbar: None, _events: task }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.jobs = self.workspace.transfers();
        let ids: HashSet<u64> = self.jobs.iter().map(|job| job.id).collect();
        self.apply_all.retain(|id| ids.contains(id));
        if self.jobs.is_empty() {
            self.expanded = false;
        }
        cx.notify();
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        cx.notify();
    }

    fn resolve(&mut self, id: u64, dest_path: &str, choice: ConflictChoice, cx: &mut Context<Self>) {
        let all = self.apply_all.contains(&id);
        self.workspace.resolve_transfer_conflict(id, choice, all, dest_path);
        cx.notify();
    }
}

fn mono(size: f32) -> gpui::Div {
    div().font_family(MONO).text_size(px(size))
}

fn glyph(name: IconName, size: f32, color: Rgba8) -> gpui::Svg {
    svg().path(name.path()).size(px(size)).flex_shrink_0().text_color(color.hsla())
}

/// `_colorFor`.
fn color_for(job: &TransferSnapshot, p: &AppPalette) -> Rgba8 {
    match job.status {
        TransferStatus::Completed => p.success,
        TransferStatus::Failed => p.error,
        TransferStatus::Cancelled => p.muted(),
        TransferStatus::Queued | TransferStatus::Running => p.text,
    }
}

/// `_statusIcon`. A job under way has a fixed mark: nothing in the app
/// turns.
fn status_icon(job: &TransferSnapshot, p: &AppPalette) -> gpui::Svg {
    if job.needs_attention() {
        return glyph(IconName::WarningAmberRounded, 13.0, p.warning);
    }
    if job.is_paused() {
        return glyph(IconName::PauseCircle, 13.0, p.muted());
    }
    match job.status {
        TransferStatus::Running => glyph(IconName::Sync, 12.0, p.primary),
        TransferStatus::Queued => glyph(IconName::Schedule, 13.0, p.muted()),
        TransferStatus::Completed => glyph(IconName::CheckCircle, 13.0, p.success),
        TransferStatus::Cancelled => glyph(IconName::Block, 13.0, p.muted()),
        TransferStatus::Failed => glyph(IconName::ErrorFilled, 13.0, p.error),
    }
}

/// `_progressBar`: 4 px high, 2 px corners; empty while it waits.
fn progress_bar(value: Option<f64>, paused: bool, width: f32, p: &AppPalette) -> gpui::Div {
    let fill = if paused { p.muted() } else { p.primary };
    div()
        .w(px(width))
        .h(px(4.0))
        .flex_shrink_0()
        .rounded(px(2.0))
        .overflow_hidden()
        .bg(p.border_subtle().hsla())
        .child(div().h_full().w(relative(value.unwrap_or(0.0).clamp(0.0, 1.0) as f32)).bg(fill.hsla()))
}

impl TransferBar {
    fn icon_button(
        &self,
        id: impl Into<ElementId>,
        icon: IconName,
        tip: impl Into<SharedString>,
        color: Option<Rgba8>,
        on: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        // No colour: the button is off.
        let p = cx.global::<Theme>().palette();
        let enabled = color.is_some();
        let shown = color.unwrap_or_else(|| p.muted());
        div()
            .id(id)
            .w(px(26.0))
            .h(px(22.0))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded(px(4.0))
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(p.border_subtle().hsla())))
            .tooltip(dart_tooltip(tip))
            .child(glyph(icon, 14.0, shown))
            .when(enabled, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on(this, cx))))
    }

    fn text_button(
        &self,
        id: impl Into<ElementId>,
        label: &'static str,
        color: Rgba8,
        p: &AppPalette,
        on: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .h(px(22.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .flex_shrink_0()
            .rounded(px(4.0))
            .cursor_pointer()
            .hover(|s| s.bg(p.border_subtle().hsla()))
            .child(mono(10.0).font_weight(gpui::FontWeight::BOLD).text_color(color.hsla()).child(label))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on(this, cx)))
    }

    /// `_jobAction`: cancel (and pause) for a job under way; retry and
    /// dismiss for one that ended.
    fn job_action(&self, job: &TransferSnapshot, p: &AppPalette, cx: &mut Context<Self>) -> gpui::Div {
        let (id, key) = (job.id, job.id as usize);
        let row = div().flex().flex_row().items_center().flex_shrink_0();
        if job.is_active() {
            let cancel_tip = if job.cancel_requested { "Cancelling…" } else { "Cancel transfer" };
            let cancel = self.icon_button(("transfer-cancel", key), IconName::Close, cancel_tip, (!job.cancel_requested).then_some(p.error), move |this, cx| {
                this.workspace.cancel_transfer(id);
                cx.notify();
            }, cx);
            let toggle = if job.is_paused() {
                Some(self.icon_button(("transfer-resume", key), IconName::PlayArrow, "Resume", Some(p.primary), move |this, _| this.workspace.resume_transfer(id), cx))
            } else if job.can_pause() {
                Some(self.icon_button(("transfer-pause", key), IconName::Pause, "Pause", Some(p.text), move |this, _| this.workspace.pause_transfer(id), cx))
            } else {
                None
            };
            return row.children(toggle).child(cancel);
        }
        let retry = job.retryable().len();
        let tip = if retry == job.total_items() { "Retry".to_string() } else { format!("Retry the {retry} unfinished item(s)") };
        let dismiss = self.icon_button(("transfer-dismiss", key), IconName::Close, "Dismiss", Some(p.text), move |this, _| this.workspace.dismiss_transfer(id), cx);
        let retry_button = (retry > 0).then(|| {
            self.icon_button(("transfer-retry", key), IconName::Refresh, tip, Some(p.primary), move |this, _| {
                this.workspace.retry_transfer(id);
            }, cx)
        });
        row.children(retry_button).child(dismiss)
    }

    fn summary_row(&self, p: &AppPalette, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let jobs = &self.jobs;
        let active: Vec<&TransferSnapshot> = jobs.iter().filter(|j| j.is_active()).collect();
        let aggregate = self.workspace.transfer_progress().unwrap_or(0.0);
        let (leading, text, color, progress, paused) = match active.as_slice() {
            [] => {
                let last = jobs.last().expect("the strip is drawn with jobs");
                let text = if jobs.len() == 1 {
                    last.result_summary()
                } else {
                    format!("{}  (+{} more)", last.result_summary(), jobs.len() - 1)
                };
                (status_icon(last, p), text, color_for(last, p), None, false)
            }
            [one] => {
                let progress = (one.status != TransferStatus::Queued).then_some(one.progress);
                (status_icon(one, p), active_line(one), p.text, progress, one.is_paused())
            }
            many => {
                let all_paused = many.iter().all(|j| j.is_paused());
                let lead = if all_paused { glyph(IconName::PauseCircle, 13.0, p.muted()) } else { glyph(IconName::Sync, 12.0, p.primary) };
                (lead, many_line(many, aggregate), p.text, Some(aggregate), all_paused)
            }
        };
        let can_toggle = jobs.len() > 1;
        let single = (jobs.len() == 1).then(|| self.job_action(&jobs[0], p, cx));
        div()
            .id("transfer-summary")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(5.0))
            .when(can_toggle, |d| d.cursor_pointer().on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle(cx))))
            .child(leading)
            .child(mono(11.0).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(color.hsla()).child(text))
            .when(!active.is_empty(), |d| d.child(div().ml(px(2.0)).child(progress_bar(progress, paused, 140.0, p))))
            .when(can_toggle, |d| {
                let (icon, tip) = if self.expanded { (IconName::ExpandMore, "Hide transfers") } else { (IconName::ExpandLess, "Show all transfers") };
                d.child(self.icon_button("transfer-toggle", icon, tip, Some(p.text), |this, cx| this.toggle(cx), cx))
            })
            .children(single)
    }

    /// `_buildConflictRow`: a name is taken; the job waits for the word.
    fn conflict_row(&self, job: &TransferSnapshot, p: &AppPalette, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let conflict = job.conflict.as_ref()?;
        let (id, key) = (job.id, job.id as usize);
        let what = if conflict.existing_is_dir { "Folder" } else { "File" };
        let mut message = format!("{what} '{}' already exists in {}", conflict.item_name, job.dest_label());
        if conflict.existing_is_dir {
            message.push_str(" (Replace deletes the existing folder first)");
        }
        let ticked = self.apply_all.contains(&id);
        let (for_replace, for_keep, for_skip) = (conflict.dest_path.clone(), conflict.dest_path.clone(), conflict.dest_path.clone());
        let apply = (conflict.remaining_items > 0).then(|| {
            div()
                .id(("transfer-apply-all", key))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .ml(px(8.0))
                .cursor_pointer()
                .child(glyph(if ticked { IconName::CheckBox } else { IconName::CheckBoxOutlineBlank }, 14.0, p.text))
                .child(mono(10.0).text_color(p.text.hsla()).child(format!("Apply to all ({} more)", conflict.remaining_items)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if !this.apply_all.remove(&id) {
                        this.apply_all.insert(id);
                    }
                    cx.notify();
                }))
        });
        Some(
            div()
                .id(("transfer-conflict", key))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .pl(px(10.0))
                .pr(px(4.0))
                .py(px(4.0))
                .bg(p.warning.with_alpha(0.08).hsla())
                .child(glyph(IconName::WarningAmberRounded, 14.0, p.warning))
                .child(mono(11.0).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(p.warning.hsla()).child(message))
                .children(apply)
                .child(self.text_button(("transfer-replace", key), "Replace", p.error, p, move |this, cx| this.resolve(id, &for_replace, ConflictChoice::Replace, cx), cx))
                .child(self.text_button(("transfer-keep-both", key), "Keep both", p.primary, p, move |this, cx| this.resolve(id, &for_keep, ConflictChoice::KeepBoth, cx), cx))
                .child(self.text_button(("transfer-skip", key), "Skip", p.success, p, move |this, cx| this.resolve(id, &for_skip, ConflictChoice::Skip, cx), cx))
                .child(self.icon_button(("transfer-conflict-cancel", key), IconName::Close, "Cancel transfer", Some(p.error), move |this, cx| {
                    this.workspace.cancel_transfer(id);
                    cx.notify();
                }, cx)),
        )
    }

    /// `_buildExpanded`: the list, with what applies to all of it.
    fn expanded_list(&self, p: &AppPalette, cx: &mut Context<Self>) -> gpui::Div {
        let jobs = &self.jobs;
        let has_active = jobs.iter().any(|j| j.is_active());
        let has_finished = jobs.iter().any(|j| !j.is_active());
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .pl(px(10.0))
            .pr(px(4.0))
            .pt(px(6.0))
            .pb(px(2.0))
            .child(mono(10.0).font_weight(gpui::FontWeight::BOLD).text_color(p.muted().hsla()).child(format!("TRANSFERS ({})", jobs.len())))
            .child(div().flex_1())
            .when(has_finished, |d| d.child(self.text_button("transfer-clear", "Clear finished", p.text, p, |this, _| this.workspace.clear_finished_transfers(), cx)))
            .when(jobs.iter().any(|j| j.can_pause()), |d| d.child(self.text_button("transfer-pause-all", "Pause all", p.text, p, |this, _| this.workspace.pause_all_transfers(), cx)))
            .when(jobs.iter().any(|j| j.is_paused()), |d| d.child(self.text_button("transfer-resume-all", "Resume all", p.primary, p, |this, _| this.workspace.resume_all_transfers(), cx)))
            .when(has_active, |d| d.child(self.text_button("transfer-cancel-all", "Cancel all", p.error, p, |this, _| this.workspace.cancel_all_transfers(), cx)));
        let rows: Vec<gpui::Div> = jobs.iter().map(|job| self.job_row(job, p, cx)).collect();
        div()
            .flex()
            .flex_col()
            .child(header)
            .child(div().id("transfer-rows").max_h(px(180.0)).overflow_y_scroll().flex().flex_col().children(rows))
            .child(div().h(px(1.0)).bg(p.border_subtle().hsla()))
    }

    fn job_row(&self, job: &TransferSnapshot, p: &AppPalette, cx: &mut Context<Self>) -> gpui::Div {
        let detail = if job.is_active() { active_detail(job) } else { job.result_summary() };
        let detail_color = if job.is_active() { p.muted() } else { color_for(job, p) };
        let progress = (job.status != TransferStatus::Queued).then_some(job.progress);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(3.0))
            .child(status_icon(job, p))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        mono(11.0)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(p.primary_text().hsla())
                            .child(format!("{} → {}", job.title(), job.dest_label())),
                    )
                    .child(mono(10.0).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(detail_color.hsla()).child(detail)),
            )
            .when(job.is_active(), |d| d.child(div().ml(px(2.0)).child(progress_bar(progress, job.is_paused(), 120.0, p))))
            .child(self.job_action(job, p, cx))
    }
}

impl Render for TransferBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The taskbar button shows the mean progress, in steps of one percent.
        let percent = crate::shell::taskbar::step(self.workspace.transfer_progress());
        if percent != self.on_taskbar {
            self.on_taskbar = percent;
            crate::shell::taskbar::show(window, percent);
        }
        if self.jobs.is_empty() {
            return div().into_any_element();
        }
        let p = cx.global::<Theme>().palette();
        let attention = self.jobs.iter().find(|job| job.needs_attention()).cloned();
        let border = if attention.is_some() { p.warning } else { p.border_subtle() };
        div()
            .id("transfer-bar")
            .mx(px(PANEL_GAP))
            .mb(px(PANEL_GAP))
            .flex()
            .flex_col()
            .rounded(px(6.0))
            .border_1()
            .border_color(border.hsla())
            .bg(p.surface_secondary().hsla())
            .when(self.expanded, |d| d.child(self.expanded_list(p, cx)))
            .children(attention.and_then(|job| self.conflict_row(&job, p, cx)))
            .child(self.summary_row(p, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::files::FileEntry;
    use nexus_core::files::NodeTarget;
    use nexus_core::files::transfer::TransferRequest;

    fn job(items: usize, status: TransferStatus) -> TransferSnapshot {
        let entry = |n: usize| FileEntry {
            name: format!("f{n}"),
            path: format!("C:\\src\\f{n}"),
            is_dir: false,
            size: 1,
            modified: None,
            modified_text: None,
        };
        TransferSnapshot {
            id: 1,
            request: TransferRequest {
                items: (0..items).map(entry).collect(),
                src: NodeTarget::Local,
                src_dir: "C:\\src".into(),
                dst: NodeTarget::Local,
                dst_dir: "C:\\dst".into(),
                is_move: false,
                owner: None,
            },
            status,
            progress: 0.4,
            completed_items: 0,
            current_file: "f0".into(),
            current_bytes: None,
            total_bytes: None,
            conflict: None,
            transferred: Vec::new(),
            skipped: Vec::new(),
            error: None,
            cancel_requested: false,
            paused: false,
            halted: false,
            eta: None,
            links: 0,
            unnamed: 0,
            kept: 0,
            active_elapsed: Duration::ZERO,
        }
    }

    #[test]
    fn a_percent_and_a_duration_read_as_darts() {
        assert_eq!(pct(0.376), "37%");
        assert_eq!(pct(1.4), "100%");
        assert_eq!(pct(-1.0), "0%");
        assert_eq!(fmt_duration(Duration::from_secs(59)), "59s");
        assert_eq!(fmt_duration(Duration::from_secs(61)), "1m 1s");
        assert_eq!(fmt_duration(Duration::from_secs(3720)), "1h 2m");
    }

    #[test]
    fn a_job_under_way_says_what_it_does() {
        let mut one = job(1, TransferStatus::Running);
        assert_eq!(active_detail(&one), "f0 · 40%");
        assert_eq!(active_line(&one), "Copying f0 → C:\\dst · f0 · 40%");
        one.eta = Some(Duration::from_secs(90));
        assert_eq!(active_detail(&one), "f0 · 40% · ~1m 30s left");
        let mut many = job(3, TransferStatus::Running);
        many.completed_items = 1;
        assert_eq!(active_detail(&many), "2/3 · f0 · 40%");
        assert_eq!(active_line(&job(1, TransferStatus::Queued)), "Queued: Copying f0 → C:\\dst");
        assert_eq!(active_detail(&job(1, TransferStatus::Queued)), "Queued (waiting for a free slot or same host)");
        many.cancel_requested = true;
        assert_eq!(active_detail(&many), "Cancelling…");
    }

    #[test]
    fn a_pause_says_when_it_has_taken_hold() {
        let mut one = job(2, TransferStatus::Running);
        one.paused = true;
        assert_eq!(active_detail(&one), "Pausing after the current file (f0)…");
        one.halted = true;
        assert_eq!(active_detail(&one), "Paused · 40%");
    }

    #[test]
    fn several_jobs_are_counted_in_one_line() {
        let (a, mut b, c) = (job(1, TransferStatus::Running), job(1, TransferStatus::Running), job(1, TransferStatus::Queued));
        b.paused = true;
        assert_eq!(many_line(&[&a, &b, &c], 0.37), "3 transfers · 1 paused · 1 queued · 37%");
        assert_eq!(many_line(&[&a, &c], 0.0), "2 transfers · 1 queued · 0%");
    }
}
