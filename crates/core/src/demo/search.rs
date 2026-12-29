//! Demo search: messages and files answered from the demo's own store with the local matcher.

use crate::demo::slack::files as demo_files;
use crate::demo::{Data, Profile};
use crate::model::Users;
use crate::search::{Filter, LocalMsg, SearchQuery, Term, matches_local, parse};
use crate::search_state::SEARCH_PAGE;
use crate::view::ts_num;
use chrono_tz::Tz;
use slack_api::{FilePage, SearchMatch, SearchPage, SearchSort};
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, Store};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The ts of the top-level message `back` messages from the newest of `channel` (1 is the
/// newest).
pub(crate) fn nth_back(data: &Data, channel: &str, back: usize) -> Option<String> {
    let mut top: Vec<&MessageRecord> = data
        .messages
        .iter()
        .filter(|m| m.channel == channel && m.thread_ts.as_ref().is_none_or(|t| *t == m.ts))
        .collect();
    top.sort_by_key(|m| ts_num(&m.ts));
    let m = top.len().checked_sub(back).map(|i| top[i])?;
    Some(m.ts.clone())
}

/// Pinned messages as (conversation, ts), from [`Profile::pins`].
pub(crate) fn pinned(data: &Data) -> HashSet<(String, String)> {
    data.profile
        .pins
        .iter()
        .filter_map(|&(channel, back)| Some((channel.to_string(), nth_back(data, channel, back)?)))
        .collect()
}

/// What demo search scans: every message of the demo store with its conversation, and the
/// demo users. Built once, then again only after the demo store changed.
pub(crate) struct Index {
    /// Each conversation with its messages, thread replies included.
    pub(crate) convs: Vec<(ConversationRecord, Vec<MessageRecord>)>,
    users: Users,
    /// The people of each thread, by conversation and thread ts, and of each direct message
    /// (empty ts): their ids and names.
    with: HashMap<(String, String), Vec<String>>,
    /// Deleted files, also those no message carries.
    pub(crate) gone: HashSet<String>,
}

impl Index {
    pub fn build(store: &Store, p: &Profile) -> slack_store::Result<Index> {
        let ids: Vec<String> = p.users.iter().map(|u| u.0.to_string()).collect();
        let mut users = Users::default();
        for u in store.users(&ids)? {
            users.insert(u.id.clone(), u);
        }
        let mut convs = Vec::new();
        for c in store.conversations()? {
            let top = store.latest_messages(&c.id, usize::MAX)?;
            let mut seen: HashSet<String> = top.iter().map(|m| m.ts.clone()).collect();
            let mut all = top.clone();
            for m in top.iter().filter(|m| m.reply_count > 0) {
                for r in store.thread_messages(&c.id, &m.ts)? {
                    if seen.insert(r.ts.clone()) {
                        all.push(r);
                    }
                }
            }
            convs.push((c, all));
        }
        let mut people: HashMap<(String, String), BTreeSet<&str>> = HashMap::new();
        for (c, all) in &convs {
            let dm = c
                .dm_peer
                .as_deref()
                .filter(|_| c.kind == ConversationKind::Im);
            if let Some(peer) = dm {
                let both = [peer, p.self_id()];
                people
                    .entry((c.id.clone(), String::new()))
                    .or_default()
                    .extend(both);
            }
            for m in all {
                let (Some(thread), Some(user)) = (&m.thread_ts, &m.user) else {
                    continue;
                };
                let set = people.entry((c.id.clone(), thread.clone())).or_default();
                set.insert(user);
                set.extend(dm.into_iter().flat_map(|peer| [peer, p.self_id()]));
            }
        }
        let with = people
            .into_iter()
            .map(|(key, ids)| {
                let names = ids.iter().filter_map(|id| users.get(id));
                let all = ids.iter().copied().chain(names.map(|u| u.name.as_str()));
                (key, all.map(String::from).collect())
            })
            .collect();
        Ok(Index {
            convs,
            users,
            with,
            gone: HashSet::new(),
        })
    }
}

/// What demo search knows of messages besides their record, as (conversation, ts).
#[derive(Default)]
pub(crate) struct Marks {
    pub(crate) pins: HashSet<(String, String)>,
    pub(crate) saved: HashSet<(String, String)>,
}

/// Page `page` of every message in `index` matching `api_query` in order `sort` (relevance is
/// the number of highlighted hits, then newest), matched terms between Slack's highlight
/// markers. Days are read in `tz`.
pub(crate) fn search(
    index: &Index,
    marks: &Marks,
    api_query: &str,
    page: u32,
    tz: Tz,
    sort: SearchSort,
) -> SearchPage {
    let mut found = matching(index, marks, api_query, tz);
    match sort {
        SearchSort::Newest => {}
        SearchSort::Oldest => found.reverse(),
        // Stable: equal hits stay newest first.
        SearchSort::Relevant => {
            found.sort_by_key(|m| std::cmp::Reverse(m.text.matches('\u{E000}').count()))
        }
    }
    let total = found.len() as u32;
    let pages = total.div_ceil(SEARCH_PAGE);
    let from = (page.max(1) - 1) as usize * SEARCH_PAGE as usize;
    let matches = found
        .into_iter()
        .skip(from)
        .take(SEARCH_PAGE as usize)
        .collect();
    SearchPage {
        total,
        page,
        pages,
        matches,
    }
}

/// Page `page` of the files in `index` whose name matches the words of `query`, and whose
/// message its modifiers, oldest first for [`SearchSort::Oldest`], else newest first. Days are
/// read in `tz`.
pub(crate) fn files(
    index: &Index,
    marks: &Marks,
    query: &str,
    page: u32,
    tz: Tz,
    sort: SearchSort,
) -> FilePage {
    let q = by_id(parse(query), &index.users);
    let posted = demo_files::posted(index);
    let mut entries = demo_files::entries(&posted);
    let mut found: Vec<_> = posted
        .iter()
        .filter(|p| {
            let name = p.file.name.as_deref().unwrap_or("");
            let msg = LocalMsg {
                has_file: true,
                ..local(index, marks, p.conv, p.message, name)
            };
            matches_local(&q, &msg, tz)
        })
        .collect();
    found.sort_by_key(|p| std::cmp::Reverse(ts_num(&p.message.ts)));
    let mut seen = HashSet::new();
    found.retain(|p| seen.insert(&p.file.id));
    if sort == SearchSort::Oldest {
        found.reverse();
    }
    let size = SEARCH_PAGE as usize;
    let from = (page.max(1) - 1) as usize * size;
    FilePage {
        total: Some(found.len() as u32),
        page,
        has_more: found.len() > from + size,
        files: found
            .into_iter()
            .skip(from)
            .take(size)
            .filter_map(|p| entries.remove(&p.file.id))
            .collect(),
    }
}

/// `m` of `c` as the matcher sees it, with `text` as its words.
fn local<'a>(
    index: &'a Index,
    marks: &Marks,
    c: &'a ConversationRecord,
    m: &'a MessageRecord,
    text: &'a str,
) -> LocalMsg<'a> {
    let author = m.user.as_deref().and_then(|u| index.users.get(u));
    let key = (c.id.clone(), m.ts.clone());
    LocalMsg {
        text,
        channel_name: &c.name,
        dm_partner: c
            .dm_peer
            .as_deref()
            .filter(|_| c.kind == ConversationKind::Im),
        author_name: author.map_or("", |u| u.name.as_str()),
        author_id: m.user.as_deref().unwrap_or(""),
        ts: &m.ts,
        in_thread: m.thread_ts.is_some(),
        has_reaction: !m.reactions.is_empty(),
        has_file: !m.files.is_empty(),
        has_link: m.text.contains("<http"),
        pinned: marks.pins.contains(&key),
        saved: marks.saved.contains(&key),
        with: index
            .with
            .get(&(c.id.clone(), m.thread_ts.clone().unwrap_or_default()))
            .or_else(|| index.with.get(&(c.id.clone(), String::new())))
            .map_or(&[], Vec::as_slice),
    }
}

/// Every match of `api_query`, newest first.
fn matching(index: &Index, marks: &Marks, api_query: &str, tz: Tz) -> Vec<SearchMatch> {
    let q = by_id(parse(api_query), &index.users);
    let words: Vec<&str> = q
        .terms
        .iter()
        .filter_map(|t| match t {
            Term::Word {
                text,
                negate: false,
            }
            | Term::Phrase {
                text,
                negate: false,
            } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let mut found: Vec<SearchMatch> = Vec::new();
    for (c, all) in &index.convs {
        let peer = (c.kind == ConversationKind::Im)
            .then(|| c.dm_peer.clone())
            .flatten();
        for m in all {
            let shown = visible_text(&m.text);
            if !matches_local(&q, &local(index, marks, c, m, &shown), tz) {
                continue;
            }
            found.push(SearchMatch {
                files: Vec::new(),
                me: crate::said::is_me(m.subtype.as_deref()),
                ts: m.ts.clone(),
                channel_id: c.id.clone(),
                // Slack names a DM by its person's id.
                channel_name: Some(peer.clone().unwrap_or_else(|| c.name.clone())),
                is_im: c.kind == ConversationKind::Im,
                is_mpim: c.kind == ConversationKind::Mpim,
                user: m.user.clone(),
                username: m.author_name.clone(),
                text: marked(&m.text, &words),
                thread_ts: m.thread_ts.clone().filter(|t| *t != m.ts),
            });
        }
    }
    found.sort_by_key(|m| std::cmp::Reverse(ts_num(&m.ts)));
    found
}

/// `q` with each `from:` and `in:@` person as their id: Slack's `<@U1>` form, or a name a demo
/// user has (handle, display name, real name).
fn by_id(mut q: SearchQuery, users: &Users) -> SearchQuery {
    let id = |name: &str| -> Option<String> {
        if let Some(id) = name.strip_prefix("<@").and_then(|n| n.strip_suffix('>')) {
            return Some(id.to_string());
        }
        users.find_by_name(name)
    };
    for f in &mut q.filters {
        match f {
            Filter::From { name, .. } | Filter::With { name } => {
                if let Some(id) = id(name) {
                    *name = id;
                }
            }
            Filter::In { name, .. } => {
                let person = name
                    .strip_prefix('@')
                    .or(name.starts_with("<@").then_some(&**name));
                if let Some(id) = person.and_then(id) {
                    *name = format!("@{id}");
                }
            }
            _ => {}
        }
    }
    q
}

/// The byte ranges of `text` a reader sees as words: plain text and the label of a link or
/// channel link, not an address or a mention. Slack matches and highlights only these.
fn visible(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find('<').map(|i| at + i) {
        let Some(close) = text[open..].find('>').map(|i| open + i) else {
            break;
        };
        out.push((at, open));
        if let Some(bar) = text[open..close].find('|') {
            out.push((open + bar + 1, close));
        }
        at = close + 1;
    }
    out.push((at, text.len()));
    out
}

/// What demo search matches `text` against: its visible words only.
fn visible_text(text: &str) -> String {
    visible(text)
        .into_iter()
        .map(|(a, b)| &text[a..b])
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` with every occurrence of each of `words` (ASCII case ignored) in its visible words
/// between the markers.
fn marked(text: &str, words: &[&str]) -> String {
    let mut hits: Vec<(usize, usize)> = Vec::new();
    for (a, b) in visible(text) {
        for i in text[a..b].char_indices().map(|(i, _)| a + i) {
            for w in words.iter().filter(|w| !w.is_empty()) {
                if i + w.len() <= b
                    && text
                        .get(i..i + w.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(w))
                {
                    hits.push((i, i + w.len()));
                }
            }
        }
    }
    hits.sort();
    let mut out = String::with_capacity(text.len() + hits.len() * 6);
    let mut at = 0;
    let mut open: Option<(usize, usize)> = None;
    let mut merged = Vec::new();
    for (s, e) in hits {
        match &mut open {
            Some((_, end)) if s <= *end => *end = (*end).max(e),
            _ => {
                merged.extend(open.take());
                open = Some((s, e));
            }
        }
    }
    merged.extend(open);
    for (s, e) in merged {
        out.push_str(&text[at..s]);
        out.push('\u{E000}');
        out.push_str(&text[s..e]);
        out.push('\u{E001}');
        at = e;
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
#[path = "search_filter_tests.rs"]
mod filter_tests;

#[cfg(test)]
#[path = "search_sort_tests.rs"]
mod sort_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::{MAIN, build, fill};
    use crate::search::highlight;

    fn demo() -> (Store, Index, HashSet<(String, String)>) {
        let data = build();
        let store = Store::open_in_memory().unwrap();
        fill(&store, &data).unwrap();
        let index = Index::build(&store, &MAIN).unwrap();
        (store, index, pinned(&data))
    }

    /// Every match of `q`, each with its record.
    fn all(
        (store, index, pins): &(Store, Index, HashSet<(String, String)>),
        q: &str,
    ) -> Vec<(SearchMatch, MessageRecord)> {
        matching(index, &marks(pins), q, chrono_tz::UTC)
            .into_iter()
            .map(|m| {
                let rec = store.message(&m.channel_id, &m.ts).unwrap().unwrap();
                (m, rec)
            })
            .collect()
    }

    fn marks(pins: &HashSet<(String, String)>) -> Marks {
        Marks {
            pins: pins.clone(),
            ..Marks::default()
        }
    }

    fn day(ts: &str) -> String {
        let secs = ts_num(ts).0;
        chrono::DateTime::from_timestamp(secs, 0)
            .unwrap()
            .format("%Y-%m-%d")
            .to_string()
    }

    #[test]
    fn demo_search_applies_modifiers() {
        let d = demo();
        let pins = &d.2;

        let r = all(&d, "deploy");
        assert!(!r.is_empty());
        let tss: Vec<_> = r.iter().map(|(m, _)| ts_num(&m.ts)).collect();
        assert!(tss.windows(2).all(|w| w[0] >= w[1]), "newest first");
        for (m, rec) in &r {
            assert!(rec.text.to_lowercase().contains("deploy"));
            let (plain, ranges) = highlight(&m.text);
            assert_eq!(plain, rec.text);
            assert!(
                ranges
                    .iter()
                    .all(|x| plain[x.clone()].eq_ignore_ascii_case("deploy"))
            );
            assert!(!ranges.is_empty());
        }
        let r = all(&d, "deploy -runbook");
        assert!(!r.is_empty());
        assert!(r.iter().all(|(_, rec)| !rec.text.contains("runbook")));

        // `from:` as Slack gets it from the core (an id) and by a demo name.
        for q in [
            "from:<@UDEMO4> ok",
            "from:@maggie ok",
            "from:\"Margaret Hamilton\" ok",
        ] {
            let r = all(&d, q);
            assert!(!r.is_empty(), "{q}");
            assert!(
                r.iter()
                    .all(|(_, rec)| rec.user.as_deref() == Some("UDEMO4")),
                "{q}"
            );
        }
        let r = all(&d, "-from:<@UDEMO4> ok in:#general");
        assert!(!r.is_empty());
        assert!(
            r.iter()
                .all(|(m, rec)| rec.user.as_deref() != Some("UDEMO4")
                    && m.channel_id == "CDEMOGEN"
                    && m.channel_name.as_deref() == Some("general"))
        );

        let r = all(&d, "in:<@UDEMO2>");
        assert!(!r.is_empty());
        assert!(r.iter().all(|(m, _)| m.channel_id == "DDEMO2"
            && m.is_im
            && m.channel_name.as_deref() == Some("UDEMO2")));
        assert_eq!(all(&d, "in:@grace").len(), r.len());

        let r = all(&d, "ok before:2026-12-14");
        assert!(!r.is_empty());
        assert!(r.iter().all(|(m, _)| day(&m.ts).as_str() < "2026-12-14"));
        let r = all(&d, "ok after:2026-12-13");
        assert!(!r.is_empty());
        assert!(r.iter().all(|(m, _)| day(&m.ts).as_str() > "2026-12-13"));

        let r = all(&d, "has:link in:#general");
        assert!(!r.is_empty());
        assert!(r.iter().all(|(_, rec)| rec.text.contains("<http")));
        let r = all(&d, "has:file in:#design");
        assert!(!r.is_empty());
        assert!(r.iter().all(|(_, rec)| !rec.files.is_empty()));
        let r = all(&d, "has:reaction in:#general");
        assert!(!r.is_empty());
        assert!(r.iter().all(|(_, rec)| !rec.reactions.is_empty()));
        let r = all(&d, "has:pin");
        let found: HashSet<_> = r
            .iter()
            .map(|(m, _)| (m.channel_id.clone(), m.ts.clone()))
            .collect();
        assert_eq!(&found, pins);
        assert_eq!(pins.len(), MAIN.pins.len());

        let r = all(&d, "is:thread in:#general");
        assert!(
            r.iter().any(|(m, _)| m.thread_ts.is_some()),
            "replies found"
        );
        assert!(r.iter().all(|(_, rec)| rec.thread_ts.is_some()));
        for (m, rec) in &r {
            let reply = rec.thread_ts.as_deref() != Some(rec.ts.as_str());
            assert_eq!(m.thread_ts.is_some(), reply);
        }
    }

    #[test]
    fn demo_search_applies_with_and_saved() {
        let d = demo();
        // Grace, in her DM and in the threads she wrote in.
        let r = all(&d, "with:<@UDEMO2>");
        assert!(r.iter().any(|(m, _)| m.is_im), "her DM");
        assert!(r.iter().any(|(_, rec)| rec.thread_ts.is_some()), "a thread");
        assert!(r.iter().all(|(m, rec)| m.is_im || rec.thread_ts.is_some()));
        assert_eq!(all(&d, "with:@grace").len(), r.len());

        let (m, rec) = &all(&d, "deploy")[0];
        let marks = Marks {
            saved: [(m.channel_id.clone(), rec.ts.clone())].into(),
            ..Marks::default()
        };
        let found = matching(&d.1, &marks, "is:saved", chrono_tz::UTC);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].ts, rec.ts);
    }

    #[test]
    fn pages_hold_twenty_and_count_all() {
        let (_, index, pins) = demo();
        let p1 = search(
            &index,
            &marks(&pins),
            "in:#general",
            1,
            chrono_tz::UTC,
            SearchSort::Relevant,
        );
        assert_eq!(p1.matches.len(), 20);
        assert!(p1.total > 260, "replies count too: {}", p1.total);
        assert_eq!(p1.pages, p1.total.div_ceil(20));
        let p2 = search(
            &index,
            &marks(&pins),
            "in:#general",
            2,
            chrono_tz::UTC,
            SearchSort::Relevant,
        );
        assert!(ts_num(&p1.matches[19].ts) > ts_num(&p2.matches[0].ts));
    }

    #[test]
    fn only_visible_words_match_and_highlight() {
        let raw = "see <https://x.io/deploy|the notes> and <https://x.io/deploy> <@U1>";
        assert_eq!(marked(raw, &["deploy"]), raw, "an address is not a word");
        assert!(!visible_text(raw).contains("deploy"));
        assert_eq!(
            marked("<https://x.io|deploy notes> deploy", &["deploy"]),
            "<https://x.io|\u{E000}deploy\u{E001} notes> \u{E000}deploy\u{E001}"
        );
        let d = demo();
        for (m, rec) in all(&d, "deploy") {
            assert!(visible_text(&rec.text).to_lowercase().contains("deploy"));
            assert!(m.text.contains('\u{E000}'));
        }
    }

    #[test]
    fn marked_wraps_each_hit_ignoring_case() {
        assert_eq!(
            marked("Deploy then deploy", &["deploy"]),
            "\u{E000}Deploy\u{E001} then \u{E000}deploy\u{E001}"
        );
        assert_eq!(marked("abc", &["ab", "bc"]), "\u{E000}abc\u{E001}");
        assert_eq!(marked("é x", &["x"]), "é \u{E000}x\u{E001}");
    }
}
