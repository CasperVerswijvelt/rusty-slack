//! The hover toolbar of a message row and its More menu (slack-ui.md "Message hover toolbar",
//! order per D20: three quick reactions, Add reaction, Reply in thread, Forward, Save, More).
//! The toolbar is built only for the row last hovered (`ConvUi::hover_msg`), the one hovered
//! before it (`ConvUi::hover_prev`, so it fades out), the focused row and a
//! row whose menu or picker is open, and shown by the row's hover group. It appears at once and
//! fades out over `Motion::SHORT`.

use super::toolbar_room::{off_edit, toolbar_top};
use super::{
    Pane, Slot, State,
    clickable::clickable,
    emoji_picker::Target,
    file_actions,
    file_delete::{self, AskedAt},
    files, icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    reactions,
    saving::{remind_items, save_item},
    theme::*,
};
use rune::{Color, El, Icon, Transition, Tx, icon, row};
use rune_kit::Placement;
use slack_core::shortcuts::MessageAction;
use slack_core::{Command, ComposerBar, CopyImage, MessageRow, copy_image_items, emoji_base};
use std::time::Duration;

/// Key of the More button of message `ts`.
pub(super) fn more_key(pane: Pane, ts: &str) -> String {
    format!("{}more-{ts}", pane.prefix())
}

/// The toolbar of row `m`, or `None` for a row that is not sent yet (or is being edited).
/// A quick reaction toggles that reaction, Add reaction opens the picker, Forward opens the
/// forward modal, Save toggles Later, More has Remind me, Copy link and, for yours, Edit and
/// Delete. A thread has no "Reply in thread".
pub(super) fn toolbar(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> Option<El> {
    let editing = s
        .editing
        .as_ref()
        .is_some_and(|e| e.pane == pane && e.ts == m.ts);
    if m.send_state != slack_core::SendState::Sent || editing {
        return None;
    }
    let ts = m.ts.clone();
    let picking = s.picker.as_ref().is_some_and(|p| p.is_for(pane, &ts));
    let open = s.menu_is_for(pane, &ts);
    if !s.has_toolbar(pane, &ts) {
        return None;
    }
    let pre = pane.prefix();
    let live = s.messages_change(pane);
    let base = |key: String, label: String| {
        row()
            .key(key)
            .role("button")
            .help(label.clone())
            .label(label)
            .size(TOOLBAR_BUTTON, TOOLBAR_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
    };
    let button = |key: String, label: &'static str, glyph: &'static Icon, ink: Color| {
        base(key, label.to_string()).child(icon(glyph, TOOLBAR_GLYPH).color(ink))
    };
    // An open menu or picker hangs from the toolbar, which then stays with its row.
    let top = match toolbar_top(s, m, pane) {
        None if open || picking => off_edit(s, &ts, pane, TOOLBAR_RISE),
        top => top?,
    };
    let mut group = row()
        .key(format!("{pre}actions-{ts}"))
        .role("toolbar")
        .label("Message actions")
        .pin(None, Some(-top), Some(TOOLBAR_RIGHT), None)
        // Not raised: it stays inside its row, under the composer, the suggestions, menus and
        // dialogs. The sticky day chip it reaches up into is painted over it (`day_chip`).
        .padding(TOOLBAR_PAD)
        .radius(TOOLBAR_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        // Shown by the row's hover; kept while its menu is open.
        .group_opacity(0.0, 1.0)
        .group_motion(
            Motion::fade(Motion::INSTANT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        );
    for (i, e) in s.view_state().quick_reactions.iter().enumerate() {
        // One you reacted with in another skin tone shows as yours, and a press takes that back.
        let theirs = m.own_reaction(&e.name);
        let mine = theirs.is_some();
        // The button stays itself when the skin tone changes.
        let plain = emoji_base(&e.name);
        let face = reactions::custom(s, e, TOOLBAR_GLYPH, &format!("quick-{ts}"), i)
            .unwrap_or_else(|| reactions::emoji(e, TOOLBAR_GLYPH, t.toolbar_glyph));
        let key = format!("{pre}quick-{ts}-{plain}");
        let b = base(key, format!("React with {plain}")).child(face);
        let (ts, name) = (ts.clone(), theirs.unwrap_or(&e.name).to_string());
        group = group.child(clickable(
            if mine { b.fill(t.reaction_own_fill) } else { b },
            t.hover_pane,
            live.then_some(move |s: &mut State| s.toggle_reaction(pane, &ts, &name)),
        ));
    }
    group = group.child(clickable(
        button(
            format!("{pre}react-{ts}"),
            "Add reaction",
            &icons::EMOJI_ADD,
            t.toolbar_glyph,
        ),
        t.hover_pane,
        live.then_some({
            let ts = ts.clone();
            move |s: &mut State, tx: &mut Tx| {
                let target = Target::Message {
                    pane,
                    ts: ts.clone(),
                };
                s.open_picker(target, format!("{}react-{ts}", pane.prefix()), tx)
            }
        }),
    ));
    if !pane.is_thread() {
        group = group.child(clickable(
            button(
                format!("reply-{ts}"),
                "Reply in thread",
                &icons::REPLY,
                t.toolbar_glyph,
            ),
            t.hover_pane,
            Some({
                // A broadcast reply opens its parent's thread.
                let root = m.thread_root().to_string();
                move |s: &mut State, tx: &mut Tx| match pane.is_card() {
                    true => s.open_card_box(pane, tx),
                    false => s.open_thread(pane, &root),
                }
            }),
        ));
    }
    group = group.child(clickable(
        button(
            format!("{pre}forward-{ts}"),
            "Forward message",
            &icons::FORWARD,
            t.toolbar_glyph,
        ),
        t.hover_pane,
        Some({
            let ts = ts.clone();
            move |s: &mut State, tx: &mut Tx| s.open_forward(pane, &ts, tx)
        }),
    ));
    let saved = m.saved;
    let (label, glyph) = if saved {
        ("Remove from Later", &icons::BOOKMARK_FILLED)
    } else {
        ("Save for later", &icons::BOOKMARK)
    };
    let ink = if saved { t.danger } else { t.toolbar_glyph };
    // The outline and the filled bookmark fade through each other over SHORT.
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let save = base(format!("{pre}save-{ts}"), label.to_string()).child(
        icon(glyph, TOOLBAR_GLYPH)
            .color(ink)
            .key(if saved { "saved" } else { "unsaved" })
            .transition(Transition::opacity())
            .transition_opacity_motion(fade, fade),
    );
    group = group.child(clickable(
        save,
        t.hover_pane,
        Some({
            let ts = ts.clone();
            move |s: &mut State| {
                let saved = s.is_saved(pane, &ts);
                if let Some(channel) = s.pane_channel(pane).map(str::to_string) {
                    s.toggle_save(&channel, &ts, saved);
                }
            }
        }),
    ));
    let more = button(more_key(pane, &ts), "More", &icons::MORE, t.toolbar_glyph)
        .has_popup(rune::HasPopup::Menu);
    // Pressed while its menu is open.
    let more = if open { more.fill(t.hover_pane) } else { more };
    group = group.child(clickable(
        more,
        t.hover_pane,
        Some({
            let ts = ts.clone();
            move |s: &mut State| {
                let anchor = Anchor::Element {
                    key: format!("{}actions-{ts}", pane.prefix()),
                    placement: Placement::BottomEnd,
                    gap: MENU_GAP - TOOLBAR_PAD,
                };
                s.open_message_menu(pane, &ts, anchor, None);
            }
        }),
    ));
    // It lies over the row above or below its own: the whole group, its padding too, is the
    // row's.
    group = group.on_hover_change_any(|_, tx: &mut Tx| tx.live_only());
    // Kept while its picker is open.
    if open || picking || s.is_message_focused(pane, &ts) {
        group = group.group_opacity(1.0, 1.0);
    }
    Some(group)
}

/// The row's named actions for a screen reader: what the keys do to it, under the menu's names.
pub(super) fn reader_actions(s: &State, m: &MessageRow, pane: Pane, mut line: El) -> El {
    let channel = s.pane_channel(pane).unwrap_or_default();
    let pin = s.view_state().pin_label(channel, m.pinned_by.is_some());
    let live = s.messages_change(pane);
    let all = files::download_all(s, m, pane).flatten().is_some();
    let mut actions = slack_core::row_actions(m, !pane.is_channel(), live, pin, all);
    if pane.is_card() {
        actions.insert(0, (MessageAction::OpenThread, "Reply in thread"));
    }
    for (action, label) in actions {
        let ts = m.ts.clone();
        line = line.a11y_action(
            format!("{action:?}"),
            label,
            move |s: &mut State, tx: &mut Tx| s.message_action(action, pane, &ts, tx),
        );
    }
    line
}

/// "Copy": the text selected when the menu opened.
fn copy_item(text: String) -> Item {
    Item::new("menu-copy", "Copy")
        .on(move |s: &mut State, tx: &mut Tx| s.copy_text(text.clone(), tx))
}

/// The More menu of message `ts`: Remind me about this and Save for later (Remove from Later when
/// saved), then Edit message and Delete message for your own. From More it is anchored to the
/// toolbar, so their right edges line up (the gap is the old one from the More button less the
/// toolbar padding); from a right-click it opens at the pointer.
fn more_menu(
    s: &State,
    pane: Pane,
    ts: &str,
    anchor: Anchor,
    copy: Option<String>,
    picture: Option<CopyImage>,
) -> Menu {
    let channel = s.pane_channel(pane).unwrap_or_default().to_string();
    let reminder = s.message_in(pane, ts).is_some_and(|m| m.reminder);
    let live = s.messages_change(pane);
    let all = s
        .message_in(pane, ts)
        .and_then(|m| files::download_all(s, m, pane));
    let mut items: Vec<Item> = copy.map(copy_item).into_iter().collect();
    // The clicked picture, else (from More and the keys) every picture of the message.
    let pictures = match picture {
        Some(image) => vec![("Copy image".to_string(), image)],
        None => (s.message_in(pane, ts))
            .map_or_else(Vec::new, |m| copy_image_items(m, s.settings.link_previews)),
    };
    items.extend(pictures.into_iter().enumerate().map(|(i, (label, image))| {
        let key = match i {
            0 => "menu-copy-image".to_string(),
            i => format!("menu-copy-image-{i}"),
        };
        Item::new(key, label).on(move |s: &mut State, tx: &mut Tx| s.copy_image(image.clone(), tx))
    }));
    items.extend([
        Item::new("menu-remind", "Remind me about this")
            .submenu(remind_items(s, &channel, ts, reminder)),
        save_item(&channel, ts, s.is_saved(pane, ts)),
        {
            let ts = ts.to_string();
            Item::new("menu-forward", "Forward message")
                .on(move |s: &mut State, tx: &mut Tx| s.open_forward(pane, &ts, tx))
        },
        {
            let ts = ts.to_string();
            Item::new("menu-copy-link", "Copy link")
                .on(move |s: &mut State, tx: &mut Tx| s.copy_link(pane, &ts, tx))
        },
        {
            let ts = ts.to_string();
            Item::new("menu-pin", s.pin_item_label(pane, &ts))
                .on_if(live, move |s, _| s.toggle_pin(pane, &ts))
        },
    ]);
    // A message of a thread, outside that thread's own window.
    let root = (s.message_in(pane, ts))
        .filter(|m| m.thread_ts.is_some() || m.reply_count > 0)
        .map(|m| m.thread_root().to_string())
        .filter(|root| s.window_thread() != Some(root));
    if let Some(root) = root {
        let channel = channel.clone();
        items.push(
            Item::new("menu-thread-window", "Open thread in new window")
                .on(move |s: &mut State, tx: &mut Tx| s.open_thread_window(&channel, &root, tx)),
        );
    }
    if let Some(command) = all {
        items.push(Item::new("menu-download-all", "Download all").on_if(
            command.is_some(),
            move |s, _| {
                if let Some(c) = &command {
                    s.command(c.clone());
                }
            },
        ));
    }
    if pane.is_channel() {
        let (channel, ts) = (channel.clone(), ts.to_string());
        items.push(
            Item::new("menu-unread", "Mark unread")
                .on(move |s: &mut State, _: &mut Tx| s.mark_unread(&channel, &ts)),
        );
    }
    let own: Vec<_> = s
        .message_in(pane, ts)
        .iter()
        .flat_map(|m| &m.files)
        .filter(|f| f.can_delete)
        .collect();
    let at = AskedAt::Message {
        pane,
        ts: ts.to_string(),
    };
    let delete_files: Vec<Item> = own
        .iter()
        .map(|f| {
            let label = match own.len() {
                1 => "Delete file".to_string(),
                _ => format!("Delete {}", f.name),
            };
            let key = format!("menu-delete-file-{}", f.id);
            file_delete::item(key, label, &f.id, &f.name, at.clone())
        })
        .collect();
    let edits: Vec<_> = s
        .message_in(pane, ts)
        .iter()
        .flat_map(|m| &m.files)
        .filter_map(|f| Some((f, f.edit_url.clone()?)))
        .collect();
    let several = edits.len() > 1;
    items.extend(edits.into_iter().map(|(f, url)| {
        let label = match several {
            false => "Edit in browser".to_string(),
            true => format!("Edit {} in browser", f.name),
        };
        file_actions::edit_item(format!("menu-edit-file-{}", f.id), label, url)
    }));
    let mine = s.message_in(pane, ts).filter(|m| m.is_own);
    if mine.is_none() && !delete_files.is_empty() {
        items.push(Item::separator());
    }
    if let Some(m) = mine {
        // A message with blocks the editor cannot hold stays whole: its Edit is disabled.
        let can_edit = m.edit_doc.is_some();
        let edit = {
            let ts = ts.to_string();
            move |s: &mut State, tx: &mut Tx| s.start_edit(pane, &ts, tx)
        };
        let delete = {
            let ts = ts.to_string();
            move |s: &mut State, tx: &mut Tx| {
                if let Some(channel) = s.pane_channel(pane).map(str::to_string) {
                    s.ask_delete(pane, channel, ts.clone(), tx);
                }
            }
        };
        items.push(Item::separator());
        items.push(Item::new("menu-edit", "Edit message").on_if(live && can_edit, edit));
        items.extend(delete_files);
        items.push(
            Item::new("menu-delete", "Delete message")
                .danger()
                .on_if(live, delete),
        );
    } else {
        items.extend(delete_files);
    }
    Menu::new("message-menu", anchor, items).owned_by(pane, ts)
}

impl State {
    /// Slack takes reactions, pins, edits and deletes in the conversation of `pane`. A thread
    /// pane that is closing still goes by its own.
    pub(super) fn messages_change(&self, pane: Pane) -> bool {
        match pane.slot {
            Slot::Channel => {
                (self.pane_channel(pane)).is_some_and(|c| !self.conv(pane).is_archived(c))
            }
            Slot::Thread => self.thread_shown(pane).is_some_and(|t| {
                let bar = t.composer_bar.as_ref();
                bar.and_then(ComposerBar::archived).is_none()
            }),
            Slot::Card(_) => {
                (self.pane_channel(pane)).is_some()
                    && self
                        .composer_bar(pane)
                        .and_then(ComposerBar::archived)
                        .is_none()
            }
        }
    }

    /// Opens the More menu of message `ts` of `pane`; `copy` is the selected text it offers to
    /// copy.
    pub(super) fn open_message_menu(
        &mut self,
        pane: Pane,
        ts: &str,
        anchor: Anchor,
        copy: Option<String>,
    ) {
        self.open_message_menu_on(pane, ts, anchor, copy, None);
    }

    /// [`State::open_message_menu`] after a click on a picture, which offers "Copy image".
    pub(super) fn open_message_menu_on(
        &mut self,
        pane: Pane,
        ts: &str,
        anchor: Anchor,
        copy: Option<String>,
        picture: Option<CopyImage>,
    ) {
        self.conv_ui_mut(pane).msg_focus = None;
        let menu = more_menu(self, pane, ts, anchor, copy, picture);
        self.open_menu(menu);
    }

    /// A right-click on a link of message `ts`: an address has a menu of its own, a mention is
    /// part of the message.
    pub(super) fn open_link_menu(
        &mut self,
        pane: Pane,
        ts: &str,
        url: &str,
        at: (f32, f32),
        tx: &Tx,
    ) {
        let anchor = Anchor::Point(at.0, at.1);
        let selected = super::right_click::selected(tx, pane, ts);
        if slack_core::is_mention_link(url) {
            return self.open_message_menu(pane, ts, anchor, selected);
        }
        let (open, copy) = (url.to_string(), url.to_string());
        let mut items: Vec<Item> = selected.map(copy_item).into_iter().collect();
        items.extend([
            Item::new("menu-link-open", "Open link")
                .on(move |s: &mut State, tx: &mut Tx| s.follow_link(&open, tx)),
            Item::new("menu-link-copy", "Copy link")
                .on(move |s: &mut State, tx: &mut Tx| s.copy_text(copy.clone(), tx)),
        ]);
        self.open_menu(Menu::new("link-menu", anchor, items).owned_by(pane, ts));
    }

    /// Copy link: the message's link (built by `slack_core::permalink`) on the clipboard, and a
    /// toast. A reply's link carries its thread.
    fn copy_link(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let (Some(channel), Some(m)) = (self.pane_channel(pane), self.message_in(pane, ts)) else {
            return;
        };
        let link = slack_core::permalink(
            &self.view.workspace_url,
            channel,
            ts,
            m.thread_ts.as_deref(),
        );
        self.copy_confirmed(link, "Link copied", tx);
    }

    /// `text` on the clipboard, and a toast saying so.
    pub(super) fn copy_confirmed(&mut self, text: String, toast: &str, tx: &mut Tx) {
        self.copy_text(text, tx);
        self.command(Command::ShowToast { text: toast.into() });
    }
}
