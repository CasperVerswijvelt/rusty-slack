//! The section commands Slack hears of (D2, D5). Each changes model and cache at once, then
//! calls Slack; a failed call puts back what it changed, unless something newer changed it
//! since, and toasts.

use super::section_list::{
    CHANNELS, CUSTOM, Flight, PENDING, STARS, builtin, custom, home, insert_section, listing,
    put_back, remove_section, restore, settle_pending, shown_in, take_section,
};
use super::sections::persist;
use super::{Command, Ctx, section_layout, sidebar_filter};
use crate::model::Model;
use crate::source::SlackSource;
use crate::view::title;
use crate::view_sidebar::{channel_row, is_bot_dm};
use slack_store::{ConversationRecord, SectionRecord};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_PENDING: AtomicU64 = AtomicU64::new(1);
static NEXT_MOVE: AtomicU64 = AtomicU64::new(1);

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::CreateSection {
            name,
            emoji,
            channels,
        } => create(ctx, &name, &emoji, &channels),
        Command::RenameSection { id, name, emoji } => rename(ctx, id, &name, &emoji),
        Command::DeleteSection { id } => delete(ctx, id),
        Command::MoveToSection { channels, section } => {
            move_with(ctx, &channels, &To::Section(section))
        }
        Command::MoveHome { channels } => move_with(ctx, &channels, &To::Home),
        Command::SetStarred { channels, starred } => set_starred(ctx, &channels, starred),
        _ => {}
    }
}

/// A refused section write: `revert` puts back what it changed where nothing newer did, the
/// list is stored, then a dead session signs out or `text` shows.
fn failed<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    e: slack_api::Error,
    text: &str,
    revert: impl FnOnce(&mut Model),
) {
    revert(&mut ctx.model.lock().unwrap());
    persist(ctx);
    ctx.write_failed(e, Some(text));
}

enum To {
    Section(String),
    /// The built-in section for each conversation.
    Home,
}

/// A conversation moved in the model, on its way to Slack.
struct Moved {
    /// Its [`Flight`].
    seq: u64,
    channel: String,
    /// "#name" for a channel, the names for a DM.
    label: String,
    /// The section it went to; `None` is a built-in one Slack's list lacks.
    to: Option<String>,
    /// The built-in section it is in while no other lists it.
    home: Option<String>,
    /// The sections that listed it, but Starred when it leaves that.
    before: Vec<String>,
    /// It leaves Starred: `stars.remove` does that, `bulkUpdate` is not known to.
    unstar: bool,
}

impl Moved {
    /// Whether `bulkUpdate` has work: out of Starred to its built-in section needs no more
    /// than the star taken off.
    fn bulk(&self) -> bool {
        !self.unstar || !self.before.is_empty() || self.to != self.home
    }

    /// The sections Slack takes it out of: every one that listed it, else the built-in one.
    fn sources(&self) -> Vec<&String> {
        if self.before.is_empty() {
            return self.home.iter().collect();
        }
        let known = |s: &&String| Some(*s) != self.to.as_ref() && !s.starts_with(PENDING);
        self.before.iter().filter(known).collect()
    }
}

/// "#name", or how many conversations.
fn labels(moved: &[Moved]) -> String {
    match moved {
        [one] => one.label.clone(),
        _ => format!("{} conversations", moved.len()),
    }
}

/// Forgets the flights of `moved`: Slack took them.
fn landed(m: &mut Model, moved: &[Moved]) {
    m.flights.retain(|f| !moved.iter().any(|x| x.seq == f.seq));
}

/// Puts back those of `moved` still where the refused move left them. One that moved on since
/// goes back past the refused place, should that move fail too.
fn undo(m: &mut Model, moved: &[Moved]) {
    for x in moved {
        let Some(at) = m.flights.iter().position(|f| f.seq == x.seq) else {
            continue;
        };
        let f = m.flights.remove(at);
        let mut later = m.flights[at..].iter_mut();
        if let Some(next) = later.find(|n| n.channel == f.channel) {
            if next.before == f.after {
                next.before = f.before;
            }
        } else if let Some(list) = m.layout.sections.as_mut()
            && listing(list, &f.channel) == f.after
        {
            restore(list, &f.channel, &f.before);
        }
    }
}

/// Moves `channels` in the model; returns those that changed.
fn place_all(m: &mut Model, channels: &[String], to: &To) -> Vec<Moved> {
    let convs: Vec<(ConversationRecord, String, bool)> = {
        let names = m.names();
        let known = |id: &String| m.convs.iter().find(|c| c.id == *id);
        let all = channels.iter().filter_map(known);
        all.map(|c| {
            let label = title(&channel_row(c, &names));
            (c.clone(), label, is_bot_dm(c, &names))
        })
        .collect()
    };
    let Some(list) = m.layout.sections.as_mut() else {
        return Vec::new();
    };
    if let To::Section(id) = to
        && !list.iter().any(|s| s.id == *id)
    {
        return Vec::new();
    }
    let stars = builtin(list, STARS).map(str::to_owned);
    let mut moved = Vec::new();
    for (c, label, bot) in convs {
        let home = home(list, &c, bot);
        let to = match to {
            To::Section(id) => Some(id.clone()),
            To::Home => home.clone(),
        };
        let from = shown_in(list, &c, bot);
        let mut before = listing(list, &c.id);
        // Shown there already and listed nowhere else: nothing to do.
        if from == to && before.iter().all(|s| Some(s) == to.as_ref()) {
            continue;
        }
        let seq = NEXT_MOVE.fetch_add(1, Ordering::Relaxed);
        let after: Vec<String> = to.iter().cloned().collect();
        restore(list, &c.id, &after);
        m.flights.push(Flight {
            seq,
            channel: c.id.clone(),
            before: before.clone(),
            after,
        });
        let unstar = to != stars && stars.as_ref().is_some_and(|s| before.contains(s));
        if unstar {
            before.retain(|s| Some(s) != stars.as_ref());
        }
        moved.push(Moved {
            seq,
            channel: c.id,
            label,
            to,
            home,
            before,
            unstar,
        });
    }
    moved
}

/// [`Command::MoveToSection`] and [`Command::MoveHome`]: one write for all.
fn move_with<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channels: &[String], to: &To) {
    if matches!(to, To::Section(id) if id.starts_with(PENDING)) {
        return;
    }
    let moved = place_all(&mut ctx.model.lock().unwrap(), channels, to);
    if moved.is_empty() {
        return;
    }
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    // Any move can take a channel into or out of the stars.
    let write = ctx.rereads.stars.write();
    tokio::spawn(async move {
        let _write = write;
        send_moves(&ctx, moved).await;
    });
}

/// [`Command::SetStarred`]: into the `stars` section, or out of it home (D5). One call each:
/// those Slack refuses go back, in one toast.
fn set_starred<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channels: &[String], starred: bool) {
    let moved = {
        let mut m = ctx.model.lock().unwrap();
        let list = m.layout.sections.as_deref();
        let Some(stars) = list.and_then(|l| builtin(l, STARS)).map(str::to_owned) else {
            return;
        };
        if starred {
            place_all(&mut m, channels, &To::Section(stars))
        } else {
            let shown = |id: &&String| {
                let Some(c) = m.convs.iter().find(|c| c.id == **id) else {
                    return false;
                };
                list.and_then(|l| shown_in(l, c, false)).as_ref() == Some(&stars)
            };
            let channels: Vec<String> = channels.iter().filter(shown).cloned().collect();
            place_all(&mut m, &channels, &To::Home)
        }
    };
    if moved.is_empty() {
        return;
    }
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    let write = ctx.rereads.stars.write();
    tokio::spawn(async move {
        let _write = write;
        let mut error = None;
        let (done, refused) = send_stars(&ctx, moved, starred, &mut error).await;
        landed(&mut ctx.model.lock().unwrap(), &done);
        if let Some(e) = error {
            let verb = if starred { "star" } else { "unstar" };
            let text = format!("Couldn't {verb} {}. Try again.", labels(&refused));
            failed(&ctx, e, &text, |m| undo(m, &refused));
        }
    });
}

fn signed_out(e: &Option<slack_api::Error>) -> bool {
    matches!(e, Some(slack_api::Error::InvalidAuth))
}

/// Stars or unstars each; returns those Slack took and those it refused, with its last `error`.
async fn send_stars<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    moved: Vec<Moved>,
    starred: bool,
    error: &mut Option<slack_api::Error>,
) -> (Vec<Moved>, Vec<Moved>) {
    let (mut done, mut refused) = (Vec::new(), Vec::new());
    for m in moved {
        // Signed out: the rest would fail the same way.
        if !signed_out(error) {
            match ctx.source.set_star(&m.channel, starred).await {
                Ok(()) => {
                    done.push(m);
                    continue;
                }
                Err(e) => *error = Some(e),
            }
        }
        refused.push(m);
    }
    (done, refused)
}

/// Sends moves made in the model: the stars that come off, one call each, then one `bulkUpdate`
/// for what goes into or out of another section. What Slack refuses goes back, in one toast.
async fn send_moves<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, moved: Vec<Moved>) {
    let mut error = None;
    let (leaving, mut going): (Vec<_>, Vec<_>) = moved.into_iter().partition(|m| m.unstar);
    let (unstarred, mut refused) = send_stars(ctx, leaving, false, &mut error).await;
    going.extend(unstarred);
    // In the order they were moved.
    going.sort_by_key(|m| m.seq);
    let (bulk, done): (Vec<_>, Vec<_>) = going.into_iter().partition(Moved::bulk);
    landed(&mut ctx.model.lock().unwrap(), &done);
    let sent = if signed_out(&error) {
        false
    } else {
        match send_bulk(ctx, &bulk).await {
            Ok(()) => true,
            Err(e) => {
                error = Some(e);
                false
            }
        }
    };
    if sent {
        landed(&mut ctx.model.lock().unwrap(), &bulk);
    } else {
        for m in bulk.iter().filter(|m| m.unstar) {
            star_again(ctx, m, signed_out(&error)).await;
        }
        refused.extend(bulk);
    }
    if let Some(e) = error {
        let text = format!("Couldn't move {}. Try again.", labels(&refused));
        failed(ctx, e, &text, |m| undo(m, &refused));
    }
}

/// `x` lost its star, then its move was refused: the star goes back on. One that moved on since
/// stays without, and one that cannot get it back is not shown as starred.
async fn star_again<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, x: &Moved, signed_out: bool) {
    let moved_on = {
        let m = ctx.model.lock().unwrap();
        let mut later = m.flights.iter().filter(|f| f.channel == x.channel);
        later.any(|f| f.seq > x.seq)
    };
    if !moved_on && !signed_out && ctx.source.set_star(&x.channel, true).await.is_ok() {
        return;
    }
    let mut m = ctx.model.lock().unwrap();
    if let Some(f) = m.flights.iter_mut().find(|f| f.seq == x.seq) {
        f.before = x.before.clone();
    }
}

async fn send_bulk<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    moved: &[Moved],
) -> slack_api::Result<()> {
    let mut insert: Vec<(String, Vec<String>)> = Vec::new();
    let mut remove = insert.clone();
    let add = |side: &mut Vec<(String, Vec<String>)>, section: &String, channel: &String| match side
        .iter_mut()
        .find(|(s, _)| s == section)
    {
        Some((_, channels)) => channels.push(channel.clone()),
        None => side.push((section.clone(), vec![channel.clone()])),
    };
    for m in moved {
        if let Some(to) = &m.to {
            add(&mut insert, to, &m.channel);
        }
        for from in m.sources() {
            add(&mut remove, from, &m.channel);
        }
    }
    if insert.is_empty() && remove.is_empty() {
        return Ok(());
    }
    ctx.source.move_channels(&insert, &remove).await
}

/// A bare emoji name, as Slack keeps it.
fn bare(emoji: &str) -> String {
    emoji.trim().trim_matches(':').to_owned()
}

/// [`Command::CreateSection`]: shown at once before Channels under a pending id, then created;
/// `channels` move into it once Slack gave the id.
fn create<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    name: &str,
    emoji: &str,
    channels: &[String],
) {
    let (name, emoji) = (name.trim().to_owned(), bare(emoji));
    if name.is_empty() {
        return;
    }
    let pending = format!("{PENDING}{}", NEXT_PENDING.fetch_add(1, Ordering::Relaxed));
    let mut moved = {
        let mut m = ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut() else {
            return;
        };
        let before = builtin(list, CHANNELS).map(str::to_owned);
        let rec = SectionRecord {
            id: pending.clone(),
            name: name.clone(),
            emoji: emoji.clone(),
            kind: CUSTOM.into(),
            next_id: None,
            channel_ids: Vec::new(),
        };
        insert_section(list, rec, before.as_deref());
        place_all(&mut m, channels, &To::Section(pending.clone()))
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    let write = (!moved.is_empty()).then(|| ctx.rereads.stars.write());
    tokio::spawn(async move {
        let _write = write;
        let id = match ctx.source.create_section(&name, &emoji).await {
            Ok(id) => id,
            Err(e) => {
                let text = "Couldn't create the section. Try again.";
                section_layout::forget(&ctx, &pending);
                return failed(&ctx, e, text, |m| {
                    undo(m, &moved);
                    if let Some(list) = m.layout.sections.as_mut() {
                        remove_section(list, &pending);
                    }
                });
            }
        };
        let chosen = {
            let mut m = ctx.model.lock().unwrap();
            if let Some(list) = m.layout.sections.as_mut() {
                settle_pending(list, &pending, &id);
                // What moved on meanwhile is not taken back.
                let here = |c: &Moved| listing(list, &c.channel) == [id.clone()];
                let (stay, gone): (Vec<_>, Vec<_>) = moved.into_iter().partition(here);
                moved = stay;
                undo(&mut m, &gone);
            }
            for f in &mut m.flights {
                let ids = f.before.iter_mut().chain(&mut f.after);
                ids.filter(|s| **s == pending)
                    .for_each(|s| s.clone_from(&id));
            }
            section_layout::follow(&mut m, &pending, &id);
            sidebar_filter::follow(&mut m, &pending, &id)
        };
        if chosen {
            sidebar_filter::save_sections(&ctx);
        }
        section_layout::save(&ctx);
        persist(&ctx);
        ctx.publish();
        for c in &mut moved {
            c.to = Some(id.clone());
        }
        send_moves(&ctx, moved).await;
    });
}

/// [`Command::RenameSection`]: custom sections only.
fn rename<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, name: &str, emoji: &str) {
    let new = (name.trim().to_owned(), bare(emoji));
    let old = {
        let mut m = ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut().filter(|l| custom(l, &id)) else {
            return;
        };
        let s = list.iter_mut().find(|s| s.id == id).expect("custom");
        let old = (s.name.clone(), s.emoji.clone());
        if new.0.is_empty() || old == new {
            return;
        }
        (s.name, s.emoji) = new.clone();
        old
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let Err(e) = ctx.source.rename_section(&id, &new.0, &new.1).await else {
            return;
        };
        failed(&ctx, e, "Couldn't rename the section. Try again.", |m| {
            let list = m.layout.sections.iter_mut().flatten();
            let mut ours = list.filter(|s| s.id == id);
            if let Some(s) = ours.find(|s| s.name == new.0 && s.emoji == new.1) {
                (s.name, s.emoji) = old;
            }
        });
    });
}

/// [`Command::DeleteSection`]: custom sections only; its channels return to the built-in
/// sections. Its place and sort go once Slack agreed.
fn delete<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let removed = {
        let mut m = ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut().filter(|l| custom(l, &id)) else {
            return;
        };
        take_section(list, &id).expect("custom")
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let Err(e) = ctx.source.delete_section(&id).await else {
            return section_layout::forget(&ctx, &id);
        };
        failed(&ctx, e, "Couldn't delete the section. Try again.", |m| {
            if let Some(list) = m.layout.sections.as_mut()
                && !list.iter().any(|s| s.id == id)
            {
                put_back(list, removed);
            }
        });
    });
}
