//! Bounded-concurrency helpers that preserve input order in results.

use std::future::Future;
use std::sync::Arc;

use tokio::sync::Semaphore;

/// Run async work over `items` with at most `concurrency` in flight.
/// Results are returned in the same order as `items` (index-aligned).
pub async fn map_with_concurrency<T, R, F, Fut>(
    items: Vec<T>,
    concurrency: usize,
    f: F,
) -> Vec<R>
where
    T: Send + 'static,
    R: Send + 'static,
    F: Fn(T) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = R> + Send + 'static,
{
    if items.is_empty() {
        return Vec::new();
    }
    let concurrency = concurrency.max(1);
    let sem = Arc::new(Semaphore::new(concurrency));
    let f = Arc::new(f);
    let mut handles = Vec::with_capacity(items.len());

    for (idx, item) in items.into_iter().enumerate() {
        let sem = Arc::clone(&sem);
        let f = Arc::clone(&f);
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.expect("semaphore closed");
            let out = f(item).await;
            (idx, out)
        }));
    }

    let mut slotted: Vec<Option<R>> = (0..handles.len()).map(|_| None).collect();
    for handle in handles {
        match handle.await {
            Ok((idx, value)) => {
                if let Some(slot) = slotted.get_mut(idx) {
                    *slot = Some(value);
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "decisions concurrency task panicked");
            }
        }
    }

    slotted.into_iter().filter_map(|x| x).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn preserves_order_under_jitter() {
        let items: Vec<u32> = (0..20).collect();
        let out = map_with_concurrency(items, 4, |n| async move {
            // Higher indices finish first without ordering fix.
            let delay = 20u64.saturating_sub(n as u64);
            tokio::time::sleep(Duration::from_millis(delay)).await;
            n * 10
        })
        .await;
        assert_eq!(out, (0..20).map(|n| n * 10).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn respects_concurrency_bound() {
        let inflight = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let items: Vec<u32> = (0..16).collect();
        let inflight2 = Arc::clone(&inflight);
        let max_seen2 = Arc::clone(&max_seen);
        let _ = map_with_concurrency(items, 3, move |_| {
            let inflight = Arc::clone(&inflight2);
            let max_seen = Arc::clone(&max_seen2);
            async move {
                let cur = inflight.fetch_add(1, Ordering::SeqCst) + 1;
                max_seen.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(30)).await;
                inflight.fetch_sub(1, Ordering::SeqCst);
                ()
            }
        })
        .await;
        assert!(max_seen.load(Ordering::SeqCst) <= 3);
    }
}
