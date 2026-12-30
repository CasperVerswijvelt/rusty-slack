//! The rail's tabs and the order of the workspaces, as this computer's settings have them.

use crate::arrange::{Newcomer, Side, moved, remembered, stepped};
use crate::{RailTab, Settings};

/// A tab's row in Preferences > Navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavRow {
    pub tab: RailTab,
    pub shown: bool,
    /// Home stays on the rail.
    pub can_hide: bool,
    /// The row above, and below: where a one step move goes.
    pub up: Option<(RailTab, Side)>,
    pub down: Option<(RailTab, Side)>,
}

pub fn shown_tabs(s: &Settings) -> Vec<RailTab> {
    let mut tabs = s.rail_order.clone();
    tabs.retain(|t| !s.rail_hidden.contains(t));
    tabs
}

pub fn hidden_tabs(s: &Settings) -> Vec<RailTab> {
    let mut tabs = s.rail_order.clone();
    tabs.retain(|t| s.rail_hidden.contains(t));
    tabs
}

/// The rail's tabs and the ones under More, for a rail with `room` for items `item_h` high: the
/// shown tabs that fit whole beside More stay, Home always, and the rest join the hidden ones in
/// the rail's order. With no room for even Home and More nothing folds: the rail scrolls.
pub fn rail_split(s: &Settings, room: f32, item_h: f32) -> (Vec<RailTab>, Vec<RailTab>) {
    let mut kept = shown_tabs(s);
    // Half a point of room for rounding.
    let fit = ((room + 0.5) / item_h).max(0.0) as usize;
    if fit >= 2 && kept.len() >= fit {
        // One place is Home's and one More's.
        let mut others = fit - 2;
        kept.retain(|&t| {
            let stays = t == RailTab::Home || others > 0;
            if t != RailTab::Home {
                others = others.saturating_sub(1);
            }
            stays
        });
    }
    let mut under = s.rail_order.clone();
    under.retain(|t| !kept.contains(t));
    (kept, under)
}

/// How many rows of `row_h` the workspace tiles keep at least, in a rail whose tiles and tabs
/// share `room`: two (a tile and the add tile), or one where only that leaves whole Home and
/// More in sight.
pub fn rail_tile_rows(room: f32, row_h: f32, item_h: f32) -> usize {
    // Half a point of room for rounding, as `rail_split`.
    let items = |rows: f32| room + 0.5 - rows * row_h >= 2.0 * item_h;
    if !items(2.0) && items(1.0) { 1 } else { 2 }
}

pub fn set_tab_shown(s: &mut Settings, tab: RailTab, shown: bool) {
    s.rail_hidden.retain(|t| *t != tab);
    if !shown && tab != RailTab::Home {
        s.rail_hidden.push(tab);
    }
}

pub fn move_tab(s: &mut Settings, tab: RailTab, anchor: RailTab, side: Side) {
    s.rail_order = moved(&s.rail_order, &tab, &anchor, side);
}

/// Every tab, hidden ones too, in order.
pub fn nav_rows(s: &Settings) -> Vec<NavRow> {
    let order = &s.rail_order;
    let row = |&tab: &RailTab| NavRow {
        tab,
        shown: !s.rail_hidden.contains(&tab),
        can_hide: tab != RailTab::Home,
        up: stepped(order, &tab, true),
        down: stepped(order, &tab, false),
    };
    order.iter().map(row).collect()
}

/// The next shown tab, or the previous one, wrapping. `from` may be hidden.
pub fn step_tab(s: &Settings, from: RailTab, forward: bool) -> RailTab {
    let order = &s.rail_order;
    let n = order.len();
    let at = order.iter().position(|t| *t == from).unwrap_or(0);
    (1..=n)
        .map(|i| order[(at + if forward { i } else { n - i }) % n])
        .find(|t| !s.rail_hidden.contains(t))
        .unwrap_or(from)
}

/// The indices of `teams` in the rail's order. Ones the order does not know go last, as given.
pub fn ordered_workspaces(teams: &[String], s: &Settings) -> Vec<usize> {
    let rank = |i: &usize| {
        let at = s.workspace_order.iter().position(|t| *t == teams[*i]);
        at.unwrap_or(usize::MAX)
    };
    let mut at: Vec<usize> = (0..teams.len()).collect();
    at.sort_by_key(rank);
    at
}

/// Puts `team` next to `anchor`. `teams` are the ones on the rail, in its order.
pub fn move_workspace(s: &mut Settings, teams: &[String], team: &str, anchor: &str, side: Side) {
    let mut known = teams.to_vec();
    known.retain(|t| !t.is_empty());
    let order = remembered(&known, &s.workspace_order, Newcomer::Last);
    let next = moved(&order, &team.to_string(), &anchor.to_string(), side);
    if next != order {
        s.workspace_order = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RailTab::{Activity, Dms, Files, Home, Later};

    fn load(file: &str) -> Settings {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("settings.json"), file).unwrap();
        Settings::load(tmp.path())
    }

    fn teams(ids: &[&str]) -> Vec<String> {
        ids.iter().map(ToString::to_string).collect()
    }

    fn ordered<'a>(ids: &[&'a str], s: &Settings) -> Vec<&'a str> {
        let at = ordered_workspaces(&teams(ids), s);
        at.into_iter().map(|i| ids[i]).collect()
    }

    #[test]
    fn a_low_rail_folds_the_last_tabs_under_more_and_keeps_home() {
        let mut s = Settings {
            rail_order: vec![Dms, Home, Activity, Later, Files],
            rail_hidden: vec![Activity],
            ..Settings::default()
        };
        // Room for four tabs and More.
        let all = (vec![Dms, Home, Later, Files], vec![Activity]);
        assert_eq!(rail_split(&s, 500.0, 100.0), all);
        assert_eq!(rail_split(&s, 499.6, 100.0), all, "rounding");
        // The folded ones join the hidden one in the rail's order.
        assert_eq!(
            rail_split(&s, 499.0, 100.0),
            (vec![Dms, Home, Later], vec![Activity, Files])
        );
        // Home stays, wherever it stands.
        assert_eq!(
            rail_split(&s, 200.0, 100.0),
            (vec![Home], vec![Dms, Activity, Later, Files])
        );
        // Not even Home and More fit, or nothing is measured: the rail scrolls as before.
        assert_eq!(rail_split(&s, 199.0, 100.0), all);
        assert_eq!(rail_split(&s, -100.0, 100.0), all);
        // Home alone and More fit: nothing to fold.
        s.rail_hidden = vec![Dms, Activity, Later, Files];
        assert_eq!(rail_split(&s, 200.0, 100.0).0, [Home]);
    }

    #[test]
    fn the_tiles_give_up_a_row_for_home_and_more() {
        assert_eq!(rail_tile_rows(400.0, 50.0, 100.0), 2);
        assert_eq!(rail_tile_rows(299.6, 50.0, 100.0), 2, "rounding");
        assert_eq!(rail_tile_rows(299.0, 50.0, 100.0), 1);
        assert_eq!(rail_tile_rows(250.0, 50.0, 100.0), 1);
        // Nothing helps: the rail scrolls, the tiles as before.
        assert_eq!(rail_tile_rows(249.0, 50.0, 100.0), 2);
    }

    #[test]
    fn tab_lists_load_entry_by_entry() {
        let s = load(
            r#"{"rail_order":["files","inbox",7,"home","files","dms"],
                "rail_hidden":["home","later","later","nope"],
                "workspace_order":["T2","",3,"T1","T2"]}"#,
        );
        // Unknown and doubled entries go; a missing tab follows the one before it.
        assert_eq!(s.rail_order, [Files, Home, Dms, Activity, Later]);
        assert_eq!(s.rail_hidden, [Later]);
        assert_eq!(s.workspace_order, ["T2", "T1"]);
        let s = load(r#"{"rail_order":"home","rail_hidden":{},"zoom_percent":150}"#);
        assert_eq!(s.rail_order, [Home, Dms, Activity, Later, Files]);
        assert!(s.rail_hidden.is_empty() && s.zoom_percent == 150);
    }

    #[test]
    fn a_hidden_tab_leaves_the_rail_and_home_stays() {
        let mut s = Settings::default();
        set_tab_shown(&mut s, Activity, false);
        set_tab_shown(&mut s, Activity, false);
        set_tab_shown(&mut s, Home, false);
        assert_eq!(shown_tabs(&s), [Home, Dms, Later, Files]);
        assert_eq!(hidden_tabs(&s), [Activity]);
        set_tab_shown(&mut s, Activity, true);
        assert!(hidden_tabs(&s).is_empty());
    }

    #[test]
    fn home_moves_and_the_rows_know_their_neighbours() {
        let mut s = Settings::default();
        set_tab_shown(&mut s, Dms, false);
        move_tab(&mut s, Home, Dms, Side::After);
        assert_eq!(s.rail_order, [Dms, Home, Activity, Later, Files]);
        let rows = nav_rows(&s);
        assert_eq!((rows[0].tab, rows[0].shown, rows[0].up), (Dms, false, None));
        assert_eq!(rows[0].down, Some((Home, Side::After)));
        assert_eq!((rows[1].tab, rows[1].can_hide), (Home, false));
        assert_eq!(rows[4].down, None);
    }

    #[test]
    fn the_keys_step_through_the_shown_tabs_and_wrap() {
        let mut s = Settings::default();
        assert_eq!(step_tab(&s, Home, true), Dms);
        assert_eq!(step_tab(&s, Home, false), Files);
        set_tab_shown(&mut s, Dms, false);
        set_tab_shown(&mut s, Activity, false);
        assert_eq!(step_tab(&s, Home, true), Later);
        assert_eq!(step_tab(&s, Later, false), Home);
        // From a hidden open tab: the nearest shown one by the full order.
        assert_eq!(step_tab(&s, Dms, true), Later);
        assert_eq!(step_tab(&s, Activity, false), Home);
        move_tab(&mut s, Files, Home, Side::Before);
        assert_eq!(step_tab(&s, Home, false), Files);
    }

    #[test]
    fn workspaces_follow_the_saved_order_and_new_ones_go_last() {
        let mut s = Settings::default();
        assert_eq!(ordered(&["A", "B"], &s), ["A", "B"]);
        move_workspace(&mut s, &teams(&["A", "B", "C"]), "C", "A", Side::Before);
        assert_eq!(ordered(&["A", "B", "C"], &s), ["C", "A", "B"]);
        assert_eq!(ordered(&["", "D", "A", "C"], &s), ["C", "A", "", "D"]);
    }

    #[test]
    fn a_signed_out_workspace_keeps_its_place() {
        let mut s = Settings::default();
        move_workspace(&mut s, &teams(&["A", "B", "C"]), "B", "A", Side::Before);
        // B is signed out; the others move meanwhile.
        move_workspace(&mut s, &teams(&["A", "C", ""]), "C", "A", Side::Before);
        assert_eq!(ordered(&["A", "C", "B"], &s), ["B", "C", "A"]);
        assert!(s.workspace_order.iter().all(|t| !t.is_empty()));
    }

    #[test]
    fn a_move_that_changes_nothing_records_nothing() {
        let mut s = Settings::default();
        move_workspace(&mut s, &teams(&["A", "B"]), "A", "A", Side::Before);
        move_workspace(&mut s, &teams(&["A", "B"]), "A", "Z", Side::After);
        assert!(s.workspace_order.is_empty());
    }
}
