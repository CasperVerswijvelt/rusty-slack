//! The channel header (`docs/reference/channel-header.md`): a title row (star or the person's
//! avatar, name, topic, people, huddle, bell, search, menu) over a tabs row (Messages, Files and
//! links, Pins, "+"). `ViewState::header` decides what shows; this draws it. A control that cannot
//! work renders disabled.

use super::{
    Pane, State, avatar,
    clickable::{DISABLED, clickable},
    fit::measured,
    header_tabs::{self, TABS_ROW_H},
    icons, list_over,
    menu::{Anchor, Item, Menu},
    notify_menu::HEADER_BELL,
    section_menus::{leave_item, window_item},
    theme::*,
};
use rune::{El, Icon, IntoPressHandler, TextStyle, Tx, col, icon, row, text};
use rune_kit::Placement;
use slack_core::shortcuts::{self, Action, Platform, WindowAction};
use slack_core::{BellChoice, ChannelHeader, Command, ConvView, DetailsTab, TitleRoom};

// Pixels at 100%, measured 1:1 in `docs/reference/channel-header.md` (no `z()`).
const TITLE_ROW_H: f32 = 54.0;
/// Title row and tabs row; the divider under it is the pane's.
const HEADER_H: f32 = TITLE_ROW_H + TABS_ROW_H;
const PAD_LEFT: f32 = 20.0;
const PAD_RIGHT: f32 = 13.0;
const LEAD: f32 = 31.0;
const LEAD_RADIUS: f32 = 6.0;
const LEAD_GLYPH: f32 = 16.0;
const NAME_FONT: f32 = 18.0;
const NAME_PAD: f32 = 6.0;
const NAME_GAP: f32 = 6.0;
/// The private channel lock before the name.
const LOCK: f32 = 16.0;
const TOPIC_FONT: f32 = 14.0;
const TOPIC_GAP: f32 = 12.0;
/// How much faster the topic shrinks than the name when the pane narrows.
const TOPIC_SHRINK: f32 = 50.0;
/// The least the name keeps when the pane narrows (about "#firehose"); the controls give way after.
const NAME_MIN_W: f32 = 112.0;
const BUTTON: f32 = 32.0;
const BUTTON_GAP: f32 = 6.0;
const GLYPH: f32 = 20.0;
const FACE: f32 = 22.0;
const FACE_RADIUS: f32 = 5.0;
const FACE_PITCH: f32 = 18.0;
const COUNT_GAP: f32 = 10.0;
const COUNT_FONT: f32 = 14.0;

const AVATAR_KEY: &str = "header-avatar-button";
pub(super) const KEBAB_KEY: &str = "header-kebab";
const TITLE_ROW_KEY: &str = "header-title-row";
const NAME_KEY: &str = "header-name";
const NATURAL_KEY: &str = "header-name-natural";
const SHOWN_KEY: &str = "header-name-title";
/// What a status emoji after the name takes.
const STATUS_W: f32 = 26.0;
/// What the title row keeps besides the name's minimum and the controls: both paddings, the
/// lead, three gaps and the topic's margin (the topic itself shrinks to nothing).
const TITLE_FIXED: f32 = PAD_LEFT + PAD_RIGHT + LEAD + 3.0 * NAME_PAD + TOPIC_GAP;

/// The header of the message pane.
pub(super) fn header(s: &State, pane: Pane, t: &Theme) -> El {
    let c = s.conv(pane);
    let Some(h) = s.view_state().header_of(c) else {
        return row()
            .key("channel-header")
            .w_full()
            .h(HEADER_H)
            .center_y()
            .px(PAD_LEFT)
            .gap(NAME_PAD)
            .children(list_over::button(s, t))
            .child(
                text(c.channel_title.clone())
                    .font(TextStyle::new(NAME_FONT, 700.0))
                    .color(t.text_strong),
            );
    };
    let tabs = (!s.tabs_folded(pane)).then(|| header_tabs::tabs_row(s, pane, t));
    col()
        .key("channel-header")
        .w_full()
        .h(if tabs.is_some() {
            HEADER_H
        } else {
            TITLE_ROW_H
        })
        .child(title_row(s, pane, &h, t))
        .children(tabs)
}

fn title_row(s: &State, pane: Pane, h: &ChannelHeader, t: &Theme) -> El {
    let (room, controls) = controls(s, pane, h, t);
    let topic = (!h.topic.is_empty() && room.topic).then(|| {
        text(h.topic.clone())
            .key("header-topic")
            .font(TextStyle::new(TOPIC_FONT, 400.0))
            .color(t.text_secondary)
            .truncate()
    });
    measured(row(), TITLE_ROW_KEY)
        .w_full()
        .h(TITLE_ROW_H)
        .center_y()
        .pl(PAD_LEFT)
        .pr(PAD_RIGHT)
        .gap(NAME_PAD)
        .children(list_over::button(s, t))
        .child(lead(s, h, t))
        .child(name(s, h, t))
        // The topic gives way first: it shrinks far faster than the name, down to nothing, and
        // ends in an ellipsis before the controls on the right.
        .child(
            row()
                .grow(1.0)
                .shrink_by(TOPIC_SHRINK)
                .min_w(0.0)
                .ml(TOPIC_GAP)
                .children(topic),
        )
        .child(controls)
}

/// The controls on the right, in reading order. A pane too narrow for all of them builds only the
/// last ones that fit (people first to go), never fewer than the menu. The huddle button, which
/// does nothing, goes before any of them, and before the name is cut; the topic before it.
fn controls(s: &State, pane: Pane, h: &ChannelHeader, t: &Theme) -> (TitleRoom, El) {
    let mut all: Vec<(String, El)> = Vec::new();
    all.extend(people_button(s, h, t).map(|e| (people_key(h), e)));
    all.push(("header-huddle".into(), huddle_button(t)));
    all.extend(bell_button(s.conv(pane), pane, t).map(|e| (HEADER_BELL.into(), e)));
    all.push(("header-search".into(), search_button(t)));
    all.push((KEBAB_KEY.into(), kebab_button(pane, t)));
    let (room, shown) = shown_controls(s, pane, h);
    let bar = row().h(BUTTON).gap(BUTTON_GAP).center_y().children(
        all.into_iter()
            .filter(|c| shown.contains(&c.0))
            .map(|(k, e)| measured(e, k)),
    );
    (room, bar)
}

/// The people button's width follows its faces and the digits of its count, and a width is
/// kept while the button is left out: a key per shape, so another channel's is not borrowed.
fn people_key(h: &ChannelHeader) -> String {
    let digits = h.member_count.to_string().len();
    format!("header-people-{}-{digits}", h.faces.len())
}

/// The keys of the controls that have room, in reading order.
fn shown_controls(s: &State, pane: Pane, h: &ChannelHeader) -> (TitleRoom, Vec<String>) {
    let mut all: Vec<String> = Vec::new();
    all.extend((h.member_count > 0).then(|| people_key(h)));
    all.push("header-huddle".into());
    all.extend(s.conv(pane).bell.as_ref().map(|_| HEADER_BELL.into()));
    all.push("header-search".into());
    all.push(KEBAB_KEY.into());
    let row_w = s.fit.get(TITLE_ROW_KEY);
    let widths = all.iter().map(|c| s.fit.get(c) + BUTTON_GAP);
    let whole = widths.sum::<f32>() - BUTTON_GAP;
    // The button that shows the list takes its room before the name.
    let fixed = TITLE_FIXED
        + if s.list_hidden() {
            COMPOSE_BUTTON + NAME_PAD
        } else {
            0.0
        };
    let room = slack_core::title_room(row_w, fixed, name_room(s, h), whole);
    if !room.huddle {
        all.retain(|c| c != "header-huddle");
    }
    let name = match s.fit.get(NAME_KEY) {
        w if w > 0.0 => w.min(NAME_MIN_W),
        _ => NAME_MIN_W,
    };
    let avail = if row_w > 0.0 {
        (row_w - fixed - name).max(0.001)
    } else {
        0.0
    };
    let from_end: Vec<&str> = all.iter().rev().map(String::as_str).collect();
    let shown = s.fit.leading(&from_end, BUTTON_GAP, avail).max(1);
    let skip = all.len() - shown.min(all.len());
    (room, all.split_off(skip))
}

/// The width the name button needs to show the whole title, 0 before it is measured.
fn name_room(s: &State, h: &ChannelHeader) -> f32 {
    let lock = if h.private { LOCK + NAME_GAP } else { 0.0 };
    let status = if h.status.is_some() { STATUS_W } else { 0.0 };
    match s.fit.get(NATURAL_KEY) {
        w if w > 0.0 => w + lock + status + 2.0 * NAME_PAD,
        _ => 0.0,
    }
}

/// What stands before the name: the star of a channel, the person's avatar in a direct message.
fn lead(s: &State, h: &ChannelHeader, t: &Theme) -> El {
    if !h.is_channel {
        let tile = avatar::tile(
            s,
            h.avatar.as_ref(),
            h.tile.clone(),
            LEAD,
            LEAD_RADIUS,
            NAME_FONT - 4.0,
            (t.badge_text, t.badge_bg),
        );
        let dot = avatar::Dot {
            place: avatar::Place::Pane,
            size: HEADER_DOT,
            ring: 2.0,
            ring_color: t.pane_bg,
            away_ink: t.text_secondary,
        };
        let picture = avatar::with_presence(
            &format!("header-{}", h.id),
            tile.key("header-avatar"),
            LEAD,
            h.presence,
            dot,
            t,
        );
        return match &h.peer {
            Some(peer) => profile_button(s, peer, picture, t),
            None => picture,
        };
    }
    let starred = h.starred == Some(true);
    let (glyph, ink) = if starred {
        (&icons::STAR_FILLED_16, t.star_on)
    } else {
        (&icons::STAR_16, t.toolbar_glyph)
    };
    let (channel, now) = (h.id.clone(), starred);
    let action = h.starred.map(|_| {
        move |s: &mut State| {
            s.command(Command::SetStarred {
                channels: vec![channel.clone()],
                starred: !now,
            })
        }
    });
    let body = row()
        .key("header-star")
        .role("button")
        .label(if starred {
            "Unstar channel"
        } else {
            "Star channel"
        })
        .help(if starred {
            "Unstar channel"
        } else {
            "Star channel"
        })
        .size(LEAD, LEAD)
        .radius(LEAD_RADIUS)
        .center()
        .child(icon(glyph, LEAD_GLYPH).color(ink));
    let body = if starred {
        body.fill(t.highlight_yellow)
    } else {
        body
    };
    clickable(body, t.hover_pane, action)
}

/// The avatar of a direct message's person: a press opens their profile card.
fn profile_button(s: &State, peer: &str, picture: El, t: &Theme) -> El {
    let user = peer.to_string();
    let button = row()
        .key(AVATAR_KEY)
        .role("button")
        .label("View profile")
        .help("View profile")
        .radius(LEAD_RADIUS)
        .child(picture.a11y_hidden());
    clickable(
        super::profile::track(button, s, AVATAR_KEY),
        t.hover_pane,
        Some(move |s: &mut State| s.open_profile(&user, AVATAR_KEY.into())),
    )
}

/// The conversation's name: a button that opens its details (Cmd+Shift+I does the same). It keeps
/// `NAME_MIN_W` when the pane narrows, a short name only its own width.
fn name(s: &State, h: &ChannelHeader, t: &Theme) -> El {
    let font = TextStyle::new(NAME_FONT, 700.0);
    let title = text(h.title.clone())
        .font(font)
        .color(t.text_strong)
        .truncate();
    let title = measured(title, SHOWN_KEY);
    let shown = s.fit.get(SHOWN_KEY);
    let cut = shown > 0.0 && s.fit.get(NATURAL_KEY) - shown > 0.5;
    // The text's natural width, which the shown one (squeezed in a narrow pane) cannot tell.
    let natural = measured(
        text(h.title.clone())
            .key("header-name-natural")
            .a11y_hidden()
            .font(font)
            .absolute(0.0, 0.0)
            .opacity(0.0),
        NATURAL_KEY,
    );
    // 8 from the name, with the row's 6.
    let status = h
        .status
        .as_ref()
        .map(|c| super::profile::name_chip(s, c, "header-status".into(), t).ml(2.0))
        .map(El::a11y_hidden);
    let lock = h
        .private
        .then(|| icon(&icons::LOCK_16, LOCK).color(t.text_strong));
    let locked = if h.private { LOCK + NAME_GAP } else { 0.0 };
    // No minimum until the hidden text has a width: a first frame has none, and a measured one
    // follows the title on its own (a layout that moves less than half a point is not reported).
    let least = match s.fit.get(NATURAL_KEY) {
        w if w > 0.0 => (w + locked + 2.0 * NAME_PAD).min(NAME_MIN_W),
        _ => 0.0,
    };
    let button = row()
        .key(NAME_KEY)
        .role("button")
        .label(slack_core::details_label(
            &h.title,
            h.status.as_ref().map(|c| c.label.as_str()),
            h.private,
        ))
        .gap(NAME_GAP)
        .px(NAME_PAD)
        .py(3.0)
        .shrink()
        .min_w(least)
        .radius(MODAL_BUTTON_RADIUS)
        .center_y()
        .child(natural)
        .children(lock)
        .child(title)
        .children(status);
    // A cut name has its whole text in the tooltip.
    let button = if cut {
        button.help(h.title.clone())
    } else {
        button
            .help("Conversation details")
            .help_keys(shortcuts::keycaps(
                Platform::here(),
                Action::Window(WindowAction::Details),
            ))
    };
    clickable(
        measured(button, NAME_KEY),
        t.hover_pane,
        Some(|s: &mut State| s.open_details(DetailsTab::About)),
    )
    .press_on_return()
}

/// A 32 square glyph button.
fn glyph_button<M>(
    key: &str,
    label: &'static str,
    glyph: &'static Icon,
    action: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .size(BUTTON, BUTTON)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        action,
    )
}

/// The stack of faces and the count: opens the Members tab of the details.
fn people_button(s: &State, h: &ChannelHeader, t: &Theme) -> Option<El> {
    if h.member_count == 0 {
        return None;
    }
    let stack = if h.faces.is_empty() {
        row()
            .center()
            .child(icon(&icons::PEOPLE_20, GLYPH).color(t.toolbar_glyph))
    } else {
        row()
            .center_y()
            .children(h.faces.iter().enumerate().map(|(i, f)| {
                let face = avatar::tile(
                    s,
                    f.avatar.as_ref(),
                    f.tile.clone(),
                    FACE,
                    FACE_RADIUS,
                    FACE_RADIUS + 6.0,
                    (t.badge_text, t.badge_bg),
                );
                face.ml(if i == 0 { 0.0 } else { FACE_PITCH - FACE })
            }))
    };
    Some(clickable(
        row()
            .key("header-people")
            .role("button")
            .label(h.members_label())
            .h(BUTTON)
            .px(6.0)
            .gap(COUNT_GAP)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(stack)
            .child(
                text(h.member_count.to_string())
                    .font(TextStyle::new(COUNT_FONT, 400.0))
                    .color(t.text_secondary),
            ),
        t.hover_pane,
        Some(|s: &mut State| s.open_details(DetailsTab::Members)),
    ))
}

/// Huddles are not supported: disabled.
fn huddle_button(t: &Theme) -> El {
    clickable(
        row()
            .key("header-huddle")
            .role("button")
            .label("Huddle")
            .h(BUTTON)
            .px(3.0)
            .gap(8.0)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(icon(&icons::HEADSET_20, GLYPH).color(t.toolbar_glyph))
            .child(icon(&icons::CHEVRON_DOWN_16, 16.0).color(t.toolbar_glyph)),
        t.hover_pane,
        DISABLED,
    )
}

/// The bell: opens the conversation's notification menu. Shown once its bell is known.
fn bell_button(c: &ConvView, pane: Pane, t: &Theme) -> Option<El> {
    let bell = c.bell.as_ref()?;
    let said = slack_core::bell_label(bell.choice(), bell.temp_muted_until_label.as_deref());
    let glyph = match bell.choice() {
        BellChoice::AllNewPosts => &icons::BELL_20,
        BellChoice::JustMentions => &icons::BELL_AT_20,
        BellChoice::MuteAndHide => &icons::BELL_OFF_20,
    };
    let el = row()
        .key(HEADER_BELL)
        .role("button")
        .label(said)
        .help("Notifications")
        .has_popup(rune::HasPopup::Menu)
        .size(BUTTON, BUTTON)
        .radius(MODAL_BUTTON_RADIUS)
        .center()
        .child(icon(glyph, GLYPH).color(t.toolbar_glyph));
    let bell = clickable(
        el,
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.open_header_bell(pane, tx.by_keys())),
    );
    Some(bell.press_on_return())
}

/// Search in the conversation: the title bar field with `in:#name ` typed (Cmd+F does the same).
fn search_button(t: &Theme) -> El {
    glyph_button(
        "header-search",
        "Search in conversation",
        &icons::SEARCH_20,
        Some(|s: &mut State, tx: &mut rune::Tx| {
            s.focus_search(true, slack_core::MenuOpen::Click, tx);
        }),
        t,
    )
}

fn kebab_button(pane: Pane, t: &Theme) -> El {
    let more = clickable(
        row()
            .key(KEBAB_KEY)
            .role("button")
            .label("More")
            .help("More")
            .has_popup(rune::HasPopup::Menu)
            .size(BUTTON, BUTTON)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::KEBAB, GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.open_channel_menu(pane, tx.by_keys())),
    );
    more.press_on_return()
}

impl State {
    /// Where the header's bell menu hangs: the bell, or More when the pane is too narrow for it.
    pub(super) fn bell_anchor(&self, pane: Pane) -> &'static str {
        let header = self.view.header_of(self.conv(pane));
        let shows = |h| {
            shown_controls(self, pane, &h)
                .1
                .iter()
                .any(|k| k == HEADER_BELL)
        };
        if header.is_some_and(shows) {
            HEADER_BELL
        } else {
            KEBAB_KEY
        }
    }

    /// How wide the Pins popover can be: `wanted`, or the pane less the header's right padding
    /// (it hangs from the menu button at the pane's right edge when the tab is left out).
    pub(super) fn within_pane(&self, wanted: f32) -> f32 {
        match self.fit.get(TITLE_ROW_KEY) {
            w if w > 0.0 => wanted.min(w - PAD_RIGHT),
            _ => wanted,
        }
    }

    /// The kebab: details, mark as read, star, mute, copy, leave.
    fn open_channel_menu(&mut self, pane: Pane, by_key: bool) {
        let Some(h) = self.view.header_of(self.conv(pane)) else {
            return;
        };
        let mut items = vec![
            Item::new("header-menu-details", "Conversation details")
                .on(|s: &mut State, _: &mut Tx| s.open_details(DetailsTab::About)),
        ];
        // Its own window has it already.
        if self.in_main() {
            items.push(window_item("header-menu-window", &h.id));
        }
        items.extend(self.hidden_tab_items(pane));
        let view = self.view.clone();
        // None for a conversation the sidebar lacks, as one not joined.
        let shared = super::section_menus::find_row(&view, &h.id)
            .map(|(_, row)| self.shared_items("header-menu", row, &view));
        // A narrow pane drops these from the header: the menu has them then.
        let (_, shown) = shown_controls(self, pane, &h);
        if h.member_count > 0 && !shown.contains(&people_key(&h)) {
            items.push(
                Item::new("header-menu-members", h.members_label())
                    .on(|s: &mut State, _: &mut Tx| s.open_details(DetailsTab::Members)),
            );
        }
        if h.unread {
            let channel = h.id.clone();
            items.push(Item::new("header-menu-read", "Mark as read").on(
                move |s: &mut State, _: &mut Tx| {
                    s.command(Command::MarkRead {
                        channel: channel.clone(),
                    })
                },
            ));
        }
        // The sidebar row's menu's items, in its order.
        let (star, mute, copy) = match shared {
            Some(s) => (Some(s.star), s.mute.map(|m| m.0), Some(s.copy)),
            None => (None, None, None),
        };
        let mut own: Vec<Item> = star.into_iter().chain(mute).collect();
        if self.conv(pane).bell.is_some() && !shown.iter().any(|k| k == HEADER_BELL) {
            own.push(
                Item::new("header-menu-notifications", "Notifications")
                    .on(move |s: &mut State, tx: &mut Tx| s.open_header_bell(pane, tx.by_keys())),
            );
        }
        own.extend(copy);
        // Without any of them one separator is enough.
        if !own.is_empty() {
            items.push(Item::separator());
            items.extend(own);
        }
        if let Some(leave) = leave_item(
            "header-menu-leave",
            &h.id,
            h.is_channel,
            h.private,
            h.can_leave,
        ) {
            items.push(Item::separator());
            items.push(leave);
        }
        let anchor = Anchor::Element {
            key: KEBAB_KEY.into(),
            placement: Placement::BottomEnd,
            gap: MENU_GAP,
        };
        let menu = Menu::new("header-menu", anchor, items);
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }
}
