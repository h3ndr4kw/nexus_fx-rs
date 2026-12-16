//! Stopping and holding a transfer (`TransferCancelToken`).
//!
//! Cancel: loops ask at every piece, and what waits on the node waits on
//! `cancelled` beside it. Pause: a loop that asks while paused stays
//! there until it may go on, and the node is held by its own window.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::watch;

use crate::files::local::FilesError;

/// The error of a transfer that was cancelled.
pub const CANCELLED: &str = "Transfer cancelled";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct State {
    cancelled: bool,
    paused: bool,
}

struct Inner {
    state: watch::Sender<State>,
    /// The loops standing at a pause now.
    halted: AtomicUsize,
    /// Called when a loop stops at a pause or leaves it.
    changed: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Control {
    inner: Arc<Inner>,
}

/// Counts a loop as halted for as long as it lives.
struct Halt<'a>(&'a Inner);

impl<'a> Halt<'a> {
    fn enter(inner: &'a Inner) -> Halt<'a> {
        inner.halted.fetch_add(1, Ordering::AcqRel);
        (inner.changed)();
        Halt(inner)
    }
}

impl Drop for Halt<'_> {
    fn drop(&mut self) {
        self.0.halted.fetch_sub(1, Ordering::AcqRel);
        (self.0.changed)();
    }
}

impl Control {
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Control {
        let (state, _) = watch::channel(State::default());
        Control { inner: Arc::new(Inner { state, halted: AtomicUsize::new(0), changed: Box::new(changed) }) }
    }

    fn state(&self) -> State {
        *self.inner.state.borrow()
    }

    /// Cancels, and lets go whatever stood at a pause.
    pub fn cancel(&self) {
        self.inner.state.send_if_modified(|s| {
            let was = *s;
            *s = State { cancelled: true, paused: false };
            was != *s
        });
    }

    /// Whether this call paused it: not once cancelled, not twice.
    pub fn pause(&self) -> bool {
        self.inner.state.send_if_modified(|s| {
            let can = !s.cancelled && !s.paused;
            s.paused |= can;
            can
        })
    }

    /// Whether this call resumed it.
    pub fn resume(&self) -> bool {
        self.inner.state.send_if_modified(|s| std::mem::take(&mut s.paused))
    }

    pub fn is_cancelled(&self) -> bool {
        self.state().cancelled
    }

    /// A pause was asked for and not yet taken back.
    pub fn is_paused(&self) -> bool {
        self.state().paused
    }

    /// A loop stands at a pause now (a pause may still wait for the file
    /// under way).
    pub fn is_halted(&self) -> bool {
        self.inner.halted.load(Ordering::Acquire) > 0
    }

    /// The error of a cancelled transfer, once it is one.
    pub fn check(&self) -> Result<(), FilesError> {
        if self.is_cancelled() { Err(FilesError::new(CANCELLED)) } else { Ok(()) }
    }

    /// Returns at once unless paused; then when resumed. Cancelled is an
    /// error either way.
    pub async fn checkpoint(&self) -> Result<(), FilesError> {
        self.check()?;
        if !self.is_paused() {
            return Ok(());
        }
        let _halt = Halt::enter(&self.inner);
        let mut state = self.inner.state.subscribe();
        let _ = state.wait_for(|s| !s.paused || s.cancelled).await;
        self.check()
    }

    /// Ends when the transfer is cancelled.
    pub async fn cancelled(&self) {
        let mut state = self.inner.state.subscribe();
        let _ = state.wait_for(|s| s.cancelled).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn control() -> (Control, Arc<AtomicUsize>) {
        let changes = Arc::new(AtomicUsize::new(0));
        let seen = changes.clone();
        (Control::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }), changes)
    }

    #[tokio::test]
    async fn a_paused_loop_waits_until_it_is_resumed() {
        let (control, changes) = control();
        assert!(control.checkpoint().await.is_ok());
        assert!(control.pause());
        assert!(!control.pause());
        let waiting = tokio::spawn({
            let control = control.clone();
            async move { control.checkpoint().await }
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(control.is_halted() && !waiting.is_finished());
        assert!(control.resume());
        assert!(waiting.await.unwrap().is_ok());
        assert!(!control.is_halted());
        // Stopped at the pause, and left it.
        assert_eq!(changes.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn cancel_lets_a_paused_loop_go_with_its_error() {
        let (control, _) = control();
        control.pause();
        let waiting = tokio::spawn({
            let control = control.clone();
            async move { control.checkpoint().await }
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        control.cancel();
        assert_eq!(waiting.await.unwrap().unwrap_err().to_string(), CANCELLED);
        assert!(!control.is_paused() && control.is_cancelled());
        assert!(!control.pause());
        tokio::time::timeout(Duration::from_secs(1), control.cancelled()).await.unwrap();
    }
}
