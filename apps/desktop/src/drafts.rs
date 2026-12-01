//! Keystroke draft saves that never wait on the UI thread behind another store
//! write: a fully synced import commit can hold the store for hundreds of ms.

use super::*;
use std::sync::{Mutex, PoisonError};

#[derive(Default)]
pub(super) struct Drafts {
    /// Newest draft not yet written, and whether a background writer is running.
    queued: Mutex<(Option<(String, String)>, bool)>,
    /// Held across every queued write so drafts land in keystroke order.
    order: Mutex<()>,
}

impl Drafts {
    /// Writes now when the store is free; otherwise queues the draft and returns
    /// true when the caller must start `write_queued` in the background.
    pub(super) fn save(&self, store: &Store, id: &str, text: String) -> (Result<()>, bool) {
        let mut queued = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
        if !queued.1
            && let Some(saved) = store.try_save_draft(id, &text)
        {
            return (saved, false);
        }
        queued.0 = Some((id.to_owned(), text));
        (Ok(()), !std::mem::replace(&mut queued.1, true))
    }

    /// Background writer: writes queued drafts until none is left.
    pub(super) fn write_queued(&self, store: &Store) -> Result<()> {
        let mut result = Ok(());
        loop {
            let _order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
            let next = {
                let mut queued = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
                let next = queued.0.take();
                queued.1 = next.is_some();
                next
            };
            let Some((id, text)) = next else {
                return result;
            };
            if let Err(error) = store.save_draft(&id, text) {
                result = Err(error);
            }
        }
    }

    /// Writes any queued draft and waits for one in flight, then runs `write`,
    /// so a later write never races an older keystroke.
    pub(super) fn flush<T>(&self, store: &Store, write: impl FnOnce() -> Result<T>) -> Result<T> {
        let _order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
        let next = self
            .queued
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .take();
        if let Some((id, text)) = next {
            store.save_draft(&id, text)?;
        }
        write()
    }
}
