//! What empties a box, or changes a list from a menu, is said (docs/accessibility.md). A new such
//! command is one row of the table.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::Loadable;
use support::{click, demo_runtime_keys, hover, press, settle, type_text, wait, wait_synced};

type Step = fn(&mut Runtime<State>);

/// (command, what leads up to it, the press that does it, what is said then: the words end so).
const TABLE: &[(&str, Step, Step, &str)] = &[
    ("hide a header tab", tabs_dialog, hide_pins, "Pins hidden"),
    ("move a header tab", tabs_dialog, move_files, ", 3 of 3"),
    ("save as draft", draft_typed, save_draft, "Draft saved"),
    (
        "open a saved draft",
        draft_saved,
        open_draft,
        "Draft opened",
    ),
    ("add a recipient", person_found, enter, " added"),
    (
        "remove a recipient",
        person_added,
        remove_person,
        " removed",
    ),
    (
        "pick a forward destination",
        forwarding,
        pick_target,
        " chosen",
    ),
    ("unpick it", picked, unpick, " removed"),
    (
        "sidebar filter",
        manage_filter,
        unreads_item,
        "Showing unreads only",
    ),
    (
        "sidebar sort",
        manage_sort,
        recent_item,
        "Sorted by recent activity",
    ),
    (
        "muted conversations",
        manage,
        muted_item,
        "Muted conversations hidden",
    ),
    (
        "section filter",
        section_filter,
        mentions_item,
        "Showing mentions only",
    ),
    (
        "section sort",
        section_sort,
        section_recent,
        "Sorted by recent activity",
    ),
    (
        "section filter back to the sidebar's",
        section_filter,
        same_filter_item,
        "Showing all conversations",
    ),
    (
        "section sort back to the sidebar's",
        section_sort,
        same_sort_item,
        "Sorted alphabetically",
    ),
    ("add a person", member_found, pick_member, " added"),
    ("remove a person", member_picked, unpick_member, " removed"),
    ("hide a top item", top_menu, hide_item, " moved to More"),
    (
        "Unreads filter",
        unreads_filter_menu,
        unreads_filter_item,
        "Filter: ",
    ),
    (
        "Unreads sort",
        unreads_sort_menu,
        unreads_sort_item,
        "Sort: ",
    ),
];

#[test]
fn what_changes_the_screen_unasked_of_the_reader_is_said_once() {
    for (command, lead, act, said) in TABLE {
        let mut rt = demo_runtime_keys();
        rt.poll = Some(ui::poll);
        wait_synced(&mut rt);
        settle(&mut rt);
        lead(&mut rt);
        rt.take_announcements();
        act(&mut rt);
        let heard: Vec<String> = rt.take_announcements().into_iter().map(|a| a.0).collect();
        let fits = |h: &&String| match said.ends_with(": ") {
            true => h.starts_with(said),
            false => h.ends_with(said),
        };
        let count = heard.iter().filter(fits).count();
        assert_eq!(count, 1, "{command}: {said:?} in {heard:?}");
    }
}

/// A click and the frames its menu takes to show.
fn open(rt: &mut Runtime<State>, key: &str) {
    click(rt, key);
    settle(rt);
}

fn enter(rt: &mut Runtime<State>) {
    press(rt, Key::Enter, Mods::NONE);
}

fn draft_typed(rt: &mut Runtime<State>) {
    open(rt, "composer-input");
    type_text(rt, "later");
    open(rt, "composer-plus");
}

fn save_draft(rt: &mut Runtime<State>) {
    click(rt, "save-draft");
}

fn draft_saved(rt: &mut Runtime<State>) {
    draft_typed(rt);
    open(rt, "save-draft");
    let here = support::channel(rt);
    wait(rt, "the button", move |s| {
        s.view_state().saved_drafts.contains_key(&here)
    });
    settle(rt);
    open(rt, "composer-saved-drafts");
}

fn open_draft(rt: &mut Runtime<State>) {
    let drafts = &rt.state.view_state().saved_drafts[&support::channel(rt)];
    let id = drafts.items[0].id;
    click(rt, &format!("saved-draft-{id}"));
}

fn person_found(rt: &mut Runtime<State>) {
    press(rt, Key::Command('n'), Mods::CMD);
    settle(rt);
    type_text(rt, "gr");
    wait(rt, "the people", |s| !s.view_state().people.is_empty());
}

fn person_added(rt: &mut Runtime<State>) {
    person_found(rt);
    enter(rt);
    settle(rt);
}

fn remove_person(rt: &mut Runtime<State>) {
    let chips = rt.state.new_message_people().unwrap_or_default();
    click(rt, &format!("new-chip-remove-{}", chips[0]));
}

fn forwarding(rt: &mut Runtime<State>) {
    press(rt, Key::Up, Mods::SHIFT);
    press(rt, Key::Text("f".into()), Mods::NONE);
    wait(rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    settle(rt);
}

fn pick_target(rt: &mut Runtime<State>) {
    let id = rt.state.view_state().forward_targets[1].id.clone();
    click(rt, &format!("forward-target-{id}"));
}

fn picked(rt: &mut Runtime<State>) {
    forwarding(rt);
    pick_target(rt);
    settle(rt);
}

fn unpick(rt: &mut Runtime<State>) {
    click(rt, "forward-chip-remove");
}

fn tabs_dialog(rt: &mut Runtime<State>) {
    open(rt, "header-tab-add");
    open(rt, "header-edit-tabs");
}

fn hide_pins(rt: &mut Runtime<State>) {
    click(rt, "tabs-eye-pins");
}

fn move_files(rt: &mut Runtime<State>) {
    click(rt, "tabs-down-files");
}

fn manage(rt: &mut Runtime<State>) {
    open(rt, "sidebar-manage");
}

fn submenu(rt: &mut Runtime<State>, key: &str) {
    hover(rt, key);
    settle(rt);
}

fn manage_filter(rt: &mut Runtime<State>) {
    manage(rt);
    submenu(rt, "manage-filter");
}

fn unreads_item(rt: &mut Runtime<State>) {
    click(rt, "manage-filter-unreads");
}

fn manage_sort(rt: &mut Runtime<State>) {
    manage(rt);
    submenu(rt, "manage-sort");
}

fn recent_item(rt: &mut Runtime<State>) {
    click(rt, "manage-sort-recent");
}

fn muted_item(rt: &mut Runtime<State>) {
    click(rt, "manage-muted");
}

/// The menu of the Projects section.
fn section_menu(rt: &mut Runtime<State>) {
    rt.update(|_, tx| tx.focus("section-header-LDEMOPROJ".to_string(), true));
    rt.frame(1.0 / 60.0);
    press(rt, Key::ContextMenu, Mods::NONE);
    settle(rt);
}

fn section_filter(rt: &mut Runtime<State>) {
    section_menu(rt);
    submenu(rt, "section-menu-filter");
}

fn mentions_item(rt: &mut Runtime<State>) {
    click(rt, "section-menu-filter-mentions");
}

fn section_sort(rt: &mut Runtime<State>) {
    section_menu(rt);
    submenu(rt, "section-menu-sort");
}

fn section_recent(rt: &mut Runtime<State>) {
    click(rt, "section-menu-sort-recent");
}

fn top_menu(rt: &mut Runtime<State>) {
    rt.update(|_, tx| tx.focus("top-threads".to_string(), true));
    rt.frame(1.0 / 60.0);
    press(rt, Key::ContextMenu, Mods::NONE);
    settle(rt);
}

fn hide_item(rt: &mut Runtime<State>) {
    click(rt, "top-menu-hide");
}

fn unreads_view(rt: &mut Runtime<State>) {
    open(rt, "top-unreads");
    wait(rt, "the unreads", |s| s.view_state().view.is_some());
    settle(rt);
}

fn unreads_filter_menu(rt: &mut Runtime<State>) {
    unreads_view(rt);
    open(rt, "unreads-filter");
}

fn unreads_filter_item(rt: &mut Runtime<State>) {
    click(rt, "unreads-filter-1");
}

fn unreads_sort_menu(rt: &mut Runtime<State>) {
    unreads_view(rt);
    open(rt, "unreads-sort");
}

fn unreads_sort_item(rt: &mut Runtime<State>) {
    click(rt, "unreads-sort-1");
}

fn same_filter_item(rt: &mut Runtime<State>) {
    click(rt, "section-menu-filter-same");
}

fn same_sort_item(rt: &mut Runtime<State>) {
    click(rt, "section-menu-sort-same");
}

fn member_found(rt: &mut Runtime<State>) {
    open(rt, "CDEMORND");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    open(rt, "header-name");
    wait(rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    open(rt, "details-tab-members");
    wait(rt, "the members", |s| {
        let d = s.view_state().details.as_ref();
        d.is_some_and(|d| matches!(d.members, Loadable::Ready(_)))
    });
    open(rt, "details-add-people");
    type_text(rt, "a");
    wait(rt, "the people", |s| {
        s.view_state().add_people.iter().any(|p| !p.already_member)
    });
    settle(rt);
}

fn pick_member(rt: &mut Runtime<State>) {
    let people = &rt.state.view_state().add_people;
    let person = people.iter().find(|p| !p.already_member).unwrap();
    let id = person.person.id.clone();
    click(rt, &format!("add-people-person-{id}"));
}

fn member_picked(rt: &mut Runtime<State>) {
    member_found(rt);
    pick_member(rt);
    settle(rt);
}

fn unpick_member(rt: &mut Runtime<State>) {
    let picked = rt.state.add_people_picked().unwrap_or_default();
    click(rt, &format!("add-people-chip-remove-{}", picked[0]));
}
