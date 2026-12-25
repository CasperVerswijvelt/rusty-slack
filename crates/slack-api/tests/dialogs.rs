//! App dialogs, against a local `wiremock` server. No network.

mod common;

use std::time::{Duration, Instant};

use common::{client, fixture, form, ok_body, requests, slack_error};
use serde_json::{Value, json};
use slack_api::{
    Block, ClientToken, Element, ElementValue, Error, InputBlock, InputElement, PickerKind, Picks,
    RichTextElement, SubmitReply, TextInputKind, View, ViewBlock, ViewClose, ViewSubmit,
};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

const CLIENT_TOKEN: &str = "web-1700000300123";
const STATE: &str =
    r#"{"values":{"question":{"text":{"type":"plain_text_input","value":"secret-text"}}}}"#;

async fn server(response: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(response)
        .mount(&server)
        .await;
    server
}

fn submit() -> ViewSubmit {
    ViewSubmit {
        view_id: "V0SECRETB".into(),
        state: ElementValue(STATE.into()),
        client_token: ClientToken(CLIENT_TOKEN.into()),
    }
}

fn close(all: bool) -> ViewClose {
    ViewClose {
        view_id: "V0SECRETB".into(),
        root_id: all.then(|| "V0SECRETA".into()),
        client_token: ClientToken(CLIENT_TOKEN.into()),
    }
}

fn view_json() -> Value {
    serde_json::from_str(&fixture("view.json")).unwrap()
}

async fn view() -> View {
    let s = server(ok_body(
        &json!({"ok": true, "view": view_json()}).to_string(),
    ))
    .await;
    client(&s).view_get("V0SECRETB").await.unwrap()
}

/// What the app's answer `reply` reads as.
async fn submitted(reply: Value) -> slack_api::Result<SubmitReply> {
    let s = server(ok_body(&reply.to_string())).await;
    client(&s).view_submit(&submit()).await
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

#[tokio::test]
async fn request_forms() {
    let s = server(ok_body(
        &json!({"ok": true, "view": {"id": "V1"}}).to_string(),
    ))
    .await;
    let c = client(&s);
    c.view_get("V0SECRETB").await.unwrap();
    c.view_submit(&submit()).await.unwrap();
    c.view_close(&close(false)).await.unwrap();
    c.view_close(&close(true)).await.unwrap();

    let get = requests(&s, "views.get").await;
    assert_eq!(form(&get[0]), pairs(&[("view_id", "V0SECRETB")]));
    let sent = requests(&s, "views.submit").await;
    assert_eq!(
        form(&sent[0]),
        pairs(&[
            ("client_token", CLIENT_TOKEN),
            ("view_id", "V0SECRETB"),
            ("state", STATE),
        ])
    );
    let closed = requests(&s, "views.close").await;
    let one = pairs(&[("client_token", CLIENT_TOKEN), ("view_id", "V0SECRETB")]);
    assert_eq!(form(&closed[0]), one);
    let all = [one, pairs(&[("root_view_id", "V0SECRETA")])].concat();
    assert_eq!(form(&closed[1]), all);
}

/// Even where a read would wait and retry.
#[tokio::test]
async fn a_rate_limited_submit_or_close_is_sent_once() {
    for response in [ResponseTemplate::new(429), slack_error("ratelimited")] {
        let s = server(response.insert_header("Retry-After", "30")).await;
        let c = client(&s).with_max_retry_wait(Duration::from_secs(60));
        let started = Instant::now();
        for e in [
            c.view_submit(&submit()).await.unwrap_err(),
            c.view_close(&close(true)).await.unwrap_err(),
        ] {
            assert!(matches!(e, Error::RateLimited { .. }), "{e:?}");
        }
        assert!(started.elapsed() < Duration::from_secs(15), "waited");
        assert_eq!(requests(&s, "views.submit").await.len(), 1);
        assert_eq!(requests(&s, "views.close").await.len(), 1);
    }
}

#[tokio::test]
async fn submit_replies() {
    let close = [
        json!({"ok": true}),
        json!({"ok": true, "response_action": null, "errors": {}}),
        json!({"ok": true, "response_action": ""}),
    ];
    for reply in close {
        assert_eq!(submitted(reply).await.unwrap(), SubmitReply::Close);
    }
    let clear = json!({"ok": true, "response_action": "clear", "view": null});
    assert_eq!(submitted(clear).await.unwrap(), SubmitReply::Clear);

    let with_view =
        |action: &str| json!({"ok": true, "response_action": action, "view": view_json()});
    let want = Box::new(view().await);
    assert_eq!(
        submitted(with_view("update")).await.unwrap(),
        SubmitReply::Update(want.clone())
    );
    assert_eq!(
        submitted(with_view("push")).await.unwrap(),
        SubmitReply::Push(want)
    );
}

#[tokio::test]
async fn field_errors_whatever_ok_says() {
    let errors = json!({"question": "secret-text is taken", "votes": "Too many"});
    for reply in [
        json!({"ok": false, "error": "validation_failed", "errors": errors}),
        json!({"ok": true, "response_action": "errors", "errors": errors}),
        json!({"ok": true, "errors": errors}),
    ] {
        let got = submitted(reply).await.unwrap();
        assert_eq!(format!("{got:?}"), "Errors(2)");
        let SubmitReply::Errors(got) = got else {
            panic!("{got:?}")
        };
        assert_eq!(got["question"], "secret-text is taken");
        assert_eq!(got["votes"], "Too many");
    }
}

/// None of these may close the dialog: what was typed would be lost.
#[tokio::test]
async fn an_unusable_submit_reply_is_an_error() {
    let e = submitted(json!({"ok": false, "error": "post_error", "errors": {}})).await;
    assert!(matches!(e, Err(Error::Slack { code }) if code == "post_error"));
    for reply in [
        json!({"ok": true, "response_action": "secret-new"}),
        json!({"ok": true, "response_action": {"type": "secret"}}),
        json!({"ok": true, "response_action": "errors"}),
        json!({"ok": true, "response_action": "update", "view": null}),
        json!({"ok": true, "response_action": "push", "view": {"title": "secret"}}),
    ] {
        let e = submitted(reply).await.unwrap_err();
        assert!(e.may_have_run(), "{e:?}");
        assert!(!format!("{e} {e:?}").contains("secret"), "{e:?}");
    }
}

#[tokio::test]
async fn a_get_without_a_view_is_an_error() {
    let s = server(ok_body(r#"{"ok":true,"view":null}"#)).await;
    let e = client(&s).view_get("V0SECRETB").await.unwrap_err();
    assert!(matches!(e, Error::Decode(_)), "{e:?}");
}

#[tokio::test]
async fn view_fields_and_block_order() {
    let v = view().await;
    assert_eq!(v.id, "V0SECRETB");
    assert_eq!(v.root_id.as_deref(), Some("V0SECRETA"));
    assert_eq!(v.previous_id.as_deref(), Some("V0SECRETA"));
    assert_eq!(v.app_id.as_deref(), Some("A0POLLS"));
    assert_eq!(v.bot_id.as_deref(), Some("B0POLLS"));
    assert_eq!(v.app_team_id.as_deref(), Some("T0EXAMPLE"));
    assert_eq!(v.title, Some("New poll".into()));
    assert_eq!(v.submit, Some("Create".into()));
    assert_eq!(v.close, None);
    assert!(v.clear_on_close && !v.notify_on_close && v.submit_disabled);

    assert!(matches!(
        &v.blocks[0],
        ViewBlock::Block(Block::Section { accessory: Some(Element::Picker(p)), .. })
            if p.info.block_id.as_deref() == Some("intro")
    ));
    assert!(matches!(
        &v.blocks[1],
        ViewBlock::RichText(r) if matches!(r.elements[..], [RichTextElement::Section { .. }])
    ));
    assert!(matches!(&v.blocks[2], ViewBlock::Block(Block::Divider)));
    assert!(matches!(&v.blocks[3], ViewBlock::Input(i) if i.block_id == "question"));
    // An unreadable rich text keeps its place.
    assert!(matches!(&v.blocks[7], ViewBlock::Block(Block::Other)));
    assert_eq!(v.blocks.len(), 14);
}

fn inputs(v: &View) -> Vec<&InputBlock> {
    v.blocks
        .iter()
        .filter_map(|b| match b {
            ViewBlock::Input(i) => Some(i),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn text_inputs_keep_their_limits_and_initial_values() {
    let v = view().await;
    let inputs = inputs(&v);
    assert_eq!(inputs[0].label, "Question".into());
    assert_eq!(inputs[0].hint, Some("Keep it short".into()));
    assert!(!inputs[0].optional && inputs[0].dispatch_action);
    assert!(inputs[1].optional && !inputs[1].dispatch_action);

    let texts: Vec<_> = inputs[..4]
        .iter()
        .map(|i| match &i.element {
            InputElement::Text(t) => t,
            other => panic!("{other:?}"),
        })
        .collect();
    let kinds: Vec<_> = texts.iter().map(|t| t.kind.clone()).collect();
    assert_eq!(
        kinds,
        [
            TextInputKind::Plain {
                multiline: true,
                min_length: Some(3),
                max_length: Some(200),
            },
            TextInputKind::Number {
                decimal: true,
                min: Some("0.5".into()),
                max: Some("10".into()),
            },
            TextInputKind::Email,
            TextInputKind::Url,
        ]
    );
    let initial: Vec<_> = texts
        .iter()
        .map(|t| t.initial.as_ref().map(|v| v.0.as_str()))
        .collect();
    assert_eq!(
        initial,
        [
            Some("secret-text\n"),
            Some("7.25"),
            Some("secret@example.com"),
            None
        ]
    );
    assert_eq!(texts[0].action_id, "text");
    assert_eq!(texts[0].placeholder, Some("Lunch?".into()));
}

#[tokio::test]
async fn text_inputs_say_when_they_reach_the_app() {
    let v = view().await;
    let on: Vec<_> = inputs(&v)[..4]
        .iter()
        .map(|i| match &i.element {
            InputElement::Text(t) => (t.dispatch_on.enter, t.dispatch_on.character),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        on,
        [(true, false), (false, true), (true, true), (true, false)]
    );
}

#[tokio::test]
async fn control_inputs_and_unsupported_ones() {
    let v = view().await;
    let inputs = inputs(&v);
    let InputElement::Control(Element::Select(who)) = &inputs[4].element else {
        panic!("{:?}", inputs[4])
    };
    assert!(who.multi);
    assert_eq!(who.info.block_id.as_deref(), Some("who"));
    assert_eq!(who.initial, Picks::Ids(vec!["U0SECRET".into()]));
    assert!(matches!(
        &inputs[5].element,
        InputElement::Control(Element::Picker(p)) if p.kind == PickerKind::Date
    ));
    assert!(matches!(
        &inputs[6].element,
        InputElement::Control(Element::Choices(c)) if c.radio
    ));

    let unsupported: Vec<_> = inputs[7..]
        .iter()
        .map(|i| {
            assert_eq!(i.element, InputElement::Unsupported);
            (i.label.text.as_str(), i.optional)
        })
        .collect();
    assert_eq!(
        unsupported,
        [
            ("Picture", false),
            ("Rich text input", true),
            ("No id", false)
        ]
    );
}

#[tokio::test]
async fn debug_hides_ids_texts_and_initial_values() {
    let v = view().await;
    let mut shown = format!("{:?} {:?} {:?}", submit(), close(true), v);
    for i in inputs(&v) {
        shown += &format!("{i:?}");
        if let InputElement::Text(t) = &i.element {
            shown += &format!("{t:?}");
        }
    }
    shown += &format!("{:?}", SubmitReply::Push(Box::new(v)));
    for secret in ["SECRET", "secret", CLIENT_TOKEN, "7.25", "2031"] {
        assert!(!shown.contains(secret), "{secret} in {shown}");
    }
}
