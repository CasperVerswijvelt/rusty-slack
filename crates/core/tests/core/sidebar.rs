use super::*;

#[test]
fn sidebar_orders_channels_alpha_and_dms_by_recency() {
    use ConversationKind::*;
    let mut mp = conv("G1", "mpdm-x", Mpim, Some("900.1"));
    mp.mpim_members = vec!["U1".into(), "U9".into()];
    let convs = [
        conv("C2", "beta", Channel, None),
        conv("C3", "Alpha", Channel, None),
        conv("D1", "", Im, Some("1000.5")),
        conv("D2", "", Im, None),
        conv("D3", "", Im, Some("9999.0")),
        mp,
    ];
    let s = sidebar(
        &convs,
        &SidebarLayout::default(),
        None,
        &Default::default(),
        &Names,
    );
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].title, "Channels");
    let n: Vec<_> = s[0].rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(n, ["Alpha", "beta"]);
    assert_eq!(s[1].title, "Direct messages");
    let ids: Vec<_> = s[1].rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["D3", "D1", "G1", "D2"]);
    assert_eq!(s[1].rows[2].name, "ann, Unknown user");
    assert_eq!(s[1].rows[2].kind, ChannelKind::Mpim);
    // Two others and you.
    assert_eq!(s[1].rows[2].member_count, 3);
    assert_eq!(s[1].rows[0].member_count, 0);
}

#[test]
fn rail_badge_counts_unread_and_mentions() {
    let row = |id: &str, unread: bool, mentions: u32, muted: bool| ChannelRow {
        id: id.into(),
        peer: None,
        name: id.into(),
        kind: ChannelKind::Channel,
        unread,
        mentions,
        avatar: None,
        has_draft: false,
        last_activity: None,
        member_count: 0,
        muted,
        presence: None,
        out_of_sight: false,
        starred: false,
        a11y_label: String::new(),
        general: false,
        second_name: String::new(),
        search_name: String::new(),
        last_message: String::new(),
        aliases: Vec::new(),
        home: SectionKind::Channels,
        vip: false,
        vip_can_change: false,
        lifted_from: None,
        status: None,
    };
    let view = |rows: Vec<ChannelRow>| ViewState {
        sections: vec![
            SidebarSection {
                title: "Channels".into(),
                rows: rows[..1].to_vec(),
                id: "channels".into(),
                kind: SectionKind::Channels,
                collapsed: false,
                show: None,
                effective_show: Show::All,
                can_rename: false,
                can_delete: false,
                emoji: None,
                sort: None,
                effective_sort: Default::default(),
                can_move_up: false,
                can_move_down: false,
            },
            SidebarSection {
                title: "Direct messages".into(),
                rows: rows[1..].to_vec(),
                id: "direct_messages".into(),
                kind: SectionKind::DirectMessages,
                collapsed: false,
                show: None,
                effective_show: Show::All,
                can_rename: false,
                can_delete: false,
                emoji: None,
                sort: None,
                effective_sort: Default::default(),
                can_move_up: false,
                can_move_down: false,
            },
        ],
        ..ViewState::default()
    };
    let quiet = view(vec![row("C1", false, 0, false), row("D1", false, 0, false)]);
    assert_eq!(quiet.rail_badge(), RailBadge::default());
    // The core never draws a muted row unread (realtime test rail_badge_skips_muted_unread).
    let muted = view(vec![row("C1", false, 2, true), row("D1", false, 0, false)]);
    assert_eq!(
        muted.rail_badge(),
        RailBadge {
            unread: false,
            mentions: 2,
            reminders: 0,
        },
        "a muted unread leaves the dot off, its mentions count"
    );
    let both = view(vec![row("C1", false, 2, true), row("D1", true, 3, false)]);
    assert_eq!(
        both.rail_badge(),
        RailBadge {
            unread: true,
            mentions: 5,
            reminders: 0,
        }
    );
}

#[test]
fn dm_row_uses_display_name() {
    let mut d = conv("D1", "U2", ConversationKind::Im, None);
    d.dm_peer = Some("U2".into());
    d.unread = true;
    d.mentions = 2;
    let s = sidebar(
        &[d],
        &SidebarLayout::default(),
        None,
        &Default::default(),
        &Names,
    );
    assert_eq!(
        s[0].rows[0],
        ChannelRow {
            id: "D1".into(),
            peer: Some("U2".into()),
            name: "Bob B".into(),
            kind: ChannelKind::Im,
            unread: true,
            mentions: 2,
            avatar: Some(MediaKey("https://avatars.slack-edge.com/bob_72.png".into())),
            has_draft: false,
            last_activity: None,
            member_count: 0,
            muted: false,
            presence: None,
            out_of_sight: false,
            starred: false,
            a11y_label: String::new(),
            general: false,
            second_name: String::new(),
            search_name: String::new(),
            last_message: String::new(),
            aliases: Vec::new(),
            home: SectionKind::DirectMessages,
            vip: false,
            vip_can_change: false,
            lifted_from: None,
            status: None,
        }
    );
}
