//! The search results page, in place of the message pane: a header, four tabs with counts
//! (Messages, Files, Channels, People), the filters (`search_controls.rs`) and the shown tab's rows. What each tab holds, its page and
//! its error are `slack_core::SearchView`; this draws them and sends `Command::Search` or `SearchTab`. The title
//! field is `search.rs`.

use super::announce::say;
use super::{
    State, avatar,
    channel_browser::{PARTIAL_NOTE, channel_info},
    clickable::clickable,
    empty,
    file_actions::search_row,
    fit, icons, messages,
    modal::{self, Kind},
    motion::Motion,
    places, profile, search_controls, search_left_out,
    switcher::{fade_through, instant},
    tabs,
    theme::*,
    views::files::file_row_with,
};
use rune::{El, GrowthSpec, ScrollSpec, Spring, TextStyle, Tx, col, el, icon, row, spacer, text};
use slack_core::{
    BrowserRow, Command, PersonRow, SearchRow, SearchStatus, SearchTab, SearchView, has_links,
    initial,
};
use std::borrow::Cow;

/// Key of the Messages list's scroll viewport.
pub(super) const LIST_KEY: &str = "search-list";
/// Starts the key the results list has once drawn: what it holds.
pub(super) const RESULTS_KEY: &str = "results-";

/// Where the results list is in its paging: one request per answer and tab.
#[derive(Default)]
pub(super) struct Paging {
    /// The search (and toggle) each tab last said its count of.
    said: [Option<String>; 4],
    /// The shown list reaches its end, as the list last reported it.
    pub(super) at_end: bool,
    /// [`TabState::answered`] as of the last ask, per tab.
    asked: [Option<u64>; 4],
    /// [`slack_core::LeftOut::key`] of the last view.
    left_out: (u64, bool),
    /// The query and tab last on screen, whether "Show" was on, and the left out results
    /// counted.
    shown: Option<(String, SearchTab, bool, u32)>,
}

impl State {
    /// Says how many results the shown tab has, once per search and tab.
    pub(super) fn announce_search(&mut self, tx: &mut Tx) {
        let Some(v) = &self.view.search else { return };
        // The line reads otherwise: "Show" or "Hide" was pressed, or a further page was hidden
        // whole.
        let hidden = v.hidden();
        let now = (v.query.clone(), v.tab, v.left_out.shown, hidden.count);
        let further = v.current().page > 1 && hidden.stalled;
        let line = v.left_out_line();
        let before = self.search.paging.shown.replace(now.clone());
        let changed = before.is_some_and(|b| {
            b.0 == now.0 && (b.2 != now.2 || (further && b.1 == now.1 && b.3 != now.3))
        });
        if changed && let Some(line) = line {
            say(line, tx);
        }
        let Some(v) = &self.view.search else { return };
        let Some(said) = v.settled_said() else { return };
        // The Channels tab's toggle changes its count.
        let mine = v.tab == SearchTab::Channels && search_controls::only_mine(v);
        let search = format!("{}\n{}\n{:?}\n{mine}", self.view.team_id, v.query, v.sort);
        let tab = index(v.tab);
        let last = &mut self.search.paging.said[tab];
        if last.as_ref() != Some(&search) {
            *last = Some(search);
            say(said, tx);
        }
    }
}

impl Paging {
    pub(super) fn reset(&mut self) {
        *self = Paging::default();
    }

    /// Another list of channels left out, or "Show" pressed: paging starts again.
    pub(super) fn left_out_taken(&mut self, key: (u64, bool)) {
        if self.left_out != key {
            self.left_out = key;
            self.at_end = false;
            self.asked = Default::default();
        }
    }
}

fn index(tab: SearchTab) -> usize {
    SearchTab::ALL.iter().position(|t| *t == tab).unwrap_or(0)
}

fn name(tab: SearchTab) -> &'static str {
    match tab {
        SearchTab::Messages => "Messages",
        SearchTab::Files => "Files",
        SearchTab::Channels => "Channels",
        SearchTab::People => "People",
    }
}

impl State {
    /// A tab was pressed: core shows it, and loads it the first time.
    fn search_tab(&mut self, tab: SearchTab) {
        let Some(v) = &self.view.search else { return };
        if v.tab == tab {
            return;
        }
        self.search.paging.at_end = false;
        self.command(Command::SearchTab { tab });
    }

    /// Asks for page `page + 1` of the shown tab: the next page, or the retry of a failed one.
    pub(super) fn search_next(&mut self) {
        if let Some(v) = &self.view.search {
            let (query, tab, page) = (v.query.clone(), v.tab, v.current().page + 1);
            self.search.paging.asked[index(tab)] = Some(v.current().answered);
            // A first page is a retry, which must not be remembered.
            self.command(match page {
                1 => Command::SearchTab { tab },
                _ => Command::Search { query, tab, page },
            });
        }
    }

    /// Asks for the next page when core says the shown list wants it.
    pub(super) fn search_page_if_needed(&mut self) {
        let p = &self.search.paging;
        if self
            .view
            .search
            .as_ref()
            .is_some_and(|v| v.wants_more(p.at_end, p.asked[index(v.tab)]))
        {
            self.search_next();
        }
    }
}

/// The results view, in place of the message pane; `None` while no search is open.
pub(super) fn pane(s: &State, t: &Theme) -> Option<El> {
    let v = s.view.search.as_ref()?;
    let close = clickable(
        row()
            .key("search-close")
            .role("button")
            .label("Close search")
            .help("Close search")
            .size(SEARCH_CLOSE, SEARCH_CLOSE)
            .radius(SEARCH_CLOSE_RADIUS)
            .center()
            .child(icon(&icons::CLOSE_20, SEARCH_CLOSE_ICON).color(t.text_secondary)),
        t.hover_pane,
        Some(|s: &mut State| s.close_search()),
    );
    let header = row()
        .key("search-header")
        .w_full()
        .h(VIEW_HEADER_H)
        .center_y()
        .px(CHANNEL_TITLE_INSET)
        .gap(SEARCH_HEADER_GAP)
        .children(super::list_over::button(s, t))
        .child(
            text(v.title())
                .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
                .color(t.text_strong)
                .truncate()
                .shrink(),
        )
        .child(spacer())
        .child(close);
    let (id, content) = body(s, v, t);
    // Another tab shows at once; a tab going from loading to its rows fades through.
    let slot = fade_through(id, content)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .frame_motion(Motion::size(Motion::MEDIUM));
    let tab_content = instant(
        format!("search-tab-content-{}", name(v.tab)),
        col().w_full().h_full().child(slot),
    )
    .w_full()
    .grow(1.0)
    .min_h(0.0);
    Some(
        col()
            .key("search-pane")
            .w_full()
            .h_full()
            .fill(t.pane_bg)
            .child(header)
            .child(tab_bar(v, t))
            .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
            .children(search_controls::row_of(v, t))
            .child(search_left_out::line(v, t))
            .child(tab_content)
            .child(super::toast::slot(s, t, None)),
    )
}

fn tab_bar(v: &SearchView, t: &Theme) -> El {
    let mut bar = row()
        .key("search-tabs")
        .role("tablist")
        .w_full()
        .h(SEARCH_TABS_H)
        .px(SEARCH_TABS_PAD_X)
        .gap(SEARCH_TABS_GAP);
    for tab in SearchTab::ALL {
        let on = tab == v.tab;
        let ink = if on { t.text_strong } else { t.text_secondary };
        let mut label = row()
            .gap(SEARCH_TAB_GAP)
            .center_y()
            .px(SEARCH_TAB_PAD)
            .grow(1.0)
            .child(
                text(name(tab))
                    .font(TextStyle::new(
                        SEARCH_TAB_FONT,
                        if on { 700.0 } else { 600.0 },
                    ))
                    .color(ink),
            );
        if let Some(count) = v.state(tab).total_label() {
            label = label.child(
                text(count)
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_tertiary),
            );
        }
        bar = bar.child(tabs::tab(
            format!("search-tab-{}", name(tab)),
            v.state(tab).a11y_label(name(tab)),
            on,
            SEARCH_TABS_H,
            label.a11y_hidden(),
            move |s: &mut State| s.search_tab(tab),
            t,
        ));
    }
    bar
}

/// The shown tab's content and its id: another id fades through. The list's id names the
/// workspace, the query, the order and the channel filter, so a change of one mounts a fresh
/// list: at the top, its end report new.
fn body(s: &State, v: &SearchView, t: &Theme) -> (String, El) {
    let st = v.current();
    // Every filter and word cleared: nothing was asked.
    if v.query.is_empty() {
        return (
            "blank".into(),
            empty::message("search-blank", v.tab.blank_text(), t),
        );
    }
    let loaded = match v.tab {
        SearchTab::Messages => !v.tabs.messages.rows.is_empty(),
        SearchTab::Files => !v.tabs.files.rows.is_empty(),
        SearchTab::Channels => !v.tabs.channels.rows.is_empty(),
        SearchTab::People => !v.tabs.people.rows.is_empty(),
    };
    if !loaded {
        // The line above says why; only the next page is left to ask for.
        if v.all_hidden() && st.status == SearchStatus::Done {
            let more = (v.offers_load_more()).then(|| search_left_out::load_more(t));
            return (
                "left-out".into(),
                empty::block("search-empty").children(more),
            );
        }
        return match &st.status {
            SearchStatus::Idle | SearchStatus::Loading => (
                "loading".into(),
                messages::placeholders(t).pt(SEARCH_LOADING_PAD_TOP),
            ),
            // Only part of the channel list is known: an empty answer proves nothing.
            SearchStatus::Done if st.partial => (
                "partial".into(),
                empty::message("search-partial", PARTIAL_NOTE, t),
            ),
            SearchStatus::Done if v.filtered() => (
                "empty-filtered".into(),
                empty::block("search-empty")
                    .gap(SEARCH_HEADER_GAP)
                    .child(empty::line(
                        v.tab.empty_text(),
                        TextStyle::new(BODY_FONT, 400.0),
                        t.text_tertiary,
                    ))
                    .child(empty::line(
                        "Try removing a filter.",
                        TextStyle::new(BODY_FONT, 400.0),
                        t.text_tertiary,
                    ))
                    .child(search_controls::clear_button("search-empty-clear", t)),
            ),
            SearchStatus::Done => (
                "empty".into(),
                empty::message("search-empty", v.tab.empty_text(), t),
            ),
            SearchStatus::Error(msg) => (
                "error".into(),
                empty::failed(
                    "search-error",
                    "search-retry",
                    msg,
                    true,
                    Some(|s: &mut State| s.search_next()),
                    t,
                ),
            ),
        };
    }
    let id = format!(
        "{RESULTS_KEY}{}-{:?}-{}-{:?}-{}",
        s.view.team_id,
        v.sort,
        search_controls::only_mine(v),
        v.left_out.key(),
        v.query
    );
    let rows = match v.tab {
        SearchTab::Messages => "search-rows".to_string(),
        tab => format!("search-rows-{}", name(tab).to_lowercase()),
    };
    let slot = format!("{}{} {id}", places::SEARCH, name(v.tab));
    let list = match v.tab {
        SearchTab::Messages => message_list(v, t),
        SearchTab::Files => virtual_list(
            v,
            v.tabs.files.rows.len(),
            |v, i| format!("sr-file-{}", v.tabs.files.rows[i].id),
            |s, v, i, t| {
                let vs = s.view_state();
                let f = &v.tabs.files.rows[i];
                let row = file_row_with(vs.downloads.get(&f.id), vs.can_download, f, t);
                search_row(s, f, row, t)
            },
            t,
        ),
        SearchTab::Channels => virtual_list(
            v,
            v.tabs.channels.rows.len(),
            |v, i| format!("sr-channel-{}", v.tabs.channels.rows[i].id),
            |_, v, i, t| channel_row(&v.tabs.channels.rows[i], t),
            t,
        ),
        SearchTab::People => virtual_list(
            v,
            v.tabs.people.rows.len(),
            |v, i| format!("sr-person-{}", v.tabs.people.rows[i].id),
            |s, v, i, t| person_row(s, &v.tabs.people.rows[i], t),
            t,
        ),
    };
    (id, places::keep(list, slot, rows))
}

/// A scrolling list that reports its end, so the next page is asked for when it shows.
fn scroller(key: String) -> El {
    col()
        .w_full()
        .grow(1.0)
        .key(key)
        .scroll(ScrollSpec::default())
        // Reports on a change only; the next page is asked for when the end shows.
        .on_at_bottom_if(|s: &mut State, at| {
            s.search.paging.at_end = at;
            s.search_page_if_needed();
            false
        })
}

/// The rows of Files, Channels or People (all `FILE_ROW_H` high), drawn as they scroll into
/// view, with the footer under the last. `key` and `row` read row `i` of the open search.
fn virtual_list(
    v: &SearchView,
    len: usize,
    key: fn(&SearchView, usize) -> String,
    row: fn(&State, &SearchView, usize, &Theme) -> El,
    t: &Theme,
) -> El {
    let (tab, st, t) = (v.tab, v.current(), *t);
    // As the message list: Rune wants a growth stack under a virtual list.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key(format!("search-rows-{}", name(tab).to_lowercase()))
        .w_full()
        .growth(growth)
        .virtual_rows(
            len,
            FILE_ROW_H,
            move |s: &State, i| match &s.view.search {
                Some(v) => Cow::Owned(key(v, i)),
                None => Cow::Borrowed(""),
            },
            move |s: &State, i| match &s.view.search {
                Some(v) => row(s, v, i, &t),
                None => el(),
            },
        );
    let mut list = scroller(format!("search-list-{}", name(tab).to_lowercase()))
        .pb(LIST_BOTTOM_PAD)
        .child(rows)
        .child(footer(v, &t));
    if st.partial {
        list = list.child(partial_note(&t));
    }
    list
}

fn partial_note(t: &Theme) -> El {
    row()
        .key("search-partial")
        .w_full()
        .px(GUTTER)
        .py(z(10.0))
        .child(
            text(PARTIAL_NOTE)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        )
}

fn message_list(v: &SearchView, t: &Theme) -> El {
    let rows = &v.tabs.messages.rows;
    let t = *t;
    // As the message list: Rune wants a growth stack under a virtual list.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    scroller(LIST_KEY.to_string())
        .child(
            col()
                .key("search-rows")
                .w_full()
                .growth(growth)
                .selection_group(true)
                .virtual_rows(
                    rows.len(),
                    SEARCH_ROW_H,
                    |s: &State, i| match &s.view.search {
                        Some(v) => {
                            let r = &v.tabs.messages.rows[i];
                            Cow::Owned(format!("{}-{}", r.channel_id, r.ts))
                        }
                        None => Cow::Borrowed(""),
                    },
                    move |s: &State, i| match &s.view.search {
                        Some(v) => message_result(s, &v.tabs.messages.rows[i], &t),
                        None => el(),
                    },
                ),
        )
        .child(footer(v, &t))
}

/// Under the last result: loading more, the page that failed with a retry, or "Load more".
fn footer(v: &SearchView, t: &Theme) -> El {
    let line = row().w_full().h(SEARCH_FOOTER_H).center();
    let st = v.current();
    match &st.status {
        SearchStatus::Loading => line.child(
            text(st.loading_more_label())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        ),
        SearchStatus::Error(msg) => {
            let again = |s: &mut State| s.search_next();
            let failed = empty::failed("search-failed", "search-retry", msg, false, Some(again), t);
            line.child(failed.center())
        }
        SearchStatus::Idle | SearchStatus::Done => {
            line.children((v.offers_load_more()).then(|| search_left_out::load_more(t)))
        }
    }
}

/// One message result (keyed `<channel>-<ts>` by its list): where it was said, then who said it
/// and what, hits in bold on the tint. Its name says what it shows, so its plain text is not
/// read again.
pub(super) fn message_result(s: &State, r: &SearchRow, t: &Theme) -> El {
    let spans = r
        .spans
        .iter()
        .map(|sp| (&sp.span, sp.highlights.as_slice()));
    let body = col().children(super::inline::content(s, spans, false, true, false, t));
    let lead = avatar::tile(
        s,
        r.avatar.as_ref(),
        initial(&r.author),
        AVATAR,
        AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let place = row()
        .w_full()
        .gap(SEARCH_PLACE_GAP)
        .center_y()
        .child(fit::name(
            r.channel_label.clone(),
            TextStyle::new(SECONDARY_FONT, 700.0),
            t.text_secondary,
        ))
        .child(super::tooltip::tip(
            text(r.stamp_label.clone())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
            r.full_time.clone(),
            Vec::new(),
        ));
    let who = fit::fit(
        row()
            .w_full()
            .gap(TIMESTAMP_GAP)
            .center_y()
            .child(profile::with_status(
                s,
                fit::name(
                    r.author.clone(),
                    TextStyle::new(BODY_FONT, 900.0).lh(BODY_LINE_H),
                    t.text_strong,
                ),
                r.author_status.as_ref(),
                format!("sr-status-{}-{}", r.channel_id, r.ts),
                t,
            )),
    );
    let spoken = r.spans.iter().map(|sp| &sp.span);
    let links = has_links(spoken);
    let body = if links { body } else { body.a11y_hidden() };
    let (channel, ts, thread_ts) = (r.channel_id.clone(), r.ts.clone(), r.thread_ts.clone());
    let line = col()
        .w_full()
        .px(GUTTER)
        .pt(SEARCH_ROW_PAD_TOP)
        .pb(SEARCH_ROW_PAD_BOTTOM)
        .gap(SEARCH_ROW_GAP)
        .child(place.a11y_hidden())
        .child(
            row()
                .w_full()
                .items_start()
                .gap(AVATAR_GAP)
                .child(lead.a11y_hidden())
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .child(who.a11y_hidden())
                        .child(body),
                ),
        );
    let line = super::views::opening_row(line, links).label(r.a11y_label());
    clickable(
        line,
        t.row_hover,
        Some(move |s: &mut State| {
            s.jump_to_message(channel.clone(), ts.clone(), thread_ts.clone())
        }),
    )
    .w_full()
}

/// A channel result. A press opens it, one you are not in as a preview. Joining is visible to
/// others, so only its Join button does it.
fn channel_row(r: &BrowserRow, t: &Theme) -> El {
    let joined = r.joined;
    let mut line = row()
        .key(format!("sr-channel-{}", r.id))
        .role("button")
        .label(r.a11y_label())
        .w_full()
        .h(FILE_ROW_H)
        .px(GUTTER)
        .gap(z(12.0))
        .center_y()
        .child(channel_info(r, t).a11y_hidden());
    if !joined {
        let id = r.id.clone();
        let join = modal::button(
            &format!("sr-join-{}", r.id),
            "Join",
            Kind::Primary,
            modal::SMALL,
            t,
            move |s: &mut State, _: &mut rune::Tx| {
                s.command(Command::Join {
                    channel: id.clone(),
                })
            },
        );
        line = line.child(join.label(r.action_label("Join")));
    }
    let id = r.id.clone();
    clickable(
        line,
        t.row_hover,
        Some(move |s: &mut State| match joined {
            true => s.open_channel(&id),
            // `open_channel` refuses a channel you are not in.
            false => s.command(Command::OpenLinked {
                channel: id.clone(),
                ts: None,
                thread_ts: None,
            }),
        }),
    )
    .press_on_return()
    .w_full()
}

/// A person result: picture, name and title. A click opens the profile beside the row.
fn person_row(s: &State, p: &PersonRow, t: &Theme) -> El {
    let lines = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(z(2.0))
        .child(profile::with_status(
            s,
            fit::name(
                p.name.clone(),
                TextStyle::new(BODY_FONT, 700.0),
                t.text_strong,
            ),
            p.status.as_ref(),
            format!("sr-person-status-{}", p.id),
            t,
        ))
        .children((!p.title.is_empty()).then(|| {
            fit::name(
                p.title.clone(),
                TextStyle::new(SECONDARY_FONT, 400.0),
                t.text_tertiary,
            )
        }));
    let key = format!("sr-person-{}", p.id);
    let (id, anchor) = (p.id.clone(), key.clone());
    clickable(
        profile::track(
            row()
                .key(key.clone())
                .role("button")
                .label(p.name.clone())
                .w_full()
                .h(FILE_ROW_H)
                .px(GUTTER)
                .gap(z(12.0))
                .center_y()
                .child(
                    avatar::tile(
                        s,
                        p.avatar.as_ref(),
                        initial(&p.name),
                        FILE_TILE,
                        FILE_TILE_RADIUS,
                        BODY_FONT,
                        (t.badge_text, t.badge_bg),
                    )
                    // Its initial is no part of the name.
                    .a11y_hidden(),
                )
                .child(lines),
            s,
            &key,
        ),
        t.row_hover,
        Some(move |s: &mut State| s.open_profile(&id, anchor.clone())),
    )
    .w_full()
}
