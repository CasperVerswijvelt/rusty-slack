//! The hover toolbar of a message row and its More menu (slack-ui.md "Message hover toolbar",
//! order per D20: three quick reactions, Add reaction, Reply in thread, Forward, Save, More).
//! The toolbar is built only for the row last hovered (`ConvUi::hover_msg`), the one hovered
//! before it (`ConvUi::hover_prev`, so it fades out), the focused row and a
//! row whose menu or picker is open, and shown by the row's hover group. It appears at once and
//! fades out over `Motion::SHORT`.

use super::{
    Pane, Slot, State,
    clickable::clickable,
    day_chip,
    emoji_picker::Target,
    file_actions,
    file_delete::{self, AskedAt},
    files, icons,
    menu::{Anchor, Item, Menu},
    messages,
    motion::Motion,
    reactions, right_click,
    saving::{remind_items, save_item},
    theme::*,
    thread,
};
use rune::{Color, El, Icon, Transition, Tx, el, icon, row};
use rune_kit::Placement;
use slack_core::shortcuts::MessageAction;
use slack_core::{
    Block, Command, ComposerBar, CopyImage, MessageLayout, MessageRow, VSpan, copy_image_items,
    emoji_base,
};
use std::time::Duration;

const BAR_HEIGHT: f32 = TOOLBAR_BUTTON + 2.0 * TOOLBAR_PAD;

/// Key of the More button of message `ts`.
pub(super) fn more_key(pane: Pane, ts: &str) -> String {
    format!("{}more-{ts}", pane.prefix())
}

/// Where the rows that build a toolbar, the two message lists and their stuck day chips are on
/// screen, as their layout last reported. A row reports while its toolbar is placed by it
/// ([`State::toolbar_follows`]), so no reading here goes stale while it is used.
#[derive(Default)]
pub(super) struct Room {
    rows: Vec<(Pane, String, Block)>,
    /// The channel's list, then the thread's. The cards' are never reported.
    lists: [Option<Block>; 3],
    /// The pill last seen at the top of each list.
    chips: [Option<Block>; 3],
}

impl Room {
    fn row(&self, pane: Pane, ts: &str) -> Option<Block> {
        let mut rows = self.rows.iter();
        rows.find(|(p, t, _)| *p == pane && t == ts).map(|r| r.2)
    }
}

fn span(r: [f32; 4]) -> VSpan {
    VSpan {
        top: r[1],
        bottom: r[1] + r[3],
    }
}

fn block(r: [f32; 4]) -> Block {
    Block {
        x: [r[0], r[0] + r[2]],
        y: span(r),
    }
}

/// How far above its row's top the toolbar sits, negative for below it, or `None` for a compact
/// row that is out of sight. Where it would lie over the stuck day chip, or the next day's on
/// its way up, it drops below it. Beside an edited row it stays off the edit box.
pub(super) fn toolbar_top(s: &State, m: &MessageRow, pane: Pane) -> Option<f32> {
    chip_top(s, m, pane).map(|top| off_edit(s, &m.ts, pane, top))
}

/// `rise` of the toolbar of row `ts`, moved off the edit box of the row above or below it.
fn off_edit(s: &State, ts: &str, pane: Pane, rise: f32) -> f32 {
    let edit = s.editing.as_ref().filter(|e| e.pane == pane);
    let side = edit.zip(s.pane_info(pane)).and_then(|(e, p)| {
        slack_core::beside_edit(p.rows.iter().map(|r| r.ts.as_str()), ts, &e.ts)
    });
    let Some(side) = side else {
        return rise;
    };
    let row = s.conv_ui(pane).toolbar_room.row(pane, ts);
    let height = row.map(|r| r.y.bottom - r.y.top);
    slack_core::rise_off_edit(rise, side, height, BAR_HEIGHT, EDIT_BAND_PAD)
}

/// [`layout_top`], cleared of the day chips.
fn chip_top(s: &State, m: &MessageRow, pane: Pane) -> Option<f32> {
    let top = layout_top(s, m, pane)?;
    if !s.may_meet_chip(pane) {
        return Some(top);
    }
    let room = &s.conv_ui(pane).toolbar_room;
    let list = room.lists[pane.slot.at()];
    let known = room.row(pane, &m.ts).zip(room.chips[pane.slot.at()]);
    let Some(((row, chip), list)) = known.zip(list) else {
        return Some(top);
    };
    let ceiling = list.y.top
        + match pane.slot {
            Slot::Channel => s.unread_bar_cover(pane),
            Slot::Thread | Slot::Card(_) => 0.0,
        };
    // What is out of sight above the list, or under the unread bar, is cleared as a chip is.
    let above = Block {
        x: list.x,
        y: VSpan {
            top: f32::MIN,
            bottom: ceiling,
        },
    };
    let mut chips = vec![above, chip];
    if s.ends_day(pane, &m.ts) {
        // Its width is not known before it shows: as wide as any.
        let mid = (row.x[0] + row.x[1]) / 2.0;
        chips.push(Block {
            x: [
                mid - day_chip::MAX_PILL_W / 2.0,
                mid + day_chip::MAX_PILL_W / 2.0,
            ],
            y: slack_core::next_day_chip(
                row.y,
                day_chip::PILL_INSET,
                ceiling + day_chip::STUCK_PILL_TOP,
                day_chip::CLEAR_OF_CHIP - day_chip::STUCK_PILL_TOP,
            ),
        });
    }
    Some(slack_core::clear_of_chip(
        top,
        row.y,
        bar_x(s, pane, row.x[1]),
        BAR_HEIGHT,
        &chips,
        ceiling,
        s.list_floor(pane).unwrap_or(f32::MAX),
    ))
}

/// The strip under a row whose toolbar dropped away from it: the row's, so that the pointer
/// gets across to the toolbar.
pub(super) fn bridge(s: &State, m: &MessageRow, pane: Pane) -> Option<El> {
    let (rise, row) = (
        toolbar_top(s, m, pane)?,
        s.conv_ui(pane).toolbar_room.row(pane, &m.ts)?,
    );
    let gap = slack_core::bridge(rise, row.y, COMPACT_FOLLOW_PAD_Y)?;
    let [left, right] = bar_x(s, pane, row.x[1]);
    let from = row.y.bottom - row.y.top - COMPACT_FOLLOW_PAD_Y;
    Some(
        el().key(format!("{}bridge-{}", pane.prefix(), m.ts))
            .size(right - left, gap)
            .pin(None, Some(from), Some(TOOLBAR_RIGHT), None)
            .on_hover_change_any(|_, tx: &mut Tx| tx.live_only()),
    )
}

/// The left and right edge of the toolbar of a row that ends at `row_right`.
fn bar_x(s: &State, pane: Pane, row_right: f32) -> [f32; 2] {
    // Its buttons: the quick reactions, React, Forward, Save, More, and Reply in the channel.
    let buttons = s.view_state().quick_reactions.len() + 4 + usize::from(pane.is_channel());
    let right = row_right - TOOLBAR_RIGHT;
    let width = buttons as f32 * TOOLBAR_BUTTON + 2.0 * TOOLBAR_PAD;
    [right - width, right]
}

/// Where the message layout puts the toolbar, the day chip aside.
fn layout_top(s: &State, m: &MessageRow, pane: Pane) -> Option<f32> {
    if s.settings.layout == MessageLayout::Clean {
        // A continuation row has no header line to overlap, so the group sits higher.
        return Some(if m.show_header {
            TOOLBAR_TOP
        } else {
            TOOLBAR_TOP_CONTINUATION
        });
    }
    let list = s.conv_ui(pane).toolbar_room.lists[pane.slot.at()];
    let row = s.conv_ui(pane).toolbar_room.row(pane, &m.ts);
    let Some((row, list)) = row.zip(list) else {
        return Some(TOOLBAR_RISE);
    };
    // The unread bar lies over the channel list's top, the message box over a list's bottom.
    let cover = match pane.slot {
        Slot::Channel => s.unread_bar_cover(pane),
        Slot::Thread | Slot::Card(_) => 0.0,
    };
    let area = VSpan {
        top: list.y.top + cover,
        bottom: list.y.bottom - COMPOSER_OVERLAP,
    };
    slack_core::toolbar_rise(row.y, area, BAR_HEIGHT, TOOLBAR_RISE, COMPACT_FOLLOW_PAD_Y)
}

impl State {
    /// Whether `pane` is so narrow that a toolbar and the stuck day chip can overlap across. A
    /// row spans its list.
    fn may_meet_chip(&self, pane: Pane) -> bool {
        let room = &self.conv_ui(pane).toolbar_room;
        room.lists[pane.slot.at()].is_some_and(|l| {
            slack_core::may_meet_chip(bar_x(self, pane, l.x[1]), l.x, day_chip::MAX_PILL_W)
        })
    }

    /// Whether the toolbar of a row of `pane` is placed by where the row is, which the row then
    /// reports. A row that reports runs the view once as scrolling unmounts it, so in a wide
    /// pane of the clean layout none does.
    pub(super) fn toolbar_follows(&self, pane: Pane) -> bool {
        // A card's toolbar sits where its row does: its title is room enough above.
        !pane.is_card()
            && (self.settings.layout != MessageLayout::Clean || self.may_meet_chip(pane))
    }

    /// The pointer came onto a row, which now builds its toolbar. The toolbar is placed by where
    /// the row is, read here for the first frame and then told by the row.
    pub(super) fn hover_row(&mut self, pane: Pane, ts: String, tx: &mut Tx) {
        if self
            .conv_ui(pane)
            .hover_msg
            .as_ref()
            .is_some_and(|(p, t)| (*p, t) == (pane, &ts))
        {
            return;
        }
        let list = match pane.slot {
            Slot::Channel => messages::LIST_KEY.to_string(),
            Slot::Thread => self
                .thread_shown(pane)
                .map(|t| thread::list_key(&t.root_ts))
                .unwrap_or_default(),
            Slot::Card(_) => String::new(),
        };
        let line = right_click::line_key(pane, &ts);
        tx.read_elements(move |s: &mut State, elements, _| {
            let find = |key: &str| {
                elements
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                    .map(|e| e.rect)
            };
            s.take_hover(pane, ts.clone());
            if let Some(list) = find(&list) {
                s.list_moved(pane, list);
            }
            if let Some(row) = find(&line) {
                s.put_row(pane, &ts, block(row));
            }
        });
    }

    fn take_hover(&mut self, pane: Pane, ts: String) {
        let ui = self.conv_ui_mut(pane);
        ui.hover_prev = ui.hover_msg.replace((pane, ts));
    }

    /// Whether the row of message `ts` builds its toolbar: hovered now or just before, focused,
    /// or with its menu or picker open. Every row building a hidden one costs about 40% of a
    /// scroll frame.
    pub(super) fn has_toolbar(&self, pane: Pane, ts: &str) -> bool {
        let ui = self.conv_ui(pane);
        let hovered = [&ui.hover_msg, &ui.hover_prev]
            .into_iter()
            .flatten()
            .any(|(p, t)| *p == pane && t == ts);
        hovered
            || self.is_message_focused(pane, ts)
            || self.menu_is_for(pane, ts)
            || self.picker.as_ref().is_some_and(|p| p.is_for(pane, ts))
    }

    fn put_row(&mut self, pane: Pane, ts: &str, row: Block) {
        let mut rows = std::mem::take(&mut self.conv_ui_mut(pane).toolbar_room.rows);
        rows.retain(|(p, t, _)| (*p, t.as_str()) != (pane, ts) && self.has_toolbar(*p, t));
        rows.push((pane, ts.to_string(), row));
        self.conv_ui_mut(pane).toolbar_room.rows = rows;
    }

    /// The row of message `ts`, one that builds a toolbar, is at `rect`: a scroll, a new message
    /// or a resize moved it. The view runs again only when that moves the toolbar.
    pub(super) fn row_moved(&mut self, pane: Pane, ts: &str, rect: [f32; 4], tx: &mut Tx) {
        if !self.has_toolbar(pane, ts) {
            return tx.live_only();
        }
        let before = self.toolbar_place_of(pane, ts);
        self.put_row(pane, ts, block(rect));
        if self.toolbar_place_of(pane, ts) == before {
            tx.live_only();
        }
    }

    /// The message list of `pane` is at `rect`.
    pub(super) fn list_moved(&mut self, pane: Pane, rect: [f32; 4]) {
        self.conv_ui_mut(pane).toolbar_room.lists[pane.slot.at()] = Some(block(rect));
    }

    /// A day chip's pill of `pane` is at `rect`. Only one at the list's top, stuck or being
    /// pushed off it, is kept. The view runs again only when that moves a toolbar.
    pub(super) fn chip_moved(&mut self, pane: Pane, rect: [f32; 4], tx: &mut Tx) {
        let cover = match pane.slot {
            Slot::Channel => self.unread_bar_cover(pane),
            Slot::Thread | Slot::Card(_) => 0.0,
        };
        let list = self.conv_ui(pane).toolbar_room.lists[pane.slot.at()];
        if list.is_none_or(|l| rect[1] > l.y.top + cover + day_chip::STUCK_PILL_TOP + 0.5) {
            return tx.live_only();
        }
        let tops = |s: &State| -> Vec<_> {
            let room = &s.conv_ui(pane).toolbar_room;
            let rows = room.rows.iter().filter(|r| r.0 == pane);
            rows.map(|r| s.toolbar_place_of(pane, &r.1)).collect()
        };
        let before = tops(self);
        self.conv_ui_mut(pane).toolbar_room.chips[pane.slot.at()] = Some(block(rect));
        if tops(self) == before {
            tx.live_only();
        }
    }

    /// What of a row decides how its toolbar is drawn: its rise, and below the row also the
    /// row's height, for the strip in between.
    fn toolbar_place_of(&self, pane: Pane, ts: &str) -> Option<(f32, f32)> {
        let rise = self
            .message_in(pane, ts)
            .and_then(|m| toolbar_top(self, m, pane))?;
        let row = self.conv_ui(pane).toolbar_room.row(pane, ts);
        let height = row.filter(|_| rise < 0.0).map(|r| r.y.bottom - r.y.top);
        Some((rise, height.unwrap_or_default()))
    }

    fn ends_day(&self, pane: Pane, ts: &str) -> bool {
        self.pane_info(pane)
            .is_some_and(|p| slack_core::ends_day(p.rows, ts))
    }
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
