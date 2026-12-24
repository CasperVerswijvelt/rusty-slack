//! What a row carries, jumping to its message, the person list, and the demo.

use super::*;

/// Waits for the jump to `ts` of `channel`.
async fn jumped(r: &Run, channel: &str, ts: &str) {
    let want = Some((channel.to_string(), ts.to_string()));
    r.until(|v| v.highlight == want && v.view.is_none()).await;
}

fn jump(r: &Run, id: &str, channel: Option<&str>) {
    r.files(FilesCommand::Jump {
        id: id.into(),
        channel: channel.map(Into::into),
    });
}

const NOT_FOUND: &str = "Couldn't find the message";

#[tokio::test(start_paused = true)]
async fn a_jump_takes_a_known_share_and_the_newest_in_the_given_channel() {
    let mut f = pdf("F1", 10);
    f.shares = vec![
        share("CGONE", "1700000400.000000"),
        share("C1", "1700000100.000000"),
        share("C2", "1700000200.000000"),
        share("C2", "1700000300.000000"),
    ];
    let r = open(vec![vec![f]]).await;
    r.s.take();
    jump(&r, "F1", None);
    jumped(&r, "C1", "1700000100.000000").await;
    jump(&r, "F1", Some("C2"));
    jumped(&r, "C2", "1700000300.000000").await;
    assert!(!r.s.take().iter().any(|c| c.starts_with("info")));
}

#[tokio::test(start_paused = true)]
async fn a_jump_without_a_share_asks_files_info_or_says_so() {
    let r = open(vec![vec![pdf("F1", 10), pdf("F2", 5)]]).await;
    let mut f = pdf("F1", 10);
    f.shares = vec![share("C2", "1700000200.000000")];
    r.s.info.lock().unwrap().insert("F1".into(), f);
    r.s.take();
    jump(&r, "F2", None);
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text == NOT_FOUND))
        .await;
    jump(&r, "F1", None);
    jumped(&r, "C2", "1700000200.000000").await;
    let asked: Vec<String> = (r.s.take().into_iter())
        .filter(|c| c.starts_with("info"))
        .collect();
    assert_eq!(asked, ["info F2", "info F1"]);
}

#[tokio::test(start_paused = true)]
async fn a_late_files_info_answer_does_not_jump_after_the_user_left() {
    let r = open(vec![vec![pdf("F1", 10)]]).await;
    let mut f = pdf("F1", 10);
    f.shares = vec![share("C2", "1700000200.000000")];
    r.s.info.lock().unwrap().insert("F1".into(), f);
    let gate = r.s.gate("info F1");
    jump(&r, "F1", None);
    r.called("info F1").await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.selected.as_deref() == Some("C1")).await;
    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert_eq!(v.highlight, None);
}

#[tokio::test(start_paused = true)]
async fn a_row_says_what_it_can_do() {
    let mut picture = entry("F1", "png", "hosted", 30);
    picture.file.mimetype = Some("image/png".into());
    picture.file.url_private = Some("https://x/p.png".into());
    picture.file.original_w = Some(40);
    picture.file.original_h = Some(30);
    picture.file.size = Some(100);
    picture.file.permalink = Some("https://acme.slack.com/files/U1/F1".into());
    let mut doc = entry("F2", "gdoc", "external", 20);
    doc.file.is_external = true;
    doc.shares = vec![share("CGONE", "1700000400.000000")];
    let post = entry("F3", "post", "post", 10);
    // Text opens large too, up to 1 MB.
    let code = snippet("F4", 5);
    let mut huge = snippet("F5", 4);
    huge.file.size = Some(1_048_577);
    let r = open(vec![vec![picture, doc, post, code, huge]]).await;
    let v = r.shows(&["F1", "F2", "F3", "F4", "F5"]).await;
    let rows = v.view.as_ref().unwrap().files().unwrap();
    assert!(rows[0].permalink.is_some() && rows[0].can_jump && !rows[0].external);
    let Some(LargeView::Picture { full, .. }) = &rows[0].large else {
        panic!("a picture opens large");
    };
    assert_eq!((full.w, full.h), (40, 30));
    let viewer = ImageViewer::for_item(&rows[0]).expect("a viewer");
    assert!(viewer.downloadable && viewer.channel.is_empty());
    // Shared only where the app knows nothing.
    assert!(rows[1].external && !rows[1].can_jump && rows[1].large.is_none());
    assert_eq!(rows[1].permalink, None);
    assert!(ImageViewer::for_item(&rows[1]).is_none());
    assert!(rows[2].external && rows[2].can_jump && rows[2].large.is_none());
    assert_eq!(rows[3].large, Some(LargeView::Text));
    let text = ImageViewer::for_item(&rows[3]).expect("the large view");
    assert_eq!((text.kind, text.message()), (ViewerKind::Text, None));
    assert_eq!(rows[4].large, None);
}

#[tokio::test(start_paused = true)]
async fn people_are_listed_and_chosen_without_a_search() {
    let sam = UserRecord {
        id: "U7".into(),
        name: "sam".into(),
        display_name: "Sam".into(),
        ..UserRecord::default()
    };
    let r = start_on(Shared::default(), &[sam]).await;
    r.files(FilesCommand::People { text: "sa".into() });
    let v = r.until(|v| v.files_bar.people.is_some()).await;
    let people = v.files_bar.people.clone().unwrap();
    assert_eq!(people.text, "sa");
    let names: Vec<(&str, &str)> = (people.options.iter())
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
    assert_eq!(names, [("U7", "Sam")]);
    assert!(v.search.is_none());

    r.files(FilesCommand::People { text: "me".into() });
    let v = r
        .until(|v| v.files_bar.people.as_ref().is_some_and(|p| p.text == "me"))
        .await;
    assert_eq!(v.files_bar.people.as_ref().unwrap().options[0].name, "Me");

    r.filter(None, Some("U7"), "");
    let v = r.until(|v| v.files_bar.person.is_some()).await;
    assert_eq!(v.files_bar.person.as_ref().unwrap().name, "Sam");
}

#[tokio::test(start_paused = true)]
async fn demo_filters_work() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    let settle = || tokio::time::sleep(Duration::from_secs(1));
    let rows = || {
        let v = core.view();
        assert!(!v.files_bar.loading);
        v.view
            .as_ref()
            .and_then(|d| d.files())
            .unwrap_or_default()
            .to_vec()
    };
    let set = |f: FilesFilter| core.send(Command::Files(FilesCommand::Filter(f)));
    settle().await;
    core.send(Command::OpenView(ViewKind::Files));
    settle().await;
    let all = rows();

    set(filter(Some(FileKind::Snippets), None, ""));
    settle().await;
    let snippets = rows();
    assert!(!snippets.is_empty() && snippets.len() < all.len());

    // The same type through the file search, by a word of one of them.
    let word = snippets[0].name.clone();
    set(filter(Some(FileKind::Snippets), None, &word));
    settle().await;
    assert!(rows().iter().any(|f| f.id == snippets[0].id));
    set(filter(Some(FileKind::Pdfs), None, &word));
    settle().await;
    assert!(rows().is_empty());

    set(filter(None, Some("UDEMO1"), ""));
    settle().await;
    let mine = rows();
    assert!(!mine.is_empty());
    assert!(mine.iter().all(|f| f.sharer == mine[0].sharer));
}
