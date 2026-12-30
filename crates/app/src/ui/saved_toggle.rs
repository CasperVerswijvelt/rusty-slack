//! Which row a new view's saved state or "Pinned" line changed, to ease or hold the list.

use super::theme::SAVED_LABEL_H;
use super::*;

/// A row of the open conversation or of its thread changed its saved state and no row came or
/// went: `Some` with its ts and the keys of the rows after it (one per list), if any. Rows that
/// turn saved as the saved list arrives were not toggled.
pub(super) fn saved_toggled(
    before: &ViewState,
    after: &ViewState,
) -> Option<(String, Vec<String>)> {
    if before.saved_arrived != after.saved_arrived {
        return None;
    }
    let flipped = |a: &Arc<MessageRow>, b: &Arc<MessageRow>| {
        !Arc::ptr_eq(a, b) && a.ts == b.ts && a.saved != b.saved
    };
    let mut found: Option<(String, Vec<String>)> = None;
    let mut note = |ts: &str, below: Option<String>| {
        let entry = found.get_or_insert_with(|| (ts.to_string(), Vec::new()));
        entry.1.extend(below);
    };
    if before.selected == after.selected && before.messages.len() == after.messages.len() {
        let i = before
            .messages
            .iter()
            .zip(&after.messages)
            .position(|(a, b)| flipped(a, b));
        if let Some(i) = i {
            note(
                &after.messages[i].ts,
                after.messages.get(i + 1).map(|m| m.key().to_string()),
            );
        }
    }
    if let (Some(a), Some(b)) = (&before.thread, &after.thread)
        && a.channel == b.channel
        && a.root_ts == b.root_ts
        && a.rows.len() == b.rows.len()
        && let Some(i) = a.rows.iter().zip(&b.rows).position(|(x, y)| flipped(x, y))
    {
        note(
            &b.rows[i].ts,
            b.rows.get(i + 1).map(|m| thread::row_key(m.key())),
        );
    }
    found
}

/// How much taller a row of the channel list with rows below it got with the toggle. Nothing
/// for a row under all of `shown`: it moves none of the rows on screen.
pub(super) fn saved_line_change(
    toggled: &Option<(String, Vec<String>)>,
    after: &ViewState,
    shown: &[String],
) -> f64 {
    let Some((ts, below)) = toggled else {
        return 0.0;
    };
    if shown.last().is_some_and(|last| ts > last) {
        return 0.0;
    }
    let in_list = |ts: &String| after.messages.iter().find(|m| m.ts == *ts);
    let kept = |k: &String| after.messages.iter().any(|m| m.key() == k);
    match in_list(ts) {
        Some(row) if below.iter().any(kept) => {
            f64::from(SAVED_LABEL_H) * if row.saved { 1.0 } else { -1.0 }
        }
        _ => 0.0,
    }
}

impl State {
    /// The saved list landing puts its lines on rows already drawn. Left alone, a list at its
    /// end jumps up by their height and eases back, so the message lists take this one commit at
    /// once. Never `Tx::instant`: that takes the motion of whatever else shares the frame.
    pub(super) fn saved_list_landing(&mut self, before: &ViewState, tx: &mut Tx) {
        if before.saved_arrived != self.view.saved_arrived {
            self.open.saved_landing = true;
            // Another workspace may be shown by the time the frame is out.
            let (team, win) = (self.view.team_id.clone(), self.win_id());
            tx.after_presented(move |s: &mut State, _, _| s.saved_list_landed(&team, win));
        }
    }

    fn saved_list_landed(&mut self, team: &str, id: WinId) {
        let ws = self.workspaces.iter_mut().find(|w| w.view.team_id == team);
        let Some(ui) = ws.map(|w| &mut w.ui) else {
            return;
        };
        let mut wins = [&mut ui.win].into_iter().chain(&mut ui.others);
        if let Some(w) = wins.find(|w| w.id == id) {
            w.open.saved_landing = false;
        }
    }

    /// `list`, a message list of `pane`, as [`State::saved_list_landing`] has it.
    pub(super) fn landing(&self, pane: Pane, list: El) -> El {
        if self.conv_ui(pane).saved_landing {
            list.instant_changes()
        } else {
            list
        }
    }
}

/// When the "Pinned" line of the first row of `shown` came or went: the key of the row under
/// it, and how much taller that first row got.
pub(super) fn pin_line_moved(
    before: &ViewState,
    after: &ViewState,
    shown: &[String],
) -> Option<(String, f64)> {
    let first = shown
        .first()
        .filter(|_| before.selected == after.selected)?;
    let at = after.messages.iter().position(|m| m.ts == *first)?;
    let was = before.messages.iter().find(|m| m.ts == *first)?;
    let pinned = after.messages[at].pinned_by.is_some();
    let moved = was.pinned_by.is_some() != pinned;
    let below = after.messages.get(at + 1).filter(|_| moved)?;
    let taller = f64::from(SAVED_LABEL_H) * if pinned { 1.0 } else { -1.0 };
    Some((below.key().to_string(), taller))
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_core::{DemoWorkspace, Source};

    /// The demo's open conversation, and the same with its first row's saved state flipped.
    fn toggled() -> (ViewState, ViewState) {
        let source = Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        };
        let mut state = State::new(None, Some(source), chrono_tz::Tz::UTC);
        let started = std::time::Instant::now();
        while state.view_state().messages.is_empty() {
            assert!(started.elapsed().as_secs() < 20, "no demo messages");
            std::thread::yield_now();
            state.refresh();
        }
        let before = state.view_state().clone();
        let mut after = before.clone();
        let row = Arc::make_mut(&mut after.messages[0]);
        row.saved = !row.saved;
        (before, after)
    }

    /// Whether the toggle eases, with the saved list's (load ended, arrived) before and after.
    fn eases(was: (bool, bool), is: (bool, bool)) -> bool {
        let (mut before, mut after) = toggled();
        (before.saved_loaded, before.saved_arrived) = was;
        (after.saved_loaded, after.saved_arrived) = is;
        saved_toggled(&before, &after).is_some()
    }

    #[test]
    fn a_save_before_the_saved_list_has_loaded_eases() {
        assert!(eases((false, false), (false, false)));
    }

    #[test]
    fn the_saved_list_arriving_lands_at_once() {
        assert!(!eases((false, false), (true, true)));
    }

    #[test]
    fn the_saved_list_arriving_after_a_failed_load_lands_at_once() {
        assert!(!eases((true, false), (true, true)));
    }
}
