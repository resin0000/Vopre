//! Run blocking work (downloads, uv, sidecar calls) off the UI thread and bring its progress
//! and result back to an entity.

use gpui_kit::{Context, Task};

/// Run `work` on the background executor. Each progress value it reports is delivered to
/// `on_progress` on the UI thread (batched when they arrive faster than frames), then the
/// result goes to `on_done`. Dropping the returned task stops the delivery; `work` itself runs
/// to completion, so long jobs should also take a cancel token.
pub fn run_with_progress<V, P, R>(
    cx: &mut Context<V>,
    work: impl FnOnce(&mut dyn FnMut(P)) -> R + Send + 'static,
    on_progress: impl Fn(&mut V, Vec<P>, &mut Context<V>) + 'static,
    on_done: impl FnOnce(&mut V, R, &mut Context<V>) + 'static,
) -> Task<()>
where
    V: 'static,
    P: Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = flume::unbounded::<P>();
    let job = cx.background_executor().spawn(async move {
        let mut report = move |p: P| {
            let _ = tx.send(p);
        };
        work(&mut report)
    });
    cx.spawn(async move |this, cx| {
        while let Ok(first) = rx.recv_async().await {
            let mut batch = vec![first];
            batch.extend(rx.try_iter());
            if this
                .update(cx, |this, cx| on_progress(this, batch, cx))
                .is_err()
            {
                return;
            }
        }
        let result = job.await;
        let _ = this.update(cx, |this, cx| on_done(this, result, cx));
    })
}
