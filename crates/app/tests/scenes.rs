//! Scene snaps for critique (D24). `RUSTY_SLACK_SCENES=<dir> cargo test -p rusty-slack --test
//! scenes -- --ignored` writes `<name>-light.png` and `<name>-dark.png` of the message pane for
//! each scene below. To add a scene: write a function that sets the state up and add it to
//! `SCENES`.

use rune::{Env, ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Doc, DocBlock, Inline, SendState, Source, Style};
use support::step;

#[path = "scenes/autocomplete.rs"]
mod autocomplete;
#[path = "scenes/channels.rs"]
mod channels;
#[path = "scenes/details.rs"]
mod details;
#[path = "scenes/forward.rs"]
mod forward;
#[path = "scenes/new_message.rs"]
mod new_message;
#[path = "scenes/notify.rs"]
mod notify;
#[path = "scenes/pins.rs"]
mod pins;
#[path = "scenes/profile.rs"]
mod profile;
#[path = "scenes/schedule.rs"]
mod schedule;
#[path = "scenes/slash.rs"]
mod slash;
mod support;

type Scene = fn(&mut Runtime<State>);

const SCENES: &[(&str, Scene)] = &[
    ("composer-empty", |_| {}),
    ("composer-text", composer_text),
    ("composer_rich", composer_rich),
    ("link_dialog", link_dialog),
    ("upload-strip", upload_strip),
    ("upload-strip-failed", upload_strip_failed),
    ("failed-send", failed_send),
    ("hover-toolbar", hover_toolbar),
    ("more-menu", more_menu),
    ("inline-edit", inline_edit),
    ("delete-confirm", delete_confirm),
    ("workspace-menu", workspace_menu),
    ("sign-out-confirm", sign_out_confirm),
    ("rail-unread", rail_unread),
    ("presence-typing", presence_typing),
    ("search-empty", |_| {}),
    ("search-hints", search_hints),
    ("search-hints-people", search_hints_people),
    ("search-hints-empty", search_hints_empty),
    ("search-results", |rt| search_for(rt, "deploy")),
    ("search-none", |rt| search_for(rt, "zzzqqqxxx")),
    ("search-error", search_error),
    ("search-result-hover", search_result_hover),
    ("jump-channel", jump_channel),
    ("jump-thread", jump_thread),
    ("jump-mention", jump_mention),
    ("new-divider", new_divider),
    ("connecting-banner", connecting_banner),
    ("older-loaded", older_loaded),
    ("live-event", live_event),
    ("thread-open", thread_open),
    ("thread-broadcast-checked", thread_broadcast_checked),
    ("thread-resized", thread_resized),
    ("thread-typing", thread_typing),
    ("reactions", reactions),
    ("emoji-picker", emoji_picker),
    ("emoji-picker-composer", emoji_picker_composer),
    ("emoji-picker-scrolled", emoji_picker_scrolled),
    ("design-images", design_images),
    ("design-file-card", design_file_card),
    ("design-emoji", design_emoji),
    ("design-emoji-reaction", design_emoji_reaction),
    ("design-file-card-disabled", design_file_card_disabled),
    ("switcher-query", switcher_query),
    ("switcher-recents", switcher_recents),
    ("switcher-zoom-recents", switcher_zoom_recents),
    ("sidebar-draft", |_| {}),
    ("zoom-125", zoom_125),
    ("prefs", |rt| cmd(rt, ',')),
    ("prefs-custom", prefs_custom),
    ("theme-aubergine", |rt| theme(rt, "aubergine")),
    ("theme-clementine", |rt| theme(rt, "clementine")),
    ("theme-banana", |rt| theme(rt, "banana")),
    ("theme-jade", |rt| theme(rt, "jade")),
    ("theme-lagoon", |rt| theme(rt, "lagoon")),
    ("theme-barbra", |rt| theme(rt, "barbra")),
    ("theme-gray", |rt| theme(rt, "gray")),
    ("theme-moodindigo", |rt| theme(rt, "moodindigo")),
    ("theme-custom-yellow", |rt| custom_theme(rt, "#f2c744")),
    ("menu-submenu", menu_submenu),
    ("form-modal-error", form_modal_error),
    ("toast-undo", toast_undo),
    ("sidebar-sections", sidebar_sections),
    ("sidebar-collapsed", sidebar_collapsed),
    ("sidebar-row-menu", sidebar_row_menu),
    ("sidebar-header-menu", sidebar_header_menu),
    ("create-section-modal", create_section_modal),
    ("view-unreads", view_unreads),
    ("view-unreads-empty", view_unreads_empty),
    ("view-threads", view_threads),
    ("view-loading", view_loading),
    ("view-dms", view_dms),
    ("view-activity", view_activity),
    ("view-activity-mentions", view_activity_mentions),
    ("side-dms-with-thread", side_dms_with_thread),
    ("side-dms-picked", view_dms_picked),
    ("rail-activity-badge", rail_activity_badge),
    ("side-later", side_later),
    ("view-files", view_files),
    ("rail-more-menu", rail_more_menu),
    ("message-saved", message_saved),
    ("remind-menu", remind_menu),
    ("remind-menu-more", remind_menu_more),
    ("browser", channels::browser),
    ("browser-search", channels::browser_search),
    ("create-channel", channels::create_channel),
    ("create-channel-error", channels::create_channel_error),
    ("sidebar-add-channels-menu", channels::add_channels_menu),
    ("new-message", new_message::new_message),
    ("new-message-chips", new_message::new_message_chips),
    ("profile", profile::profile),
    ("status-modal", profile::status),
    ("names-status", profile::names),
    ("t10-channel", pins::channel),
    ("t10-pins", pins::list),
    ("t10-add", pins::add),
    ("t12-toolbar", forward::toolbar),
    ("t12-forward-dropdown", forward::dropdown),
    ("t12-forward", forward::picked),
    ("t14-menu", schedule::menu),
    ("t14-custom", schedule::custom),
    ("t14-view", schedule::view),
    ("t14-note", schedule::note),
    ("scheduled-edit", schedule::edit),
    ("autocomplete_people", autocomplete::people),
    ("autocomplete_emoji", autocomplete::emoji),
    ("autocomplete_channels", autocomplete::channels),
    ("autocomplete_commands", autocomplete::commands),
    ("ephemeral", slash::ephemeral),
    ("details_about", details::about),
    ("details_settings", details::settings_tab),
    ("details_dm", details::dm),
    ("edit_topic", details::edit_topic),
    ("archive_confirm", details::archive_confirm),
    ("remove_confirm", details::remove_confirm),
    ("details_members", details::members_tab),
    ("add_people", details::add_people),
    ("details_integrations", details::integrations_tab),
    ("bell_menu", notify::bell_menu),
    ("pause_menu", notify::pause_menu),
    ("rail_paused", notify::rail_paused),
    ("prefs_notifications", notify::prefs_notifications),
    (
        "prefs_notifications_sound",
        notify::prefs_notifications_sound,
    ),
    ("keyword_highlight", notify::keyword_highlight),
];

/// Scenes shot a moment after their setup, before the tint of a jump has faded.
const HELD: &[&str] = &["jump-channel", "jump-thread", "jump-mention"];

/// Scenes with a layer above the pane (menu, modal) or a change outside it (the sidebar) are shot
/// as the whole window.
const WHOLE_WINDOW: &[&str] = &[
    "t12-forward-dropdown",
    "t12-forward",
    "t14-menu",
    "t14-custom",
    "t14-view",
    "t14-note",
    "scheduled-edit",
    "t10-channel",
    "t10-pins",
    "t10-add",
    "more-menu",
    "delete-confirm",
    "workspace-menu",
    "sign-out-confirm",
    "rail-unread",
    "presence-typing",
    "search-empty",
    "search-hints",
    "search-hints-people",
    "search-hints-empty",
    "search-results",
    "search-none",
    "search-error",
    "search-result-hover",
    "jump-channel",
    "jump-thread",
    "jump-mention",
    "live-event",
    "thread-open",
    "thread-broadcast-checked",
    "thread-resized",
    "thread-typing",
    "emoji-picker",
    "emoji-picker-composer",
    "emoji-picker-scrolled",
    "design-images",
    "design-file-card",
    "design-emoji",
    "design-emoji-reaction",
    "design-file-card-disabled",
    "switcher-query",
    "switcher-recents",
    "switcher-zoom-recents",
    "sidebar-draft",
    "zoom-125",
    "prefs",
    "prefs-custom",
    "theme-aubergine",
    "theme-clementine",
    "theme-banana",
    "theme-jade",
    "theme-lagoon",
    "theme-barbra",
    "theme-gray",
    "theme-moodindigo",
    "theme-custom-yellow",
    "menu-submenu",
    "form-modal-error",
    "link_dialog",
    "sidebar-sections",
    "sidebar-collapsed",
    "sidebar-row-menu",
    "sidebar-header-menu",
    "create-section-modal",
    "view-unreads",
    "view-unreads-empty",
    "view-threads",
    "view-loading",
    "view-dms",
    "view-activity",
    "view-activity-mentions",
    "side-dms-with-thread",
    "side-dms-picked",
    "rail-activity-badge",
    "side-later",
    "view-files",
    "rail-more-menu",
    "message-saved",
    "remind-menu",
    "remind-menu-more",
    "browser",
    "browser-search",
    "create-channel",
    "create-channel-error",
    "sidebar-add-channels-menu",
    "new-message",
    "new-message-chips",
    "profile",
    "status-modal",
    "names-status",
    "autocomplete_people",
    "autocomplete_emoji",
    "autocomplete_channels",
    "autocomplete_commands",
    "details_about",
    "details_settings",
    "details_dm",
    "edit_topic",
    "archive_confirm",
    "remove_confirm",
    "details_members",
    "add_people",
    "details_integrations",
    "bell_menu",
    "pause_menu",
    "rail_paused",
    "prefs_notifications",
    "prefs_notifications_sound",
];

fn type_text(rt: &mut Runtime<State>, s: &str) {
    rt.key(KeyEvent {
        key: Key::Text(s.into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

fn newline(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::SHIFT,
    });
    rt.frame(1.0 / 60.0);
}

fn composer_text(rt: &mut Runtime<State>) {
    type_text(rt, "Thanks, I will take a look this afternoon.");
    newline(rt);
    type_text(rt, "Can you share the build log too?");
    newline(rt);
    type_text(rt, "It helps to see the full output.");
}

/// The rich composer: bold, italic, code and a link, a list and a quote, the caret in bold text
/// of the quote so the Bold and Quote strip buttons are active.
fn composer_rich(rt: &mut Runtime<State>) {
    let text = |t: &str, style: Style| Inline::Text {
        text: t.into(),
        style,
    };
    let on = |f: fn(&mut Style)| {
        let mut s = Style::default();
        f(&mut s);
        s
    };
    let plain = Style::default;
    let doc = Doc {
        blocks: vec![
            DocBlock::Paragraph(vec![
                text("Release notes: ", plain()),
                text("bold", on(|s| s.bold = true)),
                text(", ", plain()),
                text("italic", on(|s| s.italic = true)),
                text(", ", plain()),
                text("code", on(|s| s.code = true)),
                text(" and ", plain()),
                Inline::Link {
                    url: "https://example.com/notes".into(),
                    text: Some("a link".into()),
                    style: plain(),
                },
                text(" cc ", plain()),
                Inline::User("UDEMO1".into()),
            ]),
            DocBlock::List {
                ordered: false,
                indent: 0,
                offset: 0,
                border: false,
                items: vec![
                    vec![text("first change", plain())],
                    vec![text("second change", plain())],
                ],
            },
            DocBlock::Quote(vec![
                text("quoted: ", plain()),
                text("thanks all", on(|s| s.bold = true)),
            ]),
            DocBlock::code("cargo build --release"),
        ],
    };
    rt.state.set_composer_doc(&doc);
}

fn failed_send(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| {
        let m = std::sync::Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        m.send_state = SendState::Failed;
        m.local_id = Some(7);
    });
    // A pending row above it, dimmed.
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        let m = std::sync::Arc::make_mut(&mut v.messages[n - 2]);
        m.is_own = true;
        m.send_state = SendState::Pending;
        m.local_id = Some(6);
    });
}

/// Makes the last message yours; returns its ts.
fn own_last(rt: &mut Runtime<State>) -> String {
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = std::sync::Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        m.edit_text =
            Some("Shipping the fix this afternoon, I will post the build when it is green.".into());
        ts = m.ts.clone();
        v.last_own_ts = Some(ts.clone());
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    ts
}

fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn hover_row(rt: &mut Runtime<State>, ts: &str) {
    let (x, y) = center(rt, ts);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
}

fn hover_toolbar(rt: &mut Runtime<State>) {
    let ts = own_last(rt);
    hover_row(rt, &ts);
}

fn more_menu(rt: &mut Runtime<State>) {
    let ts = own_last(rt);
    hover_row(rt, &ts);
    rt.click(&format!("more-{ts}"));
}

fn inline_edit(rt: &mut Runtime<State>) {
    own_last(rt);
    rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::CMD,
    });
    rt.frame(1.0 / 60.0);
}

fn delete_confirm(rt: &mut Runtime<State>) {
    let ts = own_last(rt);
    hover_row(rt, &ts);
    rt.click(&format!("more-{ts}"));
    rt.click("menu-delete");
}

/// The active workspace tile's menu.
fn workspace_menu(rt: &mut Runtime<State>) {
    rt.click("workspace-tile-TDEMO");
}

/// The sign-out confirm, open over the whole window.
fn sign_out_confirm(rt: &mut Runtime<State>) {
    workspace_menu(rt);
    for _ in 0..30 {
        rt.frame(0.05);
    }
    rt.click("workspace-menu-signout");
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

/// Two initial tiles (the active ring on one) and the other workspace with an unread channel and
/// no mention: the ringed white dot.
fn rail_unread(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.add_second_demo());
    wait(rt, "the second workspace", |s| {
        s.view_in("TDEMO2").is_some_and(|v| !v.sections.is_empty())
    });
    rt.update(|s, _| {
        for team in ["TDEMO", "TDEMO2"] {
            s.edit_view_in(team, |v| {
                v.workspace_icon = None;
                if v.team_id == "TDEMO2" {
                    for row in v.sections.iter_mut().flat_map(|s| &mut s.rows) {
                        row.mentions = 0;
                        row.unread = true;
                    }
                }
            });
        }
    });
}

/// Someone typing under the composer (the demo only types while live).
fn presence_typing(rt: &mut Runtime<State>) {
    wait(rt, "presence", |s| {
        let rows = || s.view_state().sections.iter().flat_map(|s| &s.rows);
        rows().any(|r| r.presence == Some(slack_core::Presence::Away)) && rows().any(|r| r.muted)
    });
    let channel = rt.state.view_state().selected.clone().expect("a channel");
    rt.state.edit_view(|v| {
        v.typing = vec![slack_core::TypingEntry {
            channel,
            thread_ts: None,
            user: "UDEMO1".into(),
            name: "Ada Lovelace".into(),
        }];
    });
    rt.invalidate();
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// Cmd+G, a word half typed: the dropdown lists the modifiers it starts and the people and
/// channels it matches.
fn search_hints(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "fr");
}

/// Cmd+G, `gr` typed: the dropdown lists the demo people it matches, with their avatars.
fn search_hints_people(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "gr");
}

/// Cmd+G, nothing typed: the dropdown lists the modifiers.
fn search_hints_empty(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
}

/// Cmd+G, `query` typed and run, the first page shown.
fn search_for(rt: &mut Runtime<State>, query: &str) {
    cmd(rt, 'g');
    type_text(rt, query);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    wait(rt, "search results", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.status == slack_core::SearchStatus::Done)
    });
}

/// A result row under the pointer.
fn search_result_hover(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    let key = result_keys(rt).remove(1);
    hover_row(rt, &key);
}

/// The keys (`<channel>-<ts>`) of the results, newest first.
fn result_keys(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .view_state()
        .search
        .as_ref()
        .map(|v| {
            v.rows
                .iter()
                .map(|r| format!("{}-{}", r.channel_id, r.ts))
                .collect()
        })
        .unwrap_or_default()
}

/// Scrolls the results until the row `key` shows whole, then clicks it.
fn click_result(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        let whole = rt
            .elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key) && (e.visible[3] - e.rect[3]).abs() < 0.5);
        if whole {
            break;
        }
        rt.wheel(600.0, 400.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

/// Seconds after the jump the held scenes are shot: the tint is whole (the hold starts when the
/// entrance is over).
const HELD_AT: f64 = 0.6;

/// A search result of an old message clicked: its channel opens on a window around it, the row in
/// the middle with its tint (still holding).
fn jump_channel(rt: &mut Runtime<State>) {
    search_for(rt, "the");
    let key = result_keys(rt).pop().unwrap();
    click_result(rt, &key);
    wait(rt, "the window", |s| {
        let v = s.view_state();
        v.search.is_none() && v.highlight.is_some() && v.messages.len() > 10
    });
    for _ in 0..(HELD_AT * 60.0) as usize {
        step(rt, 1.0 / 60.0);
    }
    // The measured error of the centring, for the report of a scene run (`--nocapture`).
    let find = |f: &dyn Fn(&rune::ElementInfo) -> bool| rt.elements().into_iter().find(|e| f(e));
    let list = find(&|e| e.key.as_deref() == Some("message-list"));
    let tint = find(&|e| e.key.as_deref() == Some("flash"));
    if let (Some(list), Some(tint)) = (list, tint) {
        let mid = |r: [f32; 4]| r[1] + r[3] / 2.0;
        eprintln!(
            "jump-channel: tint centre {:.1} px, list centre {:.1} px",
            mid(tint.rect),
            mid(list.visible)
        );
    }
}

/// A result with a mention clicked: the chip on the tinted row keeps a fill that shows.
fn jump_mention(rt: &mut Runtime<State>) {
    search_for(rt, "nice one");
    let key = result_keys(rt).remove(0);
    click_result(rt, &key);
    wait(rt, "the window", |s| {
        let v = s.view_state();
        v.search.is_none() && v.highlight.is_some() && v.messages.len() > 10
    });
    for _ in 0..(HELD_AT * 60.0) as usize {
        step(rt, 1.0 / 60.0);
    }
}

/// A reply found by search clicked: the thread opens beside the channel, the reply tinted.
fn jump_thread(rt: &mut Runtime<State>) {
    search_for(rt, "is:thread");
    let key = result_keys(rt).remove(0);
    click_result(rt, &key);
    wait(rt, "the thread", |s| {
        let v = s.view_state();
        v.thread.as_ref().is_some_and(|t| !t.rows.is_empty()) && v.thread_highlight.is_some()
    });
    for _ in 0..(HELD_AT * 60.0) as usize {
        step(rt, 1.0 / 60.0);
    }
}

/// A search that failed (the demo cannot fail one).
fn search_error(rt: &mut Runtime<State>) {
    search_for(rt, "zzzqqqxxx");
    rt.state.edit_view(|v| {
        let s = v.search.as_mut().expect("a search");
        s.status = slack_core::SearchStatus::Error("Couldn't search. Try again.".into());
        s.page = 0;
    });
}

/// Reactions on the last two messages: yours, someone else's and a custom emoji.
fn reactions(rt: &mut Runtime<State>) {
    let reaction = |name: &str, unicode: Option<&str>, count, mine| slack_core::ReactionRow {
        emoji: slack_core::EmojiRef {
            name: name.into(),
            unicode: unicode.map(Into::into),
            custom: None,
        },
        count,
        mine,
    };
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        std::sync::Arc::make_mut(&mut v.messages[n - 1]).reactions = vec![
            reaction("+1", Some("\u{1f44d}"), 3, true),
            reaction("tada", Some("\u{1f389}"), 12, false),
            reaction("party_parrot", None, 1, false),
        ];
        std::sync::Arc::make_mut(&mut v.messages[n - 2]).reactions =
            vec![reaction("eyes", Some("\u{1f440}"), 1, false)];
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

/// The picker from the hover toolbar, with "smi" typed.
fn emoji_picker(rt: &mut Runtime<State>) {
    let ts = own_last(rt);
    hover_row(rt, &ts);
    rt.click(&format!("react-{ts}"));
    type_text(rt, "smi");
}

/// The picker from the composer's emoji button, nothing typed: the custom images decoded, one
/// of them hovered for the footer.
fn emoji_picker_composer(rt: &mut Runtime<State>) {
    rt.click("composer-emoji");
    rt.state
        .set_image_cache(ImageCache::new(std::sync::Arc::new(|| {})));
    settle_images(rt);
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("emoji-demo-ship"))
        .expect("a custom emoji cell")
        .rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle_images(rt);
}

/// The composer's picker on its fifth tab, the first emoji of that section hovered.
fn emoji_picker_scrolled(rt: &mut Runtime<State>) {
    rt.click("composer-emoji");
    rt.click("emoji-tab-4");
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let els = rt.elements();
    let grid_y = els
        .iter()
        .find(|e| e.key.as_deref() == Some("emoji-grid"))
        .unwrap()
        .rect[1];
    let cell = els
        .iter()
        .filter(|e| {
            e.key.as_deref().is_some_and(|k| {
                k.starts_with("emoji-")
                    && !["row", "section", "tab", "grid", "foot", "pick"]
                        .iter()
                        .any(|x| k[6..].starts_with(x))
            }) && e.rect[1] > grid_y
        })
        .min_by(|a, b| {
            (a.rect[1], a.rect[0])
                .partial_cmp(&(b.rect[1], b.rect[0]))
                .unwrap()
        })
        .expect("a cell in the section");
    rt.pointer_move(
        cell.rect[0] + cell.rect[2] / 2.0,
        cell.rect[1] + cell.rect[3] / 2.0,
    );
    rt.frame(1.0 / 60.0);
}

/// Takes `Core`'s publishes until `done` holds, then draws them.
fn wait(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !done(&rt.state) {
        assert!(std::time::Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

fn open_channel(rt: &mut Runtime<State>, id: &'static str) {
    rt.click(id);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// A channel whose last unread messages sit under the red "New" line.
fn new_divider(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOENG");
}

fn connecting_banner(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| v.connecting_banner = true);
}

/// Scrolled to the top of #general until the next page was prepended.
fn older_loaded(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOGEN");
    let n = rt.state.view_state().messages.len();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.view_state().messages.len() == n {
        assert!(std::time::Instant::now() < deadline, "no older page");
        rt.wheel(600.0, 300.0, 400.0);
        rt.frame(1.0 / 60.0);
        rt.state.refresh();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rt.invalidate();
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
}

/// #general with its thread open beside it, opened from the "N replies" label.
fn thread_open(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOGEN");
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
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// A reply typed, "Also send" checked.
fn thread_broadcast_checked(rt: &mut Runtime<State>) {
    thread_open(rt);
    type_text(rt, "Thanks, picking this up now.");
    rt.click("thread-broadcast");
}

/// The thread open with someone typing a reply under its composer.
fn thread_typing(rt: &mut Runtime<State>) {
    thread_open(rt);
    let (channel, root) = {
        let v = rt.state.view_state();
        let t = v.thread.as_ref().expect("a thread");
        (t.channel.clone(), t.root_ts.clone())
    };
    rt.state.edit_view(|v| {
        v.typing = vec![slack_core::TypingEntry {
            channel,
            thread_ts: Some(root),
            user: "UDEMO1".into(),
            name: "Ada Lovelace".into(),
        }];
    });
    rt.invalidate();
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// The thread pane dragged wider by hand.
fn thread_resized(rt: &mut Runtime<State>) {
    thread_open(rt);
    let (x, y) = center(rt, "inspector-grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 140.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x - 140.0, y);
}

/// An image and a PDF dropped on #general (the demo core takes them at once); the PDF's strip row
/// is then shown mid-upload, which the headless core never is.
fn upload_strip(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOGEN");
    rt.state
        .set_image_cache(ImageCache::new(std::sync::Arc::new(|| {})));
    let dir = std::path::PathBuf::from(std::env::var_os("RUSTY_SLACK_SCENES").unwrap());
    let pdf = dir.join("Q3 planning.pdf");
    std::fs::write(&pdf, vec![0u8; 12 * 1024]).unwrap();
    let image =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/images/thread-light.png");
    let at = center(rt, "channel-header");
    rt.drop_files(vec![image, pdf], Some(at));
    rt.frame(1.0 / 60.0);
    wait(rt, "the pending files", |s| {
        s.view_state()
            .pending_files
            .values()
            .any(|p| p.files.len() == 2)
    });
    settle_images(rt);
    rt.state.edit_view(|v| {
        for p in std::sync::Arc::make_mut(&mut v.pending_files).values_mut() {
            p.files[1].progress = Some(0.6);
        }
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

/// The same with the PDF failed: outlined, with Retry.
fn upload_strip_failed(rt: &mut Runtime<State>) {
    upload_strip(rt);
    rt.state.edit_view(|v| {
        for p in std::sync::Arc::make_mut(&mut v.pending_files).values_mut() {
            p.files[1].progress = None;
            p.files[1].failed = Some("Upload failed".into());
            p.can_send_files = false;
        }
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

/// #design with its avatars and previews decoded (a headless run has no waker: its own cache).
fn design_images(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMODSN");
    rt.state
        .set_image_cache(ImageCache::new(std::sync::Arc::new(|| {})));
    settle_images(rt);
}

/// Frames, then waits for what they asked for, until a frame asks for nothing new.
fn settle_images(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        for _ in 0..40 {
            rt.frame(0.05);
        }
        wait(rt, "images", |s| s.images_settled());
    }
}

/// #design scrolled to a message with a file card.
fn design_file_card(rt: &mut Runtime<State>) {
    design_images(rt);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| m.files.iter().any(|f| f.preview.is_none()))
        .expect("a file card")
        .ts
        .clone();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle_images(rt);
}

/// #design scrolled to a message with a custom emoji in its text.
fn design_emoji(rt: &mut Runtime<State>) {
    design_images(rt);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| {
            m.spans
                .iter()
                .any(|s| matches!(s, slack_core::Span::Emoji(e) if e.custom.is_some()))
        })
        .expect("a message with a custom emoji")
        .ts
        .clone();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle_images(rt);
}

/// #design scrolled to a message with a custom emoji reaction.
fn design_emoji_reaction(rt: &mut Runtime<State>) {
    design_images(rt);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| m.reactions.iter().any(|r| r.emoji.custom.is_some()))
        .expect("a custom emoji reaction")
        .ts
        .clone();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle_images(rt);
}

/// The same card with a downloads folder and the file already downloaded: the dimmed button.
fn design_file_card_disabled(rt: &mut Runtime<State>) {
    design_file_card(rt);
    let ids: Vec<String> = rt
        .state
        .view_state()
        .messages
        .iter()
        .flat_map(|m| m.files.iter())
        .filter(|f| f.preview.is_none())
        .map(|f| f.id.clone())
        .collect();
    rt.state.edit_view(|v| {
        v.can_download = true;
        for id in ids {
            v.downloads.insert(id, slack_core::DownloadState::Done);
        }
    });
}

fn cmd(rt: &mut Runtime<State>, c: char) {
    rt.key(KeyEvent {
        key: Key::Command(c),
        mods: Mods::CMD,
    });
    rt.frame(1.0 / 60.0);
}

/// Cmd+K with "e" typed: matches highlighted, the first row selected.
fn switcher_query(rt: &mut Runtime<State>) {
    cmd(rt, 'k');
    type_text(rt, "en");
}

/// Cmd+K, nothing typed: the recents (or the sidebar order).
fn switcher_recents(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOENG");
    cmd(rt, 'k');
}

/// 125 % zoom, eight recents: the modal must fit the window.
fn switcher_zoom_recents(rt: &mut Runtime<State>) {
    cmd(rt, '=');
    cmd(rt, '=');
    switcher_recents(rt);
}

/// Picks a preset in Preferences and closes it.
fn theme(rt: &mut Runtime<State>, id: &str) {
    cmd(rt, ',');
    rt.click(&format!("theme-{id}"));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// A custom colour typed into the field, Preferences left open.
fn prefs_custom(rt: &mut Runtime<State>) {
    cmd(rt, ',');
    rt.click("prefs-hex");
    type_text(rt, "#2eb67d");
}

/// A custom colour typed into the field, Preferences closed.
fn custom_theme(rt: &mut Runtime<State>, hex: &str) {
    cmd(rt, ',');
    rt.click("prefs-hex");
    type_text(rt, hex);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// Cmd = twice: 125 %.
fn zoom_125(rt: &mut Runtime<State>) {
    cmd(rt, '=');
    cmd(rt, '=');
}

/// A few simulated events: a new message in the open channel, others turn unread.
fn live_event(rt: &mut Runtime<State>) {
    let n = rt.state.view_state().messages.len();
    for _ in 0..6 {
        rt.state.demo_tick();
    }
    wait(rt, "live events", |s| s.view_state().messages.len() > n);
}

/// The demo menu at a point, its submenu open (opened by keys: Down, Down, Right).
fn menu_submenu(rt: &mut Runtime<State>) {
    // The host wires the app's key handler; the scene runtime does not by default.
    rt.on_key = Some(ui::on_key);
    rt.state.open_demo_menu((520.0, 260.0));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    for key in [Key::Down, Key::Down, Key::Right] {
        rt.key(KeyEvent {
            key,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
    }
}

/// The form modal with text typed, its toggle on and an error under the field.
fn form_modal_error(rt: &mut Runtime<State>) {
    rt.update(|s, tx| s.open_demo_form(true, tx));
    rt.frame(1.0 / 60.0);
    type_text(rt, "general");
    rt.state
        .demo_form_error("A channel with that name already exists.");
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.click("form-toggle");
}

/// The link dialog over a selection, its address typed.
fn link_dialog(rt: &mut Runtime<State>) {
    type_text(rt, "See the release notes for details");
    cmd(rt, 'a');
    rt.key(KeyEvent {
        key: Key::Command('u'),
        mods: Mods {
            shift: true,
            ..Mods::CMD
        },
    });
    rt.frame(1.0 / 60.0);
    type_text(rt, "https://example.com/release-notes");
}

/// A toast with an Undo.
fn toast_undo(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| {
        v.toast = Some(slack_core::Toast {
            text: "Moved #general to Later".into(),
            undo: Some(slack_core::Command::Refresh),
            label: "Undo".into(),
            seq: 1,
        })
    });
}

/// The demo sidebar once Slack's sections are in: Starred, Projects, Channels, Direct messages.
fn sections_ready(rt: &mut Runtime<State>) {
    wait(rt, "the sections", |s| s.view_state().sections_editable);
}

fn sidebar_sections(rt: &mut Runtime<State>) {
    sections_ready(rt);
}

/// Projects collapsed: its read row hides, the unread ones stay.
fn sidebar_collapsed(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("section-header-LDEMOPROJ");
    wait(rt, "the collapse", |s| {
        s.view_state().sections.iter().any(|x| x.collapsed)
    });
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn hover_key(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
}

/// The row menu of a read channel, its Move to submenu open.
fn sidebar_row_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "CDEMOANN");
    hover_key(rt, "row-menu-move");
}

/// The header menu of Channels, its Sort submenu open.
fn sidebar_header_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "section-header-LDEMOCHAN");
    hover_key(rt, "section-menu-sort");
}

fn create_section_modal(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "section-header-LDEMOCHAN");
    rt.click("section-menu-new");
    rt.frame(1.0 / 60.0);
    type_text(rt, "Reading list");
}

/// Cmd+Shift+A or T, then the view's data.
fn open_view(rt: &mut Runtime<State>, key: char, ready: impl Fn(&State) -> bool) {
    rt.key(KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            shift: true,
            ..Mods::CMD
        },
    });
    rt.frame(1.0 / 60.0);
    wait(rt, "the view", ready);
}

fn unreads_ready(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.unreads().len() > 1
            && d.unreads()
                .iter()
                .all(|g| g.state == slack_core::ViewStatus::Ready)
    })
}

fn view_unreads(rt: &mut Runtime<State>) {
    open_view(rt, 'a', unreads_ready);
}

/// Mark all as read: "You're all caught up", with the toast and its Undo.
fn view_unreads_empty(rt: &mut Runtime<State>) {
    open_view(rt, 'a', unreads_ready);
    rt.click("unreads-mark-all");
    wait(rt, "all read", |s| {
        s.view_state()
            .view
            .as_ref()
            .is_some_and(|d| d.unreads().is_empty())
            && s.view_state().toast.is_some()
    });
}

fn threads_ready(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.threads().is_some_and(|t| !t.items.is_empty()) && d.state == slack_core::ViewStatus::Ready
    })
}

fn view_threads(rt: &mut Runtime<State>) {
    open_view(rt, 't', threads_ready);
}

/// Threads before its first page: the placeholder rows.
fn view_loading(rt: &mut Runtime<State>) {
    open_view(rt, 't', threads_ready);
    rt.state.edit_view(|v| {
        v.view = Some(std::sync::Arc::new(slack_core::ViewData {
            kind: slack_core::ViewKind::Threads,
            state: slack_core::ViewStatus::Loading,
            body: slack_core::ViewBody::Threads(slack_core::ThreadList::default()),
        }));
    });
}

/// The DMs list in the sidebar column, the conversation beside it (D21).
fn view_dms(rt: &mut Runtime<State>) {
    open_view(rt, 'k', |s| {
        s.view_state()
            .side
            .as_ref()
            .is_some_and(|d| !d.dms().is_empty())
    });
}

/// The DMs list with a DM picked: its row selected, the DM in the pane.
fn view_dms_picked(rt: &mut Runtime<State>) {
    view_dms(rt);
    let id = rt.state.view_state().side.as_ref().unwrap().dms()[2]
        .id
        .clone();
    rt.click(&format!("dm-row-{id}"));
    wait(rt, "the DM", move |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
}

/// The DMs list beside a conversation with its thread pane open.
fn side_dms_with_thread(rt: &mut Runtime<State>) {
    thread_open(rt);
    view_dms(rt);
}

fn activity_ready(s: &State) -> bool {
    s.view_state().side.as_ref().is_some_and(|d| {
        d.activity().is_some_and(|a| !a.items.is_empty())
            && d.state == slack_core::ViewStatus::Ready
    })
}

fn view_activity(rt: &mut Runtime<State>) {
    open_view(rt, 'm', activity_ready);
}

fn view_activity_mentions(rt: &mut Runtime<State>) {
    open_view(rt, 'm', activity_ready);
    rt.click("activity-tab-mentions");
    wait(rt, "mentions", |s| {
        activity_ready(s)
            && s.view_state().side.as_ref().map(|d| d.kind)
                == Some(slack_core::ViewKind::Activity(
                    slack_core::ActivityFilter::Mentions,
                ))
    });
}

/// The rail's Activity count, on the conversation.
fn rail_activity_badge(rt: &mut Runtime<State>) {
    wait(rt, "the count", |s| s.view_state().activity_unread > 0);
}

/// The Later list in the sidebar column, the conversation beside it (D7, D21).
fn side_later(rt: &mut Runtime<State>) {
    rt.click("rail-tile-Later");
    wait(rt, "later", |s| {
        s.view_state().side.as_ref().is_some_and(|d| {
            d.later().is_some_and(|l| l.len() > 1) && d.state == slack_core::ViewStatus::Ready
        })
    });
}

/// More menu: Ctrl+0 or a press on the rail item.
fn rail_more_menu(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Text("0".into()),
        mods: Mods {
            ctrl: true,
            ..Mods::NONE
        },
    });
    rt.frame(1.0 / 60.0);
}

/// Files from the rail, downloads allowed.
fn view_files(rt: &mut Runtime<State>) {
    rt.click("rail-tile-Files");
    wait(rt, "files", |s| {
        s.view_state().view.as_ref().is_some_and(|d| {
            d.files().is_some_and(|f| f.len() > 1) && d.state == slack_core::ViewStatus::Ready
        })
    });
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
}

/// Two saved messages: Slack's "Saved for later" line, the bookmark filled on the hovered one.
fn message_saved(rt: &mut Runtime<State>) {
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        for m in &mut v.messages[n - 3..n - 1] {
            std::sync::Arc::make_mut(m).saved = true;
        }
        ts = v.messages[n - 2].ts.clone();
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    hover_row(rt, &ts);
}

/// The M key's menu on the focused message.
fn remind_menu(rt: &mut Runtime<State>) {
    rt.on_key = Some(ui::on_key);
    for k in ["Up", "m"] {
        rt.key(KeyEvent {
            key: if k == "Up" {
                Key::Up
            } else {
                Key::Text(k.into())
            },
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
    }
}

/// The message More menu with its Remind me submenu open beside it.
fn remind_menu_more(rt: &mut Runtime<State>) {
    more_menu(rt);
    rt.frame(1.0 / 60.0);
    hover_key(rt, "menu-remind");
}

fn snap(name: &str, setup: Scene, dark: bool) -> (u32, u32, Vec<u8>) {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    setup(&mut rt);
    rt.invalidate();
    // Let size changes finish, except where the state shown is a moment of an animation.
    if !HELD.contains(&name) {
        for _ in 0..40 {
            rt.frame(0.05);
        }
    } else {
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
    }
    let root = if WHOLE_WINDOW.contains(&name) {
        "kit-root"
    } else {
        "pane"
    };
    let (w, h, rgba) = rt
        .capture_subtree_pixels(root)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .to_rgba()
        .expect("pixels");
    (w, h, rgba.to_vec())
}

#[test]
#[ignore = "writes PNGs to RUSTY_SLACK_SCENES"]
fn scene_snaps() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("RUSTY_SLACK_SCENES").expect("set RUSTY_SLACK_SCENES to an output dir"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    // `RUSTY_SLACK_ONLY=theme-` shoots the scenes whose name contains it.
    let only = std::env::var("RUSTY_SLACK_ONLY").unwrap_or_default();
    for (name, setup) in SCENES.iter().filter(|(n, _)| n.contains(only.as_str())) {
        for (theme, dark) in [("light", false), ("dark", true)] {
            let (w, h, rgba) = snap(name, *setup, dark);
            let png = rune::encode_png_rgba8(w, h, &rgba).expect("encode png");
            std::fs::write(dir.join(format!("{name}-{theme}.png")), png).unwrap();
        }
    }
}
