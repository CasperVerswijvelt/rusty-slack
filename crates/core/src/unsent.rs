//! What a composer holds that no draft does, kept in the cache's `unsent` table (kept over a
//! version change, like drafts) and gone with the cache at sign-out.

pub(crate) mod files;

use crate::channels::{PersonRow, person_row};
use crate::drafts::Unsaved;
use crate::model::Model;
use crate::richtext::Doc;
use crate::sync::Ctx;
use crate::uploads::NEW_MESSAGE_KEY;
use serde::{Deserialize, Serialize};
use slack_api::Gif;
use slack_store::Store;
use std::sync::Arc;

/// The name of the New message pane's Send; a composer's GIFs are under [`GIFS`] and its key.
pub(crate) const NEW_MESSAGE: &str = NEW_MESSAGE_KEY;
const GIFS: &str = "gifs:";

#[derive(Serialize, Deserialize)]
struct SavedMessage {
    users: Vec<String>,
    /// The document's draft text.
    text: String,
}

#[derive(Serialize, Deserialize)]
struct SavedGifs {
    /// When the last one was added, for the Drafts list.
    at: i64,
    gifs: Vec<Gif>,
}

/// The New message pane's Send whose conversation had not opened when the app quit: the pane
/// opens with both again, and nothing is sent by itself. Both empty: the pane has only files.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptNewMessage {
    pub people: Vec<PersonRow>,
    pub doc: Doc,
}

/// The stored form of the New message pane's people and text; `None` when it cannot be written.
/// Empty when there is neither: nothing is kept.
pub(crate) fn message_value(users: &[String], doc: &Doc) -> Option<String> {
    if users.is_empty() && doc.is_empty() {
        return Some(String::new());
    }
    serde_json::to_string(&SavedMessage {
        users: users.to_vec(),
        text: doc.to_draft(),
    })
    .ok()
}

pub(crate) fn write_message(store: &Store, value: &str) -> slack_store::Result<()> {
    store.set_unsent(NEW_MESSAGE, (!value.is_empty()).then_some(value))
}

/// The name of the GIFs composer `key` holds.
pub(crate) fn gifs_name(key: &str) -> String {
    format!("{GIFS}{key}")
}

/// Runs `write`; it takes over what is kept under each name of `moved`, which goes with it in one
/// transaction: a quit leaves that in one place, never in both.
pub(crate) fn moving<T>(
    store: &Store,
    moved: &[String],
    write: impl FnOnce() -> slack_store::Result<T>,
) -> slack_store::Result<T> {
    store.in_one_write(|| {
        let out = write()?;
        for name in moved {
            store.set_unsent(name, None)?;
        }
        Ok(out)
    })
}

/// Writes the New message pane's people and text still waiting, if any.
pub(crate) fn write_waiting<S>(ctx: &Ctx<S>) {
    let _disk = ctx.unsaved().lock_disk();
    if !ctx.signed_out() {
        // The store tries a refused one again.
        let _ = ctx.unsaved().write_new_message(&ctx.store.lock().unwrap());
    }
}

/// The restored pane changed: written after the pause a draft waits, at once when emptied.
pub(crate) fn edited<S: Send + Sync + 'static>(ctx: &Arc<Ctx<S>>, emptied: bool) {
    if emptied {
        return write_waiting(ctx);
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(crate::drafts::DEBOUNCE).await;
        write_waiting(&ctx);
    });
}

/// Writes the New message Send that just reached the core.
pub(crate) fn keep_new_message<S>(ctx: &Ctx<S>) {
    {
        let _disk = ctx.unsaved().lock_disk();
        // The store tries a refused one again.
        let _ = ctx.unsaved().write_new_message(&ctx.store.lock().unwrap());
    }
    ctx.model.lock().unwrap().kept_new_message = None;
}

/// The New message Send is in a draft or the outbox now, back in its pane, or given up.
pub(crate) fn drop_new_message<S>(ctx: &Ctx<S>) {
    {
        let _disk = ctx.unsaved().lock_disk();
        ctx.unsaved().forget_new_message();
        delete_new_message(&ctx.store.lock().unwrap());
    }
    let shown = ctx.model.lock().unwrap().kept_new_message.take();
    if shown.is_some() {
        ctx.publish();
    }
}

pub(crate) fn delete_new_message(store: &Store) {
    let _ = store.set_unsent(NEW_MESSAGE, None);
}

/// Writes the GIFs composer `key` holds now.
pub(crate) fn keep_gifs<S>(ctx: &Ctx<S>, key: &str) {
    let m = ctx.model.lock().unwrap();
    write_gifs(&m, &ctx.store.lock().unwrap(), key);
}

/// [`keep_gifs`] with the model and the store at hand.
pub(crate) fn write_gifs(m: &Model, store: &Store, key: &str) {
    let saved = {
        let c = m.uploads.composers.get(key).filter(|c| !c.gifs.is_empty());
        c.and_then(|c| {
            serde_json::to_string(&SavedGifs {
                at: c.gifs_at,
                gifs: c.gifs.iter().map(|g| g.tile.gif.clone()).collect(),
            })
            .ok()
        })
    };
    let _ = store.set_unsent(&gifs_name(key), saved.as_deref());
}

/// The cache was rebuilt: writes the files and GIFs every composer holds. A New message it lost
/// waits to be written.
pub(crate) fn rewrite(m: &Model, unsaved: &Unsaved, store: &Store) {
    let keys: Vec<&str> = m.uploads.composers.keys().map(String::as_str).collect();
    for key in &keys {
        write_gifs(m, store, key);
    }
    files::write(m, store, &keys, None);
    let rows = store.unsent().unwrap_or_default();
    if rows.iter().all(|(name, _)| name != NEW_MESSAGE) {
        let earlier = m.kept_new_message.as_ref().and_then(|kept| {
            let users: Vec<String> = kept.people.iter().map(|p| p.id.clone()).collect();
            message_value(&users, &kept.doc)
        });
        unsaved.lost_new_message(earlier);
    }
}

/// What an earlier run left, into `m`, whose people are loaded.
pub(crate) fn load(store: &Store, m: &mut Model) {
    for (name, value) in store.loaded(store.unsent()) {
        if let Some(key) = name.strip_prefix(GIFS) {
            let Ok(saved) = serde_json::from_str::<SavedGifs>(&value) else {
                continue;
            };
            for tile in crate::gifs::tiles(saved.gifs) {
                m.uploads.add_gif(key, tile);
            }
            if let Some(c) = m.uploads.composers.get_mut(key) {
                c.gifs_at = saved.at;
            }
        } else if let Some(key) = name.strip_prefix(files::FILES) {
            files::load(m, key, &value);
        } else if name == NEW_MESSAGE
            && let Ok(saved) = serde_json::from_str::<SavedMessage>(&value)
        {
            for u in store.users(&saved.users).unwrap_or_default() {
                m.users.insert(u.id.clone(), u);
            }
            let person = |id: &String| match m.users.get(id) {
                Some(u) => person_row(u, None, m.display.names, None),
                None => PersonRow {
                    id: id.clone(),
                    name: id.clone(),
                    second_name: String::new(),
                    title: String::new(),
                    avatar: None,
                    presence: None,
                    status: None,
                },
            };
            m.kept_new_message = Some(Arc::new(KeptNewMessage {
                people: saved.users.iter().map(person).collect(),
                doc: Doc::from_draft(&saved.text),
            }));
        }
    }
}
