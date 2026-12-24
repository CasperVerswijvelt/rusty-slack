//! The section commands Slack hears of (D2, D5). Each changes model and cache at once, then
//! calls Slack; a failed call puts back what it changed, unless something newer changed it
//! since, and toasts.

use super::section_list::{
    CHANNELS, CUSTOM, PENDING, STARS, builtin, custom, home, insert_section, listing, put_back,
    remove_section, restore, settle_pending, shown_in, take_section,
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
    revert: impl FnOnce(&mut Vec<SectionRecord>),
) {
    if let Some(list) = ctx.model.lock().unwrap().layout.sections.as_mut() {
        revert(list);
    }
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
    channel: String,
    /// "#name" for a channel, the names for a DM.
    label: String,
    /// The section it went to; `None` is a built-in one Slack's list lacks.
    to: Option<String>,
    /// The section it showed in.
    from: Option<String>,
    /// The sections that listed it.
    before: Vec<String>,
}

impl Moved {
    /// Where a move that nothing changed since lists it.
    fn after(&self) -> Vec<String> {
        self.to.iter().cloned().collect()
    }

    /// The sections Slack takes it out of: every one that listed it, else the built-in one.
    fn sources(&self) -> Vec<&String> {
        if self.before.is_empty() {
            return self.from.iter().collect();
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

/// Puts back those of `moved` still where the refused move left them.
fn undo(list: &mut [SectionRecord], moved: &[Moved]) {
    for m in moved {
        if listing(list, &m.channel) == m.after() {
            restore(list, &m.channel, &m.before);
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
    let mut moved = Vec::new();
    for (c, label, bot) in convs {
        let to = match to {
            To::Section(id) => Some(id.clone()),
            To::Home => home(list, &c, bot),
        };
        let from = shown_in(list, &c, bot);
        let before = listing(list, &c.id);
        // Shown there already and listed nowhere else: nothing to do.
        if from == to && before.iter().all(|s| Some(s) == to.as_ref()) {
            continue;
        }
        let item = Moved {
            channel: c.id,
            label,
            to,
            from,
            before,
        };
        restore(list, &item.channel, &item.after());
        moved.push(item);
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
        send_moves(&ctx, &moved).await;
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
        let mut refused = Vec::new();
        let mut error = None;
        for m in moved {
            // Signed out: the rest would fail the same way.
            if !matches!(error, Some(slack_api::Error::InvalidAuth)) {
                match ctx.source.set_star(&m.channel, starred).await {
                    Ok(()) => continue,
                    Err(e) => error = Some(e),
                }
            }
            refused.push(m);
        }
        if let Some(e) = error {
            let verb = if starred { "star" } else { "unstar" };
            let text = format!("Couldn't {verb} {}. Try again.", labels(&refused));
            failed(&ctx, e, &text, |list| undo(list, &refused));
        }
    });
}

/// Sends moves made in the model as one `bulkUpdate`; rolls them back and toasts on failure.
async fn send_moves<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, moved: &[Moved]) {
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
        return;
    }
    if let Err(e) = ctx.source.move_channels(&insert, &remove).await {
        let text = format!("Couldn't move {}. Try again.", labels(moved));
        failed(ctx, e, &text, |list| undo(list, moved));
    }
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
                return failed(&ctx, e, text, |list| {
                    undo(list, &moved);
                    remove_section(list, &pending);
                });
            }
        };
        let chosen = {
            let mut m = ctx.model.lock().unwrap();
            if let Some(list) = m.layout.sections.as_mut() {
                settle_pending(list, &pending, &id);
                // What moved on meanwhile is not taken back.
                moved.retain(|c| listing(list, &c.channel) == [id.clone()]);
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
        send_moves(&ctx, &moved).await;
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
        failed(&ctx, e, "Couldn't rename the section. Try again.", |list| {
            let mut ours = list.iter_mut().filter(|s| s.id == id);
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
        failed(&ctx, e, "Couldn't delete the section. Try again.", |list| {
            if !list.iter().any(|s| s.id == id) {
                put_back(list, removed);
            }
        });
    });
}
