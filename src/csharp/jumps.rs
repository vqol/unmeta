//! jumps back to `if`, `else`, `break` and `continue`. a compiler writes a bit of code down once when two places end the same way, and jumps
//! there from the other one. nothing in here changes what runs, only where it's written down, and a method either loses a jump or stays how it was
use super::*;

/// this many lines get written twice at most, more isn't easier to read than a jump
const TWICE: usize = 8;

/// what happens after the last line of a list
#[derive(Clone, PartialEq)]
enum After {
    /// that was all of it
    Method,
    /// there's a label for it
    On,
    /// the next round of a loop, or the next case
    Other,
}

/// a label and what's behind it in the same list
struct Spot {
    code: Vec<S>,
    /// gets there without a jump too
    walks: bool,
    after: After,
}

pub(super) fn undo(b: &mut Vec<S>, not: &dyn Fn(&X) -> X) {
    if count(b) == 0 {
        return;
    }
    tidy(b, not);
    // every round loses at least one
    while let Some(to) = targets(b).iter().find_map(|l| {
        let n = count(b);
        [skipped, twice, later].iter().find_map(|f| {
            let mut to = b.clone();
            f(&mut to, l)?;
            tidy(&mut to, not);
            (count(&to) < n).then_some(to)
        })
    }) {
        *b = to;
    }
    // `if (a) return; else b;` doesn't need the else
    lists(b, &mut |b| {
        let mut i = 0;
        while i < b.len() {
            if let S::If(_, yes, no) = &mut b[i] {
                if over(yes) && !no.is_empty() {
                    let no = std::mem::take(no);
                    b.splice(i + 1..i + 1, no);
                }
            }
            i += 1;
        }
    });
}

fn targets(b: &[S]) -> Vec<String> {
    let mut all = vec![];
    lists_ref(b, &mut |s| if let S::Goto(l) = s {
        if !all.contains(l) {
            all.push(l.clone());
        }
    });
    all
}
fn count(b: &[S]) -> usize {
    let mut n = 0;
    lists_ref(b, &mut |s| n += matches!(s, S::Goto(_)) as usize);
    n
}
fn size(b: &[S]) -> usize {
    let mut n = 0;
    lists_ref(b, &mut |_| n += 1);
    n
}
fn goes(b: &[S], l: &str) -> bool {
    let mut hit = false;
    lists_ref(b, &mut |s| hit |= matches!(s, S::Goto(x) if x == l));
    hit
}
/// somewhere a jump or a switch can land
fn lands(b: &[S]) -> bool {
    let mut hit = false;
    lists_ref(b, &mut |s| hit |= matches!(s, S::Label(_)));
    hit || b.iter().any(|s| matches!(s, S::Case(_)))
}

/// never gets past the last line
fn over(b: &[S]) -> bool {
    match b.last() {
        Some(S::Return(_) | S::Goto(_) | S::Break | S::Continue) => true,
        Some(S::If(_, yes, no)) => over(yes) && over(no),
        Some(s) => stops(s),
        None => false,
    }
}

/// drops the jumps to where it goes anyway
fn tidy(b: &mut Vec<S>, not: &dyn Fn(&X) -> X) {
    go(b, &[], None, None);
    let left = targets(b);
    lists(b, &mut |b| {
        b.retain(|s| !matches!(s, S::Label(l) if !left.contains(l)));
        for s in b.iter_mut() {
            if let S::If(c, yes, no) = s {
                if yes.is_empty() && !no.is_empty() {
                    *c = not(c);
                    std::mem::swap(yes, no);
                }
            }
        }
    });

    /// next, out and round = the labels that are right behind this list, behind the loop or switch, and at the end of the loop
    fn go(b: &mut Vec<S>, next: &[String], out: Option<&[String]>, round: Option<&[String]>) {
        let mut i = b.len();
        // from the back, so i always knows what's behind it
        let mut behind = next.to_vec();
        while i > 0 {
            i -= 1;
            match &mut b[i] {
                S::Label(l) => {
                    behind.push(l.clone());
                    continue;
                }
                S::Goto(l) => {
                    if behind.contains(l) {
                        b.remove(i);
                        continue;
                    }
                    if out.is_some_and(|o| o.contains(l)) {
                        b[i] = S::Break;
                    } else if round.is_some_and(|r| r.contains(l)) {
                        b[i] = S::Continue;
                    }
                }
                S::If(_, yes, no) => {
                    go(yes, &behind, out, round);
                    go(no, &behind, out, round);
                }
                S::Switch(_, b) => go(b, &behind, Some(&behind), round),
                S::While(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => {
                    let end: Vec<String> = b.iter().rev().map_while(|s| if let S::Label(l) = s { Some(l.clone()) } else { None }).collect();
                    go(b, &[], Some(&behind), Some(&end));
                }
                S::Break => {
                    behind = out.unwrap_or_default().to_vec();
                    continue;
                }
                _ => {}
            }
            behind.clear();
        }
    }
}

/// `if (a) { b; goto end; } c; end:` is `if (a) { b; } else { c; } end:`
fn skipped(b: &mut Vec<S>, l: &str) -> Option<()> {
    let mut done = None;
    lists(b, &mut |b| {
        let Some(end) = b.iter().position(|s| matches!(s, S::Label(x) if x == l)) else { return };
        let Some(from) = b[..end].iter().position(|s| goes(std::slice::from_ref(s), l)) else { return };
        let mut part = b[from..end].to_vec();
        if last(&mut part, l).is_some() {
            b.splice(from..end, part);
            done = Some(());
        }
    });
    done
}

/// makes every jump to l the last thing that happens in this list
fn last(b: &mut Vec<S>, l: &str) -> Option<()> {
    let mut i = 0;
    while i < b.len() {
        if !goes(&b[i..=i], l) {
            i += 1;
            continue;
        }
        match &mut b[i] {
            S::Goto(_) => {
                // nothing gets to what's behind it
                if lands(&b[i + 1..]) {
                    return None;
                }
                b.truncate(i + 1);
            }
            S::If(_, yes, no) => {
                last(yes, l)?;
                last(no, l)?;
                if i + 1 < b.len() {
                    if lands(&b[i + 1..]) {
                        return None;
                    }
                    let mut rest = b.split_off(i + 1);
                    last(&mut rest, l)?;
                    let n = ways(&b[i..]);
                    if n > 1 && (n - 1) * size(&rest) > TWICE {
                        return None;
                    }
                    add(b, &rest);
                }
            }
            // out of a loop or a switch, that's not one of these
            _ => return None,
        }
        i += 1;
    }
    Some(())
}

/// how many ways there are to get past the last line
fn ways(b: &[S]) -> usize {
    match b.last() {
        Some(S::If(_, yes, no)) => ways(yes) + ways(no),
        _ => !over(b) as usize,
    }
}
/// puts more behind all of those
fn add(b: &mut Vec<S>, more: &[S]) {
    if over(b) {
        return;
    }
    if let Some(S::If(_, yes, no)) = b.last_mut() {
        add(yes, more);
        add(no, more);
    } else {
        b.extend(more.iter().cloned());
    }
}

/// `goto end; .. end: a; b;` is `a; b;`, when that's short or nobody else gets there
fn twice(b: &mut Vec<S>, l: &str) -> Option<()> {
    let mut jumps = 0;
    lists_ref(b, &mut |s| jumps += matches!(s, S::Goto(x) if x == l) as usize);
    let end = format!("{l}_end");
    let mut spot = find(b, l, &end)?;
    // break means something else over there
    if spot.code.is_empty() || lands(&spot.code) || goes(&spot.code, l) || leaves(&spot.code) {
        return None;
    }
    if (spot.walks || jumps > 1) && size(&spot.code) * (jumps - !spot.walks as usize) > TWICE {
        return None;
    }
    let on = !over(&spot.code);
    let long = spot.code.len();
    match spot.after {
        _ if !on => {}
        After::Method => spot.code.push(S::Return(None)),
        After::On => spot.code.push(S::Goto(end.clone())),
        After::Other => return None,
    }
    // the first one goes away when only jumps got there
    lists(b, &mut |b| if let Some(i) = b.iter().position(|s| matches!(s, S::Label(x) if x == l)) {
        if !spot.walks {
            b.drain(i..=i + long);
        }
    });
    lists(b, &mut |b| {
        let mut i = 0;
        while i < b.len() {
            if matches!(&b[i], S::Goto(x) if x == l) {
                b.splice(i..=i, spot.code.iter().cloned());
                i += spot.code.len();
            } else {
                i += 1;
            }
        }
    });
    if on && spot.after == After::On {
        skipped(b, &end);
    }
    Some(())
}

/// how the method ends, inside an if. puts it at the end, then everybody who jumps there can just go on
fn later(b: &mut Vec<S>, l: &str) -> Option<()> {
    let end = format!("{l}_end");
    let spot = find(b, l, &end)?;
    // that one isn't needed here
    lists(b, &mut |b| b.retain(|s| !matches!(s, S::Label(x) if *x == end)));
    let done = over(&spot.code);
    if spot.code.is_empty() || lands(&spot.code) || goes(&spot.code, l) || leaves(&spot.code) || !done && spot.after != After::Method {
        return None;
    }
    if b.iter().any(|s| matches!(s, S::Label(x) if x == l)) {
        return None;
    }
    lists(b, &mut |b| if let Some(i) = b.iter().position(|s| matches!(s, S::Label(x) if x == l)) {
        b.splice(i..=i + spot.code.len(), [S::Goto(l.into())]);
    });
    if !over(b) {
        b.push(S::Return(None));
    }
    b.push(S::Label(l.into()));
    b.extend(spot.code);
    skipped(b, l)
}

/// break or continue for something around it
fn leaves(b: &[S]) -> bool {
    b.iter().any(|s| match s {
        S::Break | S::Continue => true,
        S::If(_, yes, no) => leaves(yes) || leaves(no),
        S::Switch(_, b) => {
            let mut hit = false;
            lists_ref(b, &mut |s| hit |= *s == S::Continue);
            hit
        }
        _ => false,
    })
}

/// where l is. what comes after it gets a label too, called end
fn find(b: &mut Vec<S>, l: &str, end: &str) -> Option<Spot> {
    if let Some(i) = b.iter().position(|s| matches!(s, S::Label(x) if x == l)) {
        let walks = !over(&b[..i]);
        // up to the next case, when it doesn't go on in there
        return Some(match b[i..].iter().position(|s| matches!(s, S::Case(_))) {
            Some(n) => Spot { code: b[i + 1..i + n].to_vec(), walks, after: After::Other },
            None => Spot { code: b[i + 1..].to_vec(), walks, after: After::Method },
        });
    }
    for i in 0..b.len() {
        let hit = match &mut b[i] {
            S::If(_, yes, no) => find(yes, l, end).or_else(|| find(no, l, end)),
            S::Switch(_, b) => find(b, l, end),
            S::While(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) => find(b, l, end).map(|mut s| {
                if s.after == After::Method {
                    s.after = After::Other;
                }
                s
            }),
            _ => None,
        };
        let Some(mut hit) = hit else { continue };
        // so far it looked like the end of the method, but here's more
        if hit.after == After::Method && i + 1 < b.len() {
            b.insert(i + 1, S::Label(end.into()));
            hit.after = After::On;
        }
        return Some(hit);
    }
    None
}

/// `goto end; .. end: return x;` is just `return x;`. only when it's a few lines and none of them goes round again
pub fn short(b: &mut Vec<S>) {
    // what comes after a line, til the method is over
    fn look(b: &[S], after: Option<&[S]>, out: &mut HashMap<String, Vec<S>>) {
        for (i, s) in b.iter().enumerate() {
            let rest = &b[i + 1..];
            let next = || -> Option<Vec<S>> {
                let mut all: Vec<S> = vec![];
                for s in rest {
                    match s {
                        S::Label(_) => continue,
                        S::Do(_) | S::Return(_) => all.push(s.clone()),
                        _ => return None,
                    }
                    if matches!(s, S::Return(_)) || stops(s) {
                        return Some(all);
                    }
                }
                all.extend_from_slice(after?);
                Some(all)
            };
            match s {
                S::Label(l) => if let Some(n) = next().filter(|n| n.len() <= 3) {
                    out.insert(l.clone(), n);
                },
                S::If(_, yes, no) => {
                    let n = next();
                    look(yes, n.as_deref(), out);
                    look(no, n.as_deref(), out);
                }
                S::While(_, b) | S::Until(b, _) | S::For(_, _, _, b) | S::Each(_, _, b) | S::Switch(_, b) => look(b, None, out),
                _ => {}
            }
        }
    }
    let mut to = HashMap::new();
    look(b, Some(&[S::Return(None)]), &mut to);
    if to.is_empty() {
        return;
    }
    lists(b, &mut |b| {
        let mut i = 0;
        while i < b.len() {
            if let Some(new) = if let S::Goto(l) = &b[i] { to.get(l) } else { None } {
                b.splice(i..=i, new.iter().cloned());
            }
            i += 1;
        }
    });
    let mut left = HashSet::new();
    lists_ref(b, &mut |s| if let S::Goto(l) = s { left.extend([l.clone()]) });
    lists(b, &mut |b| b.retain(|s| !matches!(s, S::Label(l) if !left.contains(l))));
}
