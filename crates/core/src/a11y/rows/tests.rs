use super::*;
use crate::drafts_view::DraftRecording;
use crate::mrkdwn::{NameLookup, parse_mrkdwn};
use crate::search_state::rows::SearchSpan;
use crate::view::{MessageRow, SendState};
use std::sync::Arc;

struct Names;

impl NameLookup for Names {
    fn user(&self, _: &str) -> Option<String> {
        Some("Ana".into())
    }

    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

fn spans(text: &str) -> Vec<Span> {
    parse_mrkdwn(text, &Names)
}

fn message(author: &str, text: &str) -> Arc<MessageRow> {
    Arc::new(MessageRow {
        ts: "1.0".into(),
        author: author.into(),
        time_label: "10:42".into(),
        dated_time: None,
        full_time: String::new(),
        date_label: String::new(),
        day: None,
        show_header: true,
        spans: spans(text),
        only_emoji: false,
        edited: false,
        reply_count: 0,
        repliers: Vec::new(),
        last_reply: None,
        reactions: Vec::new(),
        avatar: None,
        avatar_emoji: None,
        app: false,
        files: Vec::new(),
        notes: Vec::new(),
        me: false,
        is_own: false,
        countable: false,
        edit_text: None,
        edit_doc: None,
        broadcast: false,
        root_preview: None,
        thread_ts: None,
        new_divider: false,
        membership: None,
        run: None,
        send_state: SendState::Sent,
        local_id: None,
        saved: false,
        reminder: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_by: None,
        author_status: None,
        author_id: None,
        keyword_hits: Vec::new(),
        theme: None,
    })
}

fn dm() -> DmRow {
    DmRow {
        id: "D1".into(),
        name: "ada".into(),
        names: Vec::new(),
        out_of_sight: false,
        kind: ChannelKind::Im,
        avatar: None,
        member_count: 0,
        presence: Some(Presence::Active),
        status: None,
        unread: true,
        mentions: 2,
        preview: "You: see you.".into(),
        latest_ts: None,
        time_label: "Yesterday".into(),
    }
}

#[test]
fn a_dm_says_presence_counts_and_the_last_message() {
    assert_eq!(
        dm().a11y_label(),
        "ada, active, unread, 2 mentions, You: see you, Yesterday"
    );
    let group = DmRow {
        kind: ChannelKind::Mpim,
        member_count: 3,
        presence: None,
        unread: false,
        mentions: 0,
        preview: String::new(),
        ..dm()
    };
    assert_eq!(group.a11y_label(), "ada, 3 people, Yesterday");
}

#[test]
fn an_activity_item_says_what_happened() {
    let item = ActivityItem {
        key: "k".into(),
        kind: ActivityKind::Reaction,
        unread: true,
        out_of_sight: false,
        actor: None,
        by_vip: false,
        actor_name: "ada".into(),
        actor_avatar: None,
        channel: "C1".into(),
        title: "#dev".into(),
        ts: "1.0".into(),
        thread_ts: None,
        time_label: "Dec 14th at 16:28".into(),
        full_time: String::new(),
        time_short: "Dec 14".into(),
        message: None,
        preview: "Shipping".into(),
        reaction: Some("party_popper".into()),
        unread_replies: 0,
    };
    assert_eq!(
        item.a11y_label(),
        "ada reacted party popper to your message in #dev, unread, Shipping, Dec 14th at 16:28"
    );
}

#[test]
fn a_saved_item_says_when_it_is_due_and_who_wrote_it() {
    let item = SavedItem {
        channel: "C1".into(),
        ts: "1.0".into(),
        title: "#dev".into(),
        message: Some(message("Ana", "the message")),
        due: Some(1),
        due_label: Some("Overdue by 2 hours".into()),
        overdue: true,
        completed: false,
        preview: "the message".into(),
    };
    assert_eq!(
        item.a11y_label(),
        "#dev, Overdue by 2 hours, Ana, the message"
    );
}

#[test]
fn a_thread_card_says_where_it_is() {
    let item = ThreadItem {
        channel: "C1".into(),
        thread_ts: "1.0".into(),
        title: "#dev".into(),
        kind: ChannelKind::Channel,
        avatar: None,
        rows: vec![message("Ana", "Release?"), message("Bo", "Friday.")],
        hidden: 0,
        unread: 1,
        can_reply: true,
        composer_bar: None,
        broadcast_label: String::new(),
        broadcast_target: None,
        last_own_ts: None,
    };
    assert_eq!(
        item.a11y_label(false),
        "Thread in #dev, Ana: Release?, 1 unread reply"
    );
    // Two threads of one channel differ by their start, cut.
    let long = ThreadItem {
        rows: vec![message("Bo", &"word ".repeat(40))],
        unread: 0,
        ..item
    };
    assert_eq!(
        long.a11y_label(false),
        format!("Thread in #dev, Bo: {}…", "word ".repeat(8).trim_end())
    );
}

#[test]
fn a_long_draft_that_cannot_be_sent_is_cut_as_a_message_is() {
    let row = DraftRow {
        full: Some(format!("line one\n{}", "word ".repeat(200))),
        files: 0,
        ..draft("#general")
    };
    let said = row.a11y_label();
    assert!(said.starts_with("#general, 12:03, line one word"), "{said}");
    assert!(said.ends_with("… message continues"), "{said}");
    assert!(said.len() < 360, "{}", said.len());
}

fn draft(title: &str) -> DraftRow {
    DraftRow {
        key: "C1".into(),
        channel: Some("C1".into()),
        thread_ts: None,
        title: title.into(),
        kind: ChannelKind::Channel,
        avatar: None,
        recording: None,
        failed: None,
        saved: None,
        files: 1,
        gifs: 0,
        note: None,
        text: "Notes".into(),
        full: None,
        copy: None,
        time: "12:03".into(),
        full_time: String::new(),
        can_send: true,
    }
}

#[test]
fn a_failed_message_row_says_so_and_its_buttons_name_a_message() {
    let row = DraftRow {
        failed: Some(7),
        files: 0,
        gifs: 1,
        ..draft("Thread in #general")
    };
    assert_eq!(
        row.a11y_label(),
        "Thread in #general, not sent, 12:03, Notes, 1 GIF"
    );
    assert_eq!(
        row.action_label("Delete"),
        "Delete message to thread in #general"
    );
    assert_eq!(
        failed_action_label("Retry", "#general"),
        "Retry message to #general"
    );
}

#[test]
fn a_draft_with_a_recording_and_a_note_says_both() {
    let row = DraftRow {
        recording: Some(DraftRecording {
            id: "r1".into(),
            seconds: 12,
            label: "Voice clip, 0:12".into(),
            busy: false,
        }),
        files: 0,
        note: Some("Join #general to open this thread.".into()),
        text: String::new(),
        ..draft("#general")
    };
    assert_eq!(
        row.a11y_label(),
        "#general, 12:03, Voice clip, 0:12, Join #general to open this thread"
    );
}

#[test]
fn a_draft_and_its_actions_name_where_it_goes() {
    assert_eq!(
        draft("#general").a11y_label(),
        "#general, 12:03, Notes, 1 file"
    );
    assert_eq!(
        draft("#general").action_label("Delete"),
        "Delete draft to #general"
    );
    assert_eq!(
        draft("Thread in #general").action_label("Send"),
        "Send draft to thread in #general"
    );
    assert_eq!(
        draft("Unknown conversation").action_label("Edit"),
        "Edit draft to unknown conversation"
    );
}

#[test]
fn a_scheduled_message_says_where_and_when() {
    let row = ScheduledRow {
        id: "Q1".into(),
        channel: "C1".into(),
        channel_label: "#general".into(),
        destination: "in #general".into(),
        author: "You".into(),
        avatar: None,
        spans: spans("Standup at ten."),
        edit_doc: Default::default(),
        when_label: "tomorrow at 9:00".into(),
        editable: true,
    };
    assert_eq!(
        row.a11y_label(),
        "Scheduled message in #general, for tomorrow at 9:00, Standup at ten"
    );
    assert_eq!(
        row.action_label("Delete"),
        "Delete scheduled message in #general"
    );
}

#[test]
fn a_sent_row_says_where_it_went() {
    let row = SearchRow {
        channel_id: "C1".into(),
        channel_label: "#general".into(),
        author: "You".into(),
        author_status: None,
        avatar: None,
        ts: "1.0".into(),
        thread_ts: None,
        stamp_label: "Dec 14th at 16:28".into(),
        me: false,
        full_time: String::new(),
        spans: spans("Done")
            .into_iter()
            .map(|span| SearchSpan {
                span,
                highlights: Vec::new(),
            })
            .collect(),
    };
    assert_eq!(row.a11y_label(), "#general, Dec 14th at 16:28, You, Done");
}

#[test]
fn a_file_says_its_size_and_how_its_download_goes() {
    let file = FileItem {
        edit_url: None,
        copy: None,
        id: "F1".into(),
        name: "plan.pdf".into(),
        alt: None,
        kind_label: "PDF".into(),
        class: crate::files::FileClass::Pdf,
        size_label: "1 MB".into(),
        sharer: "Ana".into(),
        title: "#dev".into(),
        date_label: "Dec 14th".into(),
        permalink: None,
        can_jump: false,
        external: false,
        can_delete: false,
        large: None,
    };
    assert_eq!(
        file.a11y_label(true, "Downloaded"),
        "plan.pdf, PDF, 1 MB, Ana, #dev, Dec 14th, Downloaded"
    );
    assert_eq!(
        file.a11y_label(false, ""),
        "plan.pdf, PDF, 1 MB, Ana, Dec 14th"
    );
}

#[test]
fn links_and_mentions_are_something_to_press() {
    assert!(!has_links(&spans("plain *bold* :tada:")));
    assert!(has_links(&spans("see <https://example.com|this>")));
    assert!(has_links(&spans("hi <@U1>")));
}

#[test]
fn a_search_tab_says_its_count_and_a_person_both_names() {
    let mut tab = TabState::default();
    assert_eq!(tab.a11y_label("Files"), "Files");
    tab.total = Some(1469);
    assert_eq!(tab.a11y_label("Messages"), "Messages, 1,469");
    let person = PersonRow {
        id: "U1".into(),
        name: "radia".into(),
        second_name: "Radia Perlman".into(),
        title: String::new(),
        avatar: None,
        presence: None,
        status: None,
    };
    assert_eq!(person.a11y_label(), "radia, Radia Perlman");
}

#[test]
fn a_quote_is_named_once() {
    assert_eq!(
        crate::spans_text(&spans("see\n&gt; one\n&gt; two\nok")),
        "see quote: one two ok"
    );
}
