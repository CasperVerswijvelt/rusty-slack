use slack_api::SearchSort;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request};

use crate::support::*;

fn form(request: &Request) -> Vec<(String, String)> {
    let mut form: Vec<(String, String)> = url::form_urlencoded::parse(&request.body)
        .into_owned()
        .collect();
    form.sort();
    form
}

fn value<'a>(form: &'a [(String, String)], key: &str) -> Option<&'a str> {
    form.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

const ORDERS: [(SearchSort, &str, &str); 3] = [
    (SearchSort::Relevant, "score", "desc"),
    (SearchSort::Newest, "timestamp", "desc"),
    (SearchSort::Oldest, "timestamp", "asc"),
];

#[tokio::test]
async fn search_messages_sends_sort() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ok_json("search_messages.json"))
        .mount(&server)
        .await;
    for (sort, _, _) in ORDERS {
        client(&server)
            .search_messages("lunch", 1, 20, sort)
            .await
            .unwrap();
    }
    let requests = server.received_requests().await.unwrap();
    for ((_, by, dir), request) in ORDERS.iter().zip(&requests) {
        let form = form(request);
        assert_eq!(value(&form, "sort"), Some(*by));
        assert_eq!(value(&form, "sort_dir"), Some(*dir));
    }
    assert_eq!(requests.len(), 3);
}

#[tokio::test]
async fn search_files_sends_sort_and_reads_page() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/search.files"))
        .respond_with(ok_json("search_files.json"))
        .mount(&server)
        .await;

    let page = client(&server)
        .search_files_sorted("report", 1, 20, SearchSort::Oldest)
        .await
        .unwrap();
    assert_eq!((page.total, page.page, page.has_more), (Some(22), 1, true));
    // The entry without an id is dropped.
    assert_eq!(page.files.len(), 1);
    let pdf = &page.files[0];
    assert_eq!(pdf.file.id, "F0FAKE0001");
    assert_eq!(pdf.user.as_deref(), Some("U0FAKE0001"));
    assert_eq!(pdf.created, Some(1_700_000_000));
    // Rows look the same in every order: where it was shared is left out.
    assert!(pdf.channels.is_empty() && pdf.groups.is_empty() && pdf.ims.is_empty());

    let last = client(&server)
        .search_files_sorted("report", 2, 20, SearchSort::Newest)
        .await
        .unwrap();
    assert!(!last.has_more);

    let requests = server.received_requests().await.unwrap();
    let sent = form(&requests[0]);
    let sent: Vec<(&str, &str)> = sent.iter().map(|(k, v)| (&**k, &**v)).collect();
    assert_eq!(
        sent,
        [
            ("count", "20"),
            ("page", "1"),
            ("query", "report"),
            ("sort", "timestamp"),
            ("sort_dir", "asc"),
            ("token", TOKEN),
        ]
    );
    assert_eq!(value(&form(&requests[1]), "sort_dir"), Some("desc"));
}
