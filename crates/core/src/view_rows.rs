//! Message rows: built from records, grouped by author and day, with the "New" divider.

use crate::compose::{edit_doc, edit_text};
use crate::display::HourClock;
use crate::hidden_files::{deletable, edit_url};
use crate::interact::uses::Controls;
use crate::media::MediaKey;
use crate::mrkdwn::{NameLookup, Span, emoji_ref_with};
use crate::reactors::reactors;
use crate::rows::content::{attachment_rows, block_rows, body_spans};
use crate::rows::notes::{Gone, file_notes, note_nothing};
use crate::said::sender;
use crate::view::{FileRow, Membership, MessageRow, ReactionRow, RowContext, SendState, file_row};
use chrono::{DateTime, NaiveDate, TimeZone, Timelike};
use slack_store::{BotRecord, FileRecord, MessageRecord};
use std::borrow::Borrow;

const GROUP_SECS: i64 = 5 * 60;

fn ts_secs(ts: &str) -> i64 {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Numeric order of a Slack ts: seconds, then microseconds ("1.5" is "1.500000").
pub(crate) fn ts_num(ts: &str) -> (i64, u32) {
    let (secs, frac) = ts.split_once('.').unwrap_or((ts, ""));
    let mut micros = 0u32;
    for i in 0..6 {
        let d = frac.as_bytes().get(i).map_or(0, |b| b.wrapping_sub(b'0'));
        micros = micros * 10 + u32::from(d.min(9));
    }
    (secs.parse().unwrap_or(0), micros)
}

/// The sent message before and after `ts` in `rows`, for moving keyboard focus between
/// messages. Rows not sent yet or failed are skipped (day lines and the "New" divider are fields
/// of a row, not rows). `(None, None)` when `ts` is not a sent row.
pub fn message_neighbours<'a, R: Borrow<MessageRow>>(
    rows: &'a [R],
    ts: &str,
) -> (Option<&'a str>, Option<&'a str>) {
    let sent = |r: &&'a R| (**r).borrow().send_state == SendState::Sent;
    let Some(at) = rows
        .iter()
        .position(|r| r.borrow().holds(ts) && r.borrow().send_state == SendState::Sent)
    else {
        return (None, None);
    };
    let ts_of = |r: &'a R| r.borrow().ts.as_str();
    let prev = rows[..at].iter().rev().find(sent).map(ts_of);
    let next = rows[at + 1..].iter().find(sent).map(ts_of);
    (prev, next)
}

/// The sent messages of `rows` with their places, and where `ts` is among them.
fn sent_at<'a, R: Borrow<MessageRow>>(
    rows: &'a [R],
    ts: &str,
) -> Option<(Vec<(usize, &'a str)>, usize)> {
    let sent: Vec<(usize, &str)> = rows
        .iter()
        .map(Borrow::borrow)
        .enumerate()
        .filter(|(_, r)| r.send_state == SendState::Sent)
        .map(|(i, r)| (i, r.ts.as_str()))
        .collect();
    let at = sent.iter().position(|(i, _)| rows[*i].borrow().holds(ts))?;
    Some((sent, at))
}

/// Where Page Up and Page Down go from the focused message `ts`: one less than the `in_sight`
/// messages away, at least one, and no further than the first or last sent one.
pub fn page_neighbour<'a, R: Borrow<MessageRow>>(
    rows: &'a [R],
    ts: &str,
    in_sight: usize,
    forward: bool,
) -> Option<&'a str> {
    let (sent, at) = sent_at(rows, ts)?;
    let step = in_sight.saturating_sub(1).max(1);
    let to = if forward {
        (at + step).min(sent.len() - 1)
    } else {
        at.saturating_sub(step)
    };
    Some(sent[to].1)
}

/// Where Shift+Page Up and Page Down go from the focused message `ts`: the first sent message of
/// the day before or after its own, by the day lines of `rows`. With no such day loaded, the
/// first or the last sent message.
pub fn day_neighbour<'a, R: Borrow<MessageRow>>(
    rows: &'a [R],
    ts: &str,
    forward: bool,
) -> Option<&'a str> {
    let (sent, at) = sent_at(rows, ts)?;
    let day_of = |row: usize| rows[..=row].iter().rev().find_map(|r| r.borrow().day);
    let own = day_of(sent[at].0);
    let to = if forward {
        let next = sent[at..].iter().find(|(row, _)| day_of(*row) != own);
        next.or(sent.last())
    } else {
        let before = sent[..at].iter().rev().find(|(row, _)| day_of(*row) != own);
        let day = before.map(|(row, _)| day_of(*row));
        day.and_then(|day| sent.iter().find(|(row, _)| day_of(*row) == day))
            .or(sent.first())
    };
    to.map(|(_, ts)| *ts)
}

/// The oldest sent message of `rows`.
pub fn oldest_message<R: Borrow<MessageRow>>(rows: &[R]) -> Option<&str> {
    rows.iter()
        .map(|r| r.borrow())
        .find(|r| r.send_state == SendState::Sent)
        .map(|r| r.ts.as_str())
}

/// The newest sent message of `rows`.
pub fn newest_message<R: Borrow<MessageRow>>(rows: &[R]) -> Option<&str> {
    rows.iter()
        .rev()
        .map(|r| r.borrow())
        .find(|r| r.send_state == SendState::Sent)
        .map(|r| r.ts.as_str())
}

/// Rows for messages in chronological order.
pub fn message_rows(
    msgs: &[MessageRecord],
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    ctx: RowContext,
) -> Vec<MessageRow> {
    rows_with_local(msgs, &[], names, tz, ctx)
}

/// Rows for `msgs` (chronological), then for `local`: messages not sent yet, each with its
/// local id and state. Local rows never carry the "New" divider.
pub(crate) fn rows_with_local(
    msgs: &[MessageRecord],
    local: &[(&MessageRecord, u64, SendState)],
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    ctx: RowContext,
) -> Vec<MessageRow> {
    let mut rows = Vec::with_capacity(msgs.len() + local.len());
    let mut prev: Option<&MessageRecord> = None;
    let mut newest = msgs.last().map(|m| local_time(&m.ts, tz).date_naive());
    // The first message after the cursor that is not your own; none once found.
    let mut divider_after = ctx.read_cursor.map(ts_num);
    let all = msgs
        .iter()
        .map(|m| (m, None))
        .chain(local.iter().map(|&(m, id, state)| (m, Some((id, state)))));
    for (m, pending) in all {
        let new_divider = pending.is_none()
            && !is_own(m, ctx)
            && divider_after.is_some_and(|cursor| ts_num(&m.ts) > cursor);
        if new_divider {
            divider_after = None;
        }
        let mut row = build_row(m, prev, names, tz, ctx, new_divider, pending);
        if pending.is_some() {
            settle_local(&mut row, &m.ts, &mut newest, tz);
        }
        rows.push(row);
        prev = Some(m);
    }
    rows
}

/// A row not sent yet stays at the bottom whatever its age, so it gets a day line only for a
/// day after every one above it (`newest`, which this moves on). One of an earlier day has its
/// own header, whose time says the day.
pub(crate) fn settle_local(
    row: &mut MessageRow,
    ts: &str,
    newest: &mut Option<NaiveDate>,
    tz: chrono_tz::Tz,
) {
    let date = local_time(ts, tz).date_naive();
    if newest.is_none_or(|n| date > n) {
        row.day = Some(date);
        *newest = Some(date);
        return;
    }
    row.day = None;
    if newest.is_some_and(|n| date < n) {
        row.show_header = true;
        row.dated_time = Some(format!("{} at {}", row.date_label, row.time_label));
    }
}

fn is_own(m: &MessageRecord, ctx: RowContext) -> bool {
    ctx.self_id.is_some() && m.user.as_deref() == ctx.self_id
}

/// The index of the message the "New" divider sits above: the first after the cursor that is
/// not your own. `msgs` is in ts order, as [`rows_with_local`] walks it.
pub(crate) fn divider_index(msgs: &[MessageRecord], ctx: RowContext) -> Option<usize> {
    let cursor = ctx.read_cursor?;
    let first = unread_of(msgs, cursor, ctx.self_id).next()?;
    let at = ts_num(&first.ts);
    Some(msgs.partition_point(|m| ts_num(&m.ts) < at))
}

/// The unread messages of `msgs` (oldest first): after `cursor` and not `me`'s own. The "New"
/// line sits above the first; the unread bar counts them.
pub(crate) fn unread_of<'a>(
    msgs: &'a [MessageRecord],
    cursor: &str,
    me: Option<&'a str>,
) -> impl Iterator<Item = &'a MessageRecord> {
    let cursor = ts_num(cursor);
    let from = msgs.partition_point(|m| ts_num(&m.ts) <= cursor);
    msgs[from..]
        .iter()
        .filter(move |m| me.is_none() || m.user.as_deref() != me)
}

/// The clock label of a ts, as on message rows.
pub(crate) fn clock_label(ts: &str, tz: chrono_tz::Tz, clock: HourClock) -> String {
    let t = local_time(ts, tz);
    clock.padded(t.hour(), t.minute())
}

/// The local time of a ts.
pub(crate) fn local_time(ts: &str, tz: chrono_tz::Tz) -> DateTime<chrono_tz::Tz> {
    tz.timestamp_opt(ts_secs(ts), 0)
        .single()
        .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap())
}

/// The most emoji a message draws large.
const LARGE_EMOJI_MAX: usize = 23;

/// Whether `spans` are 1 to [`LARGE_EMOJI_MAX`] emoji and white space.
fn only_emoji(spans: &[Span]) -> bool {
    let mut count = 0;
    let rest_is_space = spans.iter().all(|s| match s {
        Span::Emoji(_) => {
            count += 1;
            true
        }
        Span::Text { text, .. } => text.trim().is_empty(),
        _ => false,
    });
    rest_is_space && (1..=LARGE_EMOJI_MAX).contains(&count)
}

/// The row of `m`, which follows `prev`. `pending`: its local id and state when not sent yet.
pub(crate) fn build_row(
    m: &MessageRecord,
    prev: Option<&MessageRecord>,
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    ctx: RowContext,
    new_divider: bool,
    pending: Option<(u64, SendState)>,
) -> MessageRow {
    let secs = ts_secs(&m.ts);
    let local = local_time(&m.ts, tz);
    let date = local.date_naive();
    let new_day = prev.is_none_or(|p| local_time(&p.ts, tz).date_naive() != date);
    // A join or leave line is no start of a group.
    let same_author = prev.is_some_and(|p| {
        Membership::of(p).is_none()
            && same_sender(p, m, names)
            && secs - ts_secs(&p.ts) <= GROUP_SECS
    });
    let bot = shown_bot(m, names);
    let saved_entry = ctx
        .saved
        .and_then(|s| s.get(&m.channel))
        .and_then(|t| t.get(&m.ts))
        .copied();
    let own = is_own(m, ctx);
    let controls = Controls::new(m, ctx.uses, tz);
    let blocks = block_rows(&m.blocks, names, &controls, None);
    let hidden = |f: &FileRecord| ctx.hidden_files.is_some_and(|h| h.hides(&f.id));
    let shows = |f: &&FileRecord| !hidden(f) && Gone::of(f).is_none();
    let file = |f: &FileRecord| FileRow {
        can_delete: pending.is_none() && deletable(f, ctx.self_id),
        edit_url: edit_url(f, ctx.self_id).filter(|_| pending.is_none()),
        ..file_row(f)
    };
    let mut files: Vec<FileRow> = m.files.iter().filter(shows).map(file).collect();
    let mut gone: Vec<Gone> = (m.files.iter())
        .filter(|f| !hidden(f))
        .filter_map(Gone::of)
        .collect();
    // A file this app is deleting goes like one Slack says is gone.
    if m.files_deleted || m.files.iter().any(hidden) {
        gone.push(Gone::Deleted);
    }
    let notes = match pending {
        None => file_notes(gone),
        Some(_) => Vec::new(),
    };
    let attachments = attachment_rows(m, own, !files.is_empty(), names, tz, &controls);
    let me = crate::said::is_me(m.subtype.as_deref());
    let mut spans = body_spans(m, &files, &blocks, &attachments, names);
    if me {
        crate::said::slant(&mut spans);
    }
    crate::text_files::apply(&mut files, ctx.texts);
    let reactions: Vec<ReactionRow> = m
        .reactions
        .iter()
        .map(|r| {
            let (who, unnamed) = reactors(r, ctx.self_id, names);
            ReactionRow {
                emoji: emoji_ref_with(&r.name, |base| names.custom_emoji(base)),
                count: r.count,
                mine: ctx
                    .self_id
                    .is_some_and(|me| r.users.iter().any(|u| u == me)),
                who,
                unnamed,
            }
        })
        .collect();
    // A `/me` of emoji alone is still a sentence: not drawn large.
    let only_emoji = !me
        && blocks.is_empty()
        && attachments.is_empty()
        && files.is_empty()
        && only_emoji(&spans);
    let time_label = clock_label(&m.ts, tz, names.clock());
    let mut row = MessageRow {
        theme: crate::theme::theme_in_message(&spans, &blocks),
        ts: m.ts.clone(),
        author: sender(m, names),
        time_label,
        dated_time: None,
        full_time: crate::search_state::full_stamp(&local, names.clock()),
        date_label: crate::interact::time::date_text(local.date_naive(), tz),
        day: new_day.then_some(date),
        show_header: new_day || !same_author,
        spans,
        only_emoji,
        edited: m.edited,
        reply_count: m.reply_count,
        repliers: crate::replies::repliers(m, names),
        last_reply: crate::replies::last_reply(m, tz, names.clock()),
        reactions,
        avatar: bot
            .and_then(|b| b.image.as_deref())
            .and_then(crate::rows::content::media_key)
            .or_else(|| {
                let user = m.user.as_deref()?;
                names.avatar(user).map(MediaKey)
            }),
        avatar_emoji: bot
            .and_then(|b| b.emoji.as_deref())
            .map(|e| emoji_ref_with(e.trim_matches(':'), |base| names.custom_emoji(base)))
            .filter(|e| e.unicode.is_some() || e.custom.is_some()),
        app: bot.is_some(),
        notes,
        files,
        me,
        is_own: is_own(m, ctx),
        countable: pending.is_none()
            && crate::latest_pill::countable(m.subtype.as_deref(), m.user.as_deref(), ctx.self_id),
        edit_text: own.then(|| edit_text(&m.text)),
        // Block Kit blocks beside the text (not `rich_text`) have no place in the editor, and a
        // save would drop them: such a message is not edited.
        edit_doc: (own && m.blocks.is_empty()).then(|| edit_doc(&m.rich_text, &m.text)),
        broadcast: m.subtype.as_deref() == Some("thread_broadcast"),
        root_preview: (m.root.as_ref()).and_then(|r| crate::thread_line::preview(r, names)),
        thread_ts: m.thread_ts.clone(),
        new_divider,
        send_state: pending.map_or(SendState::Sent, |l| l.1),
        local_id: pending.map(|l| l.0),
        saved: saved_entry.is_some(),
        reminder: saved_entry == Some(true),
        attachments,
        blocks,
        pinned_by: crate::pins::label(m, names),
        author_status: m.user.as_deref().and_then(|u| names.status(u)),
        author_id: m.user.clone(),
        keyword_hits: Vec::new(),
        membership: Membership::of(m),
        run: None,
    };
    note_nothing(&mut row, &m.blocks);
    row
}

/// The bot whose picture `m` shows. A person's message sent through an app names the app too:
/// it stays the person's.
fn shown_bot<'a>(m: &'a MessageRecord, names: &impl NameLookup) -> Option<&'a BotRecord> {
    m.bot
        .as_ref()
        .filter(|_| m.user.as_deref().is_none_or(|u| names.is_bot(u)))
}

/// Whether `p` and `m` are of one sender who looks the same: the same user, else the same bot,
/// under one name and picture.
fn same_sender(p: &MessageRecord, m: &MessageRecord, names: &impl NameLookup) -> bool {
    let one = match (&p.user, &m.user) {
        (Some(p), Some(m)) => p == m,
        // Without a user the row is named by the message itself.
        (None, None) => {
            m.bot_id.is_some() && p.bot_id == m.bot_id && p.author_name == m.author_name
        }
        _ => false,
    };
    let picture = |m| shown_bot(m, names).map(|b| (b.image.as_deref(), b.emoji.as_deref()));
    one && picture(p).unwrap_or_default() == picture(m).unwrap_or_default()
}

pub(crate) fn ts_key(ts: &Option<String>) -> (i64, i64) {
    let Some(ts) = ts else { return (-1, 0) };
    let (a, b) = ts.split_once('.').unwrap_or((ts, "0"));
    (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
}
