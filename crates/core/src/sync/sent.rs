//! The "Drafts & sent" view: the Sent tab's pages, and its commands.

use super::serve::{Ctx, SyncError, user_message};
use super::views::after;
use crate::drafts_view::DraftsCommand;
use crate::search_state::api_query;
use crate::source::SlackSource;
use crate::view::ts_num;
use crate::views::ViewStatus;
use slack_api::{SearchMatch, SearchPage, SearchSort};
use slack_store::MessageRecord;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// Your messages as the search lists them, and those sent in this run.
#[derive(Default)]
pub(crate) struct Sent {
    /// Of the first page.
    pub state: ViewStatus,
    listed: Vec<SearchMatch>,
    /// Sent in this run: the search may not list them for a while.
    new: Vec<SearchMatch>,
    /// Deleted this run, as (channel, ts): a late search still lists them.
    gone: HashSet<(String, String)>,
    page: u32,
    pages: u32,
    pub loading_more: bool,
    pub more_error: Option<String>,
    /// Numbers first-page loads: an answer to an older one is dropped.
    seq: u64,
    /// Page 1 is on its way: no later page is asked for meanwhile.
    reloading: bool,
    /// Counts the answers taken.
    pub answers: u64,
}

fn same(a: &SearchMatch, b: &SearchMatch) -> bool {
    a.channel_id == b.channel_id && a.ts == b.ts
}

impl Sent {
    /// Starts over at page 1; the old rows stay until it answers.
    fn begin(&mut self) -> u64 {
        self.seq += 1;
        self.loading_more = false;
        self.more_error = None;
        self.reloading = true;
        if self.state != ViewStatus::Ready {
            self.state = ViewStatus::Loading;
        }
        self.seq
    }

    pub fn has_more(&self) -> bool {
        self.page < self.pages
    }

    /// Marks the next page loading: (load, page). `None` while one loads or none is left.
    fn next(&mut self) -> Option<(u64, u32)> {
        let busy = self.reloading || self.loading_more;
        if self.state != ViewStatus::Ready || busy || !self.has_more() {
            return None;
        }
        self.loading_more = true;
        self.more_error = None;
        Some((self.seq, self.page + 1))
    }

    /// Takes the answer for `page` of load `seq`; whether it was still wanted.
    fn answer(&mut self, seq: u64, page: u32, r: Result<SearchPage, String>) -> bool {
        if seq != self.seq {
            return false;
        }
        self.loading_more = false;
        self.reloading = false;
        self.answers += 1;
        match r {
            Ok(found) => {
                if page == 1 {
                    self.listed.clear();
                }
                for m in found.matches {
                    if !self.listed.iter().any(|l| same(l, &m)) {
                        self.listed.push(m);
                    }
                }
                self.page = page;
                self.pages = found.pages;
                self.state = ViewStatus::Ready;
            }
            Err(why) if page == 1 => self.state = ViewStatus::Error(why),
            Err(why) => self.more_error = Some(why),
        }
        true
    }

    /// The rows, newest first. A new one older than every listed row waits for its page.
    pub fn matches(&self) -> Vec<&SearchMatch> {
        let oldest = self.listed.iter().map(|m| ts_num(&m.ts)).min();
        let oldest = oldest.filter(|_| self.has_more());
        let new = self.new.iter().filter(|n| {
            oldest.is_none_or(|o| ts_num(&n.ts) > o) && !self.listed.iter().any(|l| same(l, n))
        });
        let mut all: Vec<&SearchMatch> = new.chain(&self.listed).collect();
        all.retain(|m| !self.gone.contains(&(m.channel_id.clone(), m.ts.clone())));
        all.sort_by_key(|m| std::cmp::Reverse(ts_num(&m.ts)));
        all
    }

    /// Your message `rec` was posted, here or elsewhere. Notes such as a join are not sent.
    pub fn posted(&mut self, rec: &MessageRecord) {
        let sent = matches!(
            rec.subtype.as_deref(),
            None | Some("thread_broadcast" | "file_share" | "me_message")
        );
        let known = |m: &SearchMatch| m.channel_id == rec.channel && m.ts == rec.ts;
        if !sent || self.new.iter().any(known) {
            return;
        }
        self.new.push(SearchMatch {
            files: (rec.files.iter())
                .filter_map(|f| f.name.clone().or_else(|| f.title.clone()))
                .collect(),
            me: crate::said::is_me(rec.subtype.as_deref()),
            ts: rec.ts.clone(),
            channel_id: rec.channel.clone(),
            channel_name: None,
            is_im: false,
            is_mpim: false,
            user: rec.user.clone(),
            username: None,
            text: rec.text.clone(),
            thread_ts: rec.thread_ts.clone(),
        });
    }

    /// A message's text changed: its row follows. Whether it was one.
    pub fn changed(&mut self, channel: &str, ts: &str, text: &str) -> bool {
        let rows = self.listed.iter_mut().chain(&mut self.new);
        let mut here = false;
        for m in rows.filter(|m| m.channel_id == channel && m.ts == ts) {
            m.text = text.into();
            here = true;
        }
        here
    }

    /// A message was deleted: it leaves. Whether it was a row here.
    pub fn deleted(&mut self, channel: &str, ts: &str) -> bool {
        let is = |m: &&SearchMatch| m.channel_id == channel && m.ts == ts;
        let here = self.listed.iter().chain(&self.new).any(|m| is(&m));
        self.gone.insert((channel.into(), ts.into()));
        here
    }
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: DraftsCommand) {
    match cmd {
        DraftsCommand::Recordings(list) => {
            if ctx.model.lock().unwrap().set_recordings(list) {
                ctx.publish();
            }
        }
        DraftsCommand::Saved(cmd) => crate::saved_drafts::handle(ctx, cmd),
        DraftsCommand::LoadMoreSent => {
            if ctx.model.lock().unwrap().views.sent.more_error.is_none() {
                load_more(ctx);
            }
        }
        DraftsCommand::RetrySent => {
            let (first, later) = {
                let m = ctx.model.lock().unwrap();
                let sent = &m.views.sent;
                let failed = matches!(sent.state, ViewStatus::Error(_));
                (failed, sent.more_error.is_some())
            };
            if first {
                start(ctx);
                ctx.publish();
            } else if later {
                load_more(ctx);
            }
        }
    }
}

/// The Sent tab opened: page 1 again.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let seq = m.views.sent.begin();
        m.views.touch();
        seq
    };
    tokio::spawn(load(ctx.clone(), seq, 1));
}

fn load_more<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let next = {
        let mut m = ctx.model.lock().unwrap();
        let next = m.views.sent.next();
        m.views.touch();
        next
    };
    if let Some((seq, page)) = next {
        ctx.publish();
        tokio::spawn(load(ctx.clone(), seq, page));
    }
}

async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64, page: u32) {
    let query = api_query(&ctx.model.lock().unwrap(), "from:me");
    let r = ctx.source.search_sorted(&query, page, SearchSort::Newest);
    let (r, err) = match r.await {
        Ok(found) => (Ok(found), None),
        Err(e) => {
            let e = SyncError::from(e);
            (Err(user_message(&e)), Some(e))
        }
    };
    {
        let mut m = ctx.model.lock().unwrap();
        if !m.views.sent.answer(seq, page, r) {
            return;
        }
        m.views.touch();
    }
    after(&ctx, err);
}

/// The Drafts tab opened: loads the people its drafts mention, to name them.
pub(super) fn name_mentioned<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ids: BTreeSet<String> = {
        let m = ctx.model.lock().unwrap();
        let mentioned = m.drafts.values();
        let mentioned = mentioned.chain(m.local.iter().map(|l| &l.rec.text));
        let mentioned = mentioned.flat_map(|d| d.split("<@").skip(1));
        mentioned
            .filter_map(|rest| rest.split(['>', '|']).next())
            .map(str::to_string)
            .collect()
    };
    if ids.is_empty() {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = ctx.know_users(ids).await;
        after(&ctx, r.err());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(ts: &str) -> SearchMatch {
        SearchMatch {
            files: Vec::new(),
            ts: ts.into(),
            channel_id: "C1".into(),
            channel_name: None,
            is_im: false,
            is_mpim: false,
            user: Some("U0".into()),
            username: None,
            text: String::new(),
            thread_ts: None,
            me: false,
        }
    }

    #[test]
    fn a_posted_me_message_is_marked() {
        let mut sent = Sent::default();
        sent.posted(&mine("1.0", Some("me_message")));
        assert!(sent.matches()[0].me);
    }

    fn page(ts: &[&str], pages: u32) -> Result<SearchPage, String> {
        Ok(SearchPage {
            total: ts.len() as u32,
            page: 1,
            pages,
            matches: ts.iter().map(|t| found(t)).collect(),
        })
    }

    fn mine(ts: &str, subtype: Option<&str>) -> MessageRecord {
        MessageRecord {
            root: None,
            channel: "C1".into(),
            ts: ts.into(),
            user: Some("U0".into()),
            text: String::new(),
            edited: false,
            reply_count: 0,
            subtype: subtype.map(Into::into),
            author_name: None,
            bot_id: None,
            app_id: None,
            bot: None,
            thread_ts: None,
            latest_reply: None,
            reply_users: Vec::new(),
            reactions: vec![],
            files: vec![],
            files_deleted: false,
            attachments: vec![],
            blocks: vec![],
            pinned_to: vec![],
            rich_text: vec![],
        }
    }

    fn rows(s: &Sent) -> Vec<&str> {
        s.matches().iter().map(|m| m.ts.as_str()).collect()
    }

    #[test]
    fn an_edit_updates_listed_rows() {
        let mut s = Sent::default();
        s.posted(&mine("9.0", None));
        let seq = s.begin();
        s.answer(seq, 1, page(&["5.0"], 1));
        assert!(s.changed("C1", "5.0", "edited"));
        assert!(s.changed("C1", "9.0", "edited too"));
        assert!(!s.changed("C2", "9.0", "elsewhere"));
        let texts: Vec<&str> = s.matches().iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["edited too", "edited"]);
    }

    #[test]
    fn a_reload_waits_for_page_one_and_every_page_counts() {
        let mut s = Sent::default();
        let seq = s.begin();
        s.answer(seq, 1, page(&["5.0"], 3));
        assert_eq!(s.answers, 1);
        let again = s.begin();
        assert_eq!(s.next(), None, "page 1 of the reload comes first");
        s.answer(again, 1, page(&["5.0"], 3));
        // A page of nothing new counts too, so the next can be asked for.
        let (seq, next) = s.next().unwrap();
        s.answer(seq, next, page(&["5.0"], 3));
        assert_eq!((rows(&s), s.answers), (vec!["5.0"], 3));
        assert_eq!(s.next(), Some((seq, 3)));
    }

    #[test]
    fn an_answer_to_an_older_load_is_dropped() {
        let mut s = Sent::default();
        let first = s.begin();
        assert!(s.answer(first, 1, page(&["5.0"], 2)));
        let (old, next) = s.next().unwrap();
        assert_eq!(s.next(), None, "one request at a time");
        let again = s.begin();
        assert!(!s.answer(old, next, page(&["1.0"], 2)));
        assert_eq!(rows(&s), ["5.0"]);
        assert!(s.answer(again, 1, page(&["6.0"], 1)));
        assert_eq!(rows(&s), ["6.0"]);
    }

    #[test]
    fn messages_of_this_run_sit_by_their_time_and_leave_when_deleted() {
        let mut s = Sent::default();
        s.posted(&mine("3.0", None));
        s.posted(&mine("9.0", None));
        s.posted(&mine("9.0", None));
        s.posted(&mine("10.0", Some("channel_join")));
        let seq = s.begin();
        s.answer(seq, 1, page(&["8.0", "5.0"], 2));
        // 3.0 belongs to a later page.
        assert_eq!(rows(&s), ["9.0", "8.0", "5.0"]);
        assert!(s.deleted("C1", "8.0"));
        assert!(!s.deleted("C2", "9.0"));
        assert_eq!(rows(&s), ["9.0", "5.0"]);
        let (seq, next) = s.next().unwrap();
        s.answer(seq, next, page(&["1.0"], 2));
        assert_eq!(rows(&s), ["9.0", "5.0", "3.0", "1.0"]);
    }
}
