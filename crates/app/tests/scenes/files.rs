//! The Files view's filters: narrowed, the person picker, nothing found.

use super::shell::view_files;
use crate::support::{click, hover, info, press, type_text, wait};
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;

fn listed(s: &State) -> bool {
    let v = s.view_state();
    !v.files_bar.loading
        && (v.view.as_ref()).is_some_and(|d| d.state == slack_core::ViewStatus::Ready)
}

fn choose_snippets(rt: &mut Runtime<State>) {
    click(rt, "files-chip-type-open");
    click(rt, "files-type-snippets");
    wait(rt, "snippets", |s| {
        listed(s) && s.view_state().files_bar.kind.is_some()
    });
}

fn open_people(rt: &mut Runtime<State>) {
    click(rt, "files-chip-person-open");
    wait(rt, "people", |s| {
        (s.view_state().files_bar.people.as_ref()).is_some_and(|p| !p.options.is_empty())
    });
}

/// Snippets of one person.
pub fn filtered(rt: &mut Runtime<State>) {
    view_files(rt);
    choose_snippets(rt);
    open_people(rt);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "the person's", |s| {
        listed(s) && s.view_state().files_bar.person.is_some()
    });
}

pub fn picker(rt: &mut Runtime<State>) {
    view_files(rt);
    open_people(rt);
}

pub fn no_match(rt: &mut Runtime<State>) {
    view_files(rt);
    choose_snippets(rt);
    click(rt, "files-find");
    type_text(rt, "zzzqqqxxx");
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "nothing found", |s| {
        listed(s)
            && (s.view_state().view.as_ref())
                .is_some_and(|d| d.files().is_some_and(|f| f.is_empty()))
    });
}

/// The first file's row, the pointer on it.
fn first_row(rt: &mut Runtime<State>) -> String {
    view_files(rt);
    let files = rt
        .state
        .view_state()
        .view
        .as_ref()
        .unwrap()
        .files()
        .unwrap();
    let row = format!("file-row-{}", files[0].id);
    hover(rt, &row);
    row
}

pub fn menu(rt: &mut Runtime<State>) {
    let row = first_row(rt);
    click(rt, &format!("{row}-more"));
}

pub fn share(rt: &mut Runtime<State>) {
    let row = first_row(rt);
    click(rt, &format!("{row}-share"));
    wait(rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    let to = rt.state.view_state().forward_targets[1].id.clone();
    rt.click(&format!("forward-target-{to}"));
}

/// The "Files and links" tab of #general.
pub fn tab(rt: &mut Runtime<State>) {
    rt.state.open_channel("CDEMOGEN");
    wait(rt, "#general", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
            && !s.view_state().messages.is_empty()
    });
    click(rt, "header-tab-files");
    wait(rt, "the files and links", |s| {
        (s.view_state().channel_files.as_ref())
            .is_some_and(|f| f.status == slack_core::ViewStatus::Ready)
    });
}

/// Changes the tab's view, as core would publish it.
fn edit_tab(rt: &mut Runtime<State>, f: impl Fn(&mut slack_core::ChannelFilesView)) {
    rt.state
        .edit_view(|v| f(std::sync::Arc::make_mut(v.channel_files.as_mut().unwrap())));
}

pub fn tab_empty(rt: &mut Runtime<State>) {
    tab(rt);
    edit_tab(rt, |v| {
        v.rows.clear();
        v.more = false;
    });
}

pub fn tab_failed(rt: &mut Runtime<State>) {
    tab(rt);
    edit_tab(rt, |v| {
        v.rows
            .retain(|r| matches!(r, slack_core::ChannelFileRow::File(_)));
        v.links_error = Some("Couldn't load links.");
    });
}

/// The pointer on a link's row.
pub fn tab_hover(rt: &mut Runtime<State>) {
    tab(rt);
    let rows = &rt.state.view_state().channel_files.as_ref().unwrap().rows;
    let key = rows.iter().find_map(|r| match r {
        slack_core::ChannelFileRow::Link(l) => Some(format!("link-row-{}-{}", l.ts, l.url)),
        _ => None,
    });
    hover(rt, &key.expect("a link"));
}

/// #design, on your message with the picture and the zip.
fn own_files(rt: &mut Runtime<State>) -> String {
    rt.state.open_channel("CDEMODSN");
    let mine = |s: &State| {
        let rows = &s.view_state().messages;
        rows.iter()
            .find(|m| m.files.iter().any(|f| f.id == "FDEMO270F"))
            .map(|m| m.ts.clone())
    };
    wait(rt, "#design", |s| mine(s).is_some());
    let ts = mine(&rt.state).expect("yours");
    let to = ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(to));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    ts
}

/// The More menu with a "Delete ...'" item per file.
pub fn delete_menu(rt: &mut Runtime<State>) {
    own_files(rt);
    let r = info(rt, "file-FDEMO270F").expect("the card").rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
}

pub fn delete_confirm(rt: &mut Runtime<State>) {
    delete_menu(rt);
    click(rt, "menu-delete-file-FDEMO270I");
}

/// The confirm over the large view.
pub fn delete_confirm_viewer(rt: &mut Runtime<State>) {
    own_files(rt);
    let preview = "preview-FDEMO270I";
    hover(rt, preview);
    click(rt, preview);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    click(rt, "viewer-more");
    click(rt, "viewer-menu-delete");
}

/// A message left with nothing to show. No message of the demo's is only a file, so the view is
/// edited.
pub fn deleted_line(rt: &mut Runtime<State>) {
    let ts = own_files(rt);
    rt.state.edit_view(move |v| {
        let row = v.messages.iter_mut().find(|m| m.ts == ts).expect("the row");
        let row = std::sync::Arc::make_mut(row);
        row.files.clear();
        row.spans.clear();
        row.deleted_note = Some("This file was deleted.");
    });
}
