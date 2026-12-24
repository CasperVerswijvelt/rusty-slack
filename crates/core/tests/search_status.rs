//! Status emoji on search rows and `@` rows (#81), gone once the status ends. A fake source and
//! paused tokio time, no network.

use slack_core::autocomplete::{Autocomplete, FieldText, trigger};
use slack_core::*;
use std::time::Duration;

mod search_support;
use search_support::*;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A core whose people have a status ending at `end`, after a search of messages and people.
async fn searched(end: i64) -> Run {
    let r = start().await;
    *r.s.status_end.lock().unwrap() = Some(end);
    r.search("plan", SearchTab::Messages, 1).await;
    r.search("plan", SearchTab::People, 1).await;
    r.until(|v| v.autocomplete.people.iter().any(|p| p.id == "U1"))
        .await;
    r
}

/// The emoji names on the first message row and the first person row.
fn on_search_rows(v: &ViewState) -> [Option<String>; 2] {
    let tabs = &v.search.as_ref().unwrap().tabs;
    let name = |c: &Option<StatusChip>| c.as_ref().map(|c| c.emoji.name.clone());
    [
        name(&tabs.messages.rows[0].author_status),
        name(&tabs.people.rows[0].status),
    ]
}

/// The emoji name on U1's row of the `@` list.
fn on_ac_row(v: &ViewState) -> Option<String> {
    let text = "@ann";
    let field = FieldText {
        text: text.into(),
        caret: text.len(),
        in_code: false,
    };
    let mut ac = Autocomplete::new("C1");
    ac.update(trigger(&field), &v.autocomplete);
    let row = ac.rows().iter().find(|r| r.key == "user:U1").expect("Ann");
    row.status.as_ref().map(|c| c.emoji.name.clone())
}

fn palm() -> Option<String> {
    Some("palm_tree".into())
}

async fn pass_an_hour() {
    slack_core::status::advance_test_clock(3601);
    tokio::time::advance(Duration::from_secs(3601)).await;
}

#[tokio::test(start_paused = true)]
async fn search_row_carries_author_status() {
    let r = searched(0).await;
    let v = r.until(|v| on_search_rows(v) == [palm(), palm()]).await;
    let row = &v.search.as_ref().unwrap().tabs.messages.rows[0];
    assert_eq!(row.author_status.as_ref().unwrap().label, ":palm_tree:");
}

#[tokio::test(start_paused = true)]
async fn expired_status_is_dropped_from_search_rows() {
    let r = searched(now() + 3600).await;
    r.until(|v| on_search_rows(v) == [palm(), palm()]).await;
    pass_an_hour().await;
    r.until(|v| on_search_rows(v) == [None, None]).await;
}

#[tokio::test(start_paused = true)]
async fn ac_person_carries_status() {
    let r = searched(0).await;
    let v = r
        .until(|v| v.autocomplete.statuses.contains_key("U1"))
        .await;
    assert_eq!(on_ac_row(&v), palm());
}

#[tokio::test(start_paused = true)]
async fn expired_status_is_dropped_from_ac() {
    let r = searched(now() + 3600).await;
    let v = r
        .until(|v| v.autocomplete.statuses.contains_key("U1"))
        .await;
    assert_eq!(on_ac_row(&v), palm());
    pass_an_hour().await;
    let v = r.until(|v| v.autocomplete.statuses.is_empty()).await;
    assert_eq!(on_ac_row(&v), None);
}
