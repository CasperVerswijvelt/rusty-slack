//! "Bulk manage conversations" (sidebar-arrange T6): two checked, then its "Move to…" menu.

use super::shell::{sections_ready, wait};
use rune::Runtime;
use rusty_slack::ui::State;

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

pub fn checked(rt: &mut Runtime<State>) {
    sections_ready(rt);
    // The muted list comes with the first sync: the sidebar is whole.
    wait(rt, "the first sync", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        rows.any(|r| r.id == "CDEMORND" && r.muted)
    });
    click(rt, "sidebar-manage");
    click(rt, "manage-bulk");
    for id in ["CDEMODSN", "CDEMOANN"] {
        click(rt, &format!("bulk-row-{id}"));
    }
}

pub fn menu(rt: &mut Runtime<State>) {
    checked(rt);
    click(rt, "bulk-move");
}
