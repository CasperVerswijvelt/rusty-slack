//! The DMs list in the sidebar column (D21): one row per direct message and group DM, newest
//! first. A click opens the conversation beside it; its row shows selected. The list is virtual.

use super::side::{self, Line};
use super::{State, count_pill, not_ready};
use crate::ui::{avatar, profile, theme::*};
use rune::{El, GrowthSpec, Spring, col, el, text};
use slack_core::{ChannelKind, Command, DmRow, ViewData, ViewKind, initial};
use std::borrow::Cow;

/// The list and its id: another id fades through.
pub(super) fn body(data: &ViewData, t: &Theme) -> (&'static str, El) {
    let dms = data.dms();
    if dms.is_empty() {
        let state = not_ready(data);
        return side::not_listed(state, "No direct messages yet", ViewKind::Dms, t);
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key("dm-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            dms.len(),
            SIDE_ROW_H,
            |s: &State, i| {
                let key = s
                    .view_state()
                    .side
                    .as_ref()
                    .and_then(|d| d.dms().get(i).map(|r| format!("dm-row-{}", r.id)));
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| match s.view_state().side.as_ref().and_then(|d| d.dms().get(i)) {
                Some(r) => line(s, r, &t),
                None => el(),
            },
        );
    ("list", side::scroll("side-list").child(rows))
}

/// Avatar with its presence dot, the name and the time, then the last message. Bold when unread.
fn line(s: &State, r: &DmRow, t: &Theme) -> El {
    let selected = s.selected_row() == Some(r.id.as_str());
    let label = match r.kind {
        ChannelKind::Mpim => r.member_count.to_string(),
        _ => initial(&r.name),
    };
    let tile = avatar::tile(
        s,
        r.avatar.as_ref(),
        label,
        SIDE_AVATAR,
        SIDE_AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let behind = if selected {
        t.sidebar_selected_bg
    } else {
        t.sidebar_bg
    };
    let (ink, _) = side::inks(r.unread, selected, t);
    let d = avatar::Dot {
        place: avatar::Place::Nav,
        size: PRESENCE_DOT_LARGE,
        ring: 0.0,
        ring_color: behind,
        away_ink: ink,
    };
    let face = avatar::with_presence(&r.id, tile, SIDE_AVATAR, r.presence, d, t);
    let name = text(r.name.clone())
        .font(side::title_font(r.unread && !selected))
        .color(ink);
    let badge = (r.mentions > 0).then(|| count_pill(format!("dm-count-{}", r.id), r.mentions, t));
    let id = r.id.clone();
    side::line(
        Line {
            key: format!("dm-row-{}", r.id),
            label: r.name.clone(),
            face,
            lead: None,
            title: name,
            mark: r
                .status
                .as_ref()
                .map(|c| profile::name_chip(s, c, format!("dm-status-{}", r.id), t)),
            time: r.time_label.clone(),
            middle: Vec::new(),
            preview: r.preview.clone(),
            badge,
            unread: r.unread,
            selected,
            focused: false,
        },
        move |s: &mut State| s.command(Command::OpenChannel(id.clone())),
        t,
    )
}
