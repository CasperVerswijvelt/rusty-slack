//! `media`: what the files of one self-DM message are and whether the cookie alone fetches them.

use super::*;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

const TS: &str = "1700000005.000500";

/// Every host name resolves to the mock server, so Slack hosts are served locally.
struct ToMock(std::net::SocketAddr);

impl Resolve for ToMock {
    fn resolve(&self, _: Name) -> Resolving {
        let addr = self.0;
        Box::pin(async move { Ok(Box::new(std::iter::once(addr)) as Addrs) })
    }
}

/// An MP4 box.
fn boxed(kind: &str, body: &[u8]) -> Vec<u8> {
    let len = (body.len() as u32 + 8).to_be_bytes();
    [&len[..], kind.as_bytes(), body].concat()
}

/// `ftyp`, then `moov` with one sample entry per codec.
fn mp4(codecs: &[&str]) -> Vec<u8> {
    let traks: Vec<u8> = codecs
        .iter()
        .flat_map(|c| {
            let stsd = [&[0, 0, 0, 0, 0, 0, 0, 1][..], &boxed(c, &[0; 8])].concat();
            ["stsd", "stbl", "minf", "mdia", "trak"]
                .iter()
                .fold(stsd, |inner, kind| boxed(kind, &inner))
        })
        .collect();
    [boxed("ftyp", b"isom\0\0\0\0"), boxed("moov", &traks)].concat()
}

async fn mount(s: &MockServer, at: &str, content_type: &str, body: Vec<u8>) {
    let reply = ResponseTemplate::new(200).set_body_raw(body, content_type);
    Mock::given(path(at)).respond_with(reply).mount(s).await;
}

#[tokio::test]
async fn media_reports_containers_and_codecs_and_no_content() {
    let s = server().await;
    let port = s.address().port();
    let at = |p: &str| format!("http://files.slack.com:{port}{p}");
    let message = json!({"type": "message", "ts": TS, "text": "my private caption", "files": [{
        "id": "F0CLIP1234", "name": "zelda.mp4", "mimetype": "video/mp4", "filetype": "mp4",
        "subtype": "slack_video", "mode": "hosted", "media_display_type": "video",
        "duration_ms": 4200, "audio_wave_samples": [1, 90, 3],
        "transcription": {"status": "complete", "preview": {"content": "zelda says hello"}},
        "url_private": at("/clip.mp4"), "url_private_download": at("/login"),
        "mp4": "https://zelda.example/clip.mp4", "aac": at("/gone"),
        "hls": at("/hls/list.m3u8"), "hls_embed": "data:zelda", "vtt": at("/clip.vtt")}]});
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok(json!({"ok": true, "messages": [message]})))
        .mount(&s)
        .await;
    mount(&s, "/clip.mp4", "video/mp4", mp4(&["avc1", "mp4a"])).await;
    mount(
        &s,
        "/login",
        "text/html; charset=utf-8",
        b"<!DOCTYPE html>zelda".to_vec(),
    )
    .await;
    mount(
        &s,
        "/clip.vtt",
        "text/vtt",
        b"WEBVTT\n\nzelda says hello".to_vec(),
    )
    .await;
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:CODECS=\"avc1.64001f,mp4a.40.2\"\nzelda/v.m3u8\n";
    mount(&s, "/hls/list.m3u8", "application/x-mpegURL", master.into()).await;
    let variant = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4,\nseg0.m4s\n";
    mount(
        &s,
        "/hls/zelda/v.m3u8",
        "application/x-mpegURL",
        variant.into(),
    )
    .await;
    mount(&s, "/hls/zelda/init.mp4", "video/mp4", mp4(&["hvc1"])).await;

    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(std::sync::Arc::new(ToMock(*s.address())))
        .build()
        .unwrap();
    let pacer = Pacer::new(pace_dir()).with_gap(Duration::ZERO);
    let mut r = Runner::new(client(&s).with_media_http(http), Redactor::new(b"s"), pacer);
    let out = r.media(TS).await.unwrap();

    let file = &out["files"][0];
    assert_eq!(file["mimetype"], "video/mp4");
    assert_eq!(file["media_display_type"], "video");
    assert_eq!(file["duration_ms"], 4200);
    assert_eq!(file["waveform_samples"], 3);
    assert_eq!(file["transcription"], "complete");
    assert_eq!(file["transcript_preview"], true);
    assert_eq!(file["hls_embed"], true);
    let got = |field: &str| {
        let all = file["fetched"].as_array().unwrap();
        all.iter().find(|f| f["field"] == field).unwrap().clone()
    };
    let clip = got("url_private");
    assert_eq!(clip["ok"], true);
    assert_eq!(clip["slack_host"], true);
    assert_eq!(clip["content_type"], "video/mp4");
    assert_eq!(clip["container"], "mp4");
    assert_eq!(clip["brand"], "isom");
    assert_eq!(clip["codecs"], json!(["avc1", "mp4a"]));
    assert_eq!(got("url_private_download")["container"], "html");
    assert_eq!(got("mp4")["error"], "not_allowed");
    assert_eq!(got("mp4")["slack_host"], false);
    assert_eq!(got("aac")["error"], "http_status_404");
    assert_eq!(got("vtt")["container"], "vtt");
    let hls = got("hls");
    assert_eq!(hls["codecs"], json!(["avc1.64001f", "mp4a.40.2"]));
    assert_eq!(hls["first"]["container"], "hls");
    assert_eq!(hls["first"]["first"]["codecs"], json!(["hvc1"]));

    let text = out.to_string();
    for leak in [
        "zelda",
        "my private",
        "F0CLIP",
        "http:",
        "https:",
        "seg0",
        "init.",
        TOKEN,
        COOKIE,
    ] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
    // Media requests: GET with the cookie alone, never the token.
    let cookie = format!("d={COOKIE}");
    for q in s.received_requests().await.unwrap() {
        if q.url.path().starts_with("/api/") {
            continue;
        }
        assert_eq!(q.method.as_str(), "GET");
        assert_eq!(q.headers.get("cookie").unwrap().to_str().unwrap(), cookie);
        assert!(q.headers.get("authorization").is_none());
        assert!(q.body.is_empty() && !q.url.as_str().contains("xoxc"));
    }
}

#[tokio::test]
async fn media_needs_a_message_of_the_self_dm() {
    let s = server().await;
    mount_dm_messages(&s).await;
    let mut r = runner(&s);
    assert!(refused(r.media("1700000009.000900").await).contains("self-DM"));
    for q in calls(&s, "conversations.history").await {
        assert_eq!(field(&q, "channel").as_deref(), Some(DM));
    }
}
