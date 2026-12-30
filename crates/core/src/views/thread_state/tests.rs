//! A thread state against a model that knows all of it and counts again after every step.

use super::*;
use crate::demo::Rng;

fn ts(n: usize) -> String {
    format!("{}.000000", 1000 + n)
}

/// Whether `s` knows that reply `n` is removed, and that `had` has it.
fn counts(s: &ThreadState, n: usize) -> bool {
    s.removed.iter().any(|r| r.counted && r.reply.ts == ts(n))
}

/// A reply as Slack and you know it.
struct Truth {
    kind: Kind,
    alive: bool,
    /// Your delete is on its way.
    asked: bool,
    /// Slack deleted it, and the root's new count is not here yet.
    uncounted: bool,
    known: bool,
}

/// What an answer says: the count, its newest replies and the mark.
type Page = (u32, Vec<usize>, usize);

#[derive(Default)]
struct Load {
    /// `None`: Slack answers as it lands.
    page: Option<Page>,
    arrived: Vec<(String, Kind)>,
    gone: Vec<String>,
    reads: Vec<usize>,
    root_moved: bool,
}

struct World {
    rng: Rng,
    state: ThreadState,
    all: Vec<Truth>,
    read: usize,
    /// Replies up to this one are not bold.
    left_out: usize,
    load: Option<Load>,
    /// The count fell for a reply the state does not know: which one it was shows later.
    loose: bool,
    checked: u32,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut w = World {
            rng: Rng(seed),
            state: ThreadState::default(),
            all: Vec::new(),
            read: 0,
            left_out: 0,
            load: None,
            loose: false,
            checked: 0,
        };
        for n in 0..6 {
            w.all.push(w.reply(n));
        }
        w.load = Some(Load::default());
        w.land();
        w
    }

    fn reply(&self, n: usize) -> Truth {
        Truth {
            kind: [Kind::Mine, Kind::Theirs, Kind::Theirs, Kind::Theirs][n % 4],
            alive: true,
            asked: false,
            uncounted: false,
            known: false,
        }
    }

    fn page(&self) -> Page {
        let alive: Vec<_> = (1..=self.all.len())
            .filter(|n| self.all[n - 1].alive)
            .collect();
        let last = alive[alive.len().saturating_sub(3)..].to_vec();
        (alive.len() as u32, last, self.read)
    }

    /// A random reply (from 1) that `f` takes.
    fn pick(&mut self, f: impl Fn(&Truth) -> bool) -> Option<usize> {
        let of: Vec<_> = (1..=self.all.len())
            .filter(|n| f(&self.all[n - 1]))
            .collect();
        let at = self.rng.below(of.len().max(1) as u64) as usize;
        of.get(at).copied()
    }

    /// The root with Slack's count.
    fn count(&mut self) {
        self.state.counted(self.page().0);
        for (n, r) in self.all.iter_mut().enumerate() {
            let counted = std::mem::take(&mut r.uncounted);
            self.loose |= counted && !counts(&self.state, n + 1);
        }
        self.load.iter_mut().for_each(|l| l.root_moved = true);
    }

    fn arrive(&mut self) {
        // Its root may come first. Slack tells of one change at a time.
        let root_first = self.rng.below(3) == 0;
        if root_first {
            self.count();
        }
        self.all.push(self.reply(self.all.len()));
        let n = self.all.len();
        let r = &mut self.all[n - 1];
        r.known = true;
        if r.kind == Kind::Theirs && self.rng.below(2) == 0 {
            r.kind = Kind::Seen;
        }
        let kind = r.kind;
        if root_first {
            self.count();
            self.state.arrive(&ts(n), kind);
        } else {
            self.state.arrive(&ts(n), kind);
            self.state.counted(self.state.count() + 1);
        }
        if let Some(l) = &mut self.load {
            l.arrived.push((ts(n), kind));
            l.root_moved = true;
        }
    }

    fn remove(&mut self, n: usize) {
        self.state.remove(&ts(n));
        self.load.iter_mut().for_each(|l| l.gone.push(ts(n)));
    }

    fn ask(&mut self) {
        if let Some(n) = self.pick(|r| r.alive && r.known && !r.asked) {
            self.loose &= self.all.iter().any(|r| r.asked || r.uncounted);
            self.all[n - 1].asked = true;
            self.state.settle();
            self.remove(n);
        }
    }

    /// Slack says that a reply is deleted, before or after the root's count.
    fn deleted(&mut self, asked: bool) {
        let Some(n) = self.pick(|r| r.alive && r.asked == asked) else {
            return;
        };
        let r = &mut self.all[n - 1];
        let named = asked || r.known;
        (r.alive, r.asked, r.uncounted) = (false, false, !named);
        if self.rng.below(2) == 0 {
            self.loose |= asked && !counts(&self.state, n);
            self.count();
        } else {
            r.uncounted = true;
        }
        self.remove(n);
    }

    fn refuse(&mut self) {
        if let Some(n) = self.pick(|r| r.asked) {
            self.all[n - 1].asked = false;
            // A page may have come without it.
            self.all[n - 1].known |= self.state.removed(&ts(n));
            self.state.put_back(&ts(n));
            self.load
                .iter_mut()
                .for_each(|l| l.gone.retain(|t| *t != ts(n)));
        }
    }

    fn mark(&mut self) {
        let n = self.rng.below(self.all.len() as u64 + 1) as usize;
        self.state.mark(&ts(n));
        let seen = |k: &Kind| *k == Kind::Seen;
        for r in self.all[n..].iter_mut().filter(|r| seen(&r.kind)) {
            r.kind = Kind::Theirs;
        }
        if let Some(l) = &mut self.load {
            l.reads.push(n);
            for (t, k) in l.arrived.iter_mut().filter(|(_, k)| seen(k)) {
                *k = if *t > ts(n) { Kind::Theirs } else { *k };
            }
        }
        (self.read, self.left_out) = (n, 0);
    }

    fn read_all(&mut self) {
        if let Some(n) = (1..=self.all.len()).rfind(|n| self.visible(*n)) {
            self.read = n;
            self.state.read_to(&ts(n));
            self.load.iter_mut().for_each(|l| l.reads.push(n));
        }
    }

    /// Slack tells of a reply again.
    fn again(&mut self) {
        if let Some(n) = self.pick(|r| r.known) {
            self.state.arrive(&ts(n), Kind::Theirs);
        }
    }

    /// The thread pane got all of the thread, as Slack has it.
    fn fetch(&mut self) {
        let has: Vec<_> = (1..).zip(&self.all).filter(|(_, r)| r.alive).collect();
        let has: Vec<_> = has.iter().map(|(n, _)| ts(*n)).collect();
        let has = |t: &str| has.iter().any(|h| h == t);
        self.state.fetched(Some(self.page().0), has);
        self.all.iter_mut().for_each(|r| r.uncounted = false);
        self.loose = false;
        self.load.iter_mut().for_each(|l| l.root_moved = true);
    }

    fn land(&mut self) {
        let Some(load) = self.load.take() else { return };
        let (count, last, read) = load.page.clone().unwrap_or_else(|| self.page());
        for (n, r) in self.all.iter_mut().enumerate() {
            let came = load.arrived.iter().find(|(t, _)| *t == ts(n + 1));
            r.known = last.contains(&(n + 1)) || came.is_some();
            r.kind = match came {
                Some((_, kind)) => *kind,
                None if r.kind == Kind::Mine || r.asked => r.kind,
                None => Kind::Theirs,
            };
        }
        let kind = |n: usize| match self.all[n - 1].kind {
            Kind::Mine => Kind::Mine,
            _ => Kind::Theirs,
        };
        let replies = last.iter().map(|n| (ts(*n), kind(*n))).collect();
        let mut state = ThreadState::new(count, replies, ts(read));
        let came: Vec<_> = load.arrived.iter().map(|(t, k)| (t.as_str(), *k)).collect();
        let newer = load.root_moved.then(|| self.state.count());
        let gone = |t: &str| load.gone.iter().any(|g| g == t);
        state.catch_up(Some(&self.state), newer, &came, gone);
        for n in load.reads {
            state.read_to(&ts(n));
        }
        self.state = state;
        self.left_out = 0;
        self.loose &= load.root_moved;
    }

    fn visible(&self, n: usize) -> bool {
        let r = &self.all[n - 1];
        r.alive && r.known && !r.asked
    }

    fn step(&mut self) -> &'static str {
        match self.rng.below(16) {
            0..=2 => (self.arrive(), "reply").1,
            3 | 4 => (self.ask(), "ask").1,
            5 => (self.deleted(true), "confirm").1,
            6 => (self.deleted(false), "delete elsewhere").1,
            7 => (self.refuse(), "refuse").1,
            8 => (self.count(), "count").1,
            9 => (self.mark(), "mark").1,
            10 => (self.read_all(), "read").1,
            11 => {
                self.left_out = self.all.len();
                self.state.leave_out();
                "counts"
            }
            12 => {
                let early = self.rng.below(2) == 0;
                let page = early.then(|| self.page());
                self.load = Some(Load {
                    page,
                    ..Load::default()
                });
                "load"
            }
            13 => (self.again(), "again").1,
            14 => (self.fetch(), "fetch").1,
            _ => (self.land(), "land").1,
        }
    }

    fn check(&mut self, at: &str) {
        let visible: Vec<_> = (1..=self.all.len()).filter(|n| self.visible(*n)).collect();
        let unread = visible.iter().copied();
        let unread = unread.filter(|n| *n > self.read && self.all[n - 1].kind == Kind::Theirs);
        let unread: Vec<_> = unread.collect();
        let s = &self.state;
        assert_eq!(s.unread() as usize, unread.len(), "unread, {at}");
        let bold = unread.iter().any(|n| *n > self.left_out);
        assert_eq!(s.bold(), bold, "bold, {at}");
        let latest = visible.last().map(|n| ts(*n));
        assert_eq!(s.latest(), latest.as_deref(), "latest, {at}");
        let shown = visible.iter().filter(|n| s.shows(&ts(**n))).count();
        assert_eq!(s.shown, shown, "shown, {at}");
        // Slack may still count a reply whose delete the state has no trace of.
        let open = |r: &&Truth| r.asked || r.uncounted;
        let lost = (self.all.iter().enumerate()).any(|(n, r)| open(&r) && !counts(s, n + 1));
        if !lost && !(self.loose && self.all.iter().any(|r| open(&r))) {
            let left = self.all.iter().filter(|r| r.alive && !r.asked).count();
            assert_eq!(s.hidden() as usize, left - shown, "hidden, {at}");
            self.checked += 1;
        }
    }
}

#[test]
fn any_order_of_changes_ends_as_counting_again_does() {
    let mut checked = 0;
    for seed in 1..=400 {
        let mut w = World::new(seed * 7919);
        let mut steps = Vec::new();
        for _ in 0..50 {
            steps.push(w.step());
            w.check(&format!("seed {seed} after {steps:?}: {:?}", w.state));
        }
        checked += w.checked;
    }
    assert!(checked > 10_000, "{checked}");
}

/// A first page has no state before it, only the loaded root's count.
#[test]
fn a_first_page_older_than_a_delete_keeps_the_hidden_count() {
    let replies = [1, 2, 3].map(|n| (ts(n), Kind::Theirs)).to_vec();
    let mut s = ThreadState::new(3, replies, ts(0));
    s.catch_up(None, Some(3), &[(&ts(4), Kind::Theirs)], |t| t == ts(3));
    assert_eq!((s.hidden(), s.unread(), s.shown), (1, 3, 2));
}

/// An answer from before a reply existed is no word that it is deleted.
#[test]
fn a_reply_an_older_fetch_lacks_comes_back_with_the_next_page() {
    let page = || {
        let replies = [1, 2, 3].map(|n| (ts(n), Kind::Theirs)).to_vec();
        ThreadState::new(3, replies, ts(0))
    };
    for count in [None, Some(2)] {
        let mut s = page();
        s.fetched(count, |t| t != ts(3));
        assert_eq!(s.latest(), Some(ts(2).as_str()));
        let mut next = page();
        next.catch_up(Some(&s), None, &[], |_| false);
        assert_eq!(next.latest(), Some(ts(3).as_str()), "{count:?}");
        assert_eq!((next.hidden(), next.shown), (1, 2), "{count:?}");
    }
}
