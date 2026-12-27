use super::*;
use crate::saved::{Entry, Placed, Saved, new_entry};
use std::collections::VecDeque;

#[derive(Clone, Copy)]
enum Do {
    Wish(bool),
    Event(bool),
    Taken,
    Refused,
    Read(bool),
    Unknown,
}

/// What the app shows of one thing, and the calls it made.
#[derive(Clone, Default)]
struct App {
    turns: InTurn<(), bool>,
    shown: bool,
    calls: Vec<bool>,
    given_up: usize,
}

impl App {
    fn next(&mut self) {
        match self.turns.next(&()) {
            Some(Next::Call { to, .. }) => self.calls.push(to),
            Some(Next::Done(v)) => self.shown = v,
            None => {}
        }
    }

    fn wish(&mut self, v: bool) {
        let first = self.turns.wish((), self.shown, v);
        self.shown = v;
        if first {
            self.next();
        }
    }

    fn event(&mut self, v: bool) {
        if !self.turns.heard(&(), v) {
            self.shown = v;
        }
    }

    fn answer(&mut self, a: Answer<bool>) {
        self.given_up += usize::from(self.turns.answered(&(), a));
        if let Some(v) = self.turns.wished(&()) {
            self.shown = *v;
        }
        self.next();
    }

    fn act(&mut self, step: Do) {
        match step {
            Do::Wish(v) => self.wish(v),
            Do::Event(v) => self.event(v),
            Do::Taken => self.answer(Answer::Taken),
            Do::Refused => self.answer(Answer::Refused),
            Do::Read(v) => self.answer(Answer::Read(v)),
            Do::Unknown => self.answer(Answer::Unknown),
        }
    }
}

/// What happens to a thing that is off, the calls made, what shows at the end, and how many toasts
/// say a change was not taken.
type Row = (&'static str, &'static [Do], &'static [bool], bool, usize);

#[test]
fn orders_of_answers_and_events() {
    use Do::*;
    const ON: bool = true;
    const OFF: bool = false;
    #[rustfmt::skip]
    let table: &[Row] = &[
        ("taken", &[Wish(ON), Taken], &[ON], ON, 0),
        ("refused", &[Wish(ON), Refused], &[ON], OFF, 1),
        ("on, off, taken", &[Wish(ON), Wish(OFF), Taken, Taken], &[ON, OFF], OFF, 0),
        ("on, off, refused: nothing left to send", &[Wish(ON), Wish(OFF), Refused], &[ON], OFF, 0),
        ("on, off, on, taken: one call", &[Wish(ON), Wish(OFF), Wish(ON), Taken], &[ON], ON, 0),
        ("on, off, on, refused", &[Wish(ON), Wish(OFF), Wish(ON), Refused], &[ON], OFF, 1),
        ("on, off, second refused", &[Wish(ON), Wish(OFF), Taken, Refused], &[ON, OFF], ON, 1),
        ("lost, it was taken", &[Wish(ON), Read(ON)], &[ON], ON, 0),
        ("lost, it was not taken", &[Wish(ON), Read(OFF)], &[ON], OFF, 1),
        ("lost, no read", &[Wish(ON), Unknown], &[ON], ON, 0),
        ("lost, no read, then off", &[Wish(ON), Wish(OFF), Unknown, Taken], &[ON, OFF], OFF, 0),
        ("lost, not taken, off since", &[Wish(ON), Wish(OFF), Read(OFF)], &[ON], OFF, 0),
        ("echo, taken", &[Wish(ON), Event(ON), Taken], &[ON], ON, 0),
        ("taken, echo", &[Wish(ON), Taken, Event(ON)], &[ON], ON, 0),
        ("echo, then off elsewhere", &[Wish(ON), Event(ON), Event(OFF), Taken], &[ON], OFF, 0),
        ("on elsewhere, ours refused", &[Wish(ON), Event(ON), Refused], &[ON], ON, 0),
        ("an older event", &[Wish(ON), Event(OFF), Taken], &[ON], ON, 0),
        ("echo, off, answer lost", &[Wish(ON), Event(ON), Wish(OFF), Read(ON), Taken], &[ON, OFF], OFF, 0),
    ];
    for (name, steps, calls, shown, given_up) in table {
        let mut app = App::default();
        steps.iter().for_each(|s| app.act(*s));
        assert_eq!(
            (&app.calls[..], app.shown, app.given_up),
            (*calls, *shown, *given_up),
            "{name}"
        );
        assert!(app.turns.0.is_empty(), "{name}: the turn ends");
    }
}

/// Slack, with its answer and events on their way to the app.
#[derive(Clone, Default)]
struct World {
    app: App,
    slack: bool,
    /// Calls Slack has not got to yet, by count of `app.calls`.
    handled: usize,
    answer: Option<Reply>,
    events: VecDeque<bool>,
    wishes: usize,
    others: usize,
    trail: Vec<&'static str>,
}

#[derive(Clone, Copy)]
enum Reply {
    Taken,
    Refused,
    Lost,
}

impl World {
    fn set(&mut self, v: bool) {
        if self.slack != v {
            self.slack = v;
            self.events.push_back(v);
        }
    }

    /// Every world one step on.
    fn steps(&self) -> Vec<World> {
        let mut out = Vec::new();
        let mut add = |name, f: &dyn Fn(&mut World)| {
            let mut w = self.clone();
            w.trail.push(name);
            f(&mut w);
            out.push(w);
        };
        if self.wishes > 0 {
            add("wish", &|w| {
                w.wishes -= 1;
                w.app.wish(!w.app.shown);
            });
        }
        if self.others > 0 {
            add("someone else", &|w| {
                w.others -= 1;
                w.set(!w.slack);
            });
        }
        if let Some(&to) = self.app.calls.get(self.handled) {
            for (name, takes, reply) in [
                ("taken", true, Reply::Taken),
                ("refused", false, Reply::Refused),
                ("taken, answer lost", true, Reply::Lost),
                ("not taken, answer lost", false, Reply::Lost),
            ] {
                add(name, &|w| {
                    w.handled += 1;
                    w.answer = Some(reply);
                    if takes {
                        w.set(to);
                    }
                });
            }
        }
        if let Some(reply) = self.answer {
            add("answer", &|w| {
                w.answer = None;
                let a = match reply {
                    Reply::Taken => Answer::Taken,
                    Reply::Refused => Answer::Refused,
                    Reply::Lost => Answer::Read(w.slack),
                };
                w.app.answer(a);
            });
        }
        if !self.events.is_empty() {
            add("event", &|w| {
                let v = w.events.pop_front().unwrap();
                w.app.event(v);
            });
        }
        out
    }
}

/// Every order of a few changes here and elsewhere, their answers and events.
#[test]
fn every_order_ends_on_what_slack_has() {
    for (wishes, others) in [(3, 0), (2, 1), (1, 2)] {
        let mut open = vec![World {
            wishes,
            others,
            ..World::default()
        }];
        let mut ends = 0;
        while let Some(w) = open.pop() {
            let steps = w.steps();
            if steps.is_empty() {
                ends += 1;
                assert_eq!(w.app.shown, w.slack, "{:?}", w.trail);
                assert!(w.app.turns.0.is_empty(), "{:?}", w.trail);
            }
            open.extend(steps);
        }
        assert!(ends > 100, "{ends}");
    }
}

fn preview(id: i64, url: &str) -> AttachmentRecord {
    AttachmentRecord {
        id: Some(id),
        from_url: Some(url.into()),
        ..Default::default()
    }
}

fn links(p: &Previews) -> Vec<(i64, &str)> {
    (p.0.iter())
        .map(|a| (a.id.unwrap(), a.from_url.as_deref().unwrap()))
        .collect()
}

/// Hiding a and b is two calls; each names the id its link has by then. A refusal of one leaves
/// the other hidden.
#[test]
fn previews_go_one_at_a_time() {
    let all = Previews(vec![preview(1, "a"), preview(2, "b"), preview(3, "c")]);
    let wish = Previews(vec![preview(1, "c")]);
    let first = all.step(&wish);
    assert_eq!(all.gone(&first)[0].id, Some(1));
    assert_eq!(links(&first), [(1, "b"), (2, "c")]);
    let second = first.step(&wish);
    assert_eq!(first.gone(&second)[0].id, Some(1));
    assert_eq!(links(&second), [(1, "c")]);
    // "a" was refused.
    let left = Previews::merge(&first, &wish, &all);
    assert_eq!(links(&left), [(1, "a"), (2, "c")]);
    // The message got another link meanwhile.
    let new = Previews(vec![preview(1, "a"), preview(2, "b"), preview(3, "d")]);
    assert_eq!(links(&Previews::rebase(&all, &wish, &new)), [(1, "d")]);
}

fn placed(due: Option<i64>, completed: bool, archived: bool) -> Placed {
    Saved::default().place_of(Some(Entry {
        completed: completed.then_some(5),
        archived,
        ..new_entry("C1", "1.0", 1, due)
    }))
}

/// Whatever a saved message is and should be, the calls get there.
#[test]
fn saved_steps_reach_the_wish() {
    let mut states = vec![Placed::default(), placed(None, false, true)];
    for due in [None, Some(10), Some(20)] {
        states.extend([placed(due, false, false), placed(due, true, false)]);
    }
    for from in &states {
        for to in states.iter().filter(|s| **s != states[1]) {
            let mut now = from.clone();
            let mut calls = 0;
            while now != *to {
                now = now.step(to);
                calls += 1;
                assert!(calls <= 3, "{from:?} to {to:?}");
            }
        }
    }
}

/// A reminder that was refused does not undo the completion made after it.
#[test]
fn a_refused_reminder_keeps_the_completion() {
    let plain = placed(None, false, false);
    let reminded = placed(Some(10), false, false);
    let mut turns = InTurn::default();
    assert!(turns.wish((), plain.clone(), reminded));
    assert!(matches!(turns.next(&()), Some(Next::Call { .. })));
    assert!(!turns.wish((), plain, placed(Some(10), true, false)));
    assert!(turns.answered(&(), Answer::Refused));
    assert_eq!(turns.wished(&()), Some(&placed(None, true, false)));
}
