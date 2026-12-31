//! A row of a list of files and links (the Files view, the channel tab): what a press does (D4),
//! the Download, Share and More buttons on hover or keyboard focus, and the same menu on a
//! right-click. The caller draws the row; this makes it act. What cannot be done is disabled;
//! a link has no download at all.

use super::{
    State,
    clickable::{clickable, hover_action, waiting},
    file_delete::{self, AskedAt},
    files::REVEAL_LABEL,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    theme::*,
    views::files::file_row_key,
};
use rune::{El, PointerPress, Tx, col, row};
use rune_kit::Placement;
use slack_core::{Command, DownloadState, FileItem, FilesCommand, ImageViewer, LinkItem};
use std::{rc::Rc, time::Duration};

/// The surface key of the menu.
const MENU_KEY: &str = "row-actions-menu";

/// What a row lists.
pub(in crate::ui) enum Listed<'a> {
    /// `channel` is the conversation the list is of, for Jump to message; `None` in the Files
    /// view.
    File {
        file: &'a FileItem,
        channel: Option<&'a str>,
    },
    Link(&'a LinkItem),
}

type Run = Rc<dyn Fn(&mut State, &mut Tx)>;

/// What can be done with a row; `None` is impossible now.
struct Actions {
    /// What a screen reader says of the row.
    label: String,
    press: Option<Run>,
    open: Option<Run>,
    /// The download button's label and glyph; `None` for a link, which has no download items.
    download_look: Option<(&'static str, &'static rune::Icon)>,
    download: Option<Run>,
    /// The download runs: what starts it waits, and keeps the focus.
    waits: bool,
    /// The download button once there is a file: opens it.
    button_open: Option<Run>,
    reveal: Option<Run>,
    share: Option<Run>,
    copy: Option<Run>,
    /// Only a picture has the item.
    copy_image: Option<Run>,
    jump: Option<Run>,
    /// The browser page that edits your snippet.
    edit: Option<String>,
    /// The file's id and name, when it is yours.
    delete: Option<(String, String)>,
}

fn run(f: impl Fn(&mut State, &mut Tx) + 'static) -> Run {
    Rc::new(f)
}

fn send(command: Command) -> Run {
    run(move |s, _| s.command(command.clone()))
}

fn share(title: &'static str, url: &str, name: &str, row_key: &str) -> Run {
    let (url, name) = (url.to_string(), name.to_string());
    let row = row_key.to_string();
    run(move |s, tx| s.open_share(title, url.clone(), name.clone(), row.clone(), tx))
}

fn copy(url: &str) -> Run {
    let url = url.to_string();
    run(move |s, tx| s.copy_confirmed(url.clone(), "Link copied", tx))
}

/// What is known of `parts`, `sep` between.
pub(in crate::ui) fn joined(parts: &[&str], sep: &str) -> String {
    let known: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    known.join(sep)
}

fn file_actions(s: &State, f: &FileItem, channel: Option<&str>, row_key: &str) -> Actions {
    let vs = s.view_state();
    let state = vs.downloads.get(&f.id);
    let done = matches!(state, Some(DownloadState::Done));
    let can = vs.can_download;
    let open_saved = |reveal| {
        (done && can).then(|| {
            send(Command::Files(FilesCommand::OpenDownload {
                file_id: f.id.clone(),
                reveal,
            }))
        })
    };
    let download = (!done && !f.external && can && !matches!(state, Some(DownloadState::Running)))
        .then(|| {
            send(Command::Files(FilesCommand::DownloadViewFile {
                id: f.id.clone(),
            }))
        });
    let viewer = ImageViewer::for_item(f).filter(|v| v.shows(vs.can_view_pdf));
    let viewer = viewer.map(|v| {
        let back = row_key.to_string();
        run(move |s, tx| s.open_listed_viewer(v.clone(), back.clone(), tx))
    });
    let browser = f.permalink.clone().filter(|_| f.external).map(|url| {
        let id = f.id.clone();
        run(move |s, tx| {
            s.looked_at(&id);
            let _ = tx.open_url(&url);
        })
    });
    let here = viewer.or(browser);
    let press = here.clone().or_else(|| match done {
        true => open_saved(false),
        false => download.clone(),
    });
    let download_look = match state {
        Some(DownloadState::Done) => ("Open downloaded file", &icons::OPEN),
        Some(DownloadState::Running) => ("Downloading", &icons::DOWNLOAD),
        Some(DownloadState::Failed) => ("Retry download", &icons::DOWNLOAD),
        None => ("Download", &icons::DOWNLOAD),
    };
    let says = match state {
        Some(DownloadState::Done) => "Downloaded",
        Some(DownloadState::Running) => "Downloading",
        Some(DownloadState::Failed) => "Download failed",
        None => "",
    };
    let jump = f.can_jump.then(|| {
        send(Command::Files(FilesCommand::Jump {
            id: f.id.clone(),
            channel: channel.map(str::to_string),
        }))
    });
    Actions {
        waits: can && matches!(state, Some(DownloadState::Running)),
        label: f.a11y_label(channel.is_none(), says),
        press,
        open: open_saved(false).or(here),
        download_look: Some(download_look),
        download,
        button_open: open_saved(false),
        reveal: open_saved(true),
        share: (f.permalink.as_deref()).map(|url| share("Share this file", url, &f.name, row_key)),
        copy: f.permalink.as_deref().map(copy),
        copy_image: f
            .copy
            .clone()
            .map(|image| run(move |s, tx| s.copy_image(image.clone(), tx))),
        jump,
        edit: f.edit_url.clone(),
        delete: f.can_delete.then(|| (f.id.clone(), f.name.clone())),
    }
}

fn link_actions(l: &LinkItem, row_key: &str) -> Actions {
    let url = l.url.clone();
    let follow = run(move |s, tx| s.follow_link(&url, tx));
    Actions {
        label: joined(&[&l.title, &l.host, &l.sender, &l.date_label], ", "),
        press: Some(follow.clone()),
        open: Some(follow),
        download_look: None,
        download: None,
        waits: false,
        button_open: None,
        reveal: None,
        share: Some(share("Share this link", &l.url, &l.title, row_key)),
        copy: Some(copy(&l.url)),
        copy_image: None,
        jump: Some(send(Command::JumpToMessage {
            channel: l.channel.clone(),
            ts: l.ts.clone(),
            thread_ts: l.thread_ts.clone(),
        })),
        edit: None,
        delete: None,
    }
}

fn menu(a: &Actions, anchor: Anchor, row_key: &str) -> Menu {
    let item = |key: &str, label: &str, run: &Option<Run>| {
        let item = Item::new(format!("row-action-{key}"), label);
        match run.clone() {
            Some(run) => item.on(move |s: &mut State, tx: &mut Tx| run(s, tx)),
            None => item,
        }
    };
    let mut items = vec![item("open", "Open", &a.open)];
    if a.download_look.is_some() {
        items.push(item("download", "Download", &a.download));
        items.push(item("reveal", REVEAL_LABEL, &a.reveal));
    }
    items.extend([
        Item::separator(),
        item("share", "Share", &a.share),
        item("copy", "Copy link", &a.copy),
    ]);
    if a.copy_image.is_some() {
        items.push(item("copy-image", "Copy image", &a.copy_image));
    }
    items.push(item("jump", "Jump to message", &a.jump));
    if let Some(url) = &a.edit {
        items.push(edit_item("row-action-edit", "Edit in browser", url.clone()));
    }
    if let Some((id, name)) = &a.delete {
        items.push(Item::separator());
        items.push(delete_item(id, name, row_key));
    }
    Menu::new(MENU_KEY, anchor, items).target(row_key)
}

/// "Edit in browser" for a snippet of yours.
pub(in crate::ui) fn edit_item(
    key: impl Into<String>,
    label: impl Into<String>,
    url: String,
) -> Item {
    Item::new(key.into(), label.into())
        .on(move |s: &mut State, tx: &mut Tx| s.follow_link(&url, tx))
}

fn delete_item(id: &str, name: &str, row_key: &str) -> Item {
    let at = AskedAt::Row(row_key.to_string());
    file_delete::item("row-action-delete", "Delete file", id, name, at)
}

/// A file of the search results, whose look `content` has its own press. Yours gets a More
/// button beside it, and a right-click, with "Delete file".
pub(in crate::ui) fn search_row(s: &State, f: &FileItem, content: El, t: &Theme) -> El {
    let key = file_row_key(&f.id);
    // The virtual list keys what this returns as its own row: the look keeps its key inside,
    // where the focus goes after a delete beside it.
    if !f.can_delete {
        return row()
            .key(item_key(&key))
            .w_full()
            .h(FILE_ROW_H)
            .child(content);
    }
    let menu = {
        let (id, name, key) = (f.id.clone(), f.name.clone(), key.clone());
        let edit = f.edit_url.clone();
        Rc::new(move |anchor| {
            let edit = edit.clone();
            let edit = edit.map(|url| edit_item("row-action-edit", "Edit in browser", url));
            let items = edit.into_iter().chain([delete_item(&id, &name, &key)]);
            Menu::new(MENU_KEY, anchor, items.collect::<Vec<_>>()).target(&key)
        })
    };
    let actions = format!("{key}-actions");
    let more = {
        let (menu, anchor) = (menu.clone(), actions.clone());
        move |s: &mut State, _: &mut Tx| {
            s.open_menu(menu(Anchor::Element {
                key: anchor.clone(),
                placement: Placement::BottomEnd,
                gap: MENU_GAP,
            }));
        }
    };
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let button = hover_action(
        format!("{key}-more"),
        "More actions",
        &icons::MORE,
        t,
        Some(more),
    );
    let mut bar = row()
        .key(actions)
        .role("group")
        .child(button.has_popup(rune::HasPopup::Menu))
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade);
    // Kept while its menu is open.
    if s.menu_target() == Some(key.as_str()) {
        bar = bar.group_opacity(1.0, 1.0);
    }
    row()
        .key(item_key(&key))
        .w_full()
        .h(FILE_ROW_H)
        .center_y()
        .hover_group()
        .on_secondary_press(move |s: &mut State, p: PointerPress, _: &mut Tx| {
            s.open_menu(menu(Anchor::Point(p.x, p.y)));
        })
        .child(col().grow(1.0).min_w(0.0).child(content))
        .child(col().pr(GUTTER).child(bar))
}

/// The key of the element [`row_with_actions`] returns: what a virtual list calls the row.
pub(in crate::ui) fn item_key(row_key: &str) -> String {
    format!("{row_key}-item")
}

/// `content` (the row's look, keyed `row_key`, `height` tall) with its press, its hover
/// buttons and its menu. The buttons lie over the row's right edge: what the row says there
/// fades out while its group is hovered, and while `State::menu_target` is `row_key`.
pub(in crate::ui) fn row_with_actions(
    s: &State,
    listed: Listed,
    row_key: &str,
    height: f32,
    content: El,
    t: &Theme,
) -> El {
    // What the menu shows is read when it opens, so it is current.
    let build = {
        let listed = match listed {
            Listed::File { file, channel } => {
                Owned::File(Box::new(file.clone()), channel.map(str::to_string))
            }
            Listed::Link(l) => Owned::Link(l.clone()),
        };
        let key = row_key.to_string();
        Rc::new(move |s: &State| match &listed {
            Owned::File(f, channel) => file_actions(s, f, channel.as_deref(), &key),
            Owned::Link(l) => link_actions(l, &key),
        })
    };
    let a = build(s);
    let press = a.press.clone();
    let main = clickable(
        content.role("button").label(a.label.clone()),
        t.row_hover,
        press.map(|run| move |s: &mut State, tx: &mut Tx| run(s, tx)),
    )
    .w_full();
    // A row whose press is its download.
    let main = match a.waits && a.press.is_none() {
        true => waiting(main.disabled(false)),
        false => main,
    };
    // The list is one Tab stop: Tab goes on from the focused row into its own actions.
    let here = s.row_actions_at.as_deref() == Some(row_key);
    let stop = move |b: El| {
        let b = b.focus_group_item(false);
        if here { b } else { b.tab_index(-1) }
    };
    let button = |slug: &str, label: &'static str, glyph, run: &Option<Run>| {
        stop(hover_action(
            format!("{row_key}-{slug}"),
            label,
            glyph,
            t,
            run.clone()
                .map(|run| move |s: &mut State, tx: &mut Tx| run(s, tx)),
        ))
    };
    let actions_key = format!("{row_key}-actions");
    let more = {
        let (build, key, anchor) = (build.clone(), row_key.to_string(), actions_key.clone());
        move |s: &mut State, _: &mut Tx| {
            let anchor = Anchor::Element {
                key: anchor.clone(),
                placement: Placement::BottomEnd,
                gap: MENU_GAP,
            };
            let menu = menu(&build(s), anchor, &key);
            s.open_menu(menu);
        }
    };
    let download = a.download_look.map(|(label, glyph)| {
        let run = a.button_open.as_ref().or(a.download.as_ref());
        let button = button("download", label, glyph, &run.cloned());
        match a.waits {
            true => waiting(button.disabled(false)),
            false => button,
        }
    });
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let mut bar = row()
        .key(actions_key)
        .padding(TOOLBAR_PAD)
        .radius(TOOLBAR_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        // A press on a disabled button must not press the row under it.
        .on_press(|_: &mut State| {})
        .role("group")
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
        .children(download)
        .child(button("share", "Share", &icons::FORWARD, &a.share))
        .child(stop(
            hover_action(
                format!("{row_key}-more"),
                "More actions",
                &icons::MORE,
                t,
                Some(more),
            )
            .has_popup(rune::HasPopup::Menu),
        ));
    // Kept while its menu is open.
    if s.menu_target() == Some(row_key) {
        bar = bar.group_opacity(1.0, 1.0);
    }
    let key = row_key.to_string();
    let within_key = key.clone();
    col()
        .key(item_key(row_key))
        .w_full()
        .h(height)
        .hover_group()
        .on_focus_within_change(move |s: &mut State, within, _: &mut Tx| {
            if within {
                s.row_actions_at = Some(within_key.clone());
            } else if s.row_actions_at.as_ref() == Some(&within_key) {
                s.row_actions_at = None;
            }
        })
        .on_secondary_press(move |s: &mut State, p: PointerPress, _: &mut Tx| {
            let menu = menu(&build(s), Anchor::Point(p.x, p.y), &key);
            s.open_menu(menu);
        })
        .child(main)
        .child(
            col()
                .pin(None, Some(0.0), Some(GUTTER), None)
                .h(height)
                .justify_center()
                .child(bar),
        )
}

/// [`Listed`] kept for the menu.
enum Owned {
    File(Box<FileItem>, Option<String>),
    Link(LinkItem),
}
