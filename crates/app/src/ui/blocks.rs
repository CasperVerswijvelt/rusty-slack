//! Block Kit content of a message or attachment: header, section (text, fields, image at the
//! right), context, divider and image. Interactive blocks never reach here (core skips them).

use super::{
    State,
    attachments::{image_box, preview, spans},
    clickable::clickable,
    icons,
    modal::{Kind, SMALL},
    theme::*,
    tooltip::tip,
};
use rune::{El, TextStyle, Tx, col, el, icon, row, text};
use slack_core::{BlockRow, ContextItem, Span};

const HEADER_FONT: f32 = z(14.4);
const ACCESSORY: f32 = z(64.0);
const CONTEXT_ICON: f32 = z(12.8);

/// `scope` keeps the keys of two block lists on one screen apart.
pub(super) fn blocks(s: &State, list: &[BlockRow], scope: &str, t: &Theme) -> Vec<El> {
    let mut out: Vec<El> = list
        .iter()
        .enumerate()
        .map(|(i, b)| {
            block(s, b, format!("block-{scope}-{i}"), t).max_w(super::attachments::CARD_MAX_W)
        })
        .collect();
    // MOCKUP 3b: fake controls under the demo deploy message. Throwaway.
    if let (Ok(mode), Some(BlockRow::Header(h))) = (std::env::var("RUSTY_MOCK3B"), list.first())
        && h == "Deploy finished"
    {
        out.extend(mock(&mode, t));
    }
    out
}

// ---- MOCKUP 3b (throwaway, hardcoded) ----

const NOT_YET: &str = "Not supported yet. Open in Slack to use it.";
const CONTROL_GAP: f32 = z(6.4);
const ROW_GAP: f32 = z(6.4);
/// Disabled controls: dimmer than the shared 0.67 so they read as off next to the live link.
const MOCK_DISABLED: f32 = 0.5;

fn control(key: &str, label: &str, kind: Kind, live: Option<&'static str>, t: &Theme) -> El {
    let (fill, color, hover) = match kind {
        Kind::Outline => (t.pane_bg, t.text_strong, t.hover_pane),
        Kind::Primary => (t.primary_bg, rune::Color::WHITE, t.hover_send),
        Kind::Danger => (t.danger, rune::Color::WHITE, t.hover_send),
    };
    let mut b = row()
        .key(key.to_string())
        .role("button")
        .min_h(SMALL.h)
        .min_w(SMALL.min_w)
        .px(SMALL.pad_x)
        .py(z(2.4))
        .radius(SMALL.radius)
        .fill(fill)
        .center()
        .shrink()
        .child(
            text(label.to_string())
                .font(TextStyle::new(SMALL.font, 700.0).lh(SMALL.font * 1.3))
                .color(color)
                .wrap()
                .min_w(0.0)
                .shrink(),
        );
    if matches!(kind, Kind::Outline) {
        b = b.border(z(0.8), t.composer_border);
    }
    match live {
        Some(url) => clickable(
            b,
            hover,
            Some(move |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(url);
            }),
        ),
        None => tip(
            clickable(b, hover, super::clickable::DISABLED).opacity(MOCK_DISABLED),
            NOT_YET,
            "",
        ),
    }
}

fn select(key: &str, label: &str, t: &Theme) -> El {
    let b = row()
        .key(key.to_string())
        .role("button")
        .min_h(SMALL.h)
        .px(SMALL.pad_x)
        .radius(SMALL.radius)
        .fill(t.pane_bg)
        .border(z(0.8), t.composer_border)
        .center_y()
        .gap(z(6.4))
        .shrink()
        .child(
            text(label.to_string())
                .font(TextStyle::new(SMALL.font, 400.0))
                .color(t.text_strong)
                .wrap()
                .min_w(0.0)
                .shrink(),
        )
        .child(icon(&icons::CHEVRON_DOWN, z(9.6)).color(t.text_secondary));
    tip(
        clickable(b, t.hover_pane, super::clickable::DISABLED).opacity(MOCK_DISABLED),
        NOT_YET,
        "",
    )
}

fn overflow(key: &str, t: &Theme) -> El {
    let b = row()
        .key(key.to_string())
        .role("button")
        .label("More actions")
        .size(SMALL.h, SMALL.h)
        .radius(SMALL.radius)
        .fill(t.pane_bg)
        .border(z(0.8), t.composer_border)
        .center()
        .child(icon(&icons::MORE, z(12.0)).color(t.text_secondary));
    tip(
        clickable(b, t.hover_pane, super::clickable::DISABLED).opacity(MOCK_DISABLED),
        NOT_YET,
        "",
    )
}

fn actions(key: &str, items: Vec<El>) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .flex_wrap()
        .gap(CONTROL_GAP)
        .items_center()
        .mt(ROW_GAP)
        .children(items)
}

fn mock(mode: &str, t: &Theme) -> Vec<El> {
    let body = |s: &str| {
        text(s.to_string())
            .font(TextStyle::new(BODY_FONT, 400.0))
            .color(t.text_body)
            .wrap()
    };
    if mode == "wrap" {
        return vec![
            actions(
                "mock-wrap",
                vec![
                    control(
                        "w1",
                        "Acknowledge and silence for the next 24 hours",
                        Kind::Outline,
                        None,
                        t,
                    ),
                    control("w2", "Roll back to 2.3.9", Kind::Primary, None, t),
                    control(
                        "w3",
                        "Declare an incident and page the on-call",
                        Kind::Danger,
                        None,
                        t,
                    ),
                    control(
                        "w4",
                        "View details",
                        Kind::Outline,
                        Some("https://example.com/deploys/412"),
                        t,
                    ),
                    select("w5", "Snooze for...", t),
                    overflow("w6", t),
                ],
            ),
            actions(
                "mock-long",
                vec![control(
                    "w7",
                    "Escalate to the secondary on-call engineer, notify the whole platform team and open a post-incident review document",
                    Kind::Danger,
                    None,
                    t,
                )],
            ),
        ];
    }
    vec![
        actions(
            "mock-actions",
            vec![
                control(
                    "a1",
                    "View details",
                    Kind::Outline,
                    Some("https://example.com/deploys/412"),
                    t,
                ),
                control("a2", "Acknowledge", Kind::Outline, None, t),
                control("a3", "Roll back", Kind::Primary, None, t),
                control("a4", "Page on-call", Kind::Danger, None, t),
                select("a5", "Snooze for...", t),
                overflow("a6", t),
            ],
        ),
        el().h(z(8.0)),
        divider_like(t),
        // A section with an accessory button.
        row()
            .key("mock-acc-button")
            .w_full()
            .mt(z(3.2))
            .gap(z(9.6))
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(body("Smoke tests passed on staging.").wrap_anywhere()),
            )
            .child(control("s1", "Re-run", Kind::Outline, None, t)),
        // A section with an accessory select.
        row()
            .key("mock-acc-select")
            .w_full()
            .mt(z(3.2))
            .gap(z(9.6))
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(body("Notify channel on failure").wrap_anywhere()),
            )
            .child(select("s2", "Choose a channel", t)),
        // A section with an accessory overflow.
        row()
            .key("mock-acc-overflow")
            .w_full()
            .mt(z(3.2))
            .gap(z(9.6))
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(body("Runbook: api-gateway rollout").wrap_anywhere()),
            )
            .child(overflow("s3", t)),
    ]
}

fn divider_like(t: &Theme) -> El {
    el().w_full().h(1.0).my(z(4.8)).fill(t.divider)
}

/// Two columns: pairs of `cells` side by side.
fn grid(s: &State, cells: &[Vec<Span>], t: &Theme) -> Vec<El> {
    cells
        .chunks(2)
        .map(|pair| {
            let cell = |c: &Vec<Span>| {
                col()
                    .w(0.0)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .children(spans(s, c, t))
            };
            let r = row().w_full().gap(z(9.6)).child(cell(&pair[0]));
            match pair.get(1) {
                Some(c) => r.child(cell(c)),
                None => r.child(el().w(0.0).grow(1.0).min_w(0.0)),
            }
        })
        .collect()
}

fn block(s: &State, b: &BlockRow, key: String, t: &Theme) -> El {
    match b {
        BlockRow::Header(h) => text(h.clone())
            .key(key)
            .font(TextStyle::new(HEADER_FONT, 700.0).lh(z(18.0)))
            .color(t.text_strong)
            .wrap_anywhere()
            .mt(z(4.8)),
        BlockRow::Divider => el().key(key).w_full().h(1.0).my(z(4.8)).fill(t.divider),
        BlockRow::Image {
            preview: p, title, ..
        } => col()
            .key(key.clone())
            .gap(z(3.2))
            .children(title.as_ref().map(|title| {
                text(title.clone())
                    .font(TextStyle::new(BODY_FONT, 700.0))
                    .color(t.text_strong)
                    .wrap_anywhere()
            }))
            .child(preview(s, format!("{key}-image"), p, t)),
        BlockRow::Context(items) => {
            let mut r = row().key(key).gap(z(6.4)).center_y().w_full().min_w(0.0);
            for item in items {
                r = match item {
                    ContextItem::Image { key: k, .. } => {
                        r.child(image_box(s, k, CONTEXT_ICON, CONTEXT_ICON, z(2.4), t))
                    }
                    ContextItem::Text(sp) => r.children(spans(s, sp, t).into_iter().map(|e| {
                        e.font(TextStyle::new(SECONDARY_FONT, 400.0))
                            .color(t.text_tertiary)
                            .shrink()
                    })),
                };
            }
            r
        }
        BlockRow::Section {
            spans: sp,
            fields,
            image,
        } => {
            let main = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(z(3.2))
                .children(spans(s, sp, t))
                .children(grid(s, fields, t));
            row()
                .key(key)
                .w_full()
                .gap(z(9.6))
                .items_start()
                .child(main)
                .children(
                    image
                        .as_ref()
                        .map(|k| image_box(s, k, ACCESSORY, ACCESSORY, z(4.8), t)),
                )
        }
    }
}
