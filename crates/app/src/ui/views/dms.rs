//! The DMs list in the sidebar column (D21): one row per direct message and group DM, newest
//! first. A click opens the conversation beside it; its row shows selected. The list is virtual.

use super::side::{self, Line};
use super::side_controls;
use super::side_hold::{DM_ROWS, DMS, fold_key};
use super::{State, count_pill, not_ready};
use crate::ui::{
    avatar, profile,
    sidebar::{conversation_row, opens_on},
    theme::*,
};
use rune::{El, GrowthSpec, Spring, Tx, col, el, text};
use slack_core::{ChannelKind, Command, DmList, DmRow, SideEmpty, ViewData, ViewKind, initial};
use std::borrow::Cow;

/// The list and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let Some(list) = data.dm_list().filter(|l| !l.rows.is_empty()) else {
        let state = not_ready(data);
        return side::not_listed(state, "No direct messages yet", ViewKind::Dms, t);
    };
    let visible = s.side_drawn(DMS, |keep| list.visible(&s.dm_query.text, keep));
    if let Some(why) = visible.empty {
        return ("list", nothing(s, list, why, t));
    }
    let shown: std::rc::Rc<[usize]> = visible.rows.into();
    let keys = shown.clone();
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key(DM_ROWS)
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        // A new row at the top shows; further down the rows in sight hold.
        .scroll_anchor_off_top()
        .virtual_rows(
            shown.len(),
            SIDE_ROW_H,
            move |s: &State, n| {
                let key = keys
                    .get(n)
                    .and_then(|&i| Some(fold_key(DMS, &dm(s, i)?.id)));
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, n| match shown.get(n).and_then(|&i| dm(s, i)) {
                Some(r) => s.side_fold(DMS, &r.id, r.out_of_sight, line(s, r, &t)),
                None => el(),
            },
        );
    (
        "list",
        crate::ui::places::keep_view(
            s,
            side::scroll("Direct messages").child(rows),
            DM_ROWS,
            (list.unreads, &s.dm_query.text),
        ),
    )
}

/// No row to draw: the query first, else the Unreads switch.
fn nothing(s: &State, list: &DmList, why: SideEmpty, t: &Theme) -> El {
    if why == SideEmpty::Query {
        let query = s.dm_query.text.trim();
        let unread = if list.unreads { "unread " } else { "" };
        let line = format!("No {unread}DMs match \u{201c}{query}\u{201d}");
        let clear = |s: &mut State, tx: &mut Tx| {
            s.clear_dm_query();
            tx.focus(side_controls::FIELD_KEY, tx.focus_visible());
        };
        return side_controls::filtered_to(line, "Clear search", clear, None, t);
    }
    let all = |s: &mut State, tx: &mut Tx| {
        s.set_side_unreads(true, false);
        tx.focus("side-unreads", tx.focus_visible());
    };
    let line = "No unread messages".to_string();
    side_controls::filtered_to(line, "Show all messages", all, None, t)
}

/// Row `i` of the shown DMs list.
fn dm(s: &State, i: usize) -> Option<&DmRow> {
    s.view_state().side.as_ref()?.dms().get(i)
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
    let d = d.on_blue(selected, r.presence, t.selected_cut);
    let face = avatar::with_presence(&r.id, tile, SIDE_AVATAR, r.presence, d, t);
    let name = text(r.name.clone())
        .font(side::title_font(r.unread && !selected))
        .color(ink);
    let badge = (r.mentions > 0).then(|| count_pill(format!("dm-count-{}", r.id), r.mentions, t));
    let id = r.id.clone();
    let row = side::line(
        Line {
            key: format!("dm-row-{}", r.id),
            label: r.a11y_label(),
            face,
            lead: None,
            title: name,
            mark: r.status.as_ref().map(|c| {
                // An emoji with no picture draws its name in the body colour.
                let t = Theme {
                    text_body: ink,
                    ..*t
                };
                profile::name_chip(s, c, format!("dm-status-{}", r.id), &t)
            }),
            time: r.time_label.clone(),
            full_time: String::new(),
            middle: Vec::new(),
            preview: r.preview.clone(),
            badge,
            unread: r.unread,
            selected,
            open: false,
            reader: false,
            // Its menu is open.
            focused: s.menu_target() == Some(r.id.as_str()),
        },
        move |s: &mut State| s.command(Command::OpenChannel(id.clone())),
        t,
    );
    let row = conversation_row(row, &r.id);
    if selected { opens_on(s, row) } else { row }
}
