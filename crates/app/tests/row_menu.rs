//! The sidebar row menu: mute, notifications, copy and close (sidebar filters T3). Headless, on
//! the demo workspace.

mod support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{ChannelKind, Command, Level, TempMuteFor, channel_url};
use support::{
    count, demo_runtime_keys, has_key, has_text, hover, info, settle, wait, wait_synced,
};

/// Public, read, not open.
const DESIGN: &str = "CDEMODSN";
/// The demo's muted channel.
const RANDOM: &str = "CDEMORND";
const DM: &str = "DDEMO2";
const GROUP: &str = "GDEMO1";

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    assert_ne!(rt.state.view_state().selected.as_deref(), Some(DESIGN));
    rt
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

fn open_sub(rt: &mut Runtime<State>, parent: &str) {
    hover(rt, parent);
    settle(rt);
}

/// The menu's top-level items among `keys`, top to bottom.
fn shown(rt: &Runtime<State>) -> Vec<&'static str> {
    let keys = [
        "row-menu-read",
        "row-menu-star",
        "row-menu-move",
        "row-menu-mute",
        "row-menu-notifications",
        "row-menu-copy",
        "row-menu-leave",
        "row-menu-close",
    ];
    let mut at: Vec<(f32, &str)> = keys
        .into_iter()
        .filter_map(|k| info(rt, k).map(|e| (e.rect[1], k)))
        .collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    at.into_iter().map(|(_, k)| k).collect()
}

const CHANNEL_ITEMS: [&str; 6] = [
    "row-menu-star",
    "row-menu-move",
    "row-menu-mute",
    "row-menu-notifications",
    "row-menu-copy",
    "row-menu-leave",
];

const DM_ITEMS: [&str; 6] = [
    "row-menu-star",
    "row-menu-move",
    "row-menu-mute",
    "row-menu-notifications",
    "row-menu-copy",
    "row-menu-close",
];

/// The open menu's items are `base`, after "Mark as read" when the row is unread.
fn assert_items(rt: &Runtime<State>, id: &str, base: &[&str]) {
    let unread = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .any(|r| r.id == id && (r.unread || r.mentions > 0));
    let mut want = base.to_vec();
    if unread {
        want.insert(0, "row-menu-read");
    }
    assert_eq!(shown(rt), want, "{id}");
}

#[test]
fn a_public_channel_offers_leave_and_mute() {
    let mut rt = ready();
    right_click(&mut rt, DESIGN);
    assert_items(&rt, DESIGN, &CHANNEL_ITEMS);
    assert!(has_text(&rt, "Mute channel"));
}

#[test]
fn a_private_channel_has_the_channel_items() {
    let mut rt = ready();
    // The demo has no private channel with you in it: show this row as private.
    rt.state.edit_view(|v| {
        for sec in &mut v.sections {
            for r in &mut sec.rows {
                if r.id == DESIGN {
                    r.kind = ChannelKind::PrivateChannel;
                }
            }
        }
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    right_click(&mut rt, DESIGN);
    assert_items(&rt, DESIGN, &CHANNEL_ITEMS);
}

#[test]
fn a_dm_and_a_group_dm_offer_close_not_leave() {
    for id in [DM, GROUP] {
        let mut rt = ready();
        right_click(&mut rt, id);
        assert_items(&rt, id, &DM_ITEMS);
        assert!(has_text(&rt, "Mute conversation"), "{id}");
        assert!(has_text(&rt, "Close conversation"), "{id}");
    }
}

#[test]
fn a_muted_row_offers_unmute() {
    let mut rt = ready();
    right_click(&mut rt, RANDOM);
    eprintln!(
        "DBG {:?}",
        rt.elements()
            .into_iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.contains("menu"))
                || e.text.as_deref().is_some_and(|t| t.contains("ute")))
            .map(|e| (e.key, e.text, e.label, e.exiting))
            .collect::<Vec<_>>()
    );
    assert!(has_text(&rt, "Unmute channel"));
    rt.click("row-menu-mute");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::Unmute {
            channel: RANDOM.into()
        }]
    );
}

#[test]
fn a_temporarily_muted_row_offers_unmute() {
    let mut rt = ready();
    right_click(&mut rt, DESIGN);
    open_sub(&mut rt, "row-menu-notifications");
    rt.click("bell-temp-0");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::TempMute {
            channel: DESIGN.into(),
            mute: TempMuteFor::OneHour
        }]
    );
    wait(&mut rt, "the toast", |s| s.view_state().toast.is_some());
    right_click(&mut rt, DESIGN);
    assert!(has_text(&rt, "Unmute channel"));
    open_sub(&mut rt, "row-menu-notifications");
    assert!(has_key(&rt, "bell-temp-until"));
}

#[test]
fn mute_and_unmute_a_row_that_is_not_open() {
    let mut rt = ready();
    let open = rt.state.view_state().selected.clone();
    right_click(&mut rt, DESIGN);
    rt.click("row-menu-mute");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SetMuted {
            channel: DESIGN.into(),
            muted: true
        }]
    );
    wait(&mut rt, "muted", |s| {
        s.view_state()
            .sections
            .iter()
            .flat_map(|x| &x.rows)
            .any(|r| r.id == DESIGN && r.muted)
    });
    right_click(&mut rt, DESIGN);
    assert!(has_text(&rt, "Unmute channel"));
    rt.click("row-menu-mute");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Unmute {
            channel: DESIGN.into()
        })
    );
    assert_eq!(rt.state.view_state().selected, open);
}

#[test]
fn a_level_set_from_a_row_changes_that_conversation() {
    let mut rt = ready();
    right_click(&mut rt, DESIGN);
    open_sub(&mut rt, "row-menu-notifications");
    for key in [
        "bell-all",
        "bell-mentions",
        "bell-mute",
        "bell-temp-0",
        "bell-temp-1",
        "bell-edit-prefs",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
    assert!(!has_key(&rt, "bell-more"), "no second level");
    rt.click("bell-all");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SetChannelLevel {
            channel: DESIGN.into(),
            level: Level::Everything
        }]
    );
}

fn copy(rt: &mut Runtime<State>, id: &str, item: &str) -> Option<String> {
    right_click(rt, id);
    open_sub(rt, "row-menu-copy");
    rt.click(item);
    rt.take_copy_request().as_deref().map(String::from)
}

fn toasts(rt: &Runtime<State>, want: &str) -> usize {
    count(
        rt,
        |c| matches!(c, Command::ShowToast { text } if text == want),
    )
}

#[test]
fn copy_name_and_link_reach_the_clipboard() {
    let mut rt = ready();
    let url = rt.state.view_state().workspace_url.clone();
    assert_eq!(
        copy(&mut rt, DESIGN, "row-menu-copy-name").as_deref(),
        Some("#design")
    );
    assert_eq!(toasts(&rt, "Name copied"), 1);
    let link = channel_url(&url, DESIGN);
    assert_eq!(copy(&mut rt, DESIGN, "row-menu-copy-link"), Some(link));
    assert_eq!(toasts(&rt, "Link copied"), 1);
    let name = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|x| &x.rows)
        .find(|r| r.id == DM)
        .map(|r| r.name.clone());
    assert_eq!(copy(&mut rt, DM, "row-menu-copy-name"), name);
}

#[test]
fn close_removes_the_row_and_opens_the_neighbour() {
    let mut rt = ready();
    rt.click(DM);
    wait(&mut rt, "the DM", |s| {
        s.view_state().selected.as_deref() == Some(DM)
    });
    right_click(&mut rt, DM);
    rt.click("row-menu-close");
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::CloseConversation { channel } if channel == DM)
        ),
        1
    );
    wait(&mut rt, "the neighbour", |s| {
        s.view_state().selected.as_deref().is_some_and(|c| c != DM)
    });
    assert!(!has_key(&rt, DM));
}
