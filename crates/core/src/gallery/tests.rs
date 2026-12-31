// Each test builds a default view and sets only what it is about.
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::model::{Model, Thread};
use crate::search_tabs::{SearchView, TabState};
use crate::sync::records;
use crate::views::{ViewBody, ViewData, ViewKind, ViewStatus};
use crate::{ChannelFileRow, ChannelFilesView, MessageRow, ThreadView};
use serde_json::{Value, json};

const CH: &str = "C1";

fn image(id: &str) -> Value {
    let url = format!("https://files.slack.com/{id}.png");
    json!({"id": id, "name": format!("{id}.png"), "mimetype": "image/png",
        "url_private": url, "thumb_720": format!("{url}?720"), "thumb_720_w": 720,
        "thumb_720_h": 480, "original_w": 1440, "original_h": 960})
}

fn msg(secs: u32, files: &[&str]) -> Value {
    let files: Vec<_> = files.iter().map(|id| image(id)).collect();
    json!({"ts": format!("{secs}.000100"), "user": "U1", "text": "x", "files": files})
}

/// The view of a conversation with `messages`, oldest first.
fn view(messages: &[Value]) -> ViewState {
    let mut m = Model::default();
    m.open.selected = Some(CH.into());
    let parsed = messages
        .iter()
        .map(|v| serde_json::from_value(v.clone()).unwrap());
    m.open.messages.set(records(CH, parsed.collect()));
    m.view(chrono_tz::UTC)
}

fn rows(view: &ViewState) -> Vec<std::sync::Arc<MessageRow>> {
    view.messages.clone()
}

/// The viewer on item `file` of message `secs`, as the app opens it.
fn viewer(view: &ViewState, secs: u32, file: &str) -> ImageViewer {
    let ts = format!("{secs}.000100");
    let all = of_rows(CH, &rows(view), true);
    all.into_iter()
        .find(|v| v.ts == ts && v.file_id == file)
        .unwrap()
}

fn open(view: &ViewState, secs: u32, file: &str) -> Gallery {
    let shown = viewer(view, secs, file);
    Gallery::open(GalleryList::Conversation, &shown, view, true).unwrap()
}

/// "secs:file" of every item, by stepping from the first.
fn ids(g: &Gallery) -> Vec<String> {
    g.items
        .iter()
        .map(|v| format!("{}:{}", v.ts.split('.').next().unwrap(), v.file_id))
        .collect()
}

fn shown(step: GalleryStep) -> String {
    match step {
        GalleryStep::Show(v) => v.file_id,
        other => panic!("not a step to an item: {other:?}"),
    }
}

/// A view with older messages to load, after `answered` requests.
fn paged(messages: &[Value], answered: u64) -> ViewState {
    let mut v = view(messages);
    v.has_older = true;
    v.older.answered = answered;
    v
}

#[test]
fn pictures_of_blocks_attachments_and_files_list_as_drawn() {
    let url = "https://example.com/a.png";
    let block = json!({"type": "image", "image_url": url, "alt_text": "a",
        "image_width": 100, "image_height": 50});
    let message = json!({"ts": "20.000100", "user": "U1", "text": "",
        "files": [image("F2"), {"id": "V1", "name": "v.mp4", "mimetype": "video/mp4",
            "url_private": "https://files.slack.com/v.mp4"},
            {"id": "P1", "name": "p.pdf", "mimetype": "application/pdf"},
            {"id": "A1", "name": "a.m4a", "mimetype": "audio/mp4",
                "url_private": "https://files.slack.com/a.m4a"}],
        "blocks": [block.clone(), block],
        "attachments": [{"id": 1, "fallback": "b", "image_url": "https://example.com/b.png",
            "image_width": 100, "image_height": 50},
            {"id": 2, "fallback": "no size", "image_url": "https://example.com/c.png"}]});
    let v = view(&[msg(10, &["F1"]), message]);
    let g = open(&v, 10, "F1");
    let key = |u: &str| v.messages[1].blocks[0].picture().unwrap().preview.key.0 + u;
    let want = [
        "10:F1".to_string(),
        format!("20:pic-20.000100-b{}", key("")),
        format!("20:pic-20.000100-b{}", key("#1")),
        "20:pic-20.000100-a1".into(),
        "20:F2".into(),
        "20:V1".into(),
    ];
    assert_eq!(ids(&g), want);
    assert_eq!(g.place(), (1, 6));
    assert_eq!(g.announcement(), "F1.png, 1 of 6");
}

#[test]
fn card_images_thumbs_and_card_blocks_list_as_drawn() {
    let block = json!({"type": "image", "image_url": "https://example.com/a.png",
        "alt_text": "a", "image_width": 100, "image_height": 50});
    let message = json!({"ts": "20.000100", "user": "U1", "text": "", "attachments": [
        {"id": 1, "text": "x", "image_url": "https://example.com/b.png",
            "image_width": 100, "image_height": 50, "blocks": [block.clone()]},
        {"id": 2, "text": "x", "thumb_url": "https://example.com/t.png",
            "thumb_width": 75, "thumb_height": 75},
        {"id": 3, "text": "x", "thumb_url": "https://example.com/unsized.png"},
        {"id": 4, "is_share": true, "message_blocks": [{"message": {"blocks": [block]}}]}]});
    let v = view(&[msg(10, &["F1"]), message]);
    let g = open(&v, 10, "F1");
    let url =
        |u: &str| format!("https://slack-imgs.com/?c=1&o1=ro&url=https%3A%2F%2Fexample.com%2F{u}");
    let block = |id: u32| format!("20:pic-20.000100-a-20.000100-{id}-b{}", url("a.png"));
    let want = [
        "10:F1".to_string(),
        block(1),
        "20:pic-20.000100-i1".into(),
        "20:pic-20.000100-t2".into(),
        block(4),
    ];
    assert_eq!(ids(&g), want);
}

#[test]
fn a_link_preview_picture_is_no_item_with_link_previews_off() {
    let mut unfurl = json!({"id": 1, "fallback": "u", "image_url": "https://example.com/u.png",
        "image_width": 100, "image_height": 50});
    unfurl["from_url"] = "https://example.com/page".into();
    let message = json!({"ts": "20.000100", "user": "U1", "text": "", "attachments": [unfurl,
        {"id": 2, "fallback": "b", "image_url": "https://example.com/b.png",
            "image_width": 100, "image_height": 50}]});
    let v = view(&[msg(10, &["F1"]), message]);
    let shown = viewer(&v, 10, "F1");
    let listed = |previews| {
        let g = Gallery::open(GalleryList::Conversation, &shown, &v, previews).unwrap();
        (ids(&g), g.fetch_ahead().len())
    };
    let (on, _) = listed(true);
    assert_eq!(on, ["10:F1", "20:pic-20.000100-a1", "20:pic-20.000100-a2"]);
    let (off, ahead) = listed(false);
    assert_eq!(off, ["10:F1", "20:pic-20.000100-a2"]);
    assert_eq!(ahead, 1);
    let mut g = Gallery::open(GalleryList::Conversation, &shown, &v, false).unwrap();
    // A changed view keeps leaving it out.
    g.update(&v);
    assert_eq!(ids(&g), off);
}

#[test]
fn an_unsent_message_has_no_items() {
    let mut v = view(&[msg(10, &["F1"]), msg(20, &["F2"])]);
    let row = std::sync::Arc::make_mut(&mut v.messages[1]);
    row.send_state = SendState::Pending;
    let g = open(&v, 10, "F1");
    assert_eq!(ids(&g), ["10:F1"]);
    assert!(!g.steps());
    assert_eq!(g.count_label(), None);
}

#[test]
fn the_same_file_twice_is_two_items_told_apart_by_message() {
    let v = view(&[msg(10, &["F1"]), msg(20, &["F2"]), msg(30, &["F1"])]);
    let mut g = open(&v, 30, "F1");
    assert_eq!(g.place(), (3, 3));
    assert_eq!(g.button(Toward::Next), GalleryButton::Disabled);
    assert_eq!(shown(g.press(Toward::Previous)), "F2");
    assert_eq!(shown(g.press(Toward::Previous)), "F1");
    assert_eq!(g.shown().ts, "10.000100");
    assert_eq!(g.button(Toward::Previous), GalleryButton::Disabled);
    assert_eq!(g.press(Toward::Previous), GalleryStep::Stay);
    assert_eq!(g.count_label().as_deref(), Some("1 of 3"));
}

#[test]
fn the_place_follows_the_item_as_older_and_new_messages_arrive() {
    let v = view(&[msg(20, &["F2"]), msg(30, &["F3"])]);
    let mut g = open(&v, 20, "F2");
    assert_eq!(g.place(), (1, 2));
    let more = [msg(10, &["F1"]), msg(20, &["F2"]), msg(30, &["F3"])];
    assert_eq!(g.update(&view(&more)), GalleryStep::Stay);
    assert_eq!(g.place(), (2, 3));
    let more = [more.to_vec(), vec![msg(40, &["F4"])]].concat();
    g.update(&view(&more));
    assert_eq!((g.place(), g.shown().file_id.as_str()), ((2, 4), "F2"));
}

#[test]
fn deleted_neighbours_are_skipped() {
    let messages = [msg(10, &["F1"]), msg(20, &["F2"]), msg(30, &["F3"])];
    let v = view(&messages);
    let mut g = open(&v, 10, "F1");
    let mut after = v.clone();
    after.deleted_files = std::sync::Arc::new(["F2".to_string()].into());
    g.update(&after);
    assert_eq!(g.place(), (1, 2));
    assert_eq!(shown(g.press(Toward::Next)), "F3");
}

#[test]
fn a_deleted_shown_item_stays_and_steps_to_what_stood_beside_it() {
    let messages = [msg(10, &["F1"]), msg(20, &["F2"]), msg(30, &["F3"])];
    let v = view(&messages);
    let mut g = open(&v, 20, "F2");
    let mut after = v.clone();
    after.deleted_files = std::sync::Arc::new(["F2".to_string()].into());
    g.update(&after);
    assert_eq!((g.place(), g.shown().file_id.as_str()), ((2, 3), "F2"));
    // Its message goes too, and the one before it.
    let mut after = view(&[msg(30, &["F3"]), msg(40, &["F4"])]);
    after.deleted_files = std::sync::Arc::new(["F2".to_string()].into());
    g.update(&after);
    assert_eq!(ids(&g), ["20:F2", "30:F3", "40:F4"]);
    assert_eq!(shown(g.press(Toward::Next)), "F3");
    // Once left, it is gone, and the count with it.
    assert_eq!((g.place(), ids(&g).len()), ((1, 2), 2));
    g.update(&after);
    assert_eq!(ids(&g), ["30:F3", "40:F4"]);
}

#[test]
fn your_delete_steps_to_the_neighbour_or_ends() {
    let messages = [msg(10, &["F1"]), msg(20, &["F2"]), msg(30, &["F2", "F3"])];
    let v = view(&messages);
    let mut g = open(&v, 20, "F2");
    // Next first, and past the same file in another message.
    assert_eq!(g.step_off().unwrap().file_id, "F3");
    assert_eq!(ids(&g), ["10:F1", "30:F3"]);
    // The view that still has it changes nothing on screen, nor does a refused delete.
    assert_eq!(g.update(&v), GalleryStep::Stay);
    assert_eq!((g.place(), g.shown().file_id.as_str()), ((4, 4), "F3"));
    g.update(&view(&[msg(10, &["F1"]), msg(30, &["F3"])]));
    assert_eq!(g.step_off().unwrap().file_id, "F1");
    assert_eq!(g.step_off(), None);
}

#[test]
fn a_lone_item_that_left_keeps_its_time_among_older_ones() {
    let v = view(&[msg(20, &["F2"])]);
    let mut g = open(&v, 20, "F2");
    g.update(&view(&[msg(10, &["F1"]), msg(30, &["F3"])]));
    assert_eq!(ids(&g), ["10:F1", "20:F2", "30:F3"]);
}

#[test]
fn previous_at_the_start_loads_older_and_goes_on_when_a_picture_arrives() {
    let start = [msg(30, &["F3"])];
    let mut g = open(&paged(&start, 0), 30, "F3");
    assert!(g.steps());
    assert_eq!(g.button(Toward::Previous), GalleryButton::Enabled);
    assert_eq!(
        g.press(Toward::Previous),
        GalleryStep::Load(Command::LoadOlder)
    );
    assert_eq!(g.button(Toward::Previous), GalleryButton::Loading);
    // The command is not taken yet, and a second press asks nothing.
    assert_eq!(g.update(&paged(&start, 0)), GalleryStep::Stay);
    assert_eq!(g.press(Toward::Previous), GalleryStep::Stay);
    // A page without a picture: the next one is asked.
    let text = [msg(20, &[]), msg(30, &["F3"])];
    let step = g.update(&paged(&text, 1));
    assert_eq!(step, GalleryStep::Load(Command::LoadOlder));
    let found = [msg(10, &["F1"]), msg(20, &[]), msg(30, &["F3"])];
    assert_eq!(shown(g.update(&paged(&found, 2))), "F1");
    assert_eq!(g.button(Toward::Previous), GalleryButton::Enabled);
    assert_eq!(g.place(), (1, 2));
}

#[test]
fn a_press_asks_at_most_five_pages() {
    let start = [msg(30, &["F3"])];
    let mut g = open(&paged(&start, 0), 30, "F3");
    let load = GalleryStep::Load(Command::LoadOlder);
    assert_eq!(g.press(Toward::Previous), load);
    for page in 1..5 {
        assert_eq!(g.update(&paged(&start, page)), load, "page {page}");
    }
    assert_eq!(g.update(&paged(&start, 5)), GalleryStep::Stay);
    assert_eq!(g.button(Toward::Previous), GalleryButton::Enabled);
    assert_eq!(g.press(Toward::Previous), load);
}

#[test]
fn a_failed_page_stops_and_a_press_retries() {
    let start = [msg(30, &["F3"])];
    let mut g = open(&paged(&start, 0), 30, "F3");
    g.press(Toward::Previous);
    let mut failed = view(&start);
    failed.older = PageState {
        loading: false,
        failed: true,
        answered: 1,
    };
    assert_eq!(g.update(&failed), GalleryStep::Stay);
    assert_eq!(g.button(Toward::Previous), GalleryButton::Enabled);
    assert_eq!(
        g.press(Toward::Previous),
        GalleryStep::Load(Command::LoadOlder)
    );
}

#[test]
fn the_true_start_disables_previous_and_ends_a_wait() {
    let start = [msg(30, &["F3"])];
    let mut g = open(&paged(&start, 0), 30, "F3");
    g.press(Toward::Previous);
    let mut end = view(&start);
    end.older.answered = 1;
    assert_eq!(g.update(&end), GalleryStep::Stay);
    assert_eq!(g.button(Toward::Previous), GalleryButton::Disabled);
}

#[test]
fn another_step_ends_the_wait() {
    let start = [msg(30, &["F3"]), msg(40, &["F4"])];
    let mut g = open(&paged(&start, 0), 30, "F3");
    g.press(Toward::Previous);
    assert_eq!(shown(g.press(Toward::Next)), "F4");
    let found = [msg(10, &["F1"]), msg(30, &["F3"]), msg(40, &["F4"])];
    assert_eq!(g.update(&paged(&found, 1)), GalleryStep::Stay);
    assert_eq!(g.shown().file_id, "F4");
}

#[test]
fn a_page_already_loading_is_waited_for() {
    let start = [msg(30, &["F3"])];
    let mut v = paged(&start, 0);
    v.older.loading = true;
    let mut g = open(&v, 30, "F3");
    assert_eq!(g.press(Toward::Previous), GalleryStep::Stay);
    let found = [msg(10, &["F1"]), msg(30, &["F3"])];
    assert_eq!(shown(g.update(&paged(&found, 1))), "F1");
}

#[test]
fn next_at_the_end_of_a_day_jump_loads_newer() {
    let start = [msg(30, &["F3"])];
    let mut v = view(&start);
    v.has_newer = true;
    let mut g = open(&v, 30, "F3");
    let load = Command::LoadNewer { channel: CH.into() };
    assert_eq!(g.press(Toward::Next), GalleryStep::Load(load));
    let mut found = view(&[msg(30, &["F3"]), msg(40, &["F4"])]);
    found.newer.answered = 1;
    assert_eq!(shown(g.update(&found)), "F4");
}

#[test]
fn another_conversation_keeps_what_is_known_and_stops_paging() {
    let mut g = open(&paged(&[msg(10, &["F1"]), msg(20, &["F2"])], 0), 10, "F1");
    g.press(Toward::Previous);
    let mut other = view(&[msg(90, &["F9"])]);
    other.selected = Some("C2".into());
    assert_eq!(g.update(&other), GalleryStep::Stay);
    assert_eq!(ids(&g), ["10:F1", "20:F2"]);
    assert_eq!(g.button(Toward::Previous), GalleryButton::Disabled);
}

#[test]
fn fetch_ahead_is_each_neighbour_at_display_size() {
    let v = view(&[msg(10, &["F1"]), msg(20, &["F2"]), msg(30, &["F3"])]);
    let g = open(&v, 20, "F2");
    let key = |id: &str| MediaKey(format!("https://files.slack.com/{id}.png?720"));
    assert_eq!(g.fetch_ahead(), [key("F1"), key("F3")]);
}

#[test]
fn a_thread_steps_through_its_own_rows() {
    let replies = view(&[msg(20, &["F2"]), msg(21, &["F3"])]);
    let mut v = view(&[msg(10, &["F1"])]);
    let mut m = Model::default();
    m.open.selected = Some(CH.into());
    m.open.thread = Some(Thread {
        channel: CH.into(),
        root_ts: "20.000100".into(),
        messages: Default::default(),
        complete: true,
        counted: Default::default(),
    });
    v.thread = m.view(chrono_tz::UTC).open.thread.map(|t| ThreadView {
        rows: replies.messages.clone(),
        ..t
    });
    let first = viewer(&replies, 20, "F2");
    let mut g = Gallery::open(GalleryList::Thread, &first, &v, true).unwrap();
    assert_eq!(ids(&g), ["20:F2", "21:F3"]);
    assert_eq!(g.button(Toward::Previous), GalleryButton::Disabled);
    assert_eq!(shown(g.press(Toward::Next)), "F3");
}

fn item(id: &str) -> FileItem {
    let entry = crate::files::Entry {
        file: crate::sync::file_record(serde_json::from_value(image(id)).unwrap()),
        user: None,
        created: None,
        channel: None,
        places: Vec::new(),
        shares: Vec::new(),
        external: false,
    };
    let model = Model::default();
    crate::files::file_item(&entry, &model.names(), &[], chrono_tz::UTC)
}

fn files_view(ids: &[&str]) -> ViewState {
    let mut v = ViewState::default();
    v.view = Some(Arc::new(ViewData {
        kind: ViewKind::Files,
        state: ViewStatus::Ready,
        body: ViewBody::Files(ids.iter().map(|i| item(i)).collect()),
    }));
    v.files_bar.has_more = true;
    v
}

#[test]
fn a_file_list_pages_at_its_end() {
    let v = files_view(&["F1", "F2"]);
    let first = ImageViewer::for_item(&item("F1")).unwrap();
    let mut g = Gallery::open(GalleryList::FilesView, &first, &v, true).unwrap();
    assert_eq!(g.button(Toward::Previous), GalleryButton::Disabled);
    assert_eq!(shown(g.press(Toward::Next)), "F2");
    let load = Command::Files(FilesCommand::LoadMore);
    assert_eq!(g.press(Toward::Next), GalleryStep::Load(load));
    let mut more = files_view(&["F1", "F2", "F3"]);
    more.files_bar.answered = 1;
    assert_eq!(shown(g.update(&more)), "F3");
}

fn channel_files(file: FileItem, failed: bool) -> Option<Arc<ChannelFilesView>> {
    Some(Arc::new(ChannelFilesView {
        status: ViewStatus::Ready,
        rows: vec![ChannelFileRow::File(file)],
        files_error: failed.then_some("no"),
        links_error: None,
        links_note: None,
        more: !failed,
        loading_more: false,
        answered: 0,
    }))
}

#[test]
fn the_files_tab_retries_a_failed_page() {
    let tab = |failed: bool| {
        let mut v = ViewState::default();
        v.selected = Some(CH.into());
        v.channel_files = channel_files(item("F1"), failed);
        v
    };
    let first = ImageViewer::for_item(&item("F1")).unwrap();
    let mut g = Gallery::open(GalleryList::ChannelFiles, &first, &tab(false), true).unwrap();
    let load = GalleryStep::Load(Command::LoadMoreChannelFiles);
    assert_eq!(g.press(Toward::Next), load);
    let mut g = Gallery::open(GalleryList::ChannelFiles, &first, &tab(true), true).unwrap();
    let retry = GalleryStep::Load(Command::RetryChannelFiles);
    assert_eq!(g.press(Toward::Next), retry);
}

#[test]
fn search_files_ask_the_next_page() {
    let mut v = ViewState::default();
    let mut search = SearchView {
        query: "plan".into(),
        ..Default::default()
    };
    search.tabs.files.rows = Arc::new(vec![item("F1")]);
    search.tabs.files.state = TabState {
        status: SearchStatus::Done,
        has_more: true,
        page: 2,
        settled: 2,
        ..Default::default()
    };
    v.search = Some(search.clone());
    let first = ImageViewer::for_item(&item("F1")).unwrap();
    let mut g = Gallery::open(GalleryList::SearchFiles, &first, &v, true).unwrap();
    let load = Command::Search {
        query: "plan".into(),
        tab: SearchTab::Files,
        page: 3,
    };
    assert_eq!(g.press(Toward::Next), GalleryStep::Load(load));
    search.tabs.files.state.status = SearchStatus::Error("no".into());
    search.tabs.files.state.settled = 3;
    v.search = Some(search);
    assert_eq!(g.update(&v), GalleryStep::Stay);
    assert_eq!(g.button(Toward::Next), GalleryButton::Enabled);
}

#[test]
fn text_files_and_unknown_items_have_no_gallery() {
    let v = view(&[msg(10, &["F1"])]);
    let mut other = viewer(&v, 10, "F1");
    other.file_id = "F9".into();
    assert!(Gallery::open(GalleryList::Conversation, &other, &v, true).is_none());
    let mut text = viewer(&v, 10, "F1");
    text.kind = ViewerKind::Text;
    assert!(Gallery::open(GalleryList::Conversation, &text, &v, true).is_none());
}

/// The search is looked through first, then the Files view, then the channel's tab.
#[test]
fn a_listed_file_is_found_with_the_one_beside_it() {
    let mut v = files_view(&["a", "b", "c"]);
    assert_eq!(v.file_beside("a"), Some("b"));
    assert_eq!(v.file_beside("c"), Some("b"));
    assert_eq!(v.file_beside("x"), None);
    v.channel_files = channel_files(item("alone"), false);
    assert_eq!(v.file_beside("alone"), None);
    assert_eq!(v.own_file_name("alone"), None, "not yours");
    let mine = FileItem {
        edit_url: None,
        name: "plan.pdf".into(),
        can_delete: true,
        ..item("alone")
    };
    v.channel_files = channel_files(mine, false);
    assert_eq!(v.own_file_name("alone"), Some("plan.pdf"));
}
