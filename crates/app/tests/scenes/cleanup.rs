//! "Clean up your channel list": two picked, then the confirm of leaving them.

use super::shell::{sections_ready, wait};
use rune::Runtime;
use rusty_slack::ui::State;

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

pub fn checked(rt: &mut Runtime<State>) {
    sections_ready(rt);
    click(rt, "sidebar-manage");
    click(rt, "manage-cleanup");
    wait(rt, "the channels", |s| s.view_state().cleanup.is_some());
    rt.frame(1.0 / 60.0);
    for id in ["CDEMOOLD1", "CDEMOOLD2"] {
        click(rt, &format!("cleanup-row-{id}"));
    }
}

pub fn confirm(rt: &mut Runtime<State>) {
    checked(rt);
    click(rt, "cleanup-leave");
}
