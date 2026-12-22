//! THROWAWAY mockup 3a: search result tabs. `RS_MOCK_3A=<tab>[:<state>]` (tab messages, files,
//! channels, people; state ok, empty, loading, error). Hardcoded data, no core plumbing.

use super::{
    State, avatar,
    channel_browser::channel_info,
    clickable::clickable,
    empty, icons, messages,
    modal::{self, Kind},
    search::{message_line, result, retry_button},
    theme::*,
    views::files::file_row_with,
};
use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, spacer, text};
use slack_core::{BrowserRow, DownloadState, FileClass, FileItem, SearchView, initial};

const TAB_PAD: f32 = 10.0;
const TAB_GAP: f32 = 5.0;
const TAB_FONT: f32 = 14.5;
const TABS_H: f32 = 41.0;
const UNDERLINE: f32 = 2.0;
const ROW_H: f32 = FILE_ROW_H;

fn files() -> Vec<(FileItem, Option<DownloadState>)> {
    let f = |id: &str, name: &str, kind: &str, class, size: &str, who: &str, ch: &str, d: &str| {
        FileItem {
            id: id.into(),
            name: name.into(),
            kind_label: kind.into(),
            class,
            size_label: size.into(),
            sharer: who.into(),
            title: ch.into(),
            date_label: d.into(),
        }
    };
    vec![
        (
            f(
                "F1",
                "Q4 design review.pdf",
                "PDF",
                FileClass::Pdf,
                "1.2 MB",
                "Maya Chen",
                "#design",
                "Dec 14th at 16:28",
            ),
            Some(DownloadState::Done),
        ),
        (
            f(
                "F2",
                "onboarding-flow-final-v7-REALLY-final-with-comments-from-legal-and-support-team.png",
                "PNG",
                FileClass::Image,
                "842 KB",
                "Alexandrina Konstantinopoulou-Whitfield",
                "#design-systems-and-brand-guidelines",
                "Dec 12th at 09:03",
            ),
            Some(DownloadState::Running),
        ),
        (
            f(
                "F3",
                "release-notes.md",
                "Markdown",
                FileClass::Code,
                "4 KB",
                "Sam Ortiz",
                "#general",
                "Dec 9th at 11:40",
            ),
            None,
        ),
        (
            f(
                "F4",
                "budget 2027.xlsx",
                "Excel",
                FileClass::Spreadsheet,
                "96 KB",
                "Priya Nair",
                "Priya Nair",
                "Dec 7th at 17:05",
            ),
            None,
        ),
        (
            f(
                "F5",
                "assets.zip",
                "Zip",
                FileClass::Archive,
                "23.4 MB",
                "Jon Park",
                "#design",
                "Dec 1st at 08:12",
            ),
            None,
        ),
        (
            f(
                "F6",
                "kickoff-notes.docx",
                "Word",
                FileClass::Document,
                "58 KB",
                "Maya Chen",
                "#general",
                "Nov 28th at 14:20",
            ),
            None,
        ),
    ]
}

fn channels() -> Vec<BrowserRow> {
    let c = |id: &str, name: &str, private, joined, m: &str, topic: &str| BrowserRow {
        id: id.into(),
        name: name.into(),
        private,
        joined,
        members: m.into(),
        topic: topic.into(),
    };
    vec![
        c(
            "C1",
            "design",
            false,
            true,
            "64 members",
            "Design crits on Tuesday, assets in the pinned folder",
        ),
        c(
            "C2",
            "design-systems-and-brand-guidelines-working-group-emea-and-apac-regional-leads-and-friends",
            false,
            true,
            "12 members",
            "Tokens, components and the long road to a single source of truth for every product team across every region we ship to, now and later",
        ),
        c(
            "C3",
            "design-ops",
            false,
            false,
            "8 members",
            "Tooling and process",
        ),
        c("C4", "design-leads", true, true, "5 members", ""),
    ]
}

fn people() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Maya Chen", "Senior Product Designer"),
        (
            "Alexandrina Konstantinopoulou-Whitfield",
            "Director of Design Systems, Brand and Accessibility Programs, Europe, Middle East and Africa, and Interim Head of Research Operations",
        ),
        ("Sam Ortiz", "Design Engineer"),
        ("Priya Nair", ""),
        ("Jon Park", "Head of Design"),
    ]
}

/// Counts shown on the tabs when loaded.
const COUNTS: [&str; 4] = ["491", "6", "4", "5"];
const TABS: [&str; 4] = ["Messages", "Files", "Channels", "People"];

fn tab_bar(active: usize, state: &str, t: &Theme) -> El {
    let mut bar = row()
        .key("search-tabs")
        .w_full()
        .h(TABS_H)
        .px(CHANNEL_TITLE_INSET - TAB_PAD + 4.0)
        .gap(4.0);
    for (i, name) in TABS.iter().enumerate() {
        let on = i == active;
        let count = match (on, state) {
            (true, "loading" | "error") => None,
            (true, "empty") => Some("0"),
            (false, _) | (true, _) => Some(COUNTS[i]),
        };
        let ink = if on { t.text_strong } else { t.text_secondary };
        let mut label = row().gap(TAB_GAP).center_y().px(TAB_PAD).grow(1.0).child(
            text(*name)
                .font(TextStyle::new(TAB_FONT, if on { 700.0 } else { 600.0 }))
                .color(ink),
        );
        if let Some(c) = count {
            label = label.child(
                text(c)
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_tertiary),
            );
        }
        let tab = col()
            .key(format!("search-tab-{name}"))
            .role("tab")
            .label(*name)
            .h(TABS_H)
            .child(label)
            .child(el().h(UNDERLINE).w_full().fill(if on {
                t.tab_underline
            } else {
                rune::Color::TRANSPARENT
            }));
        bar = bar.child(clickable(tab, t.hover_pane, Some(|_: &mut State| {})));
    }
    bar
}

fn list(rows: Vec<El>) -> El {
    col()
        .w_full()
        .grow(1.0)
        .scroll(ScrollSpec::default())
        .pb(LIST_BOTTOM_PAD)
        .children(rows)
}

fn channel_row(r: &BrowserRow, t: &Theme) -> El {
    let line = row()
        .key(format!("sr-channel-{}", r.id))
        .w_full()
        .h(ROW_H)
        .px(GUTTER)
        .gap(z(12.0))
        .center_y()
        .child(channel_info(r, t));
    if r.joined {
        // A joined channel opens on a click.
        return clickable(
            line.role("button").label(r.name.clone()),
            t.row_hover,
            Some(|_: &mut State| {}),
        )
        .w_full();
    }
    // Not joined: joining is visible to others, so only the button acts, the row does not.
    line.child(modal::button(
        &format!("sr-join-{}", r.id),
        "Join",
        Kind::Primary,
        modal::SMALL,
        t,
        |_: &mut State, _: &mut rune::Tx| {},
    ))
}

fn person_row(s: &State, name: &str, title: &str, t: &Theme) -> El {
    let lines = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(z(2.0))
        .child(
            text(name.to_string())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .children((!title.is_empty()).then(|| {
            text(title.to_string())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary)
                .truncate()
        }));
    clickable(
        row()
            .key(format!("sr-person-{name}"))
            .role("button")
            .label(name.to_string())
            .w_full()
            .h(ROW_H)
            .px(GUTTER)
            .gap(z(12.0))
            .center_y()
            .child(avatar::tile(
                s,
                None,
                initial(name),
                FILE_TILE,
                FILE_TILE_RADIUS,
                BODY_FONT,
                (t.badge_text, t.badge_bg),
            ))
            .child(lines)
            .child(spacer()),
        t.row_hover,
        Some(|_: &mut State| {}),
    )
    .w_full()
}

pub(super) fn pane(s: &State, v: &SearchView, t: &Theme) -> Option<El> {
    let spec = std::env::var("RS_MOCK_3A").ok()?;
    let (tab, state) = spec.split_once(':').unwrap_or((spec.as_str(), "ok"));
    let active = TABS
        .iter()
        .position(|n| n.eq_ignore_ascii_case(tab))
        .unwrap_or(0);
    let tt = *t;
    let content = match state {
        "loading" => messages::placeholders(t).pt(z(8.0)),
        "empty" => message_line(
            match active {
                0 => "No messages found",
                1 => "No files found",
                2 => "No channels found",
                _ => "No people found",
            },
            t,
        ),
        "error" => empty::block("search-error")
            .gap(SEARCH_HEADER_GAP)
            .child(empty::line(
                "Couldn't load results. Check your connection and try again.",
                TextStyle::new(BODY_FONT, 400.0),
                t.text_tertiary,
            ))
            .child(retry_button(t)),
        _ => match active {
            0 => {
                let mut rows: Vec<_> = v.rows.iter().take(6).cloned().collect();
                if let Some(r) = rows.get_mut(1) {
                    r.author = "Alexandrina Konstantinopoulou-Whitfield".into();
                    r.channel_label =
                        "#design-systems-and-brand-guidelines-working-group-emea-and-apac-regional-leads-and-friends-and-everyone-else-who-wants-in".into();
                }
                list(rows.iter().map(|r| result(s, r, &tt)).collect())
            }
            1 => list(
                files()
                    .iter()
                    .map(|(f, d)| file_row_with(d.as_ref(), true, f, t))
                    .collect(),
            ),
            2 => list(channels().iter().map(|r| channel_row(r, t)).collect()),
            _ => list(
                people()
                    .iter()
                    .map(|(n, ti)| person_row(s, n, ti, t))
                    .collect(),
            ),
        },
    };
    let close = icon(&icons::CLOSE, SEARCH_CLOSE_ICON).color(t.text_secondary);
    let header = row()
        .w_full()
        .h(CHANNEL_HEADER_H)
        .center_y()
        .px(CHANNEL_TITLE_INSET)
        .gap(SEARCH_HEADER_GAP)
        .child(
            text(v.title())
                .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
                .color(t.text_strong)
                .truncate()
                .shrink(),
        )
        .child(spacer())
        .child(
            row()
                .size(SEARCH_CLOSE, SEARCH_CLOSE)
                .radius(SEARCH_CLOSE_RADIUS)
                .center()
                .child(close),
        );
    Some(
        col()
            .key("search-pane")
            .w_full()
            .h_full()
            .fill(t.pane_bg)
            .child(header)
            .child(tab_bar(active, state, t))
            .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
            .child(content.w_full().grow(1.0).min_h(0.0)),
    )
}
