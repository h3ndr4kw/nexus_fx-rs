//! The File Explorer's connections, one for each node, kept for every tab
//! and pane that browses it (Dart's `RemoteSession` cache, which makes two
//! when two panes ask at once).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::files::local::FilesError;
use crate::files::remote::{NodeTarget, RemoteLink};
use crate::known_hosts::HostKeyVerifier;

/// The place of one node's connection. Its lock is held while the
/// connection is made, so a second asker waits for the first one's.
type Slot = Arc<tokio::sync::Mutex<Option<Arc<RemoteLink>>>>;

#[derive(Default)]
pub(crate) struct LinkCache {
    slots: Mutex<HashMap<String, Slot>>,
}

impl LinkCache {
    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<String, Slot>> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The node's connection: the one there is while it lives, or a new
    /// one. A failed attempt keeps nothing, so the next asker tries again.
    /// Dropping the future while it connects abandons the attempt; one
    /// waiting behind it then makes its own.
    pub(crate) async fn get(&self, target: &NodeTarget, verifier: &Arc<HostKeyVerifier>) -> Result<Arc<RemoteLink>, FilesError> {
        let (NodeTarget::Ssh { spec, .. }, Some(key)) = (target, target.link_key()) else {
            return Err(FilesError::new("This computer needs no connection"));
        };
        let slot = self.slots().entry(key).or_default().clone();
        let mut held = slot.lock().await;
        if let Some(link) = held.as_ref()
            && !link.is_closed()
        {
            return Ok(link.clone());
        }
        *held = None;
        let link = Arc::new(RemoteLink::connect(spec, verifier.clone()).await?);
        *held = Some(link.clone());
        Ok(link)
    }

    /// Lets the node's connection go (Retry, other credentials): the next
    /// asker connects anew. A listing still running on it ends on its own.
    pub(crate) fn forget(&self, target: &NodeTarget) {
        if let Some(key) = target.link_key() {
            self.slots().remove(&key);
        }
    }

    /// Says goodbye on every connection nobody is using.
    pub(crate) async fn close_all(&self) {
        let slots: Vec<Slot> = self.slots().drain().map(|(_, slot)| slot).collect();
        for slot in slots {
            let Ok(mut held) = slot.try_lock() else { continue };
            if let Some(link) = held.take()
                && let Ok(link) = Arc::try_unwrap(link)
            {
                link.close().await;
            }
        }
    }
}
