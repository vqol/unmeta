//! more than one thing at once, without making the computer unusable
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// how many things run at once. one core stays free for whatever else is going on, and past 8 it's mostly the disk that's slow
pub fn workers() -> usize {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get());
    // phones get hot, and half of their cores are slow ones
    if cfg!(target_os = "android") { (n / 2).clamp(1, 4) } else { n.saturating_sub(1).clamp(1, 8) }
}

/// does the same to every item. what comes back is in the same order, no matter who was done first
pub fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(items.len())));
    std::thread::scope(|s| {
        for _ in 0..workers().min(items.len()) {
            s.spawn(|| while let Some((i, x)) = Some(next.fetch_add(1, Relaxed)).and_then(|i| Some((i, items.get(i)?))) {
                let r = work(x);
                out.lock().unwrap().push((i, r));
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}
