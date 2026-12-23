//! Tasks and background work. nsh ends a task with the owner it was started under, and in a
//! button's handler that is the piece of UI around the button: the task would die when the user
//! switches tabs. So everything here takes the screen's `scope` (`Owner::current()` in the
//! screen's `new`), and callbacks run under it.

use std::future::Future;
use std::time::Duration;

use nsh_core::prelude::*;

/// Run `future` on the UI thread until it ends, `scope` goes, or the task is cancelled.
pub fn spawn_in<T: 'static>(scope: Owner, future: impl Future<Output = T> + 'static) -> Spawned<T> {
    scope.run(|| spawn(future))
}

/// Run `f` once after `delay`.
pub fn after(scope: Owner, delay: Duration, f: impl FnOnce() + 'static) -> Spawned<()> {
    scope.run(|| set_timeout(delay, f))
}

/// Run `f` every `period`, until cancelled or `scope` goes.
pub fn every(scope: Owner, period: Duration, f: impl Fn() + 'static) -> Spawned<()> {
    scope.run(|| set_interval(period, f))
}

/// Run blocking `work` (downloads, uv, sidecar calls) on a background thread. Each value it
/// reports goes to `on_progress` on the UI thread, batched when they come faster than the UI
/// takes them; then the result goes to `on_done`.
///
/// Cancelling the task (or losing `scope`) stops the delivery, not `work` itself: long work also
/// takes a `CancelToken`, cancelled in the screen's `cleanup`. If `work` panics, `on_done` isn't
/// called and the panic is in the log.
pub fn run_with_progress<P: Send + 'static, R: Send + 'static>(
    scope: Owner,
    work: impl FnOnce(&mut dyn FnMut(P)) -> R + Send + 'static,
    on_progress: impl Fn(Vec<P>) + 'static,
    on_done: impl FnOnce(R) + 'static,
) -> Spawned<()> {
    let (tx, rx) = flume::unbounded::<P>();
    spawn_in(scope, async move {
        let job = blocking(move || {
            let mut report = move |p: P| {
                let _ = tx.send(p);
            };
            work(&mut report)
        });
        while let Ok(first) = rx.recv_async().await {
            let mut batch = vec![first];
            batch.extend(rx.try_iter());
            scope.run(|| on_progress(batch));
        }
        match job.await {
            Ok(result) => scope.run(|| on_done(result)),
            Err(err) => log::error!("background work failed: {err}"),
        }
    })
}

/// [`run_with_progress`] for work that reports nothing.
pub fn run<R: Send + 'static>(
    scope: Owner,
    work: impl FnOnce() -> R + Send + 'static,
    on_done: impl FnOnce(R) + 'static,
) -> Spawned<()> {
    run_with_progress(scope, move |_: &mut dyn FnMut(())| work(), |_| {}, on_done)
}

/// Waits for things to settle: each [`Debounce::run`] replaces the one still waiting.
#[derive(Clone, Copy)]
pub struct Debounce {
    scope: Owner,
    delay: Duration,
    waiting: Stored<Option<Spawned<()>>>,
}

impl Debounce {
    pub fn new(delay: Duration) -> Self {
        Self {
            scope: Owner::current(),
            delay,
            waiting: stored(None),
        }
    }

    pub fn run(self, f: impl FnOnce() + 'static) {
        self.cancel();
        let task = after(self.scope, self.delay, f);
        self.waiting.replace(Some(task));
    }

    pub fn cancel(self) {
        if let Some(task) = self.waiting.replace(None) {
            task.cancel();
        }
    }
}
