//! The Files view's filters, search field, paging and states. Headless, on demo data.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, FileKind, FilesCommand, FilesFilter, ViewBody, ViewStatus};

use crate::support;
use support::{
    click, demo_runtime_keys, focused_key, has_key, has_text, press, settle, type_text, wait,
};

/// The rows of the shown filter are in.
fn listed(s: &State) -> bool {
    let v = s.view_state();
    !v.files_bar.loading
        && (v.view.as_ref()).is_some_and(|d| d.files().is_some() && d.state == ViewStatus::Ready)
}

fn files_view() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", listed);
    rt
}

fn files_sent(rt: &Runtime<State>) -> Vec<FilesCommand> {
    rt.state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::Files(f) => Some(f.clone()),
            _ => None,
        })
        .collect()
}

fn loads(rt: &Runtime<State>) -> usize {
    let sent = files_sent(rt);
    sent.iter()
        .filter(|c| matches!(c, FilesCommand::LoadMore))
        .count()
}

fn last_filter(rt: &Runtime<State>) -> (bool, FilesFilter) {
    files_sent(rt)
        .into_iter()
        .rev()
        .find_map(|c| match c {
            FilesCommand::Filter(f) => Some((false, f)),
            FilesCommand::FilterNow(f) => Some((true, f)),
            _ => None,
        })
        .expect("a filter")
}

fn choose_type(rt: &mut Runtime<State>, slug: &str) {
    click(rt, "files-chip-type-open");
    click(rt, &format!("files-type-{slug}"));
}

fn open_people(rt: &mut Runtime<State>) {
    click(rt, "files-chip-person-open");
    wait(rt, "people", |s| {
        (s.view_state().files_bar.people.as_ref()).is_some_and(|p| !p.options.is_empty())
    });
}

fn person(rt: &Runtime<State>, i: usize) -> String {
    let people = rt.state.view_state().files_bar.people.as_ref().unwrap();
    people.options[i].id.clone()
}

#[test]
fn a_type_then_a_person_send_the_filter() {
    let mut rt = files_view();
    choose_type(&mut rt, "snippets");
    let (_, f) = last_filter(&rt);
    assert_eq!((f.kind, f.person), (Some(FileKind::Snippets), None));
    open_people(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("files-pick-field"));
    let second = person(&rt, 1);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(!has_key(&rt, "files-picker"));
    let (_, f) = last_filter(&rt);
    assert_eq!((f.kind, f.person), (Some(FileKind::Snippets), Some(second)));
    wait(&mut rt, "the filtered list", |s| {
        listed(s) && s.view_state().files_bar.person.is_some()
    });
    assert!(has_key(&rt, "files-chip-person-clear"));
    click(&mut rt, "files-chip-person-clear");
    let (_, f) = last_filter(&rt);
    assert_eq!((f.kind, f.person), (Some(FileKind::Snippets), None));
}

#[test]
fn a_click_picks_a_person() {
    let mut rt = files_view();
    open_people(&mut rt);
    let first = person(&rt, 0);
    click(&mut rt, &format!("files-opt-{first}"));
    assert_eq!(last_filter(&rt).1.person, Some(first));
}

#[test]
fn typed_text_waits_and_return_runs_it_now() {
    let mut rt = files_view();
    click(&mut rt, "files-find");
    type_text(&mut rt, "log");
    let (now, f) = last_filter(&rt);
    assert_eq!((now, f.text.as_str()), (false, "log"));
    press(&mut rt, Key::Enter, Mods::NONE);
    let (now, f) = last_filter(&rt);
    assert_eq!((now, f.text.as_str()), (true, "log"));
}

#[test]
fn clear_filters_resets_type_and_text() {
    let mut rt = files_view();
    assert!(!has_key(&rt, "files-clear"));
    choose_type(&mut rt, "pdfs");
    click(&mut rt, "files-find");
    type_text(&mut rt, "a");
    wait(&mut rt, "active", |s| s.view_state().files_bar.active);
    click(&mut rt, "files-clear");
    assert_eq!(last_filter(&rt).1, FilesFilter::default());
    wait(&mut rt, "cleared", |s| !s.view_state().files_bar.active);
    click(&mut rt, "files-find");
    type_text(&mut rt, "b");
    assert_eq!(last_filter(&rt).1.text, "b", "the field was emptied");
}

#[test]
fn esc_closes_the_picker_then_clears_the_text() {
    let mut rt = files_view();
    click(&mut rt, "files-find");
    type_text(&mut rt, "log");
    open_people(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(!has_key(&rt, "files-picker"));
    assert_eq!(last_filter(&rt).1.text, "log");
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(last_filter(&rt).1.text, "");
    let sent = rt.state.sent_commands().len();
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.sent_commands().len(), sent);
    assert!(has_key(&rt, "files-find"), "still on Files");
}

#[test]
fn no_match_offers_to_clear_the_filters() {
    let mut rt = files_view();
    click(&mut rt, "files-find");
    type_text(&mut rt, "zzzqqqxxx");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "nothing found", |s| {
        listed(s)
            && (s.view_state().view.as_ref())
                .is_some_and(|d| d.files().is_some_and(|f| f.is_empty()))
    });
    assert!(has_text(&rt, "No files match"));
    click(&mut rt, "files-empty-clear");
    assert_eq!(last_filter(&rt).1, FilesFilter::default());
    wait(&mut rt, "all files", |s| {
        listed(s) && !s.view_state().files_bar.active
    });
    assert!(!has_text(&rt, "No files match"));
}

/// The list grown to `n` rows with one more page to load, as core would publish it.
fn many(rt: &mut Runtime<State>, n: usize) {
    rt.state.edit_view(|v| {
        let data = std::sync::Arc::make_mut(v.view.as_mut().unwrap());
        let ViewBody::Files(files) = &mut data.body else {
            panic!("not the Files view");
        };
        let first = files[0].clone();
        *files = (0..n)
            .map(|i| {
                let mut f = first.clone();
                f.id = format!("F{i}");
                f
            })
            .collect();
        v.files_bar.has_more = true;
    });
    rt.invalidate();
    settle(rt);
}

fn scroll_to_end(rt: &mut Runtime<State>) {
    let end = rt.scroll_max_f64("view-list").unwrap().1;
    rt.update(|_, tx| tx.scroll_to_instant("view-list", 0.0, end as f32));
    rt.settle_all();
    settle(rt);
}

#[test]
fn the_next_page_loads_as_the_end_comes_near() {
    let mut rt = files_view();
    many(&mut rt, 80);
    assert_eq!(loads(&rt), 0);
    scroll_to_end(&mut rt);
    assert!(loads(&rt) > 0);
}

#[test]
fn a_failed_page_waits_for_retry() {
    let mut rt = files_view();
    many(&mut rt, 80);
    rt.state
        .edit_view(|v| v.files_bar.more_error = Some("No connection".into()));
    rt.invalidate();
    settle(&mut rt);
    scroll_to_end(&mut rt);
    assert_eq!(loads(&rt), 0);
    assert!(has_text(&rt, "No connection"));
    click(&mut rt, "files-retry");
    assert_eq!(loads(&rt), 1);
}
