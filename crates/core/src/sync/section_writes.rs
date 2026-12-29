//! The section commands Slack hears of (D2, D5). Each changes model and cache at once, then
//! calls Slack in its turn ([`section_queue`](super::section_queue)); a failed call puts back
//! what it changed, unless something newer changed it since, and toasts.

use super::model_handle::ModelGuard;
use super::section_list::{
    CHANNELS, CUSTOM, PENDING, STARS, builtin, custom, home, insert_section, listing, place,
    put_back, remove_section, restore, settle_pending, shown_in, take_section,
};
use super::section_queue::{hold, hold_name, name_sent, section_gone, settle, settle_name, turn};
use super::sections::{every_section, persist, read_again};
use super::{Command, Ctx, section_layout, sidebar_filter};
use crate::model::Model;
use crate::refused_forms::{FormKey, FormText};
use crate::source::SlackSource;
use crate::view::title;
use crate::view_sidebar::channel_row;
use slack_store::SectionRecord;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_PENDING: AtomicU64 = AtomicU64::new(1);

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
            // A section still being made takes nothing yet.
            if !section.starts_with(PENDING) {
                let m = ctx.model.lock().unwrap();
                move_with(ctx, m, &channels, &To::Section(section), "move");
            }
        }
        Command::MoveHome { channels } => {
            move_with(ctx, ctx.model.lock().unwrap(), &channels, &To::Home, "move")
        }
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

/// The verb of [`Command::SetStarred`] on: `stars.add` for each, no `bulkUpdate`.
const STAR: &str = "star";

/// A conversation moved in the model, on its way to Slack.
struct Moved {
    channel: String,
    /// "#name" for a channel, the names for a DM.
    label: String,
    /// The section it went to; `None` is a built-in one Slack's list lacks.
    to: Option<String>,
    /// The built-in section it is in while no other lists it.
    home: Option<String>,
}

impl Moved {
    /// The sections that list it at Slack.
    fn held<'a>(&self, m: &'a Model) -> &'a [String] {
        m.held.get(&self.channel).map_or(&[], |h| &h.sections)
    }

    /// Whether Slack has it where it goes.
    fn there(&self, m: &Model) -> bool {
        let held = self.held(m);
        held.iter().all(|s| Some(s) == self.to.as_ref())
            && (!held.is_empty() || self.to == self.home)
    }

    /// Slack took it.
    fn landed(&self, m: &mut Model) {
        if let Some(h) = m.held.get_mut(&self.channel) {
            h.sections = self.to.iter().cloned().collect();
        }
        settle(m, &self.channel);
    }
}

/// "#name", or how many conversations.
fn labels(moved: &[Moved]) -> String {
    match moved {
        [one] => one.label.clone(),
        _ => format!("{} conversations", moved.len()),
    }
}

/// Moves `channels` in the model; returns those that changed.
fn place_all(m: &mut Model, channels: &[String], to: &To) -> Vec<Moved> {
    let rows: Vec<_> = {
        let names = m.names();
        let known = |id: &String| m.convs.iter().find(|c| c.id == *id);
        let all = channels.iter().filter_map(known);
        all.map(|c| channel_row(c, &names)).collect()
    };
    let Some(list) = m.layout.sections.as_mut() else {
        return Vec::new();
    };
    if let To::Section(id) = to
        && !list.iter().any(|s| s.id == *id)
    {
        return Vec::new();
    }
    let mut moved = Vec::new();
    for row in rows {
        let home = home(list, row.home);
        let to = match to {
            To::Section(id) => Some(id.clone()),
            To::Home => home.clone(),
        };
        let from = shown_in(list, &row.id).or_else(|| home.clone());
        // Shown there already and listed nowhere else: nothing to do.
        if from == to
            && listing(list, &row.id)
                .iter()
                .all(|s| Some(s) == to.as_ref())
        {
            continue;
        }
        hold(&mut m.held, list, &row.id);
        let after: Vec<String> = to.iter().cloned().collect();
        restore(list, &row.id, &after);
        moved.push(Moved {
            label: title(&row),
            channel: row.id,
            to,
            home,
        });
    }
    moved
}

/// [`Command::MoveToSection`] and [`Command::MoveHome`]: shown at once, sent in its turn.
fn move_with<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    mut m: ModelGuard,
    channels: &[String],
    to: &To,
    verb: &'static str,
) {
    let moved = place_all(&mut m, channels, to);
    if moved.is_empty() {
        return;
    }
    let turn = turn(ctx);
    drop(m);
    persist(ctx);
    ctx.publish();
    let task = ctx.clone();
    turn.run(ctx, async move { send_moves(&task, moved, verb).await });
}

/// [`Command::SetStarred`]: into the `stars` section, or out of it home (D5).
fn set_starred<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channels: &[String], starred: bool) {
    let m = ctx.model.lock().unwrap();
    let list = m.layout.sections.as_deref().unwrap_or_default();
    let Some(stars) = builtin(list, STARS).map(str::to_owned) else {
        return;
    };
    if starred {
        return move_with(ctx, m, channels, &To::Section(stars), STAR);
    }
    let shown = |id: &&String| shown_in(list, id).as_ref() == Some(&stars);
    let channels: Vec<String> = channels.iter().filter(shown).cloned().collect();
    move_with(ctx, m, &channels, &To::Home, "unstar");
}

fn signed_out(e: &Option<slack_api::Error>) -> bool {
    matches!(e, Some(slack_api::Error::InvalidAuth))
}

/// Stars or unstars `channel`; one that is so already is done.
async fn set_star<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
    starred: bool,
) -> slack_api::Result<()> {
    let done = ["not_starred", "already_starred"][usize::from(starred)];
    match ctx.source.set_star(channel, starred).await {
        Err(slack_api::Error::Slack { code }) if code == done => Ok(()),
        r => r,
    }
}

/// Sends moves made in the model, worked out from where Slack has each now: the stars that go
/// on or come off, one call each (`bulkUpdate` is not known to), then one `bulkUpdate` for what
/// goes into or out of another section. What Slack refuses goes back, in one toast.
async fn send_moves<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    moved: Vec<Moved>,
    verb: &'static str,
) {
    let star = verb == STAR;
    let mut error = None;
    let (mut refused, mut bulk) = (Vec::new(), Vec::new());
    for x in moved {
        // Signed out: the rest would fail the same way.
        if signed_out(&error) {
            refused.push(x);
            continue;
        }
        let (stars, starred) = {
            let m = ctx.model.lock().unwrap();
            let list = m.layout.sections.as_deref().unwrap_or_default();
            let stars = builtin(list, STARS).map(str::to_owned);
            let starred = stars.as_ref().is_some_and(|s| x.held(&m).contains(s));
            (stars, starred)
        };
        let unstar = starred && x.to != stars;
        if (unstar || (star && !starred))
            && let Err(e) = set_star(ctx, &x.channel, star).await
        {
            error = Some(e);
            refused.push(x);
            continue;
        }
        let mut m = ctx.model.lock().unwrap();
        if unstar && let Some(h) = m.held.get_mut(&x.channel) {
            h.sections.retain(|s| Some(s) != stars.as_ref());
        }
        if star || x.there(&m) {
            x.landed(&mut m);
        } else {
            bulk.push((x, unstar));
        }
    }
    if !bulk.is_empty() && !signed_out(&error) {
        match send_bulk(ctx, &bulk).await {
            Ok(()) => {
                let mut m = ctx.model.lock().unwrap();
                bulk.drain(..).for_each(|(x, _)| x.landed(&mut m));
            }
            Err(e) => error = Some(e),
        }
    }
    for (x, unstarred) in bulk {
        if unstarred && !signed_out(&error) {
            star_again(ctx, &x.channel).await;
        }
        refused.push(x);
    }
    if let Some(e) = error {
        let text = format!("Couldn't {verb} {}. Try again.", labels(&refused));
        failed(ctx, e, &text, |m| {
            for x in &refused {
                settle(m, &x.channel);
            }
        });
    }
}

/// `channel` lost its star, then its move was refused: the star goes back on, unless it moved
/// on since. One that cannot get it back is not shown as starred.
async fn star_again<S: SlackSource>(ctx: &Ctx<S>, channel: &str) {
    let moves = ctx.model.lock().unwrap().held.get(channel).map(|h| h.moves);
    if moves != Some(1) || set_star(ctx, channel, true).await.is_err() {
        return;
    }
    let m = &mut *ctx.model.lock().unwrap();
    let list = m.layout.sections.as_deref().unwrap_or_default();
    if let (Some(h), Some(stars)) = (m.held.get_mut(channel), builtin(list, STARS)) {
        h.sections.push(stars.to_owned());
    }
}

async fn send_bulk<S: SlackSource>(ctx: &Ctx<S>, moved: &[(Moved, bool)]) -> slack_api::Result<()> {
    let mut insert: Vec<(String, Vec<String>)> = Vec::new();
    let mut remove = insert.clone();
    let add = |side: &mut Vec<(String, Vec<String>)>, section: &String, channel: &String| match side
        .iter_mut()
        .find(|(s, _)| s == section)
    {
        Some((_, channels)) => channels.push(channel.clone()),
        None => side.push((section.clone(), vec![channel.clone()])),
    };
    {
        let m = ctx.model.lock().unwrap();
        for (x, _) in moved {
            if let Some(to) = &x.to {
                add(&mut insert, to, &x.channel);
            }
            // Out of every section that lists it, else out of the built-in one.
            let mut from = x.held(&m);
            if from.is_empty() {
                from = x.home.as_slice();
            }
            for from in from.iter().filter(|s| Some(*s) != x.to.as_ref()) {
                add(&mut remove, from, &x.channel);
            }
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

/// A new custom section.
fn section(id: &str, name: &str, emoji: &str) -> SectionRecord {
    SectionRecord {
        id: id.into(),
        name: name.into(),
        emoji: emoji.into(),
        kind: CUSTOM.into(),
        next_id: None,
        channel_ids: Vec::new(),
    }
}

/// The section Slack just made as `name` without giving its id: the one that was not there
/// `before`, by the list or by its event. `None` when that is not certain.
async fn made<S: SlackSource>(
    ctx: &Ctx<S>,
    name: &str,
    before: &HashSet<String>,
) -> Option<String> {
    let list = every_section(&*ctx.source).await.unwrap_or_default();
    let new = |s: &&SectionRecord| s.kind == CUSTOM && s.name == name && !before.contains(&s.id);
    let mut found = list.iter().filter(new);
    match (found.next(), found.next()) {
        (Some(one), None) => Some(one.id.clone()),
        _ => ctx.model.lock().unwrap().section_writes.created_as(),
    }
}

/// The section shown as `pending` goes, and what `moved` into it goes back.
fn give_up<S>(ctx: &Ctx<S>, pending: &str, moved: &[Moved]) {
    section_layout::forget(ctx, pending);
    section_layout::move_fold(ctx, pending, None);
    let shown = (ctx.model.lock().unwrap().layout.section_show).remove(pending);
    if shown.is_some() {
        sidebar_filter::save_sections(ctx);
    }
    let mut m = ctx.model.lock().unwrap();
    m.section_writes.created();
    moved.iter().for_each(|x| settle(&mut m, &x.channel));
    if let Some(list) = m.layout.sections.as_mut() {
        remove_section(list, pending);
    }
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
    let attempt = (ctx.model.lock().unwrap().refused_forms).sending(&FormKey::NewSection);
    let pending = format!("{PENDING}{}", NEXT_PENDING.fetch_add(1, Ordering::Relaxed));
    let (mut moved, turn) = {
        let mut m = ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut() else {
            return;
        };
        let before = builtin(list, CHANNELS).map(str::to_owned);
        let rec = section(&pending, &name, &emoji);
        insert_section(list, rec, before.as_deref());
        let moved = place_all(&mut m, channels, &To::Section(pending.clone()));
        (moved, turn(ctx))
    };
    persist(ctx);
    ctx.publish();
    let task = ctx.clone();
    turn.run(ctx, async move {
        let ctx = task;
        let before: HashSet<String> = {
            let mut m = ctx.model.lock().unwrap();
            m.section_writes.creating(&pending, &name, &emoji);
            let list = m.layout.sections.iter().flatten();
            list.map(|s| s.id.clone()).collect()
        };
        let id = match ctx.source.create_section(&name, &emoji).await {
            Ok(id) if id.is_empty() => made(&ctx, &name, &before).await,
            Ok(id) => Some(id),
            Err(e) => {
                give_up(&ctx, &pending, &moved);
                let text = "Couldn't create the section. Try again.";
                return failed(&ctx, e, text, |m| {
                    let typed = FormText::Section {
                        name: name.clone(),
                        emoji: emoji.clone(),
                    };
                    (m.refused_forms).refused(&FormKey::NewSection, attempt, typed);
                });
            }
        };
        let Some(id) = id else {
            // It is made: the next list has it.
            give_up(&ctx, &pending, &moved);
            persist(&ctx);
            ctx.publish();
            tokio::spawn(read_again(ctx));
            return;
        };
        let chosen = {
            let mut m = ctx.model.lock().unwrap();
            // An event of another section with this name and emoji was taken for ours.
            let mistaken = m.section_writes.created().is_some_and(|heard| heard != id);
            if let Some(list) = m.layout.sections.as_mut() {
                settle_pending(list, &pending, &id);
                if mistaken && !list.iter().any(|s| s.id == id) {
                    let before = builtin(list, CHANNELS).map(str::to_owned);
                    let rec = section(&id, &name, &emoji);
                    insert_section(list, rec, before.as_deref());
                }
            }
            // What moved on meanwhile stays where Slack has it, for its next move.
            moved.retain(|x| {
                let here = m.held.get(&x.channel).is_some_and(|h| h.moves == 1);
                if !here {
                    settle(&mut m, &x.channel);
                }
                here
            });
            if mistaken && let Some(list) = m.layout.sections.as_mut() {
                for x in &moved {
                    place(list, &x.channel, &id);
                }
            }
            section_layout::follow(&mut m, &pending, &id);
            sidebar_filter::follow(&mut m, &pending, &id)
        };
        section_layout::move_fold(&ctx, &pending, Some(&id));
        if chosen {
            sidebar_filter::save_sections(&ctx);
        }
        section_layout::save(&ctx);
        persist(&ctx);
        ctx.publish();
        for c in &mut moved {
            c.to = Some(id.clone());
        }
        send_moves(&ctx, moved, "move").await;
    });
}

/// [`Command::RenameSection`]: custom sections only.
fn rename<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, name: &str, emoji: &str) {
    let new = (name.trim().to_owned(), bare(emoji));
    let turn = {
        let m = &mut *ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut().filter(|l| custom(l, &id)) else {
            return;
        };
        let s = list.iter_mut().find(|s| s.id == id).expect("custom");
        if new.0.is_empty() || (&s.name, &s.emoji) == (&new.0, &new.1) {
            return;
        }
        hold_name(&mut m.held_names, s);
        (s.name, s.emoji) = new.clone();
        turn(ctx)
    };
    let key = FormKey::Section(id.clone());
    let attempt = ctx.model.lock().unwrap().refused_forms.sending(&key);
    persist(ctx);
    ctx.publish();
    let task = ctx.clone();
    turn.run(ctx, async move {
        let ctx = task;
        name_sent(&mut ctx.model.lock().unwrap().held_names, &id, new.clone());
        let Err(e) = ctx.source.rename_section(&id, &new.0, &new.1).await else {
            settle_name(&mut ctx.model.lock().unwrap(), &id, true);
            persist(&ctx);
            return ctx.publish();
        };
        failed(&ctx, e, "Couldn't rename the section. Try again.", |m| {
            let (name, emoji) = new.clone();
            (m.refused_forms).refused(&key, attempt, FormText::Section { name, emoji });
            settle_name(m, &id, false)
        });
    });
}

/// [`Command::DeleteSection`]: custom sections only; its channels return to the built-in
/// sections. Its place and sort go once Slack agreed.
fn delete<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let (mut removed, turn) = {
        let m = &mut *ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut().filter(|l| custom(l, &id)) else {
            return;
        };
        for c in list
            .iter()
            .filter(|s| s.id == id)
            .flat_map(|s| &s.channel_ids)
        {
            hold(&mut m.held, list, c);
        }
        let removed = take_section(list, &id).expect("custom");
        hold_name(&mut m.held_names, &removed.rec);
        m.section_writes.deleting(&id);
        (removed, turn(ctx))
    };
    // They go back to where Slack has them by then.
    let channels = std::mem::take(&mut removed.rec.channel_ids);
    persist(ctx);
    ctx.publish();
    let task = ctx.clone();
    turn.run(ctx, async move {
        let ctx = task;
        let answer = ctx.source.delete_section(&id).await;
        let gone = ctx.model.lock().unwrap().section_writes.deleted(&id);
        // Refused for a section another client deleted: it is as asked, unless signed out.
        let done = match &answer {
            Ok(()) => true,
            Err(e) => gone && !matches!(e, slack_api::Error::InvalidAuth),
        };
        if done {
            {
                let mut m = ctx.model.lock().unwrap();
                section_gone(&mut m.held, &id);
                m.held_names.remove(&id);
                channels.iter().for_each(|c| settle(&mut m, c));
            }
            section_layout::forget(&ctx, &id);
            persist(&ctx);
            return ctx.publish();
        }
        let Err(e) = answer else { return };
        failed(&ctx, e, "Couldn't delete the section. Try again.", |m| {
            if let Some(list) = m.layout.sections.as_mut()
                && !gone
                && !list.iter().any(|s| s.id == id)
            {
                put_back(list, removed);
            }
            settle_name(m, &id, false);
            channels.iter().for_each(|c| settle(m, c));
        });
    });
}
