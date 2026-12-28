//! Attachments with pictures, as apps post them, at the top of #app-controls: a large image, a
//! thumbnail, author and footer icons, image blocks, an image without a size and a forward.

use super::links::BOT;
use super::*;
use serde_json::{Value, json};

fn plain(t: &str) -> Value {
    json!({"type": "plain_text", "text": t})
}

fn cards() -> [Value; 5] {
    let chart = json!({"type": "image", "image_url": "demo:image-landscape",
        "alt_text": "Error rate over a week", "image_width": 720, "image_height": 540});
    let context = json!({"type": "context", "elements": [
        {"type": "image", "image_url": "demo:avatar-2", "alt_text": "Grace"},
        {"type": "mrkdwn", "text": "Reviewed by the on call"}]});
    [
        json!({"id": 1, "color": "2da44e", "fallback": "Traffic this week",
            "author_name": "Ada", "author_icon": "demo:avatar-1",
            "title": "Traffic this week", "text": "Requests per day, all regions.",
            "image_url": "demo:image-wide", "image_width": 720, "image_height": 405,
            "footer": "Metrics", "footer_icon": "demo:avatar-6", "ts": "1796000200"}),
        json!({"id": 1, "color": "1d9bd1", "fallback": "A new dashboard",
            "title": "A new dashboard", "text": "Latency and errors in one place.",
            "thumb_url": "demo:image-square", "thumb_width": 600, "thumb_height": 600}),
        json!({"id": 1, "color": "ecb22e", "blocks": [
            {"type": "section", "text": {"type": "mrkdwn", "text": "*Weekly report*"},
                "accessory": {"type": "image", "image_url": "demo:avatar-4",
                    "alt_text": "Report logo"}},
            chart.clone(), context.clone()]}),
        json!({"id": 1, "color": "e01e5a", "fallback": "Screenshot of the failure",
            "text": "The app reported no size for this one.",
            "image_url": "demo:image-portrait"}),
        json!({"id": 1, "is_share": true, "is_msg_unfurl": true, "author_name": "Ada",
            "author_icon": "demo:avatar-1", "channel_name": "engineering",
            "ts": "1796000000.000100", "message_blocks": [{"message": {"blocks": [
                {"type": "section", "text": {"type": "mrkdwn", "text": "The chart from today"}},
                {"type": "image", "image_url": "demo:image-gif", "alt_text": "A rolling ball",
                    "title": plain("rolling ball"), "image_width": 200, "image_height": 150},
                context]}}]}),
    ]
}

/// The messages, oldest first, the last one before `end`.
pub(super) fn messages(end: i64) -> Vec<MessageRecord> {
    let cards = cards();
    let count = cards.len() as i64;
    let sent = cards.into_iter().enumerate().map(|(i, attachment)| {
        let m = json!({
            "ts": format!("{}.000100", end - (count - i as i64) * 420),
            "user": BOT, "text": "", "bot_id": super::apps::APPS_BOT, "app_id": "ADEMO16",
            "attachments": [attachment],
        });
        serde_json::from_value(m).expect("a demo card reads as a message")
    });
    let mut out = crate::sync::records(super::apps::APPS, sent.collect());
    for m in &mut out {
        m.author_name = None;
    }
    out
}
