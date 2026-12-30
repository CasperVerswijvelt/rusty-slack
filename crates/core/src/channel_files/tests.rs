use super::*;
use slack_store::FileRecord;

struct NoNames;
impl NameLookup for NoNames {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

fn found(text: &str) -> SearchMatch {
    SearchMatch {
        files: Vec::new(),
        ts: "100.000200".into(),
        channel_id: "C1".into(),
        channel_name: None,
        is_im: false,
        is_mpim: false,
        user: Some("U1".into()),
        username: None,
        text: text.into(),
        thread_ts: None,
        me: false,
    }
}

/// (url, title) of the links of `text`.
fn links(text: &str) -> Vec<(String, String)> {
    links_of(&found(text), "acme.slack.com", &NoNames)
        .into_iter()
        .map(|l| (l.url, l.title))
        .collect()
}

fn pair(url: &str, title: &str) -> (String, String) {
    (url.into(), title.into())
}

fn file(id: &str, at: i64) -> Entry {
    Entry {
        file: FileRecord {
            id: id.into(),
            ..FileRecord::default()
        },
        user: None,
        created: Some(at),
        channel: None,
        places: Vec::new(),
        shares: Vec::new(),
        external: false,
    }
}

fn link(url: &str, at: i64) -> Link {
    Link {
        url: url.into(),
        title: url.into(),
        user: None,
        username: None,
        channel: "C1".into(),
        ts: format!("{at}.000000"),
        thread_ts: None,
    }
}

/// A page of `items` that also saw time `oldest`.
fn page<T: Listed>(items: Vec<T>, next: Option<u32>) -> Page<T> {
    let span = span_of(items.iter().map(|i| i.at()));
    Page { items, span, next }
}

fn source<T: Listed>(items: Vec<T>, next: Option<u32>) -> Source<T> {
    let mut s = Source::new();
    s.take(1, page(items, next));
    s
}

fn order(files: &Source<Entry>, links: &Source<Link>) -> Vec<String> {
    merge(files, links, None)
        .into_iter()
        .map(|f| match f {
            Found::File(e) => e.file.id.clone(),
            Found::Link(l) => l.url.clone(),
        })
        .collect()
}

#[test]
fn a_link_has_its_label_or_its_address_without_the_scheme() {
    assert_eq!(
        links("See <https://a.io/x|the \u{E000}notes\u{E001}> and <http://b.io/y?a=1&amp;b=2>"),
        [
            pair("https://a.io/x", "the notes"),
            pair("http://b.io/y?a=1&b=2", "b.io/y?a=1&b=2")
        ]
    );
    let mut m = found("<https://a.io>");
    m.thread_ts = Some("90.000100".into());
    let l = links_of(&m, "", &NoNames).remove(0);
    assert_eq!((l.channel.as_str(), l.ts.as_str()), ("C1", "100.000200"));
    assert_eq!(l.thread_ts.as_deref(), Some("90.000100"));
    assert_eq!(l.user.as_deref(), Some("U1"));
}

#[test]
fn a_url_is_listed_once_per_message() {
    assert_eq!(
        links("<https://a.io> <https://b.io> <https://a.io|again>"),
        [pair("https://a.io", "a.io"), pair("https://b.io", "b.io")]
    );
}

#[test]
fn own_slack_links_mentions_mail_and_code_are_left_out() {
    let left_out = [
        "<https://acme.slack.com/archives/C1/p100000200>",
        "<https://ACME.slack.com/files/U1/F1/a.pdf|a file>",
        "<https://files.slack.com/files-pri/T1-F1/a.pdf>",
        "<@U1> <#C1|general> <!here>",
        "<mailto:a@example.com|a@example.com> <tel:123>",
        "`<https://a.io>`",
    ];
    for text in left_out {
        assert_eq!(links(text), [], "{text}");
    }
    // Another workspace, and a page of this one that is neither.
    for url in [
        "https://other.slack.com/archives/C1/p100000200",
        "https://acme.slack.com/help",
    ] {
        assert_eq!(links(&format!("<{url}>")).len(), 1, "{url}");
    }
}

#[test]
fn nothing_shows_that_a_further_page_could_still_come_before() {
    // The links go back to 70 only, the files to 10.
    let files = source(
        vec![file("F90", 90), file("F50", 50), file("F10", 10)],
        Some(2),
    );
    let mut links = source(vec![link("L100", 100), link("L70", 70)], Some(2));
    assert_eq!(order(&files, &links), ["L100", "F90", "L70"]);
    assert_eq!(ask(&files, &links), (None, Some(2)));
    // The next page of links lets the files down to it show.
    links.take(2, page(vec![link("L60", 60), link("L40", 40)], Some(3)));
    assert_eq!(
        order(&files, &links),
        ["L100", "F90", "L70", "L60", "F50", "L40"]
    );
    // The links end: the files' own oldest is the bound.
    links.take(3, page(vec![link("L5", 5)], None));
    assert_eq!(
        order(&files, &links),
        ["L100", "F90", "L70", "L60", "F50", "L40", "F10"]
    );
    assert_eq!(ask(&files, &links), (Some(2), None));
}

#[test]
fn a_source_that_has_not_answered_holds_everything_a_failed_one_nothing() {
    let files = source(vec![file("F1", 10)], Some(2));
    let mut links = Source::<Link>::new();
    assert!(order(&files, &links).is_empty());
    links.failed = Some("no".into());
    assert_eq!(order(&files, &links), ["F1"]);
    assert_eq!(ask(&files, &links), (Some(2), None));
}

#[test]
fn matches_left_out_still_count_as_seen() {
    let files = source(vec![file("F50", 50), file("F20", 20)], Some(2));
    let mut links = Source::new();
    // A page of own links only, back to 30.
    links.take(
        1,
        Page {
            items: Vec::new(),
            span: Some(((30, 0), (90, 0))),
            next: Some(2),
        },
    );
    assert_eq!(order(&files, &links), ["F50"]);
}

fn ids(s: &Source<Entry>) -> Vec<&str> {
    s.items.iter().map(|e| e.file.id.as_str()).collect()
}

#[test]
fn a_reload_of_page_1_keeps_the_rows_after_it() {
    let mut s = source(vec![file("F9", 90), file("F8", 80)], Some(2));
    s.take(2, page(vec![file("F8", 80), file("F7", 70)], Some(3)));
    // F10 is new and F9 is gone.
    s.take(1, page(vec![file("F10", 100), file("F8", 80)], Some(2)));
    assert_eq!(ids(&s), ["F10", "F8", "F7"]);
    assert_eq!(s.next, Some(3));
    // A page that does not reach the old rows starts the list over.
    s.take(1, page(vec![file("F20", 200), file("F19", 190)], Some(2)));
    assert_eq!(ids(&s), ["F20", "F19"]);
    assert_eq!(s.next, Some(2));
}

#[test]
fn a_reload_keeps_later_rows_whatever_their_time() {
    // Later rows of the same second as the end of page 1, and page 1 with an old one in it.
    let ties = [("F9", 90), ("F8", 80), ("F7", 80), ("F6", 80)];
    let mixed = [("F9", 90), ("F1", 10), ("F8", 80), ("F7", 70)];
    for all in [ties, mixed] {
        let part = |r: std::ops::Range<usize>| all[r].iter().map(|f| file(f.0, f.1)).collect();
        let mut s = source(part(0..2), Some(2));
        s.take(2, page(part(2..4), Some(3)));
        s.take(1, page(part(0..2), Some(2)));
        assert_eq!(ids(&s), all.map(|f| f.0));
        assert_eq!(s.next, Some(3));
        // A new file moved the end of page 1 to page 2: it is not gone.
        let first = vec![file("FNEW", 99), file("F9", 90)];
        s.take(1, page(first, Some(2)));
        assert_eq!(ids(&s), ["FNEW", "F9", all[1].0, all[2].0, all[3].0]);
    }
}

#[test]
fn a_row_removed_from_page_1_goes_and_the_page_before_is_asked_again() {
    let mut s = source(vec![file("F9", 90), file("F8", 80)], Some(2));
    s.take(2, page(vec![file("F7", 70), file("F6", 60)], Some(3)));
    // F7 moved up, so what was first on page 3 is on page 2.
    s.take(1, page(vec![file("F8", 80), file("F7", 70)], Some(2)));
    assert_eq!(ids(&s), ["F8", "F7", "F6"]);
    assert_eq!(s.next, Some(2));
}

#[test]
fn a_deleted_file_leaves_and_its_page_is_asked_again() {
    let mut s = source(vec![file("F9", 90), file("F8", 80)], Some(2));
    assert!(!s.gone("F1") && s.gone("F9"));
    assert_eq!(s.items.len(), 1);
    // The files after it moved up by one.
    assert_eq!(s.next, Some(1));
    s.take(1, page(vec![file("F8", 80), file("F7", 70)], Some(2)));
    assert_eq!((s.items.len(), s.next), (2, Some(2)));
}
