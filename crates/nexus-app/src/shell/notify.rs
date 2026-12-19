//! Desktop notifications for file transfers (`transfer_notifier.dart`): this
//! is the part that listens, keeps the 2 s batch timer, asks the window
//! whether it is in front and hands a text to a [`Toaster`]. What is worth a
//! notification is `nexus_core::files::transfer::notify`.

use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

use gpui::{Context, Task, Window};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use nexus_core::files::transfer::notify::{BATCH_WINDOW, Notice, Notifier};
use nexus_core::files::transfer::{TransferEvent, TransferSnapshot};
use nexus_core::workspace::Workspace;

/// Shows one desktop notification. `on_click` runs when the user clicks it,
/// on any thread.
pub trait Toaster: Send + Sync + 'static {
    fn show(&self, title: &str, body: &str, on_click: Arc<dyn Fn() + Send + Sync>);
}

/// Whether the window is the one the user is working in. In the background
/// (another window in front, or minimized) a notification is wanted.
type InFront = Box<dyn Fn(&Window) -> bool>;

/// The notifications of this system. None in a test, which must never make a
/// shortcut in the Start menu or show a toast; none off Windows.
pub fn system_toaster() -> Arc<dyn Toaster> {
    #[cfg(all(target_os = "windows", not(test)))]
    {
        Arc::new(crate::shell::toast_windows::WindowsToaster::new())
    }
    #[cfg(any(not(target_os = "windows"), test))]
    {
        struct Silent;
        impl Toaster for Silent {
            fn show(&self, _: &str, _: &str, _: Arc<dyn Fn() + Send + Sync>) {}
        }
        Arc::new(Silent)
    }
}

pub struct TransferNotifier {
    workspace: Workspace,
    toaster: Arc<dyn Toaster>,
    notifier: Notifier,
    in_front: InFront,
    click: UnboundedSender<()>,
    /// How often a click on a notification brought the window forward.
    pub clicks: usize,
    batch_timer: Option<Task<()>>,
    _tasks: Vec<Task<()>>,
}

impl TransferNotifier {
    pub fn new(workspace: Workspace, toaster: Arc<dyn Toaster>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_front(workspace, toaster, Box::new(|window| window.is_window_active()), window, cx)
    }

    pub fn with_front(workspace: Workspace, toaster: Arc<dyn Toaster>, in_front: InFront, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut events = workspace.subscribe_transfers();
        let events = cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.recv().await {
                let alive = this
                    .update_in(cx, |this, window, cx| match event {
                        TransferEvent::Finished(job) => this.on_finished(&job, window, cx),
                        TransferEvent::Changed => {
                            let jobs = this.workspace.transfers();
                            this.on_changed(&jobs, window);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });
        let (click, mut clicked) = unbounded_channel::<()>();
        let clicks = cx.spawn_in(window, async move |this, cx| {
            while clicked.recv().await.is_some() {
                let alive = this
                    .update_in(cx, |this, window, _| {
                        this.clicks += 1;
                        window.activate_window();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });
        TransferNotifier { workspace, toaster, notifier: Notifier::new(), in_front, click, clicks: 0, batch_timer: None, _tasks: vec![events, clicks] }
    }

    /// The setting, read when it matters: a change takes effect at once.
    fn enabled(&self) -> bool {
        let settings = self.workspace.settings();
        settings.lock().unwrap_or_else(|e| e.into_inner()).get().transfer_notifications
    }

    pub fn on_finished(&mut self, job: &TransferSnapshot, window: &mut Window, cx: &mut Context<Self>) {
        let enabled = self.enabled();
        if !self.notifier.finished(job, enabled) {
            return;
        }
        self.batch_timer = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(BATCH_WINDOW).await;
            this.update_in(cx, |this, window, _| {
                this.batch_timer = None;
                let (enabled, front) = (this.enabled(), (this.in_front)(window));
                if let Some(notice) = this.notifier.flush(enabled, front) {
                    this.show(&notice);
                }
            })
            .ok();
        }));
    }

    pub fn on_changed(&mut self, jobs: &[TransferSnapshot], window: &Window) {
        // Told or not, a name is marked as told, as Dart does.
        let fresh = self.notifier.conflicts(jobs);
        if fresh.is_empty() || !self.enabled() || (self.in_front)(window) {
            return;
        }
        for (_, notice) in fresh {
            self.show(&notice);
        }
    }

    fn show(&self, notice: &Notice) {
        let click = self.click.clone();
        self.toaster.show(
            &notice.title,
            &notice.body,
            Arc::new(move || {
                click.send(()).ok();
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BATCH: Duration = BATCH_WINDOW;

    impl gpui::Render for TransferNotifier {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            gpui::div()
        }
    }

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use nexus_core::files::transfer::{TransferConflict, TransferRequest, TransferStatus};
    use nexus_core::files::{FileEntry, NodeTarget};
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::SettingsStore;
    use nexus_core::workspace::WorkspaceConfig;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct Fake {
        shown: Mutex<Vec<(String, String)>>,
        clicks: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
    }

    impl Toaster for Fake {
        fn show(&self, title: &str, body: &str, on_click: Arc<dyn Fn() + Send + Sync>) {
            self.shown.lock().unwrap().push((title.to_string(), body.to_string()));
            self.clicks.lock().unwrap().push(on_click);
        }
    }

    fn job(id: u64, status: TransferStatus, secs: u64) -> TransferSnapshot {
        TransferSnapshot {
            id,
            request: TransferRequest {
                items: vec![FileEntry {
                    name: "a.bin".into(),
                    path: r"C:\src\a.bin".into(),
                    is_dir: false,
                    size: 1,
                    modified: None,
                    modified_text: None,
                }],
                src: NodeTarget::Local,
                src_dir: r"C:\src".into(),
                dst: NodeTarget::Local,
                dst_dir: r"C:\dst".into(),
                is_move: false,
                owner: None,
            },
            status,
            progress: 1.0,
            completed_items: 1,
            current_file: String::new(),
            current_bytes: None,
            total_bytes: None,
            conflict: None,
            transferred: vec![r"C:\src\a.bin".into()],
            skipped: Vec::new(),
            error: (status == TransferStatus::Failed).then(|| "disk full".to_string()),
            cancel_requested: false,
            paused: false,
            halted: false,
            eta: None,
            links: 0,
            unnamed: 0,
            kept: 0,
            active_elapsed: Duration::from_secs(secs),
        }
    }

    struct Rig {
        notifier: Entity<TransferNotifier>,
        toaster: Arc<Fake>,
        front: Arc<AtomicBool>,
        workspace: Workspace,
    }

    fn rig(cx: &mut TestAppContext) -> (Rig, &mut VisualTestContext) {
        let home = std::env::temp_dir().join(format!("nexus-notify-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        let workspace = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(&home, &home.join("Documents")),
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        let toaster = Arc::new(Fake::default());
        let front = Arc::new(AtomicBool::new(false));
        let (ws, t, f) = (workspace.clone(), toaster.clone(), front.clone());
        let (notifier, cx) = cx.add_window_view(move |window, cx| {
            TransferNotifier::with_front(ws, t, Box::new(move |_| f.load(Ordering::SeqCst)), window, cx)
        });
        (Rig { notifier, toaster, front, workspace }, cx)
    }

    fn finish(rig: &Rig, job: TransferSnapshot, cx: &mut VisualTestContext) {
        rig.notifier.update_in(cx, |n, window, cx| n.on_finished(&job, window, cx));
    }

    fn wait(cx: &mut VisualTestContext, by: Duration) {
        cx.executor().advance_clock(by);
        cx.run_until_parked();
    }

    fn shown(rig: &Rig) -> Vec<(String, String)> {
        rig.toaster.shown.lock().unwrap().clone()
    }

    fn set_enabled(rig: &Rig, on: bool) {
        SettingsStore::update_blocking(&rig.workspace.settings(), move |s| s.transfer_notifications = on).unwrap();
    }

    #[gpui::test]
    fn a_long_job_in_the_background_shows_after_the_batch_window(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        finish(&rig, job(1, TransferStatus::Completed, 12), cx);
        wait(cx, Duration::from_millis(1900));
        assert!(shown(&rig).is_empty(), "the batch is still open");
        wait(cx, Duration::from_millis(200));
        assert_eq!(shown(&rig), vec![("Transfer complete".to_string(), r"Copied 1 item(s) to C:\dst".to_string())]);
    }

    #[gpui::test]
    fn nothing_shows_in_front_when_off_or_when_the_job_was_short(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        rig.front.store(true, Ordering::SeqCst);
        finish(&rig, job(1, TransferStatus::Failed, 1), cx);
        wait(cx, BATCH + Duration::from_millis(1));
        assert!(shown(&rig).is_empty(), "in front the bar says it all");
        rig.front.store(false, Ordering::SeqCst);
        finish(&rig, job(2, TransferStatus::Completed, 3), cx);
        wait(cx, BATCH + Duration::from_millis(1));
        assert!(shown(&rig).is_empty(), "three seconds stay quiet");
        set_enabled(&rig, false);
        finish(&rig, job(3, TransferStatus::Failed, 30), cx);
        wait(cx, BATCH + Duration::from_millis(1));
        assert!(shown(&rig).is_empty(), "the setting is off");
        set_enabled(&rig, true);
        finish(&rig, job(4, TransferStatus::Failed, 1), cx);
        wait(cx, BATCH + Duration::from_millis(1));
        assert_eq!(shown(&rig), vec![("Transfer failed".to_string(), "Copy failed: disk full".to_string())], "a failure, however short");
    }

    #[gpui::test]
    fn the_setting_is_read_when_the_batch_ends(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        finish(&rig, job(1, TransferStatus::Failed, 1), cx);
        set_enabled(&rig, false);
        wait(cx, BATCH + Duration::from_millis(1));
        assert!(shown(&rig).is_empty());
        // The batch is gone: the next job starts a new one.
        set_enabled(&rig, true);
        finish(&rig, job(2, TransferStatus::Failed, 1), cx);
        wait(cx, BATCH + Duration::from_millis(1));
        assert_eq!(shown(&rig).len(), 1);
    }

    #[gpui::test]
    fn jobs_inside_one_window_make_one_notification(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        finish(&rig, job(1, TransferStatus::Completed, 20), cx);
        wait(cx, Duration::from_millis(1500));
        finish(&rig, job(2, TransferStatus::Failed, 1), cx);
        wait(cx, Duration::from_millis(600));
        let shown = shown(&rig);
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert_eq!(shown[0].0, "2 transfers finished, 1 failed");
        assert_eq!(shown[0].1, "• Copied 1 item(s) to C:\\dst\n• Copy failed: disk full");
    }

    #[gpui::test]
    fn a_name_that_waits_is_told_once_and_only_in_the_background(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        let mut waiting = job(1, TransferStatus::Running, 1);
        waiting.conflict = Some(TransferConflict {
            item_name: "a.bin".into(),
            dest_path: r"C:\dst\a.bin".into(),
            existing_is_dir: false,
            remaining_items: 0,
        });
        let jobs = [waiting];
        rig.front.store(true, Ordering::SeqCst);
        rig.notifier.update_in(cx, |n, window, _| n.on_changed(&jobs, window));
        assert!(shown(&rig).is_empty(), "in front");
        rig.front.store(false, Ordering::SeqCst);
        rig.notifier.update_in(cx, |n, window, _| n.on_changed(&jobs, window));
        assert!(shown(&rig).is_empty(), "it was told, to nobody, while in front: Dart marks it so too");
        let mut other = jobs[0].clone();
        other.id = 2;
        rig.notifier.update_in(cx, |n, window, _| {
            n.on_changed(&[jobs[0].clone(), other.clone()], window);
            n.on_changed(&[jobs[0].clone(), other.clone()], window);
        });
        let shown = shown(&rig);
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert_eq!(shown[0].0, "Transfer needs your decision");
        assert!(shown[0].1.starts_with("File 'a.bin' already exists in C:\\dst."), "{}", shown[0].1);
    }

    #[gpui::test]
    fn a_click_on_the_notification_brings_the_window_forward(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        finish(&rig, job(1, TransferStatus::Failed, 1), cx);
        wait(cx, BATCH + Duration::from_millis(1));
        let click = rig.toaster.clicks.lock().unwrap()[0].clone();
        // (Windows calls it from its own thread; the test scheduler allows only its own.)
        click();
        cx.run_until_parked();
        assert_eq!(rig.notifier.read_with(cx, |n, _| n.clicks), 1);
    }
}
