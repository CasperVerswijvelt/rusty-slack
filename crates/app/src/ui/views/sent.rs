//! The Sent tab of "Drafts & sent": your messages, newest first, drawn as search results. A
//! click opens the message where it was sent. The next page loads as the end shows.

use super::{State, empty_state, error_line, footer_line, loading};
use crate::ui::{clickable::clickable, search_results, theme::*};
use rune::{El, GrowthSpec, Spring, TextStyle, col, el, row, text};
use slack_core::{Command, DraftsCommand, SearchRow, SentList, ViewData, ViewKind, ViewStatus};
use std::borrow::Cow;

pub(super) fn row_key(r: &SearchRow) -> String {
    format!("{}-{}", r.channel_id, r.ts)
}

/// The line under the rows, when there is one.
enum Footer {
    Loading,
    Failed(String),
}

fn footer(data: &ViewData, list: &SentList) -> Option<Footer> {
    // The first page failed over the rows of an earlier load, or a later one did.
    let failed = match &data.state {
        ViewStatus::Error(msg) => Some(msg),
        _ => list.more_error.as_ref(),
    };
    match failed {
        Some(msg) => Some(Footer::Failed(msg.clone())),
        None => list.loading_more.then_some(Footer::Loading),
    }
}

fn shown(s: &State) -> Option<(&ViewData, &SentList)> {
    let data = s.view_state().view.as_ref()?;
    Some((data, data.sent()?))
}

/// The tab's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let Some(list) = data.sent() else {
        return ("loading", loading(t));
    };
    if list.rows.is_empty() {
        return match &data.state {
            ViewStatus::Error(msg) => ("error", error_line("view-error", msg, data.kind, t)),
            ViewStatus::Ready => {
                let line = "Messages you send are listed here.";
                (
                    "empty",
                    empty_state("view-empty", "No sent messages", line, t),
                )
            }
            _ => ("loading", loading(t)),
        };
    }
    let more = footer(data, list).is_some();
    let n = list.rows.len() + usize::from(more);
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let focused = (s.view_ui.keyed)
        .then(|| {
            let ids: Vec<String> = list.rows.iter().map(row_key).collect();
            s.focused_row(&ids)
        })
        .flatten();
    let rows = col()
        .key("sent-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            n,
            VIEW_ITEM_EST,
            |s: &State, i| {
                let key = shown(s).and_then(|(_, l)| l.rows.get(i).map(row_key));
                Cow::Owned(key.map_or_else(|| "sent-more".into(), |k| format!("sent-row-{k}")))
            },
            move |s: &State, i| {
                let Some((data, list)) = shown(s) else {
                    return el();
                };
                match list.rows.get(i) {
                    Some(r) => {
                        let item = col()
                            .key(format!("sent-row-{}", row_key(r)))
                            .w_full()
                            .child(search_results::message_result(s, r, &t));
                        if focused == Some(i) {
                            item.fill(t.row_hover)
                        } else {
                            item
                        }
                    }
                    None => match footer(data, list) {
                        Some(Footer::Failed(msg)) => failed_line(msg, &t),
                        Some(Footer::Loading) => {
                            footer_line("sent-more-line".into(), "Loading more", &t)
                        }
                        None => el(),
                    },
                }
            },
        );
    ("list", super::list_scroll().key("sent-scroll").child(rows))
}

/// Why the rows end here, and a Retry that keeps them.
fn failed_line(msg: String, t: &Theme) -> El {
    let retry = clickable(
        row()
            .key("sent-retry")
            .role("button")
            .px(SEARCH_RETRY_PAD_X)
            .py(SEARCH_RETRY_PAD_Y)
            .radius(SEARCH_RETRY_RADIUS)
            .border(SEARCH_RETRY_BORDER, t.border_strong)
            .child(
                text("Try again")
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(|s: &mut State| s.command(Command::Drafts(DraftsCommand::RetrySent))),
    );
    row()
        .key("sent-failed")
        .w_full()
        .h(VIEW_MORE_H)
        .center()
        .gap(SEARCH_HEADER_GAP)
        .child(
            text(msg)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        )
        .child(retry)
}

impl State {
    /// Opens a sent message where it was sent.
    pub(super) fn open_sent(&mut self, r: &SearchRow) {
        self.jump_to_message(r.channel_id.clone(), r.ts.clone(), r.thread_ts.clone());
    }

    /// Asks for the next Sent page when the end shows and one is waiting: once per page.
    pub(super) fn sent_page_if_needed(&mut self) {
        let Some((data, list)) = shown(self) else {
            return;
        };
        let answers = list.answers as usize;
        if data.state == ViewStatus::Ready
            && self.view_ui.at_end
            && list.more
            && !list.loading_more
            && list.more_error.is_none()
            && self.view_ui.asked != Some(answers)
            && matches!(data.kind, ViewKind::Drafts(_))
        {
            self.view_ui.asked = Some(answers);
            self.command(Command::Drafts(DraftsCommand::LoadMoreSent));
        }
    }
}
