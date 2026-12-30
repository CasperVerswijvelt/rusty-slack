//! Find in section, the alt text question, recently viewed files and the unread sections.

use super::shell::sections_ready;
use rune::Runtime;
use rusty_slack::ui::State;

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

pub fn section_find(rt: &mut Runtime<State>) {
    sections_ready(rt);
    click(rt, "section-find-LDEMOCHAN");
}
