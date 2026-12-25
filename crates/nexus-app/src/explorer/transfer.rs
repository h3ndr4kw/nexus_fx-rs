//! Copy and move to the other pane (`_initiateCopy`, `_initiateMove`,
//! `_executeTransfer` and `_onTransferFinished` of `file_explorer_view.dart`,
//! commit eec7d17). The work is the workspace's queue; the page puts jobs in
//! and, when one ends, lists again the folders it touched.

use gpui::{Context, Window};
use nexus_core::files::transfer::{TransferEvent, TransferRequest, TransferSnapshot, TransferStatus};

use crate::explorer::dialogs::display_title;
use crate::explorer::model::Side;
use crate::explorer::ops::same_dir;
use crate::explorer::page::{ExplorerPage, Tone};
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};

impl ExplorerPage {
    /// The name the menu gives the pane across: `Other Pane` while two are
    /// shown, else the node it points at.
    pub(super) fn other_pane_label(&self, side: Side) -> String {
        let tab = self.tab();
        if tab.dual { "Other Pane".to_string() } else { tab.pane(side.other()).target.label().to_string() }
    }

    /// The confirmation, and on yes the job. `side` is the pane the items
    /// are in; they go to the folder the other pane is at.
    pub(super) fn ask_transfer(&mut self, side: Side, is_move: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.refuse_while_cli(cx) {
            return;
        }
        let targets = self.targets(side);
        let verb = if is_move { "move" } else { "copy" };
        let question = match targets.as_slice() {
            [] => return self.set_status(format!("No item selected to {verb}."), Tone::Info, cx),
            [one] => format!("Are you sure you want to {verb} '{}'?", one.name),
            many => format!("Are you sure you want to {verb} {} items?", many.len()),
        };
        let tab = self.tab();
        let (from, to) = (tab.pane(side), tab.pane(side.other()));
        let title = if is_move { "MOVE CONFIRMATION" } else { "COPY CONFIRMATION" };
        let spec = ConfirmSpec::new(display_title(title), question)
            .detail(format!("To: {} ({})", to.path, to.target.label()))
            .confirm_label(if is_move { "Move" } else { "Copy" })
            .letters();
        let request = TransferRequest {
            items: targets,
            src: from.target.clone(),
            src_dir: from.path.clone(),
            dst: to.target.clone(),
            dst_dir: to.path.clone(),
            is_move,
            owner: Some(tab.id),
        };
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |ok, _, cx| {
                if ok {
                    let _ = this.update(cx, |this, cx| this.start_transfer(request.clone(), cx));
                }
            });
        });
    }

    /// Puts a job in the queue; it goes on in the background.
    pub(super) fn start_transfer(&mut self, request: TransferRequest, cx: &mut Context<Self>) {
        let (is_move, to) = (request.is_move, request.dst_dir.clone());
        let id = self.workspace.enqueue_transfer(request);
        let job = self.workspace.transfers().into_iter().find(|job| job.id == id);
        let title = job.map(|job| format!("{} → {}", job.title(), job.dest_label())).unwrap_or_else(|| {
            format!("{} → {to}", if is_move { "Moving" } else { "Copying" })
        });
        self.set_status(format!("{title} (in background, see transfer bar)"), Tone::Info, cx);
    }

    /// A job ended. The tab that started it says how; any pane, in any tab,
    /// that shows a folder the job touched is listed again.
    pub(super) fn transfer_finished(&mut self, job: &TransferSnapshot, cx: &mut Context<Self>) {
        // A download for the clipboard has nothing to show in the panes.
        if let Some(paths) = self.clipboard_jobs.remove(&job.id) {
            return self.finish_clipboard_download(job, paths, cx);
        }
        if let Some(owner) = job.request.owner
            && self.tabs.iter().any(|tab| tab.id == owner)
        {
            for tab in &mut self.tabs {
                for side in [Side::Left, Side::Right] {
                    for path in &job.transferred {
                        tab.pane_mut(side).state.unmark(path);
                    }
                }
            }
            let tone = match job.status {
                TransferStatus::Failed => Tone::Error,
                TransferStatus::Completed => Tone::Success,
                _ => Tone::Info,
            };
            self.set_status(job.result_summary(), tone, cx);
        }
        let request = &job.request;
        for (target, dir) in [(&request.src, &request.src_dir), (&request.dst, &request.dst_dir)] {
            if target.is_local() {
                self.sizes.touched(dir);
            }
        }
        let shows: Vec<(u64, Side)> = self
            .tabs
            .iter()
            .flat_map(|tab| [Side::Left, Side::Right].map(|side| (tab, side)))
            .filter(|(tab, side)| {
                let pane = tab.pane(*side);
                let at = |target: &nexus_core::files::NodeTarget, dir: &str| {
                    pane.target.same_target(target) && same_dir(&pane.path, dir, target.is_local())
                };
                at(&request.src, &request.src_dir) || at(&request.dst, &request.dst_dir)
            })
            .map(|(tab, side)| (tab.id, side))
            .collect();
        for (tab, side) in shows {
            self.load(tab, side, cx);
        }
        cx.notify();
    }

    /// What the page does with what the queue tells.
    pub(super) fn on_transfer_event(&mut self, event: TransferEvent, cx: &mut Context<Self>) {
        match event {
            TransferEvent::Finished(job) => self.transfer_finished(&job, cx),
            TransferEvent::Changed => {}
        }
    }
}
