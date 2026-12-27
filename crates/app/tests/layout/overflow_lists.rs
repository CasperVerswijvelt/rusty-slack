//! Names in one line truncate with an ellipsis; times, counts, buttons and icons never shrink or
//! leave their container. Headless at the smallest window, with 80-character names on demo data.

use crate::support;
use rune::{ElementInfo, Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};
use slack_core::{Loadable, ViewBody};
use std::sync::Arc;
use support::{demo_state, info, press, settle, type_text, wait};

fn long() -> String {
    "Wolfeschlegelstein".repeat(5)[..80].to_string()
}

fn runtime() -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, MIN_WINDOW, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} is not shown"))
        .rect
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

/// `inner` lies within `outer` (keys), at its right edge to half a pixel.
fn assert_within(rt: &Runtime<State>, inner: &str, outer: &str) {
    let (i, o) = (rect(rt, inner), rect(rt, outer));
    assert!(
        i[0] >= o[0] - 0.5 && i[0] + i[2] <= o[0] + o[2] + 0.5,
        "{inner} {i:?} is not inside {outer} {o:?}"
    );
}

/// Text that starts inside the container but ends past its right edge.
fn spill(rt: &Runtime<State>, container: [f32; 4]) -> Vec<(Option<String>, [f32; 4])> {
    let right = container[0] + container[2];
    shown(rt)
        .into_iter()
        .filter(|e| {
            e.text.as_deref().is_some_and(|t| !t.is_empty())
                && e.rect[1] >= container[1] - 0.5
                && e.rect[1] + e.rect[3] <= container[1] + container[3] + 0.5
                && e.rect[0] >= container[0] - 0.5
                && e.rect[0] < right
                && e.rect[0] + e.rect[2] > right + 0.5
        })
        .map(|e| (e.text, e.rect))
        .collect()
}

fn assert_no_spill(rt: &Runtime<State>, key: &str) {
    let out = spill(rt, rect(rt, key));
    assert!(
        out.is_empty(),
        "text passes the right edge of {key}: {out:#?}"
    );
}

fn frames(rt: &mut Runtime<State>) {
    rt.invalidate();
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

fn keys_with(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
    shown(rt)
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with(prefix))
        .collect()
}

#[test]
fn files_names_take_the_free_width() {
    let mut rt = runtime();
    support::open_tab(&mut rt, "Files");
    wait(&mut rt, "files", |s| {
        s.view_state()
            .view
            .as_ref()
            .is_some_and(|d| d.files().is_some_and(|f| f.len() > 1))
    });
    let name = format!("{}.pdf", long());
    rt.state.edit_view(|v| {
        if let Some(d) = v.view.as_mut()
            && let ViewBody::Files(f) = &mut Arc::make_mut(d).body
        {
            for f in f {
                f.name = name.clone();
            }
        }
    });
    frames(&mut rt);
    let first = shown(&rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some(name.as_str()))
        .expect("a file name");
    let status = keys_with(&rt, "file-status-")
        .into_iter()
        .map(|k| rect(&rt, &k))
        .find(|r| r[1] < first.rect[1] + first.rect[3] && r[1] + r[3] > first.rect[1])
        .expect("its status");
    // Only the row's gap is left between the name and the status.
    let gap = status[0] - (first.rect[0] + first.rect[2]);
    assert!(gap < 16.0, "the name leaves {gap} px unused: {first:?}");
}

#[test]
fn sidebar_header_keeps_its_buttons_with_a_long_workspace_name() {
    let mut rt = runtime();
    rt.state
        .edit_view(|v| v.workspace_name = format!("{} {}", long(), long()));
    frames(&mut rt);
    assert_within(&rt, "sidebar-compose", "sidebar-header");
    assert_within(&rt, "workspace-header", "sidebar-header");
    let (name, compose) = (rect(&rt, "workspace-header"), rect(&rt, "sidebar-compose"));
    assert!(
        name[0] + name[2] <= compose[0] + 0.5,
        "the name covers New message"
    );
    assert_no_spill(&rt, "workspace-header");
}

#[test]
fn sidebar_section_titles_truncate() {
    let mut rt = runtime();
    let title = long();
    rt.state.edit_view(|v| {
        for s in &mut v.sections {
            s.title = title.clone();
        }
    });
    frames(&mut rt);
    let heads = keys_with(&rt, "section-header-");
    assert!(!heads.is_empty());
    for k in heads {
        assert_no_spill(&rt, &k);
    }
}

#[test]
fn title_search_placeholder_stays_in_one_line_in_the_pill() {
    let mut rt = runtime();
    rt.state.edit_view(|v| v.workspace_name = long());
    frames(&mut rt);
    let (field, pill) = (rect(&rt, "search-field"), rect(&rt, "search-box"));
    assert!(
        field[3] <= pill[3] + 0.5,
        "the placeholder wraps: {field:?} in {pill:?}"
    );
    assert_within(&rt, "search-field", "search-box");
}

#[test]
fn search_menu_rows_stay_inside_the_menu() {
    let mut rt = runtime();
    let name = long();
    // The menu's conversations are the sidebar's.
    rt.state.edit_view(|v| {
        for s in &mut v.sections {
            for r in &mut s.rows {
                r.name = name.clone();
            }
        }
    });
    press(&mut rt, Key::Command('k'), Mods::CMD);
    frames(&mut rt);
    let menu = rect(&rt, "search-menu");
    let long_rows: Vec<_> = shown(&rt)
        .into_iter()
        .filter(|e| e.text.as_deref().is_some_and(|t| t.contains(&name)))
        .collect();
    assert!(!long_rows.is_empty(), "conversations are offered");
    let out: Vec<_> = long_rows
        .into_iter()
        .filter(|e| e.rect[0] + e.rect[2] > menu[0] + menu[2] + 0.5)
        .map(|e| (e.key, e.rect))
        .collect();
    assert!(out.is_empty(), "rows pass the menu {menu:?}: {out:#?}");
}

#[test]
fn search_results_keep_their_names_in_the_row() {
    let mut rt = runtime();
    press(&mut rt, Key::Command('g'), Mods::CMD);
    type_text(&mut rt, "the");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "results", |s| {
        s.view_state().search.as_ref().is_some_and(|v| {
            v.current().status == slack_core::SearchStatus::Done && !v.tabs.messages.rows.is_empty()
        })
    });
    let name = long();
    rt.state.edit_view(|v| {
        if let Some(s) = &mut v.search {
            for r in Arc::make_mut(&mut s.tabs.messages.rows) {
                r.channel_label = format!("#{name}");
                r.author = name.clone();
            }
        }
    });
    frames(&mut rt);
    let pane = rect(&rt, "search-pane");
    let out = spill(&rt, pane);
    assert!(out.is_empty(), "search results spill: {out:#?}");
    // The stamp (time) sits beside the place, inside the pane.
    let stamps: Vec<_> = shown(&rt)
        .into_iter()
        .filter(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| !t.starts_with('#') && t.len() < 40)
                && e.rect[0] + e.rect[2] > pane[0] + pane[2] + 0.5
        })
        .collect();
    assert!(stamps.is_empty(), "something is pushed out: {stamps:#?}");
}

#[test]
fn message_author_truncates_and_keeps_the_time() {
    let mut rt = runtime();
    let name = long();
    rt.state.edit_view(|v| {
        for m in &mut v.messages {
            let m = Arc::make_mut(m);
            m.author = name.clone();
        }
    });
    frames(&mut rt);
    let time = shown(&rt)
        .into_iter()
        .filter(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t.contains(':') && t.len() < 9)
                && e.rect[0] > 0.0
        })
        .collect::<Vec<_>>();
    assert!(!time.is_empty(), "no time label is shown");
    let authors: Vec<_> = shown(&rt)
        .into_iter()
        .filter(|e| e.text.as_deref() == Some(name.as_str()))
        .collect();
    assert!(!authors.is_empty());
    for t in &time {
        assert!(
            t.rect[0] + t.rect[2] <= MIN_WINDOW.0 + 0.5,
            "the time is pushed out: {t:?}"
        );
    }
    for a in &authors {
        assert!(
            a.rect[0] + a.rect[2] <= MIN_WINDOW.0,
            "the author is not cut: {a:?}"
        );
    }
}

#[test]
fn view_headings_keep_mark_as_read() {
    let mut rt = runtime();
    press(
        &mut rt,
        Key::Command('a'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(&mut rt, "unreads", |s| {
        s.view_state().view.as_ref().is_some_and(|d| {
            d.unreads().len() > 1
                && d.unreads()
                    .iter()
                    .all(|g| g.state == slack_core::ViewStatus::Ready)
        })
    });
    let name = long();
    rt.state.edit_view(|v| {
        if let Some(d) = v.view.as_mut()
            && let ViewBody::Unreads(g) = &mut Arc::make_mut(d).body
        {
            for g in &mut g.groups {
                g.title = name.clone();
                g.mentions = 1234;
            }
        }
    });
    frames(&mut rt);
    let marks = keys_with(&rt, "unread-mark-");
    assert!(!marks.is_empty());
    for k in marks {
        let r = rect(&rt, &k);
        assert!(
            r[0] + r[2] <= MIN_WINDOW.0 + 0.5 && r[0] >= 0.0,
            "{k} {r:?} left the window"
        );
    }
    // The name takes the free width: the count sits right before Mark as read.
    for k in keys_with(&rt, "unread-count-") {
        let (r, mark) = (
            rect(&rt, &k),
            rect(&rt, &k.replace("unread-count-", "unread-mark-")),
        );
        assert!(
            mark[0] - (r[0] + r[2]) < 40.0,
            "{k} {r:?} leaves {} px before Mark as read",
            mark[0] - (r[0] + r[2])
        );
    }
    // More than 20 unread: the note truncates before the name shrinks. A short name shows whole,
    // a long one keeps a readable minimum, for a channel and a DM.
    let name_width = |rt: &Runtime<State>, title: &str| {
        let w: Vec<_> = shown(rt)
            .into_iter()
            .filter(|e| e.text.as_deref() == Some(title))
            .map(|e| e.rect[2])
            .collect();
        assert!(!w.is_empty(), "{title} is not shown");
        w.into_iter().fold(f32::MAX, f32::min)
    };
    let set = |rt: &mut Runtime<State>, title: &str, more: bool| {
        let title = title.to_string();
        rt.state.edit_view(|v| {
            if let Some(d) = v.view.as_mut()
                && let ViewBody::Unreads(g) = &mut Arc::make_mut(d).body
            {
                for (i, g) in g.groups.iter_mut().enumerate() {
                    g.kind = if i % 2 == 0 {
                        slack_core::ChannelKind::Channel
                    } else {
                        slack_core::ChannelKind::Im
                    };
                    g.title = title.clone();
                    g.more = more;
                    g.mentions = 12;
                }
            }
        });
        frames(rt);
    };
    set(&mut rt, "#random", false);
    let whole = name_width(&rt, "#random");
    set(&mut rt, "#random", true);
    // A short name's box ends at its text: the note follows at the usual gap, not an 80 px floor.
    set(&mut rt, "#dev", true);
    let all = shown(&rt);
    let names: Vec<_> = all
        .iter()
        .filter(|e| e.text.as_deref() == Some("#dev"))
        .collect();
    let notes: Vec<_> = all
        .iter()
        .filter(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t.starts_with("Showing the first"))
        })
        .collect();
    assert!(
        names.len() >= 2 && names.len() == notes.len(),
        "channel and DM rows"
    );
    for (n, m) in names.iter().zip(&notes) {
        let gap = m.rect[0] - (n.rect[0] + n.rect[2]);
        assert!(
            (0.0..14.0).contains(&gap),
            "{gap} px between #dev and the note"
        );
    }
    set(&mut rt, "#random", true);
    assert!(
        (name_width(&rt, "#random") - whole).abs() < 0.5,
        "the note squeezes #random"
    );
    set(&mut rt, &name, true);
    assert!(
        name_width(&rt, &name) >= 80.0,
        "the note squeezes a long name to {} px",
        name_width(&rt, &name)
    );
}

#[test]
fn thread_cards_keep_their_unread_count() {
    let mut rt = runtime();
    press(
        &mut rt,
        Key::Command('t'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(&mut rt, "threads", |s| {
        s.view_state().view.as_ref().is_some_and(|d| {
            d.threads().is_some_and(|t| !t.items.is_empty())
                && d.state == slack_core::ViewStatus::Ready
        })
    });
    let name = long();
    rt.state.edit_view(|v| {
        if let Some(d) = v.view.as_mut()
            && let ViewBody::Threads(t) = &mut Arc::make_mut(d).body
        {
            for i in &mut t.items {
                i.title = name.clone();
                i.unread = 1234;
            }
        }
    });
    frames(&mut rt);
    let counts = keys_with(&rt, "thread-unread-");
    assert!(!counts.is_empty());
    for k in counts {
        let r = rect(&rt, &k);
        assert!(
            r[0] + r[2] <= MIN_WINDOW.0 + 0.5,
            "{k} {r:?} left the window"
        );
    }
}

#[test]
fn pins_rows_truncate_the_name_and_keep_the_time() {
    let mut rt = runtime();
    rt.click("CDEMOGEN");
    wait(&mut rt, "pins", |s| !s.view_state().bookmarks.is_empty());
    settle(&mut rt);
    rt.click("header-pins");
    wait(&mut rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
    let name = long();
    let mut times = Vec::new();
    rt.state.edit_view(|v| {
        if let Some(p) = &mut v.pins {
            for m in &mut p.rows {
                let m = Arc::make_mut(m);
                m.author = name.clone();
                times.push(m.time_label.clone());
            }
        }
    });
    frames(&mut rt);
    let pop = rect(&rt, "pins-popover");
    // The name and the time (not the one-line message, which clips itself) stay in the popover.
    let out: Vec<_> = shown(&rt)
        .into_iter()
        .filter(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t == name || times.iter().any(|x| x == t))
        })
        .filter(|e| e.rect[0] + e.rect[2] > pop[0] + pop[2] + 0.5)
        .map(|e| (e.text, e.rect))
        .collect();
    assert!(!keys_with(&rt, "pin-row-").is_empty());
    assert!(
        out.is_empty(),
        "pins spill out of the popover {pop:?}: {out:#?}"
    );
    for t in &times {
        assert!(
            shown(&rt)
                .iter()
                .any(|e| e.text.as_deref() == Some(t.as_str())),
            "the time {t} is not drawn"
        );
    }
}

#[test]
fn new_message_suggestions_truncate() {
    let mut rt = runtime();
    press(&mut rt, Key::Command('n'), Mods::CMD);
    let name = long();
    type_text(&mut rt, "a");
    wait(&mut rt, "people", |s| !s.view_state().people.is_empty());
    rt.state.edit_view(|v| {
        for p in v.people.iter_mut() {
            p.name = name.clone();
            p.second_name = format!("{name} Real");
        }
    });
    frames(&mut rt);
    let rows = keys_with(&rt, "new-person-");
    assert!(!rows.is_empty());
    for k in rows {
        assert_no_spill(&rt, &k);
    }
}

fn open_details(
    rt: &mut Runtime<State>,
    tab: &str,
    ready: impl Fn(&slack_core::DetailsView) -> bool,
) {
    rt.click("CDEMORND");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    press(
        rt,
        Key::Command('i'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    rt.click(tab);
    wait(rt, "the tab", |s| {
        s.view_state().details.as_ref().is_some_and(&ready)
    });
}

#[test]
fn member_rows_keep_their_remove_button() {
    let mut rt = runtime();
    open_details(&mut rt, "details-tab-members", |d| {
        matches!(d.members, Loadable::Ready(_))
    });
    let name = long();
    rt.state.edit_view(|v| {
        if let Some(d) = &mut v.details
            && let Loadable::Ready(m) = &mut d.members
        {
            for r in m {
                r.name = name.clone();
                r.second_name = name.clone();
                r.can_remove = true;
            }
        }
    });
    frames(&mut rt);
    let first = keys_with(&rt, "member-")
        .into_iter()
        .find(|k| !k.starts_with("member-more-") && k.len() > 7)
        .expect("a member row");
    support::hover(&mut rt, &first);
    frames(&mut rt);
    let rows = keys_with(&rt, "member-more-");
    assert!(!rows.is_empty(), "no remove button");
    for more in rows {
        let user = more.trim_start_matches("member-more-");
        assert_within(&rt, &more, &format!("member-{user}"));
        assert_no_spill(&rt, &format!("member-{user}"));
    }
}

#[test]
fn integration_rows_truncate() {
    let mut rt = runtime();
    open_details(&mut rt, "details-tab-integrations", |d| {
        matches!(d.integrations, Loadable::Ready(_))
    });
    let name = long();
    rt.state.edit_view(|v| {
        if let Some(d) = &mut v.details {
            d.integrations = Loadable::Ready(
                (0..3)
                    .map(|_| slack_core::AppRow {
                        name: name.clone(),
                        icon: None,
                        tagline: name.clone(),
                    })
                    .collect(),
            );
        }
    });
    frames(&mut rt);
    let rows = keys_with(&rt, "app-");
    assert!(!rows.is_empty());
    for k in rows {
        assert_no_spill(&rt, &k);
        let apps: Vec<_> = shown(&rt)
            .into_iter()
            .filter(|e| e.text.as_deref() == Some("APP"))
            .collect();
        let r = rect(&rt, &k);
        assert!(
            apps.iter()
                .all(|a| a.rect[0] + a.rect[2] <= r[0] + r[2] + 0.5),
            "the APP badge left {k}"
        );
    }
}

#[test]
fn reaction_with_a_long_unloaded_emoji_name_keeps_its_count() {
    let mut rt = runtime();
    let name = "a_very_long_custom_emoji_name_".repeat(4);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        let m = Arc::make_mut(&mut v.messages[n - 1]);
        m.reactions = vec![slack_core::ReactionRow {
            emoji: slack_core::EmojiRef {
                name: name.clone(),
                unicode: None,
                custom: None,
            },
            count: 7,
            mine: false,
            who: String::new(),
            unnamed: false,
        }];
    });
    frames(&mut rt);
    let pill = rect(&rt, &format!("reaction-{ts}-{name}"));
    let count = shown(&rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some("7"))
        .expect("the count is drawn");
    assert!(
        count.rect[0] + count.rect[2] <= pill[0] + pill[2] + 0.5
            && pill[0] + pill[2] <= MIN_WINDOW.0,
        "the count {:?} is out of the pill {pill:?}",
        count.rect
    );
}

fn open_browser(rt: &mut Runtime<State>) {
    press(
        rt,
        Key::Command('l'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(rt, "the channels", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| !b.loading && !b.rows.is_empty())
    });
    settle(rt);
}

#[test]
fn channel_browser_rows_align_with_the_title_and_the_create_button() {
    let mut rt = runtime();
    open_browser(&mut rt);
    let id = rt.state.view_state().browser.as_ref().unwrap().rows[0]
        .id
        .clone();
    let row = format!("browse-{id}");
    rt.state.edit_view(|v| {
        if let Some(b) = v.browser.as_mut().map(Arc::make_mut) {
            for r in &mut b.rows {
                r.joined = true;
            }
        }
    });
    frames(&mut rt);
    // The selected row shows its button.
    let create = rect(&rt, "browser-create");
    let leave = rect(&rt, &format!("browse-leave-{id}"));
    assert!(
        ((leave[0] + leave[2]) - (create[0] + create[2])).abs() < 0.6,
        "Leave ends at {} and Create channel at {}",
        leave[0] + leave[2],
        create[0] + create[2]
    );
    let title = shown(&rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Channels"))
        .expect("the title");
    let hash = shown(&rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some("#") && e.rect[1] >= rect(&rt, &row)[1])
        .expect("a # glyph");
    assert!(
        (hash.rect[0] - title.rect[0]).abs() < 1.5,
        "rows start at {} and the title at {}",
        hash.rect[0],
        title.rect[0]
    );
}
