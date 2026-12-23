//! asks lots of funcs at once if they're after the metadata file. every thread has its own emulator that starts from the
//! same spot, so who asks doesn't change the answer. the answers get used in order, so the winner is always the same one
use crate::emu::{Emu, Start};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::*};
use std::time::Duration;

const NO: u8 = 1;
const YES: u8 = 2;
const BROKE: u8 = 3;

pub struct Scouts<'a> {
    list: &'a [u64],
    /// nobody took this one or anything behind it yet
    next: AtomicUsize,
    /// 0 = don't know yet
    said: Vec<AtomicU8>,
    /// something else needs the cores for a moment
    wait: AtomicBool,
    stop: AtomicBool,
}

impl<'a> Scouts<'a> {
    pub fn new(list: &'a [u64], from: usize) -> Self {
        Scouts { list, next: AtomicUsize::new(from), said: list.iter().map(|_| AtomicU8::new(0)).collect(), wait: AtomicBool::new(false), stop: AtomicBool::new(false) }
    }

    /// takes the next one. false = none left
    fn one(&self, emu: &mut Emu) -> bool {
        let i = self.next.fetch_add(1, Relaxed);
        let Some(f) = self.list.get(i) else { return false };
        let mut answer = Answer(&self.said[i], BROKE);
        answer.1 = emu.asks(*f).map_or(BROKE, |x| if x { YES } else { NO });
        true
    }

    /// for the other threads
    pub fn help(&self, start: std::sync::Arc<Start>) {
        // no memory for another one = the rest can do it
        let Ok(mut emu) = Emu::again(start) else { return };
        while !self.stop.load(Relaxed) {
            if self.wait.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            } else if !self.one(&mut emu) {
                break;
            }
        }
    }

    /// does something that uses every core itself, the others wait for it
    pub fn alone<T>(&self, work: impl FnOnce() -> T) -> T {
        self.wait.store(true, Relaxed);
        let r = work();
        self.wait.store(false, Relaxed);
        r
    }

    /// does number i ask for the file? helps out til somebody knows
    pub fn asks(&self, i: usize, emu: &mut Emu) -> Result<bool, String> {
        loop {
            match self.said[i].load(Acquire) {
                0 if self.one(emu) => {}
                0 => std::thread::sleep(Duration::from_millis(1)),
                // so there's an error to show
                BROKE => return emu.asks(self.list[i]),
                x => return Ok(x == YES),
            }
        }
    }
}

/// a thread that crashes still has to say something, else everybody waits for it forever
struct Answer<'a>(&'a AtomicU8, u8);

impl Drop for Answer<'_> {
    fn drop(&mut self) {
        self.0.store(self.1, Release);
    }
}

/// whatever way this ends, the others have to stop too
pub struct Stop<'s, 'a>(pub &'s Scouts<'a>);

impl Drop for Stop<'_, '_> {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_is_an_answer() {
        let said = AtomicU8::new(0);
        std::thread::scope(|s| {
            let t = s.spawn(|| {
                let _answer = Answer(&said, BROKE);
                std::panic::resume_unwind(Box::new(()));
            });
            assert!(t.join().is_err());
        });
        assert_eq!(said.load(Acquire), BROKE);
    }
}
