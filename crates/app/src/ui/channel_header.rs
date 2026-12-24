//! The channel header (`docs/reference/channel-header.md`): a title row (star or the person's
//! avatar, name, topic, people, huddle, bell, search, menu) over a tabs row (Messages, Files and
//! links, Pins, "+"). `ViewState::header` decides what shows; this draws it. A control that cannot
//! work renders disabled.

use super::{
    State, avatar,
    clickable::{DISABLED, clickable},
    fit::measured,
    icons,
    menu::{Anchor, Item, Menu},
    notify_menu::HEADER_BELL,
    pins,
    section_menus::leave_item,
    theme::*,
};
use rune::{El, Icon, IntoPressHandler, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::Placement;
use slack_core::shortcuts::{self, Action, Platform, WindowAction};
use slack_core::{BellChoice, ChannelHeader, Command, DetailsTab, ViewState};

// Pixels at 100%, measured 1:1 in `docs/reference/channel-header.md` (no `z()`).
const TITLE_ROW_H: f32 = 54.0;
const TABS_ROW_H: f32 = 41.0;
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
const TAB_PAD: f32 = 10.0;
const TAB_LEFT: f32 = 18.0;
const TAB_LABEL_GAP: f32 = 4.0;
const PLUS_GLYPH: f32 = 14.0;
const TAB_GAP: f32 = 4.0;
const TAB_GLYPH: f32 = 16.0;
const TAB_FONT: f32 = 14.5;
const UNDERLINE: f32 = 2.0;

const AVATAR_KEY: &str = "header-avatar-button";
const KEBAB_KEY: &str = "header-kebab";
const TAB_ADD_KEY: &str = "header-tab-add";
const TITLE_ROW_KEY: &str = "header-title-row";
const TABS_ROW_KEY: &str = "header-tabs-row";
const NAME_KEY: &str = "header-name";
const NATURAL_KEY: &str = "header-name-natural";
/// What the title row keeps besides the name's minimum and the controls: both paddings, the
/// lead, three gaps and the topic's margin (the topic itself shrinks to nothing).
const TITLE_FIXED: f32 = PAD_LEFT + PAD_RIGHT + LEAD + 3.0 * NAME_PAD + TOPIC_GAP;

/// The header of the message pane.
pub(super) fn header(s: &State, v: &ViewState, t: &Theme) -> El {
    let Some(h) = v.header() else {
        return row()
            .key("channel-header")
            .w_full()
            .h(HEADER_H)
            .center_y()
            .px(PAD_LEFT)
            .child(
                text(v.channel_title.clone())
                    .font(TextStyle::new(NAME_FONT, 700.0))
                    .color(t.text_strong),
            );
    };
    col()
        .key("channel-header")
        .w_full()
        .h(HEADER_H)
        .child(title_row(s, v, &h, t))
        .child(tabs_row(s, t))
}

fn title_row(s: &State, v: &ViewState, h: &ChannelHeader, t: &Theme) -> El {
    let topic = (!h.topic.is_empty()).then(|| {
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
        .child(controls(s, v, h, t))
}

/// The controls on the right, in reading order. A pane too narrow for all of them builds only the
/// last ones that fit (people first to go), never fewer than the menu.
fn controls(s: &State, v: &ViewState, h: &ChannelHeader, t: &Theme) -> El {
    let mut all: Vec<(String, El)> = Vec::new();
    // The people button's width follows its faces and the digits of its count, and a width is
    // kept while the button is left out: a key per shape, so another channel's is not borrowed.
    let people = format!(
        "header-people-{}-{}",
        h.faces.len(),
        h.member_count.to_string().len()
    );
    all.extend(people_button(s, h, t).map(|e| (people, e)));
    all.push(("header-huddle".into(), huddle_button(t)));
    all.extend(bell_button(v, t).map(|e| (HEADER_BELL.into(), e)));
    all.push(("header-search".into(), search_button(t)));
    all.push((KEBAB_KEY.into(), kebab_button(t)));
    let name = match s.fit.get(NAME_KEY) {
        w if w > 0.0 => w.min(NAME_MIN_W),
        _ => NAME_MIN_W,
    };
    let row_w = s.fit.get(TITLE_ROW_KEY);
    let avail = if row_w > 0.0 {
        (row_w - TITLE_FIXED - name).max(0.001)
    } else {
        0.0
    };
    let from_end: Vec<&str> = all.iter().rev().map(|c| c.0.as_str()).collect();
    let shown = s.fit.leading(&from_end, BUTTON_GAP, avail).max(1);
    let skip = all.len() - shown.min(all.len());
    row()
        .h(BUTTON)
        .gap(BUTTON_GAP)
        .center_y()
        .children(all.into_iter().skip(skip).map(|(k, e)| measured(e, k)))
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
        .child(picture);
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
    // The text's natural width, which the shown one (squeezed in a narrow pane) cannot tell.
    let natural = measured(
        text(h.title.clone())
            .key("header-name-natural")
            .font(font)
            .absolute(0.0, 0.0)
            .opacity(0.0),
        NATURAL_KEY,
    );
    // 8 from the name, with the row's 6.
    let status = h
        .status
        .as_ref()
        .map(|c| super::profile::name_chip(s, c, "header-status".into(), t).ml(2.0));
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
    clickable(
        measured(
            row()
                .key(NAME_KEY)
                .role("button")
                .label("Conversation details")
                .help("Conversation details")
                .help_keys(shortcuts::keycaps(
                    Platform::here(),
                    Action::Window(WindowAction::Details),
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
                .children(status),
            NAME_KEY,
        ),
        t.hover_pane,
        Some(|s: &mut State| s.open_details(DetailsTab::About)),
    )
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
            .label(format!("{} members", h.member_count))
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
fn bell_button(v: &ViewState, t: &Theme) -> Option<El> {
    let glyph = match v.bell.as_ref()?.choice() {
        BellChoice::AllNewPosts => &icons::BELL_20,
        BellChoice::JustMentions => &icons::BELL_AT_20,
        BellChoice::MuteAndHide => &icons::BELL_OFF_20,
    };
    let el = row()
        .key(HEADER_BELL)
        .role("button")
        .label("Notifications")
        .help("Notifications")
        .has_popup(rune::HasPopup::Menu)
        .size(BUTTON, BUTTON)
        .radius(MODAL_BUTTON_RADIUS)
        .center()
        .child(icon(glyph, GLYPH).color(t.toolbar_glyph));
    Some(clickable(
        el,
        t.hover_pane,
        Some(|s: &mut State| s.open_header_bell()),
    ))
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

fn kebab_button(t: &Theme) -> El {
    clickable(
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
        Some(|s: &mut State| s.open_channel_menu()),
    )
}

const TAB_KEYS: [&str; 4] = [
    "header-tab-messages",
    "header-tab-files",
    pins::BUTTON_KEY,
    TAB_ADD_KEY,
];

impl State {
    /// How many of the tabs (Messages, Files and links, Pins, "+") fit the pane: the rest are in
    /// the header menu. Messages always shows.
    fn tabs_shown(&self) -> usize {
        let w = self.fit.get(TABS_ROW_KEY);
        let avail = if w > 0.0 {
            (w - TAB_LEFT).max(0.001)
        } else {
            0.0
        };
        self.fit.leading(&TAB_KEYS, TAB_GAP, avail).max(1)
    }

    /// How wide the Pins popover can be: `wanted`, or the pane less the header's right padding
    /// (it hangs from the menu button at the pane's right edge when the tab is left out).
    pub(super) fn within_pane(&self, wanted: f32) -> f32 {
        match self.fit.get(TITLE_ROW_KEY) {
            w if w > 0.0 => wanted.min(w - PAD_RIGHT),
            _ => wanted,
        }
    }

    /// Where the Pins popover hangs: from the tab, else from the menu button.
    pub(super) fn pins_anchor(&self) -> (&'static str, Placement) {
        if self.tabs_shown() > 2 {
            (pins::BUTTON_KEY, Placement::BottomStart)
        } else {
            (KEBAB_KEY, Placement::BottomEnd)
        }
    }
}

fn tabs_row(s: &State, t: &Theme) -> El {
    let pins_open = s.pins_open.is_some();
    let pins = tab(
        pins::BUTTON_KEY,
        "Pins",
        &icons::PIN_16,
        false,
        Some(|s: &mut State, tx: &mut Tx| s.toggle_pins_popover(tx)),
        t,
    );
    let tabs = [
        tab(
            TAB_KEYS[0],
            "Messages",
            &icons::REPLY_16,
            true,
            Some(|s: &mut State| s.pins_open = None),
            t,
        ),
        // No per-channel file list is loaded.
        tab(
            TAB_KEYS[1],
            "Files and links",
            &icons::FILES_16,
            false,
            DISABLED,
            t,
        ),
        if pins_open {
            pins.fill(t.hover_pane)
        } else {
            pins
        },
        add_tab(t),
    ];
    // A narrow pane builds only the tabs that fit; Pins and "+" are then in the header menu.
    measured(row(), TABS_ROW_KEY)
        .w_full()
        .h(TABS_ROW_H)
        .pl(TAB_LEFT)
        .gap(TAB_GAP)
        .children(
            tabs.into_iter()
                .zip(TAB_KEYS)
                .take(s.tabs_shown())
                .map(|(e, k)| measured(e, k)),
        )
}

/// A tab: glyph and label, with the underline under the active one.
fn tab<M>(
    key: &str,
    label: &'static str,
    glyph: &'static Icon,
    active: bool,
    action: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    let ink = if active {
        t.text_strong
    } else {
        t.text_secondary
    };
    let weight = if active { 700.0 } else { 600.0 };
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .h(TABS_ROW_H)
            .px(TAB_PAD)
            .gap(TAB_LABEL_GAP)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(icon(glyph, TAB_GLYPH).color(ink))
            .child(
                text(label)
                    .font(TextStyle::new(TAB_FONT, weight))
                    .color(ink),
            )
            .children(active.then(|| underline(t))),
        t.hover_pane,
        action,
    )
}

fn underline(t: &Theme) -> El {
    el().key("header-tab-underline")
        .h(UNDERLINE)
        .fill(t.tab_underline)
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
}

/// The "+" tab: its menu holds what can be added here, a bookmark or a folder.
fn add_tab(t: &Theme) -> El {
    clickable(
        row()
            .key(TAB_ADD_KEY)
            .role("button")
            .label("Add a tab")
            .has_popup(rune::HasPopup::Menu)
            .h(TABS_ROW_H)
            .px(TAB_PAD)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::PLUS_14, PLUS_GLYPH).color(t.text_secondary)),
        t.hover_pane,
        Some(|s: &mut State| s.open_tab_add_menu()),
    )
}

/// What can be added to the bookmarks bar.
pub(super) fn add_bookmark_items() -> [Item; 2] {
    [
        Item::new("header-add-bookmark", "Add a bookmark")
            .icon(&icons::BOOKMARK)
            .on(|s: &mut State, tx: &mut Tx| s.open_add_bookmark(None, tx)),
        Item::new("header-add-folder", "Add a folder")
            .icon(&icons::FOLDER_16)
            .on(|s: &mut State, tx: &mut Tx| s.open_add_folder(tx)),
    ]
}

impl State {
    fn open_tab_add_menu(&mut self) {
        self.open_menu(Menu::new(
            "header-tab-add-menu",
            Anchor::Element {
                key: TAB_ADD_KEY.into(),
                placement: Placement::BottomStart,
                gap: MENU_GAP,
            },
            add_bookmark_items().into(),
        ));
    }

    /// The kebab: details, mark as read, leave.
    fn open_channel_menu(&mut self) {
        let Some(h) = self.view.header() else {
            return;
        };
        let mut items = vec![
            Item::new("header-menu-details", "Conversation details")
                .on(|s: &mut State, _: &mut Tx| s.open_details(DetailsTab::About)),
        ];
        // What the narrow tabs row left out.
        let shown = self.tabs_shown();
        if shown <= 2 {
            items.push(
                Item::new("header-menu-pins", "Pins")
                    .icon(&icons::PIN)
                    .on(|s: &mut State, tx: &mut Tx| s.toggle_pins_popover(tx)),
            );
        }
        if shown <= 3 {
            items.extend(add_bookmark_items());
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
        self.open_menu(Menu::new(
            "header-menu",
            Anchor::Element {
                key: KEBAB_KEY.into(),
                placement: Placement::BottomEnd,
                gap: MENU_GAP,
            },
            items,
        ));
    }
}
