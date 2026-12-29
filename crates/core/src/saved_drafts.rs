//! "Save as draft": drafts put aside per composer. A box's text and a saved draft swap places
//! in one transaction. The app shows the new box at once; a refused swap is given back
//! ([`DraftRevert`]) and until then the text counts as unsaved.

use crate::SlackSource;
use crate::drafts::split_composer_key;
use crate::model::{Model, Names};
use crate::notify::{plain_lines, truncate};
use crate::richtext::Doc;
use crate::seq_list::SeqList;
use crate::sync::Ctx;
use crate::views::dm_time_label;
use slack_store::SavedDraftRecord;
use std::collections::HashMap;
use std::sync::Arc;

const NOT_SAVED: &str = "Couldn't save the draft. Its text is back in the box.";
const NOT_OPENED: &str = "Couldn't open the saved draft. The box is as it was.";

/// The commands of saved drafts, [`crate::DraftsCommand::Saved`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedDraftCommand {
    /// Puts `text`, what composer `key` held, among its saved drafts (blank saves none). With
    /// `open` that saved draft leaves the list: the app already shows it in the box.
    Swap {
        key: String,
        text: String,
        open: Option<i64>,
    },
    /// Deletes a saved draft.
    Delete { id: i64 },
    /// The app put the `back` of a [`DraftRevert`] in its box and sent that as its draft.
    Reverted { key: String, text: String },
}

/// A swap the disk refused: the box of `key` shows `shown` and is to hold `back` again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRevert {
    pub key: String,
    pub shown: String,
    pub back: String,
    pub seq: u64,
}

/// The saved drafts of one composer, for its button and menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedBox {
    /// "2 drafts".
    pub label: String,
    /// "2 drafts, saved", the button's name: it starts with what the button says.
    pub a11y: String,
    /// Newest first.
    pub items: Vec<SavedEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedEntry {
    pub id: i64,
    /// As a draft is stored.
    pub text: String,
    /// Its first line in plain words.
    pub line: String,
    /// As a draft row's time.
    pub time: String,
}

#[derive(Default)]
pub(crate) struct Saved {
    /// Newest first.
    pub list: Vec<SavedDraftRecord>,
    pub reverts: SeqList<DraftRevert>,
    /// The cache was rebuilt and `list` is not in it yet.
    pub lost: bool,
}

impl Saved {
    pub fn get(&self, id: i64) -> Option<&SavedDraftRecord> {
        self.list.iter().find(|d| d.id == id)
    }

    pub fn revert(&mut self, key: &str, open: Option<i64>, text: &str) {
        let shown = open.and_then(|id| self.get(id));
        let shown = shown.map_or_else(String::new, |d| d.text.clone());
        self.reverts.push(|seq| DraftRevert {
            key: key.into(),
            shown,
            back: text.into(),
            seq,
        });
    }
}

impl Model {
    /// [`crate::ViewState::saved_drafts`].
    pub(crate) fn saved_boxes(
        &self,
        now: i64,
        tz: chrono_tz::Tz,
    ) -> Arc<HashMap<String, SavedBox>> {
        let mut boxes: HashMap<String, SavedBox> = HashMap::new();
        if self.saved.list.is_empty() {
            return Arc::new(boxes);
        }
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        for d in &self.saved.list {
            // No box to open one into: it would go unseen.
            let channel = split_composer_key(&d.key).0;
            if self.composer_bar(channel).is_some() || self.refuses_sends(channel) {
                continue;
            }
            let all = plain_lines(&Doc::from_draft(&d.text).to_mrkdwn(), &names);
            let line = all.lines().find(|l| !l.trim().is_empty());
            let at = (d.updated_at / 1000).to_string();
            let entry = SavedEntry {
                id: d.id,
                text: d.text.clone(),
                line: truncate(line.unwrap_or_default()),
                time: dm_time_label(&at, now, tz, self.display.clock),
            };
            let of = boxes.entry(d.key.clone()).or_insert_with(|| SavedBox {
                label: String::new(),
                a11y: String::new(),
                items: Vec::new(),
            });
            of.items.push(entry);
        }
        for of in boxes.values_mut() {
            let n = of.items.len();
            let s = if n == 1 { "" } else { "s" };
            of.label = format!("{n} draft{s}");
            of.a11y = format!("{n} draft{s}, saved");
        }
        Arc::new(boxes)
    }
}

/// Writes the list into a rebuilt cache that lacks it. No swap or delete runs before this is
/// done: a new row could take the id of one not written back.
pub(crate) fn write_lost<S>(ctx: &Ctx<S>) -> slack_store::Result<()> {
    let mut m = ctx.model.lock().unwrap();
    if m.saved.lost {
        let written = ctx
            .store
            .lock()
            .unwrap()
            .restore_saved_drafts(&m.saved.list);
        written.inspect_err(|e| ctx.disk.failed(e))?;
        m.saved.lost = false;
    }
    Ok(())
}

/// Reads the list again after a write.
fn reload<S>(ctx: &Ctx<S>) {
    let list = ctx.store.lock().unwrap().saved_drafts();
    if let Ok(list) = list {
        ctx.model.lock().unwrap().set_saved_drafts(list);
    }
}

pub(crate) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: SavedDraftCommand) {
    match cmd {
        SavedDraftCommand::Swap { key, text, open } => swap(ctx, &key, &text, open),
        SavedDraftCommand::Delete { id } => {
            let deleted =
                write_lost(ctx).and_then(|()| ctx.store.lock().unwrap().delete_saved_draft(id));
            match deleted {
                Ok(()) => {
                    reload(ctx);
                    ctx.publish();
                }
                Err(e) => ctx.fail(e.into()),
            }
        }
        // [`crate::Core::send`] took it.
        SavedDraftCommand::Reverted { .. } => {}
    }
}

fn swap<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str, text: &str, open: Option<i64>) {
    match write_lost(ctx).and_then(|()| crate::drafts::swap(ctx, key, text, open)) {
        Ok(taken) => {
            reload(ctx);
            if let Some(taken) = taken {
                ctx.model.lock().unwrap().set_draft(key, &taken);
            }
            ctx.publish();
        }
        Err(e) => {
            ctx.disk.failed(&e);
            ctx.model.lock().unwrap().saved.revert(key, open, text);
            let why = if open.is_some() {
                NOT_OPENED
            } else {
                NOT_SAVED
            };
            ctx.toast(why, None);
            ctx.publish();
        }
    }
}
