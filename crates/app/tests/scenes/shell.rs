//! Scenes of the window around the pane: threads, uploads, design, switcher, themes, sidebar and views.

use super::*;
use slack_core::Command;

/// Takes `Core`'s publishes until `done` holds, then draws them.
pub fn wait(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    crate::support::wait_state(&mut rt.state, what, done);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

/// Element `key` is drawn whole, so a click lands on it. A small window may clip it.
fn whole(rt: &Runtime<State>, key: &str) -> bool {
    crate::support::info(rt, key)
        .is_some_and(|e| e.visible[2] > e.rect[2] - 0.5 && e.visible[3] > e.rect[3] - 0.5)
}

/// Opens conversation `id`: by its sidebar row, or by the command where the row is out of
/// sight.
pub fn open_channel(rt: &mut Runtime<State>, id: &'static str) {
    if whole(rt, id) {
        rt.click(id);
    } else {
        rt.state.send(Command::OpenChannel(id.to_string()));
    }
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// A channel whose last unread messages sit under the red "New" line.
/// #announcements: its runs of join and leave lines.
pub fn join_runs(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOANN");
    // A small window starts below the last run: up until it is in sight.
    let run = (rt.state.view_state().messages.iter().rev())
        .find(|m| m.run.is_some())
        .map(|m| m.key().to_string())
        .expect("a run");
    for _ in 0..100 {
        if whole(rt, &run) {
            break;
        }
        let list = crate::support::info(rt, "message-list")
            .expect("the list")
            .rect;
        rt.wheel(list[0] + list[2] / 2.0, list[1] + list[3] / 2.0, 60.0);
        for _ in 0..4 {
            rt.frame(0.05);
        }
    }
}

pub fn new_divider(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOENG");
}

pub fn connecting_banner(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| v.connecting_banner = true);
}

/// Scrolled to the top of #general until the next page was prepended.
pub fn older_loaded(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOGEN");
    let n = rt.state.view_state().messages.len();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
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
pub fn thread_open(rt: &mut Runtime<State>) {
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
    let replies = format!("replies-{root}");
    if whole(rt, &replies) {
        rt.click(&replies);
    } else {
        rt.state.send(Command::OpenThread {
            channel: "CDEMOGEN".to_string(),
            ts: root,
        });
    }
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// A reply typed, "Also send" checked.
pub fn thread_broadcast_checked(rt: &mut Runtime<State>) {
    thread_open(rt);
    type_text(rt, "Thanks, picking this up now.");
    rt.click("thread-broadcast");
}

/// The thread open with someone typing a reply under its composer.
pub fn thread_typing(rt: &mut Runtime<State>) {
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
pub fn thread_resized(rt: &mut Runtime<State>) {
    thread_open(rt);
    let (x, y) = center(rt, "inspector-grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 140.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x - 140.0, y);
}

/// The thread dragged to its narrowest, the edit box open on a reply of yours.
pub fn thread_edit(rt: &mut Runtime<State>) {
    thread_open(rt);
    let (x, y) = center(rt, "inspector-grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 600.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + 600.0, y);
    rt.state.edit_view(|v| {
        let t = v.thread.as_mut().unwrap();
        let m = std::sync::Arc::make_mut(t.rows.last_mut().unwrap());
        m.is_own = true;
        m.show_header = true;
        m.edit_doc = Some(Doc::from_mrkdwn(
            "Thanks, I will look at this after lunch and send a longer answer.",
        ));
        t.last_own_ts = Some(m.ts.clone());
    });
    rt.invalidate();
    rt.click("thread-composer-input");
    rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::NONE,
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// An image and a PDF dropped on #general (the demo core takes them at once); the PDF's strip row
/// is then shown mid-upload, which the headless core never is.
pub fn upload_strip(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOGEN");
    rt.state
        .set_image_cache(ImageCache::new(std::sync::Arc::new(|| {})));
    // Read only while the files are dropped and read: gone with this function.
    let (_tmp, dir) = crate::support::scratch();
    let pdf = dir.join("Q3 planning.pdf");
    std::fs::write(&pdf, vec![0u8; 12 * 1024]).unwrap();
    let image =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/images/main-light.png");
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
pub fn upload_strip_failed(rt: &mut Runtime<State>) {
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
pub fn design_images(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMODSN");
    rt.state
        .set_image_cache(ImageCache::new(std::sync::Arc::new(|| {})));
    settle_images(rt);
}

/// Frames, then waits for what they asked for, until a frame asks for nothing new.
pub fn settle_images(rt: &mut Runtime<State>) {
    // Every round waits for what the one before asked for.
    for _ in 0..20 {
        wait(rt, "images", |s| s.images_settled());
        for _ in 0..40 {
            rt.frame(0.05);
        }
        if rt.state.images_settled() {
            return;
        }
    }
    panic!("images never settled");
}

/// #design scrolled to a message with a file card.
pub fn design_file_card(rt: &mut Runtime<State>) {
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
pub fn design_emoji(rt: &mut Runtime<State>) {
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
pub fn design_emoji_reaction(rt: &mut Runtime<State>) {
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

/// The same card with a downloads folder and the file already downloaded: enabled Open and reveal buttons.
pub fn design_file_card_downloaded(rt: &mut Runtime<State>) {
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

pub fn cmd(rt: &mut Runtime<State>, c: char) {
    rt.key(KeyEvent {
        key: Key::Command(c),
        mods: Mods::CMD,
    });
    rt.frame(1.0 / 60.0);
}

/// Cmd+K with "en" typed: matches highlighted, the best conversation selected.
pub fn switcher_query(rt: &mut Runtime<State>) {
    cmd(rt, 'k');
    type_text(rt, "en");
}

/// Cmd+K, nothing typed: recent searches, recent conversations and the filters.
pub fn switcher_recents(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOENG");
    cmd(rt, 'k');
}

/// Three channels visited, one step back (the Back button), the Recent dropdown open.
pub fn nav_recent(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOENG");
    open_channel(rt, "CDEMOGEN");
    open_channel(rt, "CDEMODSN");
    rt.click("nav-back");
    wait(rt, "the step back", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    for _ in 0..20 {
        rt.frame(0.05);
    }
    rt.click("nav-recent");
    rt.frame(1.0 / 60.0);
}

/// 125 % zoom, eight recents: the modal must fit the window.
pub fn switcher_zoom_recents(rt: &mut Runtime<State>) {
    cmd(rt, '=');
    cmd(rt, '=');
    switcher_recents(rt);
}

/// Picks a preset in Preferences and closes it.
pub fn theme(rt: &mut Runtime<State>, id: &str) {
    cmd(rt, ',');
    rt.click(&format!("theme-{id}"));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// Replaces the text of the navigation colour's field in the open Preferences.
fn type_navigation(rt: &mut Runtime<State>, hex: &str) {
    rt.update(|_, tx| tx.scroll_into_view("theme-hex-navigation".to_string()));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    rt.click("theme-hex-navigation");
    cmd(rt, 'a');
    type_text(rt, hex);
}

/// A custom colour typed into the field, Preferences left open.
pub fn prefs_custom(rt: &mut Runtime<State>) {
    cmd(rt, ',');
    type_navigation(rt, "#2eb67d");
}

/// A custom colour typed into the field, Preferences closed.
pub fn custom_theme(rt: &mut Runtime<State>, hex: &str) {
    cmd(rt, ',');
    type_navigation(rt, hex);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// Cmd = twice: 125 %.
pub fn zoom_125(rt: &mut Runtime<State>) {
    cmd(rt, '=');
    cmd(rt, '=');
}

/// A few simulated events: a new message in the open channel, others turn unread.
pub fn live_event(rt: &mut Runtime<State>) {
    let n = rt.state.view_state().messages.len();
    for _ in 0..6 {
        rt.state.demo_tick();
    }
    wait(rt, "live events", |s| s.view_state().messages.len() > n);
}

/// The demo menu at a point, its submenu open (opened by keys: Down, Down, Right).
pub fn menu_submenu(rt: &mut Runtime<State>) {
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
pub fn form_modal_error(rt: &mut Runtime<State>) {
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
pub fn link_dialog(rt: &mut Runtime<State>) {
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
pub fn toast_undo(rt: &mut Runtime<State>) {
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
pub fn sections_ready(rt: &mut Runtime<State>) {
    wait(rt, "the sections", |s| s.view_state().sections_editable);
}

pub fn sidebar_sections(rt: &mut Runtime<State>) {
    sections_ready(rt);
}

/// The Manage menu with its Filter submenu open.
pub fn sidebar_manage_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("sidebar-manage");
    rt.frame(1.0 / 60.0);
    hover_key(rt, "manage-filter");
}

/// The whole sidebar filtered from the Manage menu.
fn filtered(rt: &mut Runtime<State>, item: &str, show: slack_core::Show) {
    sidebar_manage_menu(rt);
    rt.click(item);
    wait(rt, "the filter", |s| s.view_state().show == show);
    rt.pointer_move(700.0, 400.0);
}

pub fn sidebar_unreads(rt: &mut Runtime<State>) {
    filtered(rt, "manage-filter-unreads", slack_core::Show::Unreads);
}

/// Mentions only: some sections keep just their header.
pub fn sidebar_mentions(rt: &mut Runtime<State>) {
    filtered(rt, "manage-filter-mentions", slack_core::Show::Mentions);
}

/// The end of the list, where the demo's group messages quiet for months are.
pub fn sidebar_quiet(rt: &mut Runtime<State>) {
    sections_ready(rt);
    scroll_sidebar_to_end(rt);
}

/// Active only: of those, the plainly idle one is gone.
pub fn sidebar_active(rt: &mut Runtime<State>) {
    filtered(rt, "manage-filter-active", slack_core::Show::Active);
    scroll_sidebar_to_end(rt);
}

fn scroll_sidebar_to_end(rt: &mut Runtime<State>) {
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    let max = rt.scroll_max_f64("sidebar-rows").expect("the list").1;
    rt.update(|_, tx| tx.scroll_to_instant("sidebar-rows", 0.0, max as f32));
}

/// The Filter submenu of the Channels header, which shows its own filter.
pub fn sidebar_section_filter(rt: &mut Runtime<State>) {
    sections_ready(rt);
    let open = |rt: &mut Runtime<State>| {
        right_click(rt, "section-header-LDEMOCHAN");
        hover_key(rt, "section-menu-filter");
    };
    open(rt);
    rt.click("section-menu-filter-unreads");
    wait(rt, "the filter", |s| {
        let mut sections = s.view_state().sections.iter();
        sections.any(|x| x.show == Some(slack_core::Show::Unreads))
    });
    open(rt);
}

/// The narrowest sidebar with a long workspace name.
pub fn sidebar_narrow(rt: &mut Runtime<State>) {
    sections_ready(rt);
    let (x, y) = center(rt, "sidebar-grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 2000.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x - 2000.0, y);
    rt.state
        .edit_view(|v| v.workspace_name = "Northwind Research and Development".into());
}

/// Projects collapsed: its read row hides, the unread ones stay.
pub fn sidebar_collapsed(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("section-header-LDEMOPROJ");
    wait(rt, "the collapse", |s| {
        s.view_state().sections.iter().any(|x| x.collapsed)
    });
}

pub fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
}

pub fn hover_key(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
}

/// The row menu of a read channel, its Move to submenu open.
pub fn sidebar_row_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "CDEMOANN");
    hover_key(rt, "row-menu-move");
}

/// The row menu of a channel, its Notifications submenu open.
pub fn sidebar_row_menu_notifications(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "CDEMOANN");
    hover_key(rt, "row-menu-notifications");
}

/// The row menu of a DM low in the sidebar, its Copy submenu open.
pub fn sidebar_row_menu_dm(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "DDEMO2");
    hover_key(rt, "row-menu-copy");
}

/// The header menu of Channels, its Sort submenu open.
pub fn sidebar_header_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "section-header-LDEMOCHAN");
    hover_key(rt, "section-menu-sort");
}

pub fn create_section_modal(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "section-header-LDEMOCHAN");
    rt.click("section-menu-new");
    rt.frame(1.0 / 60.0);
    type_text(rt, "Reading list");
}

/// Cmd+Shift+A or T, then the view's data.
pub fn open_view(rt: &mut Runtime<State>, key: char, ready: impl Fn(&State) -> bool) {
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

pub fn threads_ready(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.threads().is_some_and(|t| !t.items.is_empty()) && d.state == slack_core::ViewStatus::Ready
    })
}

pub fn view_threads(rt: &mut Runtime<State>) {
    open_view(rt, 't', threads_ready);
}

/// Threads before its first page: the placeholder rows.
pub fn view_loading(rt: &mut Runtime<State>) {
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
pub fn view_dms(rt: &mut Runtime<State>) {
    open_view(rt, 'k', |s| {
        s.view_state()
            .side
            .as_ref()
            .is_some_and(|d| !d.dms().is_empty())
    });
}

/// The DMs list with a DM picked: its row selected, the DM in the pane.
pub fn view_dms_picked(rt: &mut Runtime<State>) {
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
pub fn side_dms_with_thread(rt: &mut Runtime<State>) {
    thread_open(rt);
    view_dms(rt);
}

pub fn activity_ready(s: &State) -> bool {
    s.view_state().side.as_ref().is_some_and(|d| {
        d.activity().is_some_and(|a| !a.items.is_empty())
            && d.state == slack_core::ViewStatus::Ready
    })
}

pub fn view_activity(rt: &mut Runtime<State>) {
    open_view(rt, 'm', activity_ready);
}

pub fn view_activity_mentions(rt: &mut Runtime<State>) {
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
pub fn rail_activity_badge(rt: &mut Runtime<State>) {
    wait(rt, "the count", |s| s.view_state().activity_unread > 0);
}

/// The Later list in the sidebar column, the conversation beside it (D7, D21).
pub fn side_later(rt: &mut Runtime<State>) {
    crate::support::open_tab(rt, "Later");
    wait(rt, "later", |s| {
        s.view_state().side.as_ref().is_some_and(|d| {
            d.later().is_some_and(|l| l.len() > 1) && d.state == slack_core::ViewStatus::Ready
        })
    });
}

/// More menu: Ctrl+0 (Alt+0 off macOS) or a press on the rail item.
pub fn rail_more_menu(rt: &mut Runtime<State>) {
    let mods = if cfg!(target_os = "macos") {
        Mods {
            ctrl: true,
            ..Mods::NONE
        }
    } else {
        Mods::ALT
    };
    rt.key(KeyEvent {
        key: Key::Text("0".into()),
        mods,
    });
    rt.frame(1.0 / 60.0);
}

/// Files from the rail, downloads allowed.
pub fn view_files(rt: &mut Runtime<State>) {
    crate::support::open_tab(rt, "Files");
    wait(rt, "files", |s| {
        s.view_state().view.as_ref().is_some_and(|d| {
            d.files().is_some_and(|f| f.len() > 1) && d.state == slack_core::ViewStatus::Ready
        })
    });
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
}

/// Two saved messages: Slack's "Saved for later" line, the bookmark filled on the hovered one.
pub fn message_saved(rt: &mut Runtime<State>) {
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
pub fn remind_menu(rt: &mut Runtime<State>) {
    rt.on_key = Some(ui::on_key);
    for (key, mods) in [(Key::Up, Mods::SHIFT), (Key::Text("m".into()), Mods::NONE)] {
        rt.key(KeyEvent { key, mods });
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.menu_open(), "M opened no menu");
}

/// The message More menu with its Remind me submenu open beside it.
pub fn remind_menu_more(rt: &mut Runtime<State>) {
    more_menu(rt);
    rt.frame(1.0 / 60.0);
    hover_key(rt, "menu-remind");
}

/// #design scrolled to an image message, the pointer on the image: the download button shows.
pub fn design_image_hover(rt: &mut Runtime<State>) {
    let key = scroll_to_image(rt);
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    hover_key(rt, &key);
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// The viewer open on that image.
pub fn image_viewer(rt: &mut Runtime<State>) {
    let key = scroll_to_image(rt);
    rt.state.edit_view(|v| v.can_download = true);
    rt.click(&key);
    settle_images(rt);
}

/// #design scrolled to a message with an inline image; the key of the image.
fn scroll_to_image(rt: &mut Runtime<State>) -> String {
    design_images(rt);
    let (ts, id) = {
        let m = rt
            .state
            .view_state()
            .messages
            .iter()
            .rev()
            .find(|m| m.files.iter().any(|f| f.preview.is_some()))
            .expect("an image");
        let f = m.files.iter().find(|f| f.preview.is_some()).unwrap();
        (m.ts.clone(), f.id.clone())
    };
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle_images(rt);
    format!("preview-{id}")
}
