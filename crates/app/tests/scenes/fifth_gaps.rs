//! Find in section, the alt text question, recently viewed files and the unread sections.

use super::pending_files;
use super::shell::sections_ready;
use super::snippet_dialog;
use super::support::{hover, open_tab, press, settle, wait};
use super::unreads::view_unreads;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

pub fn section_find(rt: &mut Runtime<State>) {
    sections_ready(rt);
    click(rt, "section-find-LDEMOCHAN");
}

/// Unreads limited to one sidebar section, with the menu open over it.
pub fn unread_sections(rt: &mut Runtime<State>) {
    view_unreads(rt);
    click(rt, "unreads-sections");
    click(rt, "unreads-sections-1");
    wait(rt, "one section", unreads_ready_some);
    click(rt, "unreads-sections");
}

fn unreads_ready_some(s: &State) -> bool {
    let d = s.view_state().view.as_ref();
    let list = d.and_then(|d| d.unread_list());
    list.is_some_and(|l| l.sections.iter().any(|c| c.on))
        && d.is_some_and(|d| (d.unreads().iter()).all(|g| g.state == slack_core::ViewStatus::Ready))
}

/// "Add people" after a list was pasted: two picked, two left over and a member named.
pub fn add_people_pasted(rt: &mut Runtime<State>) {
    click(rt, "CDEMOENG");
    wait(rt, "#engineering", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    click(rt, "header-name");
    wait(rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    settle(rt);
    click(rt, "details-tab-members");
    settle(rt);
    click(rt, "details-add-people");
    rt.paste("ken@example.com; Maggie\ngrace, nobody@example.com");
    rt.frame(1.0 / 60.0);
    wait(rt, "looked up", |s| {
        s.view_state().add_people_many.is_some()
    });
    rt.update(|s, tx| s.wake_refresh(tx, false));
    settle(rt);
}

/// The menu of your own snippet, with "Edit in browser".
pub fn snippet_edit_menu(rt: &mut Runtime<State>) {
    snippet_dialog::filled(rt);
    click(rt, "snippet-create");
    let own = |s: &State| {
        let rows = &s.view_state().messages;
        rows.iter()
            .rev()
            .find(|m| m.files.iter().any(|f| f.edit_url.is_some()))
            .map(|m| m.ts.clone())
    };
    wait(rt, "the snippet", |s| own(s).is_some());
    let ts = own(&rt.state).expect("waited for");
    rt.update(|s, tx| s.wake_refresh(tx, false));
    settle(rt);
    hover(rt, &ts);
    click(rt, &format!("more-{ts}"));
    settle(rt);
}

/// The Files view with files looked at before.
pub fn files_recent(rt: &mut Runtime<State>) {
    rt.state.demo_looked_files();
    open_tab(rt, "Files");
    wait(rt, "recently viewed", |s| {
        let v = s.view_state();
        !v.files_bar.loading
            && !v.files_bar.loading_more
            && (v.view.as_ref()).is_some_and(|d| d.files().is_some_and(|f| !f.is_empty()))
    });
}

/// Pictures, one without a description, sent with the reminder on.
pub fn alt_reminder(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    click(rt, "prefs-nav-messages");
    settle(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-alt-reminder"));
    settle(rt);
    click(rt, "prefs-alt-reminder");
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
    pending_files::tiles(rt);
    click(rt, "composer-input");
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
}
