//! Scenes of the message pane: composer, hover and menus, search, jumps, reactions and emoji.

use super::*;

pub fn type_text(rt: &mut Runtime<State>, s: &str) {
    rt.key(KeyEvent {
        key: Key::Text(s.into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

pub fn newline(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::SHIFT,
    });
    rt.frame(1.0 / 60.0);
}

pub fn composer_text(rt: &mut Runtime<State>) {
    type_text(rt, "Thanks, I will take a look this afternoon.");
    newline(rt);
    type_text(rt, "Can you share the build log too?");
    newline(rt);
    type_text(rt, "It helps to see the full output.");
}

/// The rich composer: bold, italic, code and a link, a list and a quote, the caret in bold text
/// of the quote so the Bold and Quote strip buttons are active.
pub fn composer_rich(rt: &mut Runtime<State>) {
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
                Inline::User("UDEMO1".into(), Default::default()),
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

pub fn failed_send(rt: &mut Runtime<State>) {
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
pub fn own_last(rt: &mut Runtime<State>) -> String {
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

pub fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

pub fn hover_row(rt: &mut Runtime<State>, ts: &str) {
    let (x, y) = center(rt, ts);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
}

pub fn hover_toolbar(rt: &mut Runtime<State>) {
    let ts = own_last(rt);
    hover_row(rt, &ts);
}

pub fn more_menu(rt: &mut Runtime<State>) {
    let ts = own_last(rt);
    hover_row(rt, &ts);
    rt.click(&format!("more-{ts}"));
}

pub fn inline_edit(rt: &mut Runtime<State>) {
    own_last(rt);
    rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::CMD,
    });
    rt.frame(1.0 / 60.0);
}

pub fn delete_confirm(rt: &mut Runtime<State>) {
    let ts = own_last(rt);
    hover_row(rt, &ts);
    rt.click(&format!("more-{ts}"));
    rt.click("menu-delete");
}

/// Enter on a message with `@channel` in a channel counted at 64 (the demo's hold six).
pub fn broadcast_confirm(rt: &mut Runtime<State>) {
    let mut view = rt.state.view_state().clone();
    let id = view.selected.clone().expect("a channel");
    view.audiences.get_mut(&id).expect("a channel").members = 64;
    rt.state.publish_view(std::sync::Arc::new(view));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    for (key, text) in [(None, "@channel"), (Some(Key::Enter), "demo starts at 3")] {
        if let Some(key) = key {
            press(rt, key);
        }
        press(rt, Key::Text(text.into()));
    }
    press(rt, Key::Enter);
}

/// Enter on a mention of Barbara, who is not in the channel.
pub fn absent_confirm(rt: &mut Runtime<State>) {
    // #general holds a demo draft.
    rt.click("CDEMORND");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    for key in [Key::Text("@barbara".into()), Key::Enter] {
        press(rt, key);
    }
    press(rt, Key::Text("can you look at the build?".into()));
    let id = rt.state.view_state().selected.clone().expect("a channel");
    wait(rt, "the member list", move |s| {
        s.view_state().absent_ask(&id, &s.composer_doc()).is_some()
    });
    press(rt, Key::Enter);
}

/// `/msg` with `@channel` to another channel.
pub fn send_confirm(rt: &mut Runtime<State>) {
    rt.poll = Some(ui::poll);
    rt.click("CDEMORND");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    rt.click("composer-input");
    // The first Enter takes `@channel` from the list.
    press(rt, Key::Text("/msg #general @chan".into()));
    press(rt, Key::Enter);
    press(rt, Key::Enter);
    wait(rt, "the question", |s| s.view_state().slash_open.is_some());
    assert!(
        (rt.elements().iter()).any(|e| e.key.as_deref() == Some("details-confirm")),
        "no question"
    );
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// The active workspace tile's menu.
pub fn workspace_menu(rt: &mut Runtime<State>) {
    wait(rt, "your presence", |s| {
        s.view_state().self_presence.is_some()
    });
    rt.click("workspace-tile-TDEMO");
}

/// The sign-out confirm, open over the whole window.
pub fn sign_out_confirm(rt: &mut Runtime<State>) {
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
pub fn rail_unread(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.add_second_demo());
    wait(rt, "the second workspace", |s| {
        s.view_in("TDEMO2").is_some_and(|v| !v.sections.is_empty())
    });
    rt.update(|s, _| {
        for team in ["TDEMO", "TDEMO2"] {
            s.edit_view_in(team, |v| {
                v.workspace_icon = None;
                if v.team_id == "TDEMO2" {
                    v.later_due = 0;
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
pub fn presence_typing(rt: &mut Runtime<State>) {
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

/// Cmd+G, a word half typed: the menu lists the modifiers it starts and the people and
/// channels it matches.
pub fn search_hints(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "fr");
}

/// Cmd+G, `gr` typed: the menu lists the demo people it matches, with their avatars.
pub fn search_hints_people(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "gr");
}

/// Cmd+G, nothing typed: the menu lists the modifiers.
pub fn search_hints_empty(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
}

/// Cmd+G, `with:` typed: the people.
pub fn search_hints_with(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "with:");
}

/// Cmd+G, `is:` typed: thread and saved.
pub fn search_hints_is(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "is:");
}

/// Cmd+G, `on:` typed: days with what they mean.
pub fn search_hints_on(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "on:");
}

/// Cmd+G, `during:` typed: the periods.
pub fn search_hints_during(rt: &mut Runtime<State>) {
    cmd(rt, 'g');
    type_text(rt, "during:");
}

/// Cmd+G, `query` typed and run, the first page shown.
pub fn search_for(rt: &mut Runtime<State>, query: &str) {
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
            .is_some_and(|v| v.current().status == slack_core::SearchStatus::Done)
    });
}

/// Results with the channel of one of them left out: the line over them.
pub fn search_left_out(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    let rows = &rt
        .state
        .view_state()
        .search
        .as_ref()
        .unwrap()
        .tabs
        .messages
        .rows;
    let hit = rows.iter().find(|r| r.channel_label.starts_with('#'));
    let channel = hit.expect("a channel hit").channel_id.clone();
    let left = LeftOutCommand::Channels(vec![channel]);
    rt.state.send(Command::LeftOut(left));
    wait(rt, "the line", |s| {
        let v = s.view_state().search.as_ref();
        v.is_some_and(|v| v.left_out_line().is_some())
    });
}

/// A result row under the pointer.
pub fn search_result_hover(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    let key = result_keys(rt).remove(1);
    hover_row(rt, &key);
}

/// The keys (`<channel>-<ts>`) of the results, newest first.
pub fn result_keys(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .view_state()
        .search
        .as_ref()
        .map(|v| {
            v.tabs
                .messages
                .rows
                .iter()
                .map(|r| format!("{}-{}", r.channel_id, r.ts))
                .collect()
        })
        .unwrap_or_default()
}

/// Scrolls the results until the row `key` shows whole, then clicks it.
pub fn click_result(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        let whole = rt
            .elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key) && (e.visible[3] - e.rect[3]).abs() < 1.0);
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
pub fn jump_channel(rt: &mut Runtime<State>) {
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
    // The measured error of the centring, for the report of a scene run (`--nocapture`). As
    // in `jump.rs`: the app centres below the unread bar and the stuck day chip (2.5 inset, 36
    // tall), down to the list's own end, which is under the composer box (`visible` ends there).
    let find = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
    };
    if let (Some(list), Some(tint)) = (find("message-list"), find("flash")) {
        let mid = |r: [f32; 4]| r[1] + r[3] / 2.0;
        let top = find("unread-bar").map_or(0.0, |b| b.rect[3]) + 2.5 + 36.0;
        let [x, y, w, h] = list.rect;
        eprintln!(
            "jump-channel: tint centre {:.1} px, free centre {:.1} px, composer covers {:.1} px",
            mid(tint.rect),
            mid([x, y + top, w, h - top]),
            h - list.visible[3]
        );
    }
}

/// A result with a mention clicked: the chip on the tinted row keeps a fill that shows.
pub fn jump_mention(rt: &mut Runtime<State>) {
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
pub fn jump_thread(rt: &mut Runtime<State>) {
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
pub fn search_error(rt: &mut Runtime<State>) {
    search_for(rt, "zzzqqqxxx");
    rt.state.edit_view(|v| {
        let s = &mut v.search.as_mut().expect("a search").tabs.messages.state;
        s.status = slack_core::SearchStatus::Error("Couldn't search.".into());
        s.page = 0;
    });
}

/// Reactions on the last two messages: yours, someone else's and a custom emoji.
pub fn reactions(rt: &mut Runtime<State>) {
    let reaction = |name: &str, unicode: Option<&str>, count, mine| slack_core::ReactionRow {
        emoji: slack_core::EmojiRef {
            name: name.into(),
            unicode: unicode.map(Into::into),
            custom: None,
        },
        count,
        mine,
        who: "Ana and Ben".into(),
        unnamed: false,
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
pub fn emoji_picker(rt: &mut Runtime<State>) {
    // "Add emoji" comes with the first sync: with it, Tab has a second stop beside the search.
    wait(rt, "the first sync", |s| s.view_state().emoji_add.available);
    let ts = own_last(rt);
    hover_row(rt, &ts);
    rt.click(&format!("react-{ts}"));
    type_text(rt, "smi");
}

/// The picker from the composer's emoji button, nothing typed: the custom images decoded, one
/// of them hovered for the footer.
pub fn emoji_picker_composer(rt: &mut Runtime<State>) {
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
pub fn emoji_picker_scrolled(rt: &mut Runtime<State>) {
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

/// A DM whose other person paused notifications: the line above the box.
pub fn dm_notice(rt: &mut Runtime<State>) {
    rt.state.open_channel("DDEMO6");
    wait(rt, "the notice", |s| s.view_state().dm_notice.is_some());
}
