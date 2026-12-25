//! `media`: what the files of one self-DM message are and whether the cookie alone fetches them.

use super::*;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use slack_live::media::describe;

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

/// A runner whose media requests reach the mock server, whatever host they name.
fn media_runner(s: &MockServer) -> (tempfile::TempDir, Runner) {
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(std::sync::Arc::new(ToMock(*s.address())))
        .build()
        .unwrap();
    let (tmp, dir) = pace_dir();
    let pacer = Pacer::new(dir).with_gap(Duration::ZERO);
    let client = client(s).with_media_http(http);
    (tmp, Runner::new(client, Redactor::new(b"s"), pacer))
}

/// The self-DM message at [`TS`] with one file.
async fn mount_file(s: &MockServer, file: Value) {
    let message = json!({"type": "message", "ts": TS, "files": [file]});
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok(json!({"ok": true, "messages": [message]})))
        .mount(s)
        .await;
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

    let (_tmp, mut r) = media_runner(&s);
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

#[test]
fn media_stops_at_the_depth_of_a_real_mp4() {
    let ftyp = boxed("ftyp", b"isom\0\0\0\0");
    // Headers alone, each holding the next: 200 000 deep.
    const N: u32 = 200_000;
    let mut bytes = ftyp.clone();
    for left in (1..=N).rev() {
        bytes.extend((left * 8).to_be_bytes());
        bytes.extend(b"moov");
    }
    assert_eq!(describe(&bytes)["codecs"], json!([]));
    // A sample entry one box deeper than `moov/trak/mdia/minf/stbl` is not read.
    let stsd = [&[0, 0, 0, 0, 0, 0, 0, 1][..], &boxed("avc1", &[0; 8])].concat();
    let deep = ["stsd", "stbl", "stbl", "minf", "mdia", "trak", "moov"]
        .iter()
        .fold(stsd, |inner, kind| boxed(kind, &inner));
    assert_eq!(describe(&[ftyp, deep].concat())["codecs"], json!([]));
}

#[test]
fn media_prints_only_known_codecs_and_few_of_them() {
    let odd = describe(&mp4(&["zeld", "mp4a", "a s3"]));
    assert_eq!(odd["codecs"], json!(["other", "mp4a", "other"]));
    let dolby = describe(&mp4(&["ac-3", "ec-3"]));
    assert_eq!(dolby["codecs"], json!(["ac-3", "ec-3"]));
    let many = describe(&mp4(&["avc1"; 30]));
    assert_eq!(many["codecs"].as_array().unwrap().len(), 8);
    let list = "#EXTM3U\n#EXT-X-STREAM-INF:CODECS=\"hvc1.1.6.L93.B0, zelda,avc1.zelda,mp4a.40.2\"\nv.m3u8\n";
    let got = describe(list.as_bytes());
    assert_eq!(
        got["codecs"],
        json!(["hvc1.1.6.L93.B0", "other", "avc1", "mp4a.40.2"])
    );
    let long = format!("#EXTM3U\nCODECS=\"{}\"\n", ["opus"; 30].join(","));
    assert_eq!(
        describe(long.as_bytes())["codecs"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
}

#[tokio::test]
async fn media_stops_at_a_rate_limit_and_records_it() {
    let s = server().await;
    let at = |p: &str| format!("http://files.slack.com:{}{p}", s.address().port());
    let file = json!({"url_private": at("/a"), "mp4": at("/b"), "aac": at("/c")});
    mount_file(&s, file).await;
    Mock::given(path("/a"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&s)
        .await;
    let (_tmp, mut r) = media_runner(&s);
    assert_eq!(api_error(r.media(TS).await), "ratelimited");
    let asked: Vec<String> = s
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|q| q.url.path().to_owned())
        .filter(|p| !p.starts_with("/api/"))
        .collect();
    assert_eq!(asked, ["/a"]);
    assert_eq!(api_error(r.media(TS).await), "rate_limited_until");
}

#[tokio::test]
async fn media_names_a_slack_host_only_where_the_cookie_goes() {
    let s = server().await;
    let at = |host: &str| format!("http://{host}:{}/x", s.address().port());
    let file = json!({"url_private": at("files.slack.com"), "mp4": at("secure.gravatar.com"),
        "aac": at("i0.wp.com"), "vtt": at("slack-imgs.com")});
    mount_file(&s, file).await;
    mount(&s, "/x", "text/vtt", b"WEBVTT\n".to_vec()).await;
    let (_tmp, mut r) = media_runner(&s);
    let out = r.media(TS).await.unwrap();
    let hosts: Vec<(&str, bool)> = out["files"][0]["fetched"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["field"].as_str().unwrap(), f["slack_host"] == true))
        .collect();
    assert_eq!(
        hosts,
        [
            ("url_private", true),
            ("mp4", false),
            ("aac", false),
            ("vtt", false)
        ]
    );
}

#[tokio::test]
async fn media_needs_a_message_of_the_self_dm() {
    let s = server().await;
    mount_dm_messages(&s).await;
    let (_tmp, mut r) = runner(&s);
    assert!(refused(r.media("1700000009.000900").await).contains("self-DM"));
    for q in calls(&s, "conversations.history").await {
        assert_eq!(field(&q, "channel").as_deref(), Some(DM));
    }
}
