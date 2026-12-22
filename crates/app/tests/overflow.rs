//! A long name never leaves its container: dialogs, the profile card, the details modal, the
//! toast and the thread composer's checkbox row. The thread test runs at 1200x800 (the pane is
//! closed at the minimum window), the rest at the minimum window (732x540).

mod support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};
use slack_core::Toast;
use support::{demo_state, has_key, info, press, settle, wait};

const PROJECTS: &str = "LDEMOPROJ";
const BARBARA: &str = "UDEMO6";
const ANNOUNCEMENTS: &str = "CDEMOANN";
const GENERAL: &str = "CDEMOGEN";
const RANDOM: &str = "CDEMORND";
const SHIFT_CMD: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

/// An 80 character name with no break in it.
fn long() -> String {
    "Wonderfullylongname".repeat(5)[..80].to_string()
}

fn small() -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, MIN_WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn open_channel(rt: &mut Runtime<State>, id: &'static str) {
    wait(rt, "sections", |s| s.view_state().sections_editable);
    rt.click(id);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
    settle(rt);
}

/// Every drawn element whose text holds one of `needles`, and every one keyed in `keys`, lies
/// wholly inside the `container`.
fn assert_contained(rt: &Runtime<State>, container: &str, needles: &[&str], keys: &[&str]) {
    let c = info(rt, container)
        .unwrap_or_else(|| panic!("no {container}"))
        .rect;
    let mut seen = 0;
    let out: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && (e
                    .text
                    .as_deref()
                    .is_some_and(|t| needles.iter().any(|n| t.contains(n)))
                    || e.key.as_deref().is_some_and(|k| keys.contains(&k)))
        })
        .inspect(|_| seen += 1)
        .filter(|e| {
            e.rect[0] < c[0] - 0.5
                || e.rect[1] < c[1] - 0.5
                || e.rect[0] + e.rect[2] > c[0] + c[2] + 0.5
                || e.rect[1] + e.rect[3] > c[1] + c[3] + 0.5
        })
        .map(|e| (e.key, e.text, e.rect))
        .collect();
    assert!(seen > 0, "nothing of {needles:?} {keys:?} drawn");
    assert!(out.is_empty(), "passes {container} {c:?}: {out:#?}");
}

/// The text of a dialog wraps: its box is taller than one line (a text box is never wider than
/// its parent, so a line that runs on shows only as a single line's height).
fn assert_wrapped(rt: &Runtime<State>, needle: &str) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(needle)))
        .unwrap_or_else(|| panic!("no text with {needle}"));
    let line = e.text_style.as_ref().expect("a text style").line_height;
    assert!(
        e.rect[3] >= 1.5 * line,
        "{needle} is {} tall, one line is {line}",
        e.rect[3]
    );
}

#[test]
fn confirm_dialog_body_wraps_inside_the_dialog() {
    let mut rt = small();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let r = info(&rt, &format!("section-header-{PROJECTS}"))
        .expect("header")
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    rt.click("section-menu-delete");
    settle(&mut rt);
    assert!(has_key(&rt, "section-delete-confirm"));
    assert_wrapped(&rt, "Channels and conversations");
    assert_contained(
        &rt,
        "section-delete-confirm",
        &["Channels and conversations"],
        &[
            "section-delete-confirm-cancel",
            "section-delete-confirm-delete",
        ],
    );
}

#[test]
fn confirm_dialog_title_stays_inside_the_dialog() {
    let mut rt = small();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.edit_view(|v| v.workspace_name = long());
    rt.invalidate();
    settle(&mut rt);
    rt.click("workspace-header");
    settle(&mut rt);
    rt.click("workspace-menu-signout");
    settle(&mut rt);
    assert!(has_key(&rt, "sign-out-confirm"));
    assert_wrapped(&rt, "Sign out of");
    assert_contained(
        &rt,
        "sign-out-confirm",
        &["Sign out of"],
        &["sign-out-confirm-cancel", "sign-out-confirm-signout"],
    );
}

/// `n` characters of one long word.
fn word(n: usize) -> String {
    "Wonderfullylongname".repeat(n / 19 + 1)[..n].to_string()
}

/// Opens Barbara's card (or, `own`, the signed-in user's) with a name, title and status of the
/// given lengths, in a window of `size`.
fn profile_with(size: (f32, f32), own: bool, lens: (usize, usize, usize)) -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    open_channel(&mut rt, ANNOUNCEMENTS);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .filter(|m| m.show_header && m.author_id.as_deref() == Some(BARBARA))
        .find(|m| info(&rt, &format!("author-{}", m.ts)).is_some())
        .expect("a message of Barbara's")
        .ts
        .clone();
    rt.click(&format!("author-{ts}"));
    wait(&mut rt, "the profile", |s| s.view_state().profile.is_some());
    rt.state.edit_view(|v| {
        let p = v.profile.as_mut().expect("profile");
        p.is_self = own;
        p.name = word(lens.0);
        p.title = Some(word(lens.1));
        let e = p.status.as_ref().map(|s| s.0.clone());
        p.status = e.map(|e| (e, word(lens.2), word(lens.2)));
    });
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// The card's action button lies wholly inside the window, whoever the card is of.
#[test]
fn profile_button_stays_inside_the_window() {
    for size in [MIN_WINDOW, (1100.0, 800.0)] {
        for (own, key) in [(false, "profile-message"), (true, "profile-set-status")] {
            for lens in [(38, 43, 51), (88, 160, 160)] {
                let rt = profile_with(size, own, lens);
                let b = info(&rt, key).unwrap_or_else(|| panic!("no {key}")).rect;
                let card = info(&rt, "profile-popover").expect("card").rect;
                assert!(
                    b[0] >= 0.0
                        && b[1] >= 0.0
                        && b[0] + b[2] <= size.0
                        && b[1] + b[3] <= size.1,
                    "{key} {b:?} outside {size:?} ({lens:?}), card {card:?}"
                );
                assert!(card[1] >= 0.0 && card[1] + card[3] <= size.1, "card {card:?}");
            }
        }
    }
}

#[test]
fn profile_name_is_one_line() {
    let rt = profile_with(MIN_WINDOW, false, (88, 43, 51));
    let n = info(&rt, "profile-name").expect("name").rect[3];
    let line = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("profile-name"))
        .and_then(|e| e.text_style)
        .expect("style")
        .line_height;
    assert!(n < 1.5 * line, "name is {n} tall, one line is {line}");
}

#[test]
fn details_title_stays_clear_of_the_close_button() {
    let mut rt = small();
    open_channel(&mut rt, RANDOM);
    press(&mut rt, Key::Command('i'), SHIFT_CMD);
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    rt.state
        .edit_view(|v| v.details.as_mut().expect("details").title = long());
    rt.invalidate();
    settle(&mut rt);
    assert_contained(&rt, "details-modal", &["Wonderfully"], &["details-close"]);
    let t = info(&rt, "details-title").expect("title").rect;
    let c = info(&rt, "details-close").expect("close").rect;
    assert!(
        t[0] + t[2] <= c[0] + 0.5,
        "title {t:?} runs under close {c:?}"
    );
}

#[test]
fn toast_with_a_long_name_keeps_its_action_inside_the_pane() {
    let mut rt = small();
    open_channel(&mut rt, RANDOM);
    rt.state.edit_view(|v| {
        v.toast = Some(Toast {
            text: format!("Moved {} to Later", long()),
            undo: Some(slack_core::Command::CloseProfile),
            label: "Undo".into(),
            seq: 1,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    let pill = info(&rt, "toast-1").expect("toast").rect;
    assert!(
        pill[0] >= 0.0 && pill[0] + pill[2] <= MIN_WINDOW.0,
        "pill {pill:?}"
    );
    assert_contained(&rt, "toast-1", &["Wonderfully"], &["toast-undo"]);
    // Inside the composer's span, so clear of the sidebar.
    let pane = info(&rt, "composer").expect("composer").rect;
    assert!(
        pill[0] >= pane[0] && pill[0] + pill[2] <= pane[0] + pane[2],
        "pill {pill:?} outside the composer {pane:?}"
    );
}

#[test]
fn short_toast_is_centred_on_the_composer() {
    let mut rt = small();
    open_channel(&mut rt, RANDOM);
    rt.state.edit_view(|v| {
        v.toast = Some(Toast {
            text: "Saved for later".into(),
            undo: None,
            label: String::new(),
            seq: 1,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    let pill = info(&rt, "toast-1").expect("toast").rect;
    let c = info(&rt, "composer").expect("composer").rect;
    let (a, b) = (pill[0] + pill[2] / 2.0, c[0] + c[2] / 2.0);
    assert!((a - b).abs() <= 0.5, "pill centre {a}, composer centre {b}");
}

#[test]
fn details_topic_wraps_one_long_word() {
    let mut rt = small();
    open_channel(&mut rt, RANDOM);
    press(&mut rt, Key::Command('i'), SHIFT_CMD);
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    rt.state
        .edit_view(|v| v.details.as_mut().expect("details").topic = long());
    rt.invalidate();
    settle(&mut rt);
    assert_contained(&rt, "details-field-topic", &["Wonderfully"], &[]);
    assert_wrapped(&rt, "Wonderfully");
}

#[test]
fn thread_also_send_label_stays_inside_the_composer() {
    let mut rt = support::demo_runtime();
    open_channel(&mut rt, GENERAL);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    rt.state
        .edit_view(|v| v.thread.as_mut().expect("thread").broadcast_target = Some(long()));
    rt.invalidate();
    settle(&mut rt);
    assert_contained(
        &rt,
        "inspector-pane",
        &["Wonderfully"],
        &["thread-broadcast"],
    );
}

#[test]
fn composer_wraps_one_long_word() {
    let mut rt = small();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let rest = info(&rt, "composer").expect("composer").rect[3];
    support::type_text(&mut rt, &"x".repeat(200));
    settle(&mut rt);
    let grown = info(&rt, "composer").expect("composer").rect[3];
    assert!(grown > rest + 10.0, "one line of {grown}, was {rest}");
}

#[test]
fn inline_edit_wraps_one_long_word() {
    let mut state = demo_state();
    state.edit_view(|v| {
        let n = v.messages.len();
        let own = std::sync::Arc::make_mut(&mut v.messages[n - 1]);
        own.is_own = true;
        own.edit_text = Some("short".into());
        own.edit_doc = Some(slack_core::Doc::from_mrkdwn("short"));
        v.last_own_ts = Some(own.ts.clone());
    });
    let mut rt = Runtime::new(state, ui::view, MIN_WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert!(has_key(&rt, "edit-input"), "no inline edit");
    let rest = info(&rt, "edit-input").expect("edit").rect[3];
    support::type_text(&mut rt, &"x".repeat(300));
    settle(&mut rt);
    let grown = info(&rt, "edit-input").expect("edit").rect[3];
    assert!(grown > rest + 10.0, "one line of {grown}, was {rest}");
}
