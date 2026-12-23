//! The GIF picker's calls and the attachment a GIF is sent as, against a local `wiremock` server.
//! No network.

mod common;

use common::{client, field, json_field, ok_body, ok_json, requests};
use serde_json::{Value, json};
use slack_api::Gif;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, api_method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{api_method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

fn gif_reply() -> Value {
    json!({"ok": true, "gifs": [
        {
            "id": "g1",
            "url": "https://giphy.example/g1",
            "content_description": "a cat waves",
            "media_formats": {
                "tinygif": {
                    "url": "https://media0.giphy.example/g1/200w.webp",
                    "dims": [200, 210],
                    "size": 648045,
                    "duration": 0,
                    "preview": "",
                },
                "gif": {"url": "https://media0.giphy.example/g1/giphy.gif", "dims": [480, 504]},
            },
        },
        {"id": "g2", "media_formats": {"gif": {"url": "https://media0.giphy.example/g2.gif"}}},
        {
            "id": "g3",
            "media_formats": {
                "tinygif": {"url": "https://media0.giphy.example/g3/200w.webp", "dims": [200, 90]},
            },
        },
    ]})
}

#[tokio::test]
async fn gifs_are_featured_without_a_query_and_searched_with_one() {
    let server = MockServer::start().await;
    mount(&server, "gif.featured", ok_body(&gif_reply().to_string())).await;
    mount(&server, "gif.search", ok_body(r#"{"ok":true,"gifs":[]}"#)).await;
    let c = client(&server);
    let gif = |id: &str, alt: &str, height, bytes| Gif {
        url: format!("https://media0.giphy.example/{id}/200w.webp"),
        alt: alt.into(),
        width: 200,
        height,
        bytes,
    };
    // The one without the small rendition is left out.
    assert_eq!(
        c.gifs("").await.unwrap(),
        [
            gif("g1", "a cat waves", 210, 648045),
            gif("g3", "GIF", 90, 0)
        ]
    );
    assert_eq!(c.gifs("cat").await.unwrap(), []);
    let sent = &requests(&server, "gif.search").await[0];
    assert_eq!(field(sent, "query").as_deref(), Some("cat"));
    assert_eq!(field(sent, "limit").as_deref(), Some("50"));
}

#[tokio::test]
async fn a_reply_without_a_readable_list_is_an_error() {
    for reply in [
        r#"{"ok":true,"results":[]}"#,
        r#"{"ok":true,"gifs":[{"id":"g1","formats":{}}]}"#,
    ] {
        let server = MockServer::start().await;
        mount(&server, "gif.search", ok_body(reply)).await;
        assert!(client(&server).gifs("cat").await.is_err(), "{reply}");
    }
}

#[tokio::test]
async fn the_picker_follows_the_workspace_and_on_grid_the_org() {
    for (extras, on) in [
        (
            r#"{"toplevel_prefs":{"allow_native_gif_picker":true}}"#,
            true,
        ),
        (
            r#"{"workspace_prefs":{"T1":{"allow_native_gif_picker":true}}}"#,
            true,
        ),
        (
            r#"{"toplevel_prefs":{"allow_native_gif_picker":true},
                "workspace_prefs":{"T1":{"allow_native_gif_picker":false}}}"#,
            false,
        ),
        (
            r#"{"workspace_prefs":{"T2":{"allow_native_gif_picker":true}}}"#,
            false,
        ),
    ] {
        let server = MockServer::start().await;
        let reply = format!(r#"{{"ok":true,"team_prefs":{extras}}}"#);
        mount(&server, "client.extras", ok_body(&reply)).await;
        let got = client(&server).gif_picker_allowed("T1", false).await;
        assert_eq!(got.unwrap(), on, "{extras}");
        let sent = &requests(&server, "client.extras").await[0];
        assert_eq!(json_field(sent, "extras"), json!(["team_prefs"]));
    }
    let server = MockServer::start().await;
    mount(&server, "client.extras", ok_body(r#"{"ok":true}"#)).await;
    let org = r#"{"ok":true,"locked_prefs":{"allow_native_gif_picker":true}}"#;
    mount(&server, "enterprise.prefs.get", ok_body(org)).await;
    let c = client(&server);
    assert!(c.gif_picker_allowed("T1", false).await.is_err());
    assert!(c.gif_picker_allowed("T1", true).await.unwrap());
}

#[tokio::test]
async fn a_gif_goes_as_an_image_attachment() {
    let server = MockServer::start().await;
    mount(&server, "chat.postMessage", ok_json("post_message.json")).await;
    let c = client(&server);
    let gif = Gif {
        url: "https://media0.giphy.example/g1/200w.webp".into(),
        alt: "a cat waves".into(),
        width: 200,
        height: 210,
        bytes: 648045,
    };
    c.post_gifs("C0GENERAL", &[], &[gif], "id-1", None, false)
        .await
        .unwrap();
    c.post_blocks("C0GENERAL", &[], "id-2", None, false)
        .await
        .unwrap();
    let sent = requests(&server, "chat.postMessage").await;
    assert_eq!(json_field(&sent[0], "blocks"), json!([]));
    assert_eq!(
        json_field(&sent[0], "attachments"),
        json!([{"blocks": [{
            "type": "image",
            "image_url": "https://media0.giphy.example/g1/200w.webp",
            "alt_text": "a cat waves",
            "image_width": 200,
            "image_height": 210,
            "image_bytes": 648045,
            "is_animated": true,
            "fallback": "a cat waves",
            "title": {"type": "plain_text", "text": "GIF", "emoji": true},
        }]}])
    );
    assert_eq!(field(&sent[1], "attachments"), None);
}
