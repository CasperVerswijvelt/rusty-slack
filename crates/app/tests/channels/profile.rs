//! The profile popover, the set-status modal and the status emoji next to names. Headless, on
//! demo data: Barbara (UDEMO6) posts in #announcements and has a status.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Availability, ClearAfter, Command, VipCommand};
use support::{count, demo_runtime_keys, focused_key, has_key, info, press, settle, wait};

const ANNOUNCEMENTS: &str = "CDEMOANN";
const BARBARA: &str = "UDEMO6";
const SHIFT_CMD: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn open_announcements() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(ANNOUNCEMENTS);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(ANNOUNCEMENTS)
    });
    settle(&mut rt);
    rt
}

/// The ts of a drawn message of Barbara's that shows its header.
fn barbara_ts(rt: &Runtime<State>) -> String {
    rt.state
        .view_state()
        .messages
        .iter()
        .filter(|m| m.show_header && m.author_id.as_deref() == Some(BARBARA))
        .find(|m| info(rt, &format!("author-{}", m.ts)).is_some())
        .expect("a drawn message of Barbara's")
        .ts
        .clone()
}

fn open_profile(rt: &mut Runtime<State>) {
    let ts = barbara_ts(rt);
    rt.click(&format!("author-{ts}"));
    wait(rt, "the profile", |s| s.view_state().profile.is_some());
}

fn open_status_modal(rt: &mut Runtime<State>) {
    press(rt, Key::Command('y'), SHIFT_CMD);
    assert!(has_key(rt, "status-modal"));
}

#[test]
fn clicking_author_name_opens_profile() {
    let mut rt = open_announcements();
    let ts = barbara_ts(&rt);
    rt.click(&format!("author-{ts}"));
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::OpenProfile { user_id } if user_id == BARBARA)
        ),
        1
    );
    wait(&mut rt, "the profile", |s| s.view_state().profile.is_some());
    assert!(has_key(&rt, "profile-popover"));
    assert!(has_key(&rt, "profile-message"));
    // The avatar opens it too, and Esc closes it.
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(count(&rt, |c| matches!(c, Command::CloseProfile)), 1);
    wait(&mut rt, "the profile to close", |s| {
        s.view_state().profile.is_none()
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "profile-popover"));
    rt.click(&format!("author-avatar-{ts}"));
    wait(&mut rt, "the profile", |s| s.view_state().profile.is_some());
}

#[test]
fn profile_message_button_opens_dm() {
    let mut rt = open_announcements();
    open_profile(&mut rt);
    rt.click("profile-message");
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::OpenDm { users } if users == &[BARBARA.to_string()])
        ),
        1
    );
}

#[test]
fn cmd_shift_y_opens_status_modal() {
    let mut rt = open_announcements();
    assert!(!has_key(&rt, "status-modal"));
    open_status_modal(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("status-input"));
    // Presets show while the field is empty.
    assert!(has_key(&rt, "status-preset-0"));
    // Esc closes it.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "status-modal"));
}

#[test]
fn preset_click_fills_status_and_clear_after() {
    let mut rt = open_announcements();
    open_status_modal(&mut rt);
    rt.click("status-preset-0");
    let (text, emoji, clear) = rt.state.status_modal_fields().unwrap();
    assert_eq!(text, "In a meeting");
    assert_eq!(emoji.as_deref(), Some("calendar"));
    assert_eq!(clear, ClearAfter::Hour1);
    // The presets give way to the typed text.
    settle(&mut rt);
    assert!(!has_key(&rt, "status-preset-0"));
    // The clear-after field opens a menu of every option; a pick changes it.
    rt.click("status-clear-after");
    assert!(has_key(&rt, "status-clear-menu-4"));
    rt.click("status-clear-menu-5");
    let (_, _, clear) = rt.state.status_modal_fields().unwrap();
    assert_eq!(clear, ClearAfter::ThisWeek);
}

#[test]
fn save_sends_set_status() {
    let mut rt = open_announcements();
    open_status_modal(&mut rt);
    // Nothing to save yet: Save is disabled.
    rt.click("status-save");
    assert_eq!(count(&rt, |c| matches!(c, Command::Availability(_))), 0);
    rt.click("status-preset-1");
    rt.click("status-save");
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::Availability(_)))
            .collect::<Vec<_>>(),
        [&Command::Availability(Availability::SetStatus {
            text: "Commuting".into(),
            emoji: "bus".into(),
            clear: ClearAfter::Minutes30,
            pause: false,
        })]
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "status-modal"));
}

#[test]
fn status_emoji_shows_after_author_name() {
    let rt = open_announcements();
    let m = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| {
            m.show_header
                && m.author_status.is_some()
                && info(&rt, &format!("author-{}", m.ts)).is_some()
        })
        .expect("a drawn message whose author has a status");
    let name = info(&rt, &format!("author-{}", m.ts)).unwrap().rect;
    let emoji = info(&rt, &format!("author-status-{}", m.ts))
        .expect("the status emoji")
        .rect;
    // 8 px to the right of the name, 16 px square, on the same line.
    assert!((emoji[0] - (name[0] + name[2]) - 8.0).abs() < 1.5, "gap");
    assert!((emoji[3] - 16.0).abs() < 1.5, "size");
}

const LOW_H: f32 = 640.0;

/// A short window, so the opener sits low and the card cannot hang below it: Barbara's lowest
/// drawn header is clicked. Returns the runtime and that header's timestamp.
fn open_low_profile() -> (Runtime<State>, String) {
    let mut rt = Runtime::new(
        support::demo_state(),
        rusty_slack::ui::view,
        (1200.0, LOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click(ANNOUNCEMENTS);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(ANNOUNCEMENTS)
    });
    settle(&mut rt);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .filter(|m| m.show_header && m.author_id.as_deref() == Some(BARBARA))
        .filter(|m| {
            info(&rt, &format!("author-{}", m.ts)).is_some_and(|i| i.rect[1] + i.rect[3] < LOW_H)
        })
        .max_by(|a, b| {
            let y = |m: &slack_core::MessageRow| {
                info(&rt, &format!("author-{}", m.ts)).unwrap().rect[1]
            };
            y(a).total_cmp(&y(b))
        })
        .expect("a drawn message of Barbara's")
        .ts
        .clone();
    rt.click(&format!("author-{ts}"));
    wait(&mut rt, "the profile", |s| s.view_state().profile.is_some());
    (rt, ts)
}

#[test]
fn profile_popover_stays_inside_window() {
    let (rt, _) = open_low_profile();
    let [x, y, w, h] = info(&rt, "profile-popover").expect("the card").rect;
    assert!(x >= 8.0 && y >= 8.0, "inside at top left: {x} {y}");
    assert!(x + w <= 1200.0 - 8.0, "right edge {}", x + w);
    // Nothing is cut: the 12 px padding still sits under the button.
    let b = info(&rt, "profile-message").expect("the button").rect;
    assert!(
        b[1] + b[3] + 12.0 <= y + h + 0.5,
        "padding cut: card {y}+{h}, button {b:?}"
    );
    assert!(y + h <= LOW_H - 8.0, "bottom edge {}, height {h}", y + h);
}

#[test]
fn profile_popover_keeps_opener_visible() {
    let (rt, ts) = open_low_profile();
    let [px, py, pw, ph] = info(&rt, "profile-popover").expect("the card").rect;
    let [ox, oy, ow, oh] = info(&rt, &format!("author-{ts}")).expect("the opener").rect;
    let apart = px >= ox + ow || px + pw <= ox || py >= oy + oh || py + ph <= oy;
    assert!(
        apart,
        "card {px},{py},{pw},{ph} covers the opener {ox},{oy},{ow},{oh}"
    );
}

/// Closing a modal under a pane view must not focus the composer hidden below it.
#[test]
fn closing_modal_under_pane_view_keeps_focus() {
    let mut rt = open_announcements();
    rt.click("rail-tile-Files");
    wait(&mut rt, "the Files view", |s| s.view_state().view.is_some());
    settle(&mut rt);
    open_status_modal(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "status-modal"));
    assert!(!rt.state.composer_focused());
    // The details modal closed over the same view: still no focus on the hidden composer.
    press(
        &mut rt,
        Key::Command('i'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(&mut rt, "the details", |s| s.view_state().details.is_some());
    settle(&mut rt);
    assert!(has_key(&rt, "details-modal"));
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the details closed", |s| {
        s.view_state().details.is_none()
    });
    settle(&mut rt);
    assert!(!rt.state.composer_focused());
}

fn card_vip(s: &State) -> Option<bool> {
    s.view_state().profile.as_ref().map(|p| p.vip)
}

#[test]
fn the_cards_vip_button_adds_and_removes() {
    let mut rt = open_announcements();
    open_profile(&mut rt);
    let label = |rt: &Runtime<State>| info(rt, "profile-vip").expect("the toggle").label;
    assert_eq!(label(&rt).as_deref(), Some("Add to VIPs"));
    rt.click("profile-vip");
    wait(&mut rt, "added", |s| card_vip(s) == Some(true));
    assert_eq!(label(&rt).as_deref(), Some("Remove from VIPs"));
    rt.click("profile-vip");
    wait(&mut rt, "removed", |s| card_vip(s) == Some(false));
    assert_eq!(label(&rt).as_deref(), Some("Add to VIPs"));
}

#[test]
fn without_writes_the_card_only_tags_a_vip() {
    let mut rt = open_announcements();
    open_profile(&mut rt);
    let lock = |rt: &mut Runtime<State>| {
        support::lock_vips(&mut rt.state);
        rt.invalidate();
        settle(rt);
    };
    lock(&mut rt);
    assert!(!has_key(&rt, "profile-vip"));
    assert!(!has_key(&rt, "profile-vip-tag"));
    rt.state.send(Command::Vip(VipCommand::Set {
        user: BARBARA.into(),
        vip: true,
    }));
    wait(&mut rt, "added", |s| card_vip(s) == Some(true));
    lock(&mut rt);
    assert!(!has_key(&rt, "profile-vip"));
    assert!(has_key(&rt, "profile-vip-tag"));
}
