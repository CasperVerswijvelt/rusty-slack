//! The channel header (`docs/reference/channel-header.md`): a title row (star or the person's
//! avatar, name, topic, people, huddle, bell, search, menu) over a tabs row (Messages, Files and
//! links, Pins, "+"). `ViewState::header` decides what shows; this draws it. A control that cannot
//! work renders disabled.

use super::{
    State, avatar,
    clickable::{DISABLED, clickable},
    icons,
    menu::{Anchor, Item, Menu},
    notify_menu::HEADER_BELL,
    pins,
    section_menus::leave_item,
    theme::*,
};
use rune::{El, Icon, IntoPressHandler, TextStyle, Tx, col, el, icon, row, row_reverse, text};
use rune_kit::Placement;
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
const TOPIC_FONT: f32 = 14.0;
const TOPIC_GAP: f32 = 12.0;
/// How much faster the topic shrinks than the name when the pane narrows.
const TOPIC_SHRINK: f32 = 50.0;
/// The least the name keeps when the pane narrows (about "#firehose"); the controls give way after.
const NAME_MIN_W: f32 = 112.0;
/// The controls shrink after the name has reached `NAME_MIN_W`, not with it.
const CONTROLS_SHRINK: f32 = 0.05;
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

const KEBAB_KEY: &str = "header-kebab";
const TAB_ADD_KEY: &str = "header-tab-add";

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
    row()
        .w_full()
        .h(TITLE_ROW_H)
        .center_y()
        .pl(PAD_LEFT)
        .pr(PAD_RIGHT)
        .gap(NAME_PAD)
        .child(lead(s, h, t))
        .child(name(h, t))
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
        // A narrow pane drops the controls from the left (people first) behind the clip, never
        // the menu at the right: a reversed row that wraps onto a hidden second line.
        .child(
            row_reverse()
                .shrink_by(CONTROLS_SHRINK)
                .min_w(0.0)
                .h(BUTTON)
                .gap(BUTTON_GAP)
                .center_y()
                .flex_wrap()
                .clip_soft(0.0)
                .child(kebab_button(t))
                .child(search_button(t))
                .children(bell_button(v, t))
                .child(huddle_button(t))
                .children(people_button(s, h, t)),
        )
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
            size: HEADER_DOT,
            ring: 2.0,
            ring_color: t.pane_bg,
            away_ink: t.text_secondary,
        };
        return avatar::with_presence(
            &format!("header-{}", h.id),
            tile.key("header-avatar"),
            LEAD,
            h.presence,
            dot,
            t,
        );
    }
    let starred = h.starred == Some(true);
    let (glyph, ink) = if starred {
        (&icons::STAR_FILLED, t.star_on)
    } else {
        (&icons::STAR, t.toolbar_glyph)
    };
    let (channel, now) = (h.id.clone(), starred);
    let action = h.starred.map(|_| {
        move |s: &mut State| {
            s.command(Command::SetStarred {
                channel: channel.clone(),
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

/// The conversation's name: a button that opens its details (Cmd+Shift+I does the same).
fn name(h: &ChannelHeader, t: &Theme) -> El {
    let title = text(h.title.clone())
        .font(TextStyle::new(NAME_FONT, 700.0))
        .color(t.text_strong)
        .truncate();
    let status = h
        .status
        .as_ref()
        .map(|e| super::reactions::emoji(e, NAME_FONT, t.text_body));
    clickable(
        row()
            .key("header-name")
            .role("button")
            .label("Conversation details")
            .help("Conversation details")
            .help_keys(["⇧", "⌘", "I"])
            .gap(6.0)
            .px(NAME_PAD)
            .py(3.0)
            .shrink()
            .min_w(NAME_MIN_W)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(title)
            .children(status),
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
            .child(icon(&icons::PEOPLE, GLYPH).color(t.toolbar_glyph))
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
            .child(icon(&icons::HEADSET, GLYPH).color(t.toolbar_glyph))
            .child(icon(&icons::CHEVRON_DOWN, 16.0).color(t.toolbar_glyph)),
        t.hover_pane,
        DISABLED,
    )
}

/// The bell: opens the conversation's notification menu. Shown once its bell is known.
fn bell_button(v: &ViewState, t: &Theme) -> Option<El> {
    let glyph = match v.bell.as_ref()?.choice() {
        BellChoice::AllNewPosts => &icons::BELL,
        BellChoice::JustMentions => &icons::BELL_AT,
        BellChoice::MuteAndHide => &icons::BELL_OFF,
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
        &icons::SEARCH,
        Some(|s: &mut State| {
            s.focus_search(true);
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

fn tabs_row(s: &State, t: &Theme) -> El {
    let pins_open = s.pins_open.is_some();
    // A narrow pane drops whole tabs from the right: they wrap onto a second line the clip hides.
    row()
        .w_full()
        .h(TABS_ROW_H)
        .pl(TAB_LEFT)
        .gap(TAB_GAP)
        .flex_wrap()
        .clip_soft(0.0)
        .child(tab(
            "header-tab-messages",
            "Messages",
            &icons::DMS,
            true,
            Some(|s: &mut State| s.pins_open = None),
            t,
        ))
        // No per-channel file list is loaded.
        .child(tab(
            "header-tab-files",
            "Files and links",
            &icons::FILES,
            false,
            DISABLED,
            t,
        ))
        .child({
            let tab = tab(
                pins::BUTTON_KEY,
                "Pins",
                &icons::PIN,
                false,
                Some(|s: &mut State| s.toggle_pins_popover()),
                t,
            );
            if pins_open {
                tab.fill(t.hover_pane)
            } else {
                tab
            }
        })
        .child(add_tab(t))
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

/// The "+" tab: its menu holds what can be added here, which is a bookmark.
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
            .child(icon(&icons::PLUS, PLUS_GLYPH).color(t.text_secondary)),
        t.hover_pane,
        Some(|s: &mut State| s.open_tab_add_menu()),
    )
}

impl State {
    fn open_tab_add_menu(&mut self) {
        let items = vec![
            Item::new("header-add-bookmark", "Add a bookmark")
                .icon(&icons::BOOKMARK)
                .on(|s: &mut State, tx: &mut Tx| s.open_add_bookmark(tx)),
        ];
        self.open_menu(Menu::new(
            "header-tab-add-menu",
            Anchor::Element {
                key: TAB_ADD_KEY.into(),
                placement: Placement::BottomStart,
                gap: MENU_GAP,
            },
            items,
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
