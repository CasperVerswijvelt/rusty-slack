//! The bookmark menus: a chip's own, a folder's links, "+" and "More", and the question before a
//! removal. A menu closes when the bookmarks it was built from change (another client, or a new
//! bookmark getting Slack's id), so none lists or acts on one that is gone.

use super::{ADD_KEY, MORE_KEY, chip_key, open_link};
pub(super) use crate::ui::menu::Anchor;
use crate::ui::{
    Pane, State,
    channel_header::KEBAB_KEY,
    header_tabs::add_bookmark_items,
    icons,
    menu::{Item, Menu},
    modal::{self, Kind},
    theme::*,
};
use rune::{El, Tx};
use rune_kit::Placement;
use slack_core::{
    BookmarkCommand, BookmarkKind, BookmarkRow, Command, bookmark_find, bookmark_remove_title,
    bookmark_remove_words, bookmark_step, same_bookmarks,
};

/// The menu of one bookmark, the menu of a folder's links, "More" and "+".
const ITEM_MENU_KEY: &str = "bookmark-menu";
const FOLDER_MENU_KEY: &str = "bookmark-folder-menu";
const MORE_MENU_KEY: &str = "bookmark-more-menu";
const ADD_MENU_KEY: &str = "bookmark-add-menu";
const MENU_MAX_H: f32 = 320.0;
/// Key of the Remove button: focused on open, so Enter confirms.
const REMOVE_KEY: &str = "bookmark-remove-ok";

pub(in crate::ui) struct Removal {
    channel: String,
    id: String,
    title: &'static str,
    words: String,
}

fn under(key: String) -> Anchor {
    Anchor::Element {
        key,
        placement: Placement::BottomStart,
        gap: MENU_GAP,
    }
}

impl State {
    /// Slack takes changes of the open conversation's bookmarks.
    pub(in crate::ui) fn bookmarks_change(&self, pane: Pane) -> bool {
        let channel = self.conv(pane).selected.as_deref();
        channel.is_some_and(|c| !self.conv(pane).is_archived(c))
    }

    /// A press on a bookmark's chip: a folder opens its links, a link opens in the browser and
    /// anything else opens its own menu. `anchor` is the key the menu hangs from.
    pub(super) fn press_bookmark(&mut self, pane: Pane, id: &str, anchor: String, tx: &mut Tx) {
        let Some(b) = bookmark_find(&self.conv(pane).bookmarks, id) else {
            return;
        };
        match (b.kind, b.link.clone()) {
            (BookmarkKind::Folder, _) => self.open_folder_links(pane, id, under(anchor)),
            (_, Some(url)) => open_link(&url, tx),
            _ => self.open_bookmark_menu(pane, id, under(anchor)),
        }
    }

    /// The bookmark's own menu: what a right click opens.
    pub(super) fn open_bookmark_menu(&mut self, pane: Pane, id: &str, anchor: Anchor) {
        let rows = self.conv(pane).bookmarks.clone();
        let Some(b) = bookmark_find(&rows, id) else {
            return;
        };
        let folder = b.kind == BookmarkKind::Folder;
        let live = self.bookmarks_change(pane);
        let inside = !rows.iter().any(|r| r.id == id);
        let mut items = Vec::new();
        if let Some(url) = b.link.clone() {
            let copy = url.clone();
            items.push(
                Item::new("bookmark-open", "Open link")
                    .on(move |_: &mut State, tx: &mut Tx| open_link(&url, tx)),
            );
            items.push(Item::new("bookmark-copy", "Copy link").on(
                move |s: &mut State, tx: &mut Tx| s.copy_confirmed(copy.clone(), "Link copied", tx),
            ));
            items.push(Item::separator());
        }
        let edit = id.to_string();
        if b.editable {
            let label = if folder {
                "Rename folder"
            } else {
                "Edit bookmark"
            };
            items.push(
                Item::new("bookmark-edit", label)
                    .on_if(live, move |s, tx| s.open_edit_bookmark(pane, &edit, tx)),
            );
        }
        if folder {
            let into = id.to_string();
            items.push(
                Item::new("bookmark-add-in", "Add a bookmark").on_if(live, move |s, tx| {
                    s.open_add_bookmark(pane, Some(into.clone()), tx)
                }),
            );
        }
        // In a folder the bookmarks follow each other downwards.
        let words = if inside {
            ["Move up", "Move down"]
        } else {
            ["Move left", "Move right"]
        };
        let moves = [("bookmark-left", true), ("bookmark-right", false)];
        for ((key, back), label) in moves.into_iter().zip(words) {
            let item = Item::new(key, label);
            let order = live && self.view.switches.bookmark_order;
            let step = bookmark_step(&rows, id, back).filter(|_| order);
            items.push(match step {
                Some((anchor, side)) => {
                    let id = id.to_string();
                    item.on(move |s: &mut State, _: &mut Tx| {
                        s.send_bookmark(pane, |channel| BookmarkCommand::Move {
                            channel,
                            id: id.clone(),
                            anchor: anchor.clone(),
                            side,
                        })
                    })
                }
                None => item,
            });
        }
        items.push(Item::separator());
        let remove = id.to_string();
        let label = if folder {
            "Remove folder"
        } else {
            "Remove bookmark"
        };
        items.push(
            Item::new("bookmark-remove", label)
                .danger()
                .on_if(live, move |s, tx| s.ask_remove_bookmark(pane, &remove, tx)),
        );
        let keyed = matches!(anchor, Anchor::Element { .. });
        let mut menu = Menu::new(ITEM_MENU_KEY, anchor, items).target(id);
        if keyed {
            menu = menu.keyed();
        }
        self.open_bookmarks_menu(pane, menu);
    }

    /// The folder's links, with "Add a bookmark" at the end.
    fn open_folder_links(&mut self, pane: Pane, id: &str, anchor: Anchor) {
        let rows = self.conv(pane).bookmarks.clone();
        let Some(folder) = bookmark_find(&rows, id) else {
            return;
        };
        let mut items: Vec<Item> = folder
            .children
            .iter()
            .map(|b| listed(pane, b, format!("bookmark-folder-{}", b.id), None))
            .collect();
        if !items.is_empty() {
            items.push(Item::separator());
        }
        let into = id.to_string();
        items.push(
            Item::new("bookmark-folder-add", "Add a bookmark")
                .icon(&icons::PLUS_14)
                .on_if(self.bookmarks_change(pane), move |s, tx| {
                    s.open_add_bookmark(pane, Some(into.clone()), tx)
                }),
        );
        let menu = Menu::new(FOLDER_MENU_KEY, anchor, items).target(id);
        self.open_bookmarks_menu(pane, menu.max_height(MENU_MAX_H));
    }

    /// The "More" menu: the chips the bar hides, each opening as its chip does.
    pub(super) fn open_bookmark_more(&mut self, pane: Pane) {
        let rows = self.conv(pane).bookmarks.clone();
        let hidden = &rows[self.conv_ui(pane).bookmark_bar.visible(&rows)..];
        let items = hidden
            .iter()
            .map(|b| listed(pane, b, format!("bookmark-more-{}", b.id), Some(MORE_KEY)))
            .collect();
        let menu = Menu::new(MORE_MENU_KEY, under(MORE_KEY.into()), items);
        self.open_bookmarks_menu(pane, menu.max_height(MENU_MAX_H));
    }

    /// The header menu's way to the bookmarks while a low window folds their bar.
    pub(in crate::ui) fn folded_bookmarks_item(&self, pane: Pane) -> Option<Item> {
        let rows = &self.conv(pane).bookmarks;
        let items: Vec<Item> = rows
            .iter()
            .map(|b| {
                listed(
                    pane,
                    b,
                    format!("header-bookmark-{}", b.id),
                    Some(KEBAB_KEY),
                )
            })
            .collect();
        (!items.is_empty()).then(|| Item::new("header-menu-bookmarks", "Bookmarks").submenu(items))
    }

    pub(super) fn open_bookmark_add_menu(&mut self, pane: Pane) {
        let items = add_bookmark_items(pane, self.bookmarks_change(pane)).into();
        self.open_menu(Menu::new(ADD_MENU_KEY, under(ADD_KEY.into()), items));
    }

    fn open_bookmarks_menu(&mut self, pane: Pane, menu: Menu) {
        self.conv_ui_mut(pane).bookmark_bar.menu_from = Some(self.conv(pane).bookmarks.clone());
        self.open_menu(menu);
    }

    /// Sends what `command` builds for the open channel.
    fn send_bookmark(&mut self, pane: Pane, command: impl FnOnce(String) -> BookmarkCommand) {
        if let Some(channel) = self.conv(pane).selected.clone() {
            self.command(Command::Bookmark(command(channel)));
        }
    }

    fn ask_remove_bookmark(&mut self, pane: Pane, id: &str, tx: &mut Tx) {
        let Some(channel) = self.conv(pane).selected.clone() else {
            return;
        };
        let Some(b) = bookmark_find(&self.conv(pane).bookmarks, id) else {
            return;
        };
        self.open.bookmark_bar.confirm = Some(Removal {
            channel,
            id: b.id.clone(),
            title: bookmark_remove_title(b),
            words: bookmark_remove_words(b),
        });
        tx.focus(REMOVE_KEY, true);
    }

    fn cancel_bookmark_removal(&mut self) {
        self.open.bookmark_bar.confirm = None;
    }

    fn bookmark_removal_confirmed(&mut self) {
        if let Some(Removal { channel, id, .. }) = self.open.bookmark_bar.confirm.take() {
            self.command(Command::Bookmark(BookmarkCommand::Remove { channel, id }));
        }
    }

    /// A menu or question about bookmarks closes when what it is about changes under it.
    pub(in crate::ui) fn track_bookmarks(&mut self) {
        let same = self
            .open
            .bookmark_bar
            .menu_from
            .as_ref()
            .is_some_and(|from| same_bookmarks(from, &self.view.bookmarks));
        if !same {
            self.open.bookmark_bar.menu_from = None;
            for key in [ITEM_MENU_KEY, FOLDER_MENU_KEY, MORE_MENU_KEY] {
                self.close_menu_keyed(key);
            }
        }
        let gone = self.open.bookmark_bar.confirm.as_ref().is_some_and(|r| {
            self.view.selected.as_ref() != Some(&r.channel)
                || bookmark_find(&self.view.bookmarks, &r.id).is_none()
        });
        if gone {
            self.open.bookmark_bar.confirm = None;
        }
    }
}

/// A bookmark as an item of a folder or of "More": picking it does what its chip does, and a
/// right click or Shift+F10 opens its own menu. `from` is the chip the list hangs from; a
/// folder's links hang from the folder's.
fn listed(pane: Pane, b: &BookmarkRow, key: String, from: Option<&'static str>) -> Item {
    let glyph = match (b.kind, &b.link) {
        (BookmarkKind::Folder, _) => &icons::FOLDER_16,
        (_, Some(_)) => &icons::LINK_LINE,
        _ => &icons::FILE,
    };
    let (press, menu) = (b.id.clone(), b.id.clone());
    Item::new(key, b.title.clone())
        .icon(glyph)
        .on(move |s: &mut State, tx: &mut Tx| {
            let anchor = from.map_or_else(|| chip_key(&press), str::to_string);
            s.press_bookmark(pane, &press, anchor, tx)
        })
        .secondary(move |s: &mut State, anchor, _: &mut Tx| {
            s.open_bookmark_menu(pane, &menu, anchor)
        })
}

/// The removal question and its scrim, while asked.
pub(in crate::ui) fn confirm(s: &State, t: &Theme) -> Option<El> {
    let removal = s.open.bookmark_bar.confirm.as_ref()?;
    Some(
        modal::dialog(
            modal::Dialog {
                prefix: "bookmark-remove",
                title: removal.title.into(),
                body: modal::body_line(removal.words.clone(), t.text_strong),
                ok_key: REMOVE_KEY,
                ok_label: "Remove".into(),
                cancel_label: "Cancel".into(),
                ok_kind: Kind::Danger,
            },
            t,
            State::cancel_bookmark_removal,
            State::bookmark_removal_confirmed,
        )
        .on_mount(|_: &mut State, tx: &mut Tx| tx.focus(REMOVE_KEY, true)),
    )
}
