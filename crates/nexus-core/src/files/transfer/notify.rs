//! When a transfer is worth a desktop notification (`transfer_notifier.dart`
//! of commit eec7d17): only while the window is in the background, for a job
//! that finished after a while, for any job that failed, and for a name that
//! waits for the user. The rules are here; showing a notification is the app's.

use std::collections::HashSet;
use std::time::Duration;

use super::manager::{TransferSnapshot, TransferStatus};

/// A job that ended well notifies only after this much active time, so quick
/// copies stay quiet.
pub const MIN_DURATION: Duration = Duration::from_secs(10);
/// Jobs that end within this of each other are one notification.
pub const BATCH_WINDOW: Duration = Duration::from_secs(2);
/// How many result lines a notification of several jobs shows.
const SHOWN: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// What has ended and what was told. It has no clock: the caller starts
/// [`BATCH_WINDOW`] when [`finished`](Notifier::finished) says so, then calls
/// [`flush`](Notifier::flush).
#[derive(Default)]
pub struct Notifier {
    batch: Vec<TransferSnapshot>,
    /// The names that waited and were told: the job and the destination.
    announced: HashSet<(u64, String)>,
}

impl Notifier {
    pub fn new() -> Notifier {
        Notifier::default()
    }

    /// A job ended (`_onFinished`). True when it opens a batch: the caller
    /// starts the timer.
    pub fn finished(&mut self, job: &TransferSnapshot, enabled: bool) -> bool {
        if !enabled {
            return false;
        }
        let worth = match job.status {
            TransferStatus::Failed => true,
            TransferStatus::Completed => job.active_elapsed >= MIN_DURATION,
            _ => false,
        };
        if !worth {
            return false;
        }
        let opens = self.batch.is_empty();
        self.batch.push(job.clone());
        opens
    }

    /// The batch is over (`_flushBatch`): what to tell, if anything. The
    /// batch is emptied either way.
    pub fn flush(&mut self, enabled: bool, in_front: bool) -> Option<Notice> {
        let jobs = std::mem::take(&mut self.batch);
        if jobs.is_empty() || !enabled || in_front {
            return None;
        }
        let failed = jobs.iter().filter(|job| job.status == TransferStatus::Failed).count();
        if let [job] = jobs.as_slice() {
            let title = if failed == 1 { "Transfer failed" } else { "Transfer complete" };
            return Some(Notice { title: title.to_string(), body: job.result_summary() });
        }
        let title = if failed == 0 {
            format!("{} transfers complete", jobs.len())
        } else {
            format!("{} transfers finished, {failed} failed", jobs.len())
        };
        let mut lines: Vec<String> = jobs.iter().take(SHOWN).map(|job| format!("• {}", job.result_summary())).collect();
        if jobs.len() > SHOWN {
            lines.push(format!("+{} more", jobs.len() - SHOWN));
        }
        Some(Notice { title, body: lines.join("\n") })
    }

    /// The list changed (`_checkConflicts`): the names that wait and were not
    /// told yet, each with its job. A name that is settled is forgotten, so
    /// that a later one is told.
    pub fn conflicts(&mut self, jobs: &[TransferSnapshot]) -> Vec<(u64, Notice)> {
        let mut pending = HashSet::new();
        let mut fresh = Vec::new();
        for job in jobs.iter().filter(|job| job.needs_attention()) {
            let Some(conflict) = &job.conflict else { continue };
            let key = (job.id, conflict.dest_path.clone());
            pending.insert(key.clone());
            if self.announced.insert(key) {
                let what = if conflict.existing_is_dir { "Folder" } else { "File" };
                fresh.push((
                    job.id,
                    Notice {
                        title: "Transfer needs your decision".to_string(),
                        body: format!(
                            "{what} '{}' already exists in {}. Choose Replace, Keep both or Skip in the transfer bar.",
                            conflict.item_name,
                            job.dest_label()
                        ),
                    },
                ));
            }
        }
        self.announced.retain(|key| pending.contains(key));
        fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::transfer::{TransferConflict, TransferRequest};
    use crate::files::{FileEntry, NodeTarget};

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

    fn waiting(id: u64, name: &str, dir: bool) -> TransferSnapshot {
        let mut j = job(id, TransferStatus::Running, 1);
        j.conflict = Some(TransferConflict {
            item_name: name.into(),
            dest_path: format!(r"C:\dst\{name}"),
            existing_is_dir: dir,
            remaining_items: 0,
        });
        j
    }

    #[test]
    fn a_job_that_ended_well_notifies_from_ten_seconds_of_active_time() {
        let mut n = Notifier::new();
        assert!(!n.finished(&job(1, TransferStatus::Completed, 9), true));
        assert_eq!(n.flush(true, false), None, "nine seconds stay quiet");
        assert!(n.finished(&job(2, TransferStatus::Completed, 10), true), "ten is enough");
        let notice = n.flush(true, false).unwrap();
        assert_eq!(notice.title, "Transfer complete");
        assert_eq!(notice.body, r"Copied 1 item(s) to C:\dst");
    }

    #[test]
    fn a_failure_always_notifies_and_a_cancel_never_does() {
        let mut n = Notifier::new();
        assert!(n.finished(&job(1, TransferStatus::Failed, 0), true));
        let notice = n.flush(true, false).unwrap();
        assert_eq!((notice.title.as_str(), notice.body.as_str()), ("Transfer failed", "Copy failed: disk full"));
        assert!(!n.finished(&job(2, TransferStatus::Cancelled, 100), true));
        assert_eq!(n.flush(true, false), None);
    }

    #[test]
    fn nothing_is_told_when_the_setting_is_off_or_the_window_is_in_front() {
        let mut n = Notifier::new();
        assert!(!n.finished(&job(1, TransferStatus::Failed, 99), false));
        assert_eq!(n.flush(true, false), None);
        // Finished while on, flushed after the setting went off, or in front: dropped, and the batch is gone.
        assert!(n.finished(&job(2, TransferStatus::Failed, 1), true));
        assert_eq!(n.flush(false, false), None);
        assert!(n.finished(&job(3, TransferStatus::Failed, 1), true), "a new batch opens");
        assert_eq!(n.flush(true, true), None);
        assert!(n.finished(&job(4, TransferStatus::Failed, 1), true));
    }

    #[test]
    fn jobs_in_one_window_are_one_notification_with_three_lines_and_a_count() {
        let mut n = Notifier::new();
        assert!(n.finished(&job(1, TransferStatus::Completed, 20), true), "the first opens the batch");
        for id in 2..=5 {
            assert!(!n.finished(&job(id, TransferStatus::Completed, 20), true), "the others join it");
        }
        let notice = n.flush(true, false).unwrap();
        assert_eq!(notice.title, "5 transfers complete");
        let line = r"• Copied 1 item(s) to C:\dst";
        assert_eq!(notice.body, format!("{line}\n{line}\n{line}\n+2 more"));
        // Three or fewer: no count.
        n.finished(&job(6, TransferStatus::Completed, 20), true);
        n.finished(&job(7, TransferStatus::Completed, 20), true);
        assert_eq!(n.flush(true, false).unwrap().body, format!("{line}\n{line}"));
    }

    #[test]
    fn a_batch_with_a_failure_says_how_many() {
        let mut n = Notifier::new();
        n.finished(&job(1, TransferStatus::Completed, 20), true);
        n.finished(&job(2, TransferStatus::Failed, 1), true);
        n.finished(&job(3, TransferStatus::Failed, 1), true);
        assert_eq!(n.flush(true, false).unwrap().title, "3 transfers finished, 2 failed");
    }

    #[test]
    fn a_name_that_waits_is_told_once_and_a_later_one_again() {
        let mut n = Notifier::new();
        let jobs = [waiting(1, "a.txt", false)];
        let told = n.conflicts(&jobs);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].0, 1);
        assert_eq!(told[0].1.title, "Transfer needs your decision");
        assert_eq!(
            told[0].1.body,
            r"File 'a.txt' already exists in C:\dst. Choose Replace, Keep both or Skip in the transfer bar."
        );
        assert!(n.conflicts(&jobs).is_empty(), "not told again while it waits");
        // Settled, then another name of the same job: told.
        assert!(n.conflicts(&[job(1, TransferStatus::Running, 1)]).is_empty());
        let next = n.conflicts(&[waiting(1, "docs", true)]);
        assert!(next[0].1.body.starts_with("Folder 'docs' already exists in "), "{next:?}");
        // The same name again after it was settled counts as new.
        n.conflicts(&[job(1, TransferStatus::Running, 1)]);
        assert_eq!(n.conflicts(&[waiting(1, "docs", true)]).len(), 1);
    }
}
