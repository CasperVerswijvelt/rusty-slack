use super::*;

#[test]
fn badge_text_caps_at_99() {
    assert_eq!(badge_text(3), "3");
    assert_eq!(badge_text(99), "99");
    assert_eq!(badge_text(100), "99+");
}

#[test]
fn reply_label_pluralises() {
    assert_eq!(reply_label(1), "1 reply");
    assert_eq!(reply_label(4), "4 replies");
}

#[test]
fn group_dm_tile_label() {
    let mut r = ChannelRow {
        id: "G1".into(),
        name: "ada, bo".into(),
        kind: ChannelKind::Mpim,
        unread: false,
        mentions: 0,
        avatar: None,
        has_draft: false,
        member_count: 3,
        muted: false,
        presence: None,
        collapsed_hidden: false,
        starred: false,
        a11y_label: String::new(),
        status: None,
        general: false,
        second_name: String::new(),
        search_name: String::new(),
        last_message: String::new(),
        aliases: Vec::new(),
    };
    assert_eq!(r.tile_label(), "3");
    r.kind = ChannelKind::Im;
    assert_eq!(r.tile_label(), "A");
}

#[test]
fn can_leave_channels_but_not_general_or_dms() {
    let mut r = ChannelRow {
        id: "C1".into(),
        name: "random".into(),
        kind: ChannelKind::Channel,
        unread: false,
        mentions: 0,
        avatar: None,
        has_draft: false,
        member_count: 0,
        muted: false,
        presence: None,
        collapsed_hidden: false,
        starred: false,
        a11y_label: String::new(),
        status: None,
        general: false,
        second_name: String::new(),
        search_name: String::new(),
        last_message: String::new(),
        aliases: Vec::new(),
    };
    assert!(r.can_leave());
    r.kind = ChannelKind::PrivateChannel;
    assert!(r.can_leave());
    r.kind = ChannelKind::Im;
    assert!(!r.can_leave());
    r.kind = ChannelKind::Channel;
    r.general = true;
    assert!(!r.can_leave());
}

#[test]
fn default_section_follows_kind() {
    use crate::view_sidebar::SectionKind;
    let mut r = ChannelRow {
        id: "C1".into(),
        name: "random".into(),
        kind: ChannelKind::PrivateChannel,
        unread: false,
        mentions: 0,
        avatar: None,
        has_draft: false,
        member_count: 0,
        muted: false,
        presence: None,
        collapsed_hidden: false,
        starred: false,
        a11y_label: String::new(),
        status: None,
        general: false,
        second_name: String::new(),
        search_name: String::new(),
        last_message: String::new(),
        aliases: Vec::new(),
    };
    assert_eq!(r.default_section(), SectionKind::Channels);
    r.kind = ChannelKind::Mpim;
    assert_eq!(r.default_section(), SectionKind::DirectMessages);
}

#[test]
fn initial_is_first_letter_upper() {
    assert_eq!(initial("ada"), "A");
    assert_eq!(initial("  \u{e9}mile"), "\u{c9}");
    assert_eq!(initial("@@"), "?");
    assert_eq!(initial(""), "?");
}
