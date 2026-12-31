//! What a screen reader says for a row: the sentence is built here, the app only passes it on.

pub(crate) mod message;
pub(crate) mod reply_line;
pub(crate) mod rows;
pub(crate) mod said;

use crate::GifStatus;
use crate::mrkdwn::Span;
use crate::notify_prefs::BellChoice;
use crate::shortcuts::MessageAction;
use crate::view::{ChannelKind, ChannelRow, MessageRow, SendState};
use slack_api::Presence;

/// A message's text is read up to this many characters.
const TEXT_LIMIT: usize = 300;

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A rail tile: "Acme", "Acme, has unread messages", "Acme, 3 mentions, 1 reminder due" (a count
/// wins over the dot), "Acme, signed out".
pub fn rail_tile_label(name: &str, badge: crate::RailBadge, signed_out: bool) -> String {
    let mut s = name.to_owned();
    if signed_out {
        s.push_str(", signed out");
    }
    if badge.mentions > 0 {
        s.push_str(", ");
        s.push_str(&plural(badge.mentions, "mention", "mentions"));
    }
    if badge.reminders > 0 {
        s.push_str(", ");
        s.push_str(&plural(badge.reminders, "reminder due", "reminders due"));
    }
    if badge.count() == 0 && badge.unread {
        s.push_str(", has unread messages");
    }
    s
}

/// The header's button on a conversation's name: what it shows, then what it opens.
/// `private`: it has the lock.
pub fn details_label(title: &str, status: Option<&str>, private: bool) -> String {
    let private = private.then_some("private");
    let parts = [Some(title), private, status, Some("conversation details")];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// A sidebar item above the sections: "Threads, 2 unread" for its badge, "Drafts & sent, 3"
/// for its plain count.
pub fn top_item_label(title: &str, badge: u32, plain: usize) -> String {
    let mut s = rail_item_label(title, badge);
    if plain > 0 {
        s.push_str(&format!(", {plain}"));
    }
    s
}

/// A button that opens a menu of values: the one it shows, then what it sets.
pub fn menu_value_label(value: &str, what: &str) -> String {
    format!("{value}, {what}")
}

/// What one of the schedule's two times sets, of `day` or of every day allowed:
/// "Monday from", "Allow notifications to".
pub fn schedule_time_name(day: Option<&str>, until: bool) -> String {
    let day = day.unwrap_or("Allow notifications");
    format!("{day} {}", if until { "to" } else { "from" })
}

/// The header's bell: "Notifications, Just mentions", with how long a temporary mute lasts.
pub fn bell_label(choice: BellChoice, muted_until: Option<&str>) -> String {
    let mut s = format!("Notifications, {}", choice.label());
    if let Some(until) = muted_until {
        s.push_str(", ");
        s.push_str(until);
    }
    s
}

/// The bell of the conversation details: "All new posts, notifications". What it shows comes
/// first, as a name must start with the visible words.
pub fn bell_name(choice: BellChoice) -> String {
    format!("{}, notifications", choice.label())
}

/// A picture: its alt text, else its file name or title.
pub fn picture_name(alt: Option<&str>, name: Option<&str>) -> String {
    let said = |s: &&str| !s.trim().is_empty();
    let found = alt.filter(said).or_else(|| name.filter(said));
    found.unwrap_or("Image").to_owned()
}

/// A file card that opens its picture: the file name it shows, then what the picture shows.
pub fn card_open_label(name: &str, alt: Option<&str>) -> String {
    let shown = picture_name(None, Some(name));
    match alt.filter(|a| !a.trim().is_empty()) {
        Some(alt) => format!("Open {shown}, {alt}"),
        None => format!("Open {shown}"),
    }
}

/// A rail item with its red count: "Activity", "Activity, 3 unread".
pub fn rail_item_label(label: &str, count: u32) -> String {
    match count {
        0 => label.to_owned(),
        n => format!("{label}, {n} unread"),
    }
}

/// The rail's Later item with its red count: "Later, 2 reminders due".
pub fn later_item_label(label: &str, due: u32) -> String {
    match due {
        0 => label.to_owned(),
        n => format!("{label}, {}", plural(n, "reminder due", "reminders due")),
    }
}

/// The rail's More item: its red count holds what the hidden tabs count, `due` of it reminders:
/// "More, 1 unread, 2 reminders due".
pub fn more_item_label(count: u32, due: u32) -> String {
    let s = rail_item_label("More", count.saturating_sub(due));
    later_item_label(&s, due)
}

/// Your avatar on the rail: your name, presence and paused notifications.
pub fn rail_self_label(name: &str, presence: Option<Presence>, paused: bool) -> String {
    let mut s = name.to_owned();
    match presence {
        Some(Presence::Active) => s.push_str(", active"),
        Some(Presence::Away) => s.push_str(", away"),
        None => {}
    }
    if paused {
        s.push_str(", notifications paused");
    }
    s
}

impl ChannelRow {
    /// "Ana, active, In a meeting, unread, 2 mentions, muted, draft": the name, then private
    /// (channels), presence (direct messages), status, unread, mentions, muted and draft when
    /// they apply. Built
    /// once into `a11y_label` when the sidebar rows are filled.
    pub fn read_label(&self) -> String {
        let mut s = self.name.clone();
        if self.kind == ChannelKind::PrivateChannel {
            s.push_str(", private");
        }
        if self.kind == ChannelKind::Im {
            match self.presence {
                Some(Presence::Active) => s.push_str(", active"),
                Some(Presence::Away) => s.push_str(", away"),
                None => {}
            }
        }
        if let Some(c) = &self.status {
            s.push_str(", ");
            s.push_str(&c.label);
        }
        if self.unread {
            s.push_str(", unread");
        }
        if self.mentions > 0 {
            s.push_str(", ");
            s.push_str(&plural(self.mentions, "mention", "mentions"));
        }
        if self.muted {
            s.push_str(", muted");
        }
        if self.has_draft {
            s.push_str(", draft");
        }
        s
    }
}

/// What a send that failed is announced as.
pub const SEND_FAILED: &str = "Message not sent";

/// An upload tile: "plan.pdf, uploading, 40%", "plan.pdf, sending", "plan.pdf, uploaded",
/// "plan.pdf, upload failed", "photo.png, has a description, uploaded". `progress` is 0 to 1 while bytes are still to go.
pub fn upload_label(
    name: &str,
    progress: Option<f32>,
    failed: bool,
    completing: bool,
    sending: bool,
    described: bool,
) -> String {
    let state = match progress {
        _ if failed => "upload failed".to_owned(),
        // Rounded down and held under 100: it is not done yet.
        Some(p) => format!("uploading, {}%", (p.clamp(0.0, 0.99) * 100.0) as u32),
        None if completing || sending => "sending".to_owned(),
        None => "uploaded".to_owned(),
    };
    let described = if described { ", has a description" } else { "" };
    format!("{name}{described}, {state}")
}

/// The name of an upload's progress bar; its number is the progress.
pub fn upload_bar_label(name: &str) -> String {
    format!("Upload of {name}")
}

/// What a row that is not a button says a press does.
pub const OPENS_CONVERSATION: &str = "Opens the conversation";

/// The description of a code box, where Tab types: how to leave it.
pub const TAB_IS_TEXT: &str = "Tab inserts a tab. Shift and Tab leaves the field.";

/// The name of a message list: the channel's, or a thread's.
pub fn feed_label(conversation: &str, thread: bool) -> String {
    let what = if thread { "Thread" } else { "Messages" };
    format!("{what} in {conversation}")
}

/// What the line over a reply also sent to the channel says of its thread's parent. A final
/// full stop goes: what follows brings its own.
fn replied_to(parent: Option<&str>) -> String {
    match parent {
        Some(parent) => format!("replied to a thread: {}", parent.trim_end_matches('.')),
        None => "replied to a thread".into(),
    }
}

/// The name of that line, which opens the thread.
pub fn thread_line_label(parent: Option<&str>) -> String {
    let said = replied_to(parent);
    format!("R{}. Open thread", &said[1..])
}

impl MessageRow {
    /// [`MessageRow::a11y_label`] in the channel, where a reply also sent there says so first:
    /// "Ana, 10:42, replied to a thread: the parent, the reply".
    pub fn channel_a11y_label(&self, today: chrono::NaiveDate) -> String {
        let label = self.a11y_label(today);
        if !self.broadcast {
            return label;
        }
        let at = format!("{}, {}", self.author, self.header_time()).len();
        let said = replied_to(self.root_preview.as_deref());
        format!("{}, {said}{}", &label[..at], &label[at..])
    }

    /// "Ana, 10:42, Shipping today. plan.pdf. edited. pinned. saved for later. reactions:
    /// tada 2. 3 replies". A send says "sending" or "not sent" first of the states. Built when
    /// the row is drawn. `today` words the thread's last reply.
    pub fn a11y_label(&self, today: chrono::NaiveDate) -> String {
        let time = self.header_time();
        if let Some(run) = &self.run {
            return format!("{}, {time}", run.names);
        }
        let (text, cut) = read_text(&self.spans);
        // A `/me` message is one sentence, "10:42, Ana waves".
        let me = self.me && !text.is_empty();
        // What stands after a text and is not read with it.
        let holds = (!text.is_empty())
            .then(|| message::after_text(self))
            .flatten();
        // Blocks, a table or attachments stand where no text does.
        let (text, cut) = match text.is_empty() {
            true => message::read_body(self),
            false => (text, cut),
        };
        let mut s = match me {
            true => time.to_string(),
            false => format!("{}, {time}", self.author),
        };
        if !text.is_empty() {
            s.push_str(", ");
            if me {
                s.push_str(&self.author);
                s.push(' ');
            }
            s.push_str(if cut {
                text.trim_end()
            } else {
                text.trim_end_matches('.')
            });
        }
        if cut {
            s.push_str("… message continues");
        }
        if let Some(holds) = holds {
            s.push_str(if s.ends_with(':') { " " } else { ". " });
            s.push_str(holds);
        }
        let mut part = |p: &str| {
            s.push_str(". ");
            s.push_str(p);
        };
        if !self.files.is_empty() {
            let names: Vec<&str> = self.files.iter().map(|f| f.name.as_str()).collect();
            part(&names.join(", "));
        }
        for note in &self.notes {
            part(note.trim_end_matches('.'));
        }
        match self.send_state {
            SendState::Pending => part("sending"),
            SendState::Failed => part("not sent"),
            SendState::Sent => {}
        }
        if self.edited {
            part("edited");
        }
        if self.pinned_by.is_some() {
            part("pinned");
        }
        if self.saved {
            part("saved for later");
        }
        if !self.reactions.is_empty() {
            let each: Vec<String> = self
                .reactions
                .iter()
                .map(|r| format!("{} {}", spoken_emoji(&r.emoji.name), r.count))
                .collect();
            part(&format!("reactions: {}", each.join(", ")));
        }
        if self.reply_count > 0 {
            part(&self.replies_sentence(today));
        }
        s
    }
}

/// The spans as plain text, whitespace collapsed, cut at [`TEXT_LIMIT`] with a "…".
pub fn spans_text(spans: &[Span]) -> String {
    let (text, cut) = read_text(spans);
    if cut { text + "…" } else { text }
}

/// [`spans_text`] without its "…", and whether there was more.
fn read_text<'a>(spans: impl IntoIterator<Item = &'a Span>) -> (String, bool) {
    let mut read = Reading::default();
    read.spans(spans);
    (read.text, read.cut)
}

/// Text taken in piece by piece, whitespace collapsed, up to [`TEXT_LIMIT`]: what lies beyond
/// is not copied.
#[derive(Default)]
struct Reading {
    text: String,
    len: usize,
    space: bool,
    cut: bool,
}

impl Reading {
    /// Adds what `spans` say; false once the limit is reached.
    fn spans<'a>(&mut self, spans: impl IntoIterator<Item = &'a Span>) -> bool {
        for span in spans {
            let (mark, text) = match span {
                Span::QuoteStart => (" quote: ", ""),
                Span::QuoteEnd => (" ", ""),
                Span::Text { text, .. } | Span::CodeBlock(text) | Span::Link { text, .. } => {
                    ("", text.as_str())
                }
                Span::UserMention { name, .. }
                | Span::Broadcast { name, .. }
                | Span::GroupMention { name, .. } => ("@", name.as_str()),
                Span::ChannelMention { name, .. } => ("#", name.as_str()),
                Span::Emoji(e) => match &e.unicode {
                    Some(u) => ("", u.as_str()),
                    None => {
                        if !(self.push(":") && self.push(&e.name) && self.push(":")) {
                            return false;
                        }
                        continue;
                    }
                },
            };
            if !(self.push(mark) && self.push(text)) {
                return false;
            }
        }
        true
    }

    /// Adds `piece`; false once the limit is reached.
    fn push(&mut self, piece: &str) -> bool {
        for c in piece.chars() {
            if c.is_whitespace() {
                self.space = self.len > 0;
                continue;
            }
            let add = 1 + usize::from(self.space);
            if self.len + add > TEXT_LIMIT {
                self.cut = true;
                // The start of a drawn character that does not fit goes with its rest.
                if !self.space {
                    let len = self.text.len();
                    self.text.push(c);
                    self.text.truncate(crate::cut::whole(&self.text, len));
                }
                return false;
            }
            if self.space {
                self.text.push(' ');
                self.space = false;
            }
            self.text.push(c);
            self.len += add;
        }
        true
    }
}

/// What the rows of a list under a field are: completions, or hits and people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListNoun {
    Suggestions,
    Results,
}

/// "5 suggestions", "1 result", "No matches".
fn count_sentence(n: usize, noun: ListNoun) -> String {
    let (one, many) = match noun {
        ListNoun::Suggestions => ("suggestion", "suggestions"),
        ListNoun::Results => ("result", "results"),
    };
    match n {
        0 => "No matches".into(),
        _ => plural(n as u32, one, many),
    }
}

/// What the GIF grid says once it has its answer: "24 results", or why there is no grid;
/// nothing while loading.
pub fn gif_count_label(status: GifStatus, tiles: usize) -> Option<String> {
    match status {
        GifStatus::Loading => None,
        GifStatus::Failed => Some("Couldn't load GIFs.".into()),
        GifStatus::Ready if tiles == 0 => Some("No GIFs to show".into()),
        GifStatus::Ready => Some(count_sentence(tiles, ListNoun::Results)),
    }
}

/// What a list under a field last said, so each settled count is said once.
#[derive(Debug, Clone, Default)]
pub struct ListCount {
    said: Option<usize>,
}

impl ListCount {
    /// What to say for the list now, if anything. `rows`: how many it has, `None` while there is
    /// no list (the next one is said again). `pending`: a search is out, so the rows may be an
    /// older query's and nothing is said. An empty list is only said when it had rows.
    pub fn say(&mut self, rows: Option<usize>, pending: bool, noun: ListNoun) -> Option<String> {
        let Some(n) = rows else {
            self.said = None;
            return None;
        };
        if pending || (n == 0 && self.said.is_none()) {
            return None;
        }
        (self.said.replace(n) != Some(n)).then(|| count_sentence(n, noun))
    }
}

/// An option of a list under a field: its name, its second line, and whether it is picked
/// already. Said in the name: on an option "selected" means the row Enter takes.
pub fn option_label(name: &str, detail: &str, chosen: bool) -> String {
    let chosen = if chosen { "chosen" } else { "" };
    option_label_of(&[name, detail, chosen])
}

/// A person in a row: both names, and that they are in the channel already.
pub fn person_label(name: &str, second: &str, status: &str, member: bool) -> String {
    let member = if member {
        "Already in this channel"
    } else {
        ""
    };
    option_label_of(&[name, second, status, member])
}

/// The parts there are, in one name.
fn option_label_of(parts: &[&str]) -> String {
    let parts: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    parts.join(", ")
}

/// An emoji's name as a screen reader says it: ":sweat_smile:" is "sweat smile".
pub fn spoken_emoji(name: &str) -> String {
    name.trim_matches(':').replace('_', " ")
}

/// The named actions of a sent message row, under the names the menus use: what the message
/// keys do, and only those that apply. `live`: its conversation takes changes; `pin`: the menu's
/// name for pinning or unpinning it.
pub fn row_actions<'a>(
    m: &MessageRow,
    in_thread: bool,
    live: bool,
    pin: &'a str,
    download_all: bool,
) -> Vec<(MessageAction, &'a str)> {
    use MessageAction as A;
    let save = if m.saved {
        "Remove from Later"
    } else {
        "Save for later"
    };
    let own = m.is_own && live;
    [
        (!in_thread, A::OpenThread, "Reply in thread"),
        (live, A::React, "Add reaction"),
        (true, A::Forward, "Forward message"),
        (true, A::Save, save),
        (true, A::Remind, "Remind me about this"),
        (live, A::Pin, pin),
        (download_all, A::DownloadAll, "Download all"),
        (!in_thread, A::MarkUnread, "Mark unread"),
        (own && m.edit_doc.is_some(), A::Edit, "Edit message"),
        (own, A::Delete, "Delete message"),
    ]
    .into_iter()
    .filter_map(|(applies, action, label)| applies.then_some((action, label)))
    .collect()
}

/// Said when a button moved an item of a list: where it is now. `at` counts from 0.
pub fn place_said(name: &str, at: usize, of: usize) -> String {
    format!("{name}, {} of {of}", at + 1)
}

/// Said when a button changed the zoom.
pub fn zoom_said(percent: u16) -> String {
    format!("Zoom {percent}%")
}

/// Said when a page turned, from "2 of 14".
pub fn page_said(label: &str) -> String {
    format!("Page {label}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gif_grid_and_the_bell_say_what_they_show() {
        use crate::GifStatus::{Failed, Loading, Ready};
        let said = |status, n| gif_count_label(status, n);
        assert_eq!(said(Loading, 0), None);
        assert_eq!(said(Ready, 0).as_deref(), Some("No GIFs to show"));
        assert_eq!(said(Ready, 24).as_deref(), Some("24 results"));
        assert_eq!(said(Failed, 0).as_deref(), Some("Couldn't load GIFs."));
        let bell = bell_name(BellChoice::AllNewPosts);
        assert_eq!(bell, "All new posts, notifications");
    }

    #[test]
    fn the_thread_line_ends_its_parent_with_one_stop() {
        assert_eq!(
            thread_line_label(Some("Ship it.")),
            "Replied to a thread: Ship it. Open thread"
        );
        assert_eq!(thread_line_label(None), "Replied to a thread. Open thread");
    }

    #[test]
    fn a_groups_mark_as_read_names_it() {
        let group = crate::UnreadGroup {
            channel: "C1".into(),
            title: "#dev".into(),
            kind: crate::ChannelKind::Channel,
            avatar: None,
            mentions: 0,
            state: crate::ViewStatus::Ready,
            more: false,
            rows: Vec::new(),
        };
        assert_eq!(group.mark_read_label(), "Mark as read, #dev");
    }

    #[test]
    fn an_upload_says_its_state() {
        let said = |progress, failed, completing, sending| {
            upload_label("plan.pdf", progress, failed, completing, sending, false)
        };
        assert_eq!(
            said(Some(0.0), false, false, false),
            "plan.pdf, uploading, 0%"
        );
        // Never 100% while bytes are still going.
        assert_eq!(
            said(Some(0.999), false, false, true),
            "plan.pdf, uploading, 99%"
        );
        assert_eq!(said(None, false, false, false), "plan.pdf, uploaded");
        assert_eq!(said(None, false, false, true), "plan.pdf, sending");
        assert_eq!(said(None, false, true, false), "plan.pdf, sending");
        assert_eq!(said(None, true, false, false), "plan.pdf, upload failed");
        assert_eq!(
            upload_label("cat.png", None, false, false, false, true),
            "cat.png, has a description, uploaded"
        );
    }

    #[test]
    fn a_person_says_both_names_and_membership() {
        assert_eq!(person_label("Ana", "", "", false), "Ana");
        assert_eq!(person_label("Ana", "", "Away", false), "Ana, Away");
        assert_eq!(
            person_label("Ana", "Ana Ruiz", "", true),
            "Ana, Ana Ruiz, Already in this channel"
        );
    }

    #[test]
    fn a_control_says_what_it_shows_first_and_then_what_it_sets() {
        assert_eq!(
            details_label("design", None, false),
            "design, conversation details"
        );
        assert_eq!(
            details_label("Ana", Some("Reading week"), false),
            "Ana, Reading week, conversation details"
        );
        assert_eq!(
            details_label("design", None, true),
            "design, private, conversation details"
        );
        assert_eq!(top_item_label("Threads", 2, 0), "Threads, 2 unread");
        assert_eq!(top_item_label("Drafts & sent", 0, 3), "Drafts & sent, 3");
        assert_eq!(
            menu_value_label("Ping", "Direct messages"),
            "Ping, Direct messages"
        );
        assert_eq!(schedule_time_name(None, false), "Allow notifications from");
        assert_eq!(schedule_time_name(Some("Monday"), true), "Monday to");
        let bell = |until| bell_label(BellChoice::JustMentions, until);
        assert_eq!(bell(None), "Notifications, Just mentions");
        assert_eq!(
            bell(Some("Muted until 5 PM")),
            "Notifications, Just mentions, Muted until 5 PM"
        );
    }

    #[test]
    fn the_later_item_says_how_many_are_due() {
        assert_eq!(later_item_label("Later", 0), "Later");
        assert_eq!(later_item_label("Later", 1), "Later, 1 reminder due");
        assert_eq!(later_item_label("Later", 3), "Later, 3 reminders due");
        assert_eq!(more_item_label(0, 0), "More");
        assert_eq!(more_item_label(1, 0), "More, 1 unread");
        assert_eq!(more_item_label(2, 2), "More, 2 reminders due");
        assert_eq!(more_item_label(3, 2), "More, 1 unread, 2 reminders due");
    }

    #[test]
    fn a_picture_is_its_alt_text_else_its_name() {
        assert_eq!(
            picture_name(Some("A red kite"), Some("a.png")),
            "A red kite"
        );
        assert_eq!(picture_name(Some(" "), Some("a.png")), "a.png");
        assert_eq!(picture_name(None, None), "Image");
    }

    #[test]
    fn a_rail_item_says_its_count_and_you_your_state() {
        assert_eq!(rail_item_label("Activity", 0), "Activity");
        assert_eq!(rail_item_label("Activity", 3), "Activity, 3 unread");
        let you = |p, paused| rail_self_label("Sam", p, paused);
        assert_eq!(you(None, false), "Sam");
        assert_eq!(you(Some(Presence::Away), false), "Sam, away");
        assert_eq!(
            you(Some(Presence::Active), true),
            "Sam, active, notifications paused"
        );
    }

    #[test]
    fn a_count_is_a_sentence() {
        use ListNoun::{Results, Suggestions};
        assert_eq!(count_sentence(0, Suggestions), "No matches");
        assert_eq!(count_sentence(1, Suggestions), "1 suggestion");
        assert_eq!(count_sentence(5, Suggestions), "5 suggestions");
        assert_eq!(count_sentence(1, Results), "1 result");
        assert_eq!(count_sentence(5, Results), "5 results");
    }

    #[test]
    fn a_list_says_each_settled_count_once() {
        let mut c = ListCount::default();
        let mut say = |rows, pending| c.say(rows, pending, ListNoun::Suggestions);
        let five = Some("5 suggestions".to_string());
        // Empty before it ever had a row: nothing.
        assert_eq!(say(Some(0), false), None);
        assert_eq!(say(Some(5), false), five);
        assert_eq!(say(Some(5), false), None);
        assert_eq!(say(Some(5), true), None);
        // Another query's rows, still shown.
        assert_eq!(say(Some(7), true), None);
        // Emptied while a search is out: wait for its answer.
        assert_eq!(say(Some(0), true), None);
        assert_eq!(say(Some(5), false), None);
        assert_eq!(say(Some(0), false).as_deref(), Some("No matches"));
        assert_eq!(say(Some(0), false), None);
        // Closed and opened again: said again.
        assert_eq!(say(Some(5), false), five);
        assert_eq!(say(None, false), None);
        assert_eq!(say(Some(5), false), five);
    }

    #[test]
    fn a_picked_option_says_so() {
        assert_eq!(option_label("Ana", "", false), "Ana");
        assert_eq!(
            option_label("Olives", "black", true),
            "Olives, black, chosen"
        );
    }

    #[test]
    fn a_card_is_named_by_its_file_then_its_description() {
        let label = |alt| card_open_label("cat.png", alt);
        assert_eq!(label(None), "Open cat.png");
        assert_eq!(label(Some(" ")), "Open cat.png");
        assert_eq!(label(Some("A cat")), "Open cat.png, A cat");
    }

    #[test]
    fn an_emoji_is_spoken_with_spaces() {
        assert_eq!(spoken_emoji(":sweat_smile:"), "sweat smile");
        assert_eq!(spoken_emoji("+1"), "+1");
    }

    #[test]
    fn a_move_a_zoom_and_a_page_are_said() {
        assert_eq!(place_said("Activity", 1, 5), "Activity, 2 of 5");
        assert_eq!(zoom_said(110), "Zoom 110%");
        assert_eq!(page_said("2 of 14"), "Page 2 of 14");
    }
}
