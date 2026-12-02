//! Keystroke draft saves, written by a background writer so the UI thread never
//! waits on the store or the disk; send, close and switching flush them first.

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
    /// Queues the draft (the newest replaces an unwritten older one) and returns true
    /// when the caller must start `write_queued` in the background. Keystrokes never
    /// write on the UI thread: even a free store took 14-264 ms per write under load.
    pub(super) fn save(&self, id: &str, text: String) -> bool {
        let mut queued = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
        queued.0 = Some((id.to_owned(), text));
        !std::mem::replace(&mut queued.1, true)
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

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn store() -> (tempfile::TempDir, Store, String) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("state.db")).unwrap();
        let id = store.create(dir.path(), "Poem").unwrap().id;
        (dir, store, id)
    }

    #[test]
    fn the_last_keystroke_wins_while_writers_run() -> Result<()> {
        let (_dir, store, id) = store();
        let (drafts, store) = (Arc::new(Drafts::default()), Arc::new(store));
        let mut writers = vec![];
        for i in 1..=300 {
            // As the input handler does: start a writer when none is running.
            if drafts.save(&id, "a".repeat(i)) {
                let (drafts, store) = (drafts.clone(), store.clone());
                writers.push(std::thread::spawn(move || drafts.write_queued(&store)));
            }
        }
        for writer in writers {
            writer.join().unwrap()?;
        }
        assert_eq!(store.session(&id)?.draft, "a".repeat(300));
        Ok(())
    }

    #[test]
    fn flush_writes_the_queued_draft_before_the_next_write() -> Result<()> {
        let (_dir, store, id) = store();
        let drafts = Drafts::default();
        assert!(drafts.save(&id, "unsent idea".into()));
        // A send, close or switch reads the draft it is about to act on.
        let seen = drafts.flush(&store, || store.session(&id))?;
        assert_eq!(seen.draft, "unsent idea");
        // Nothing older is left to land after the flushed write.
        drafts.flush(&store, || store.save_draft(&id, "sent".into()))?;
        drafts.write_queued(&store)?;
        assert_eq!(store.session(&id)?.draft, "sent");
        Ok(())
    }

    #[test]
    fn flush_waits_for_a_write_in_flight() -> Result<()> {
        let (dir, store, id) = store();
        let drafts = Arc::new(Drafts::default());
        let order = drafts.order.lock().unwrap();
        let flushed = {
            let (drafts, id) = (drafts.clone(), id.clone());
            let store = Store::open(&dir.path().join("state.db"))?;
            std::thread::spawn(move || {
                drafts.flush(&store, || store.save_draft(&id, "flushed".into()))
            })
        };
        // The in-flight write (holding `order`) lands first, then the flushed one.
        std::thread::sleep(std::time::Duration::from_millis(50));
        store.save_draft(&id, "in flight".into())?;
        drop(order);
        flushed.join().unwrap()?;
        assert_eq!(store.session(&id)?.draft, "flushed");
        Ok(())
    }
}
