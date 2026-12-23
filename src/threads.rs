//! more than one thing at once, without making the computer unusable
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// how many things run at once. one core stays free for whatever else is going on, and past 8 it's mostly the disk that's slow
pub fn workers() -> usize {
    // for the tests, and for when somebody wants something else
    if let Some(n) = std::env::var("UNMETA_THREADS").ok().and_then(|n| n.parse::<usize>().ok()) {
        return n.clamp(1, 64);
    }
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

/// how many things that need this much memory each fit in half of what's free. at least 1, it has to work somehow
pub fn fitting(bytes: usize) -> usize {
    // only linux and android just say it. everything else that can run this has a few gb
    let free = std::fs::read_to_string("/proc/meminfo").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.trim().strip_suffix(" kB")?.parse::<usize>().ok()));
    (free.map_or(2 << 30, |kb| kb.saturating_mul(1024) / 2) / bytes.max(1)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_stays_the_same() {
        let items: Vec<u64> = (0..200).collect();
        // the first ones take longest
        let slow = |x: &u64| {
            std::thread::sleep(std::time::Duration::from_micros((200 - x) * 10));
            x * 3
        };
        assert_eq!(each(&items, slow), items.iter().map(|x| x * 3).collect::<Vec<_>>());
        assert!(each(&[], slow).is_empty());
        assert!(workers() > 0 && fitting(usize::MAX) == 1 && fitting(0) > 0);
    }
}
