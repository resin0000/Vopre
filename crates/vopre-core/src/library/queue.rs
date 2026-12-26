//! The models waiting to be downloaded, shared by the library and the thread that downloads.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use vopre_env::{CancelToken, DataDir, Progress};
use vopre_protocol::ModelCatalog;

use super::DownloadEvent;

#[derive(Debug, Default)]
struct Waiting {
    ids: VecDeque<String>,
    /// No more can be added.
    closed: bool,
}

/// Clones are the same queue.
#[derive(Debug, Clone, Default)]
pub struct DownloadQueue(Arc<Mutex<Waiting>>);

impl DownloadQueue {
    pub(super) fn new(ids: impl IntoIterator<Item = String>) -> Self {
        Self(Arc::new(Mutex::new(Waiting {
            ids: ids.into_iter().collect(),
            closed: false,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns `false` when the queue is closed: the model wouldn't be downloaded.
    pub(super) fn add(&self, id: &str) -> bool {
        let mut waiting = self.lock();
        if !waiting.closed {
            waiting.ids.push_back(id.to_string());
        }
        !waiting.closed
    }

    /// Returns whether `id` was still waiting.
    pub(super) fn remove(&self, id: &str) -> bool {
        let mut waiting = self.lock();
        let at = waiting.ids.iter().position(|x| x == id);
        at.and_then(|at| waiting.ids.remove(at)).is_some()
    }

    /// The next model, also from a closed queue; close it when there is none. One step under one
    /// lock: a model is either added before it and taken, or refused.
    fn take_or_close(&self) -> Option<String> {
        let mut waiting = self.lock();
        let next = waiting.ids.pop_front();
        waiting.closed |= next.is_none();
        next
    }

    /// Refuse new models. What waits stays: that is how [`drain`] tells that a cancel left some out.
    pub(super) fn close(&self) {
        self.lock().closed = true;
    }
}

/// Blocking: download the models of `queue` one by one until none is waiting. One that fails
/// doesn't stop the rest.
pub fn download_queue(
    data: &DataDir,
    catalog: &ModelCatalog,
    queue: &DownloadQueue,
    cancel: &CancelToken,
    report: &mut dyn FnMut(DownloadEvent),
) -> Result<(), vopre_env::Error> {
    drain(queue, cancel, report, |id, progress| {
        vopre_env::download_models(data, catalog, &[id], cancel, progress)
    })
}

/// [`download_queue`] with any way to `fetch` a model.
pub(super) fn drain(
    queue: &DownloadQueue,
    cancel: &CancelToken,
    report: &mut dyn FnMut(DownloadEvent),
    mut fetch: impl FnMut(&str, &mut dyn FnMut(Progress)) -> Result<(), vopre_env::Error>,
) -> Result<(), vopre_env::Error> {
    while let Some(id) = queue.take_or_close() {
        if cancel.is_cancelled() {
            queue.close();
            return Err(vopre_env::Error::Cancelled);
        }
        report(DownloadEvent::Started(id.clone()));
        let result = fetch(&id, &mut |p| {
            if let Progress::Download { done, total, .. } = p {
                report(DownloadEvent::Bytes { done, total });
            }
        });
        match result {
            Ok(()) => report(DownloadEvent::Installed(id)),
            Err(vopre_env::Error::Cancelled) => {
                queue.close();
                return Err(vopre_env::Error::Cancelled);
            }
            Err(err) => report(DownloadEvent::Failed(id, err.to_string())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_added_at_the_last_moment_is_taken_or_refused() {
        // Added while the last one downloads: taken.
        let queue = DownloadQueue::new(["a".to_string()]);
        let mut got = Vec::new();
        let result = drain(&queue, &CancelToken::new(), &mut |_| {}, |id, _| {
            if id == "a" {
                assert!(queue.add("b"));
            }
            got.push(id.to_string());
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(got, ["a", "b"]);
        // The queue closed with the last one: refused.
        assert!(!queue.add("c"));
        assert!(!queue.remove("c"));
    }

    #[test]
    fn no_model_is_lost_between_two_threads() {
        for _ in 0..200 {
            let queue = DownloadQueue::new(["first".to_string()]);
            let thread = std::thread::spawn({
                let queue = queue.clone();
                move || {
                    let mut got = 0;
                    let count = |_: &str, _: &mut dyn FnMut(Progress)| {
                        got += 1;
                        Ok(())
                    };
                    drain(&queue, &CancelToken::new(), &mut |_| {}, count).unwrap();
                    got
                }
            });
            let mut accepted = 1;
            for _ in 0..50 {
                accepted += usize::from(queue.add("more"));
            }
            assert_eq!(thread.join().unwrap(), accepted);
        }
    }

    #[test]
    fn cancelling_closes_the_queue() {
        let queue = DownloadQueue::new(["a", "b"].map(String::from));
        let cancel = CancelToken::new();
        let mut got = Vec::new();
        let result = drain(&queue, &cancel, &mut |_| {}, |id, _| {
            got.push(id.to_string());
            cancel.cancel();
            Ok(())
        });
        assert!(matches!(result, Err(vopre_env::Error::Cancelled)));
        assert_eq!(got, ["a"]);
        assert!(!queue.add("c"));
    }
}
