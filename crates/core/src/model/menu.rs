//! `Model` methods: the open menu of an app's control.

use super::*;
use crate::channels::name_rank;
use crate::display::{NameForm, second_name};
use crate::interact::menu::{OpenMenu, RowLead};
use crate::interact::options::{Fetch, IdRow, MenuViewKey, Target};
use crate::interact::uses::drawn;
use crate::interact::{ControlId, Held, Place, Stamp, app_ref, message_controls};
use crate::jump::JumpKind;
use crate::view::ChannelKind;
use slack_api::AppRef;
use slack_store::{ConversationFilterRecord, SelectSourceRecord};

/// The most people, channels or conversations a menu lists from what the app has.
const MENU_LIMIT: usize = 50;

/// The rows whose names fit `query`, best first, then by `order` and label.
fn ranked(
    rows: impl Iterator<Item = (IdRow, usize)>,
    query: &str,
    names: impl Fn(&IdRow) -> Vec<String>,
) -> Vec<IdRow> {
    let q = query.trim().to_lowercase();
    let mut hits: Vec<_> = rows
        .filter_map(|(r, order)| {
            let names = names(&r);
            let rank = name_rank(names.iter().map(String::as_str), &q)?;
            Some((rank, order, r.label.to_lowercase(), r))
        })
        .collect();
    hits.sort_by(|a, b| (a.0, a.1, &a.2, &a.3.id).cmp(&(b.0, b.1, &b.2, &b.3.id)));
    hits.truncate(MENU_LIMIT);
    hits.into_iter().map(|h| h.3).collect()
}

fn person(u: &UserRecord, form: NameForm) -> IdRow {
    let name = form.of(u).to_string();
    IdRow {
        id: u.id.clone(),
        detail: Some(second_name(u, &name).to_string()).filter(|r| !r.is_empty()),
        lead: RowLead {
            kind: JumpKind::Dm,
            avatar: u.avatar_url.clone().map(MediaKey),
            tile: crate::view::initial(&name),
        },
        label: name,
    }
}

/// Bots and closed accounts are not offered; you are.
fn offered(u: &UserRecord) -> bool {
    !u.is_bot && !u.deleted
}

fn conversation(c: &ConversationRecord, names: &Names<'_>) -> IdRow {
    let r = channel_row(c, names);
    IdRow {
        id: r.id.clone(),
        detail: Some(r.second_name.clone()).filter(|n| !n.is_empty() && *n != r.name),
        lead: RowLead {
            kind: match r.kind {
                ChannelKind::Channel => JumpKind::Channel,
                ChannelKind::PrivateChannel => JumpKind::PrivateChannel,
                ChannelKind::Im => JumpKind::Dm,
                ChannelKind::Mpim => JumpKind::GroupDm,
            },
            avatar: r.avatar.clone(),
            tile: r.tile_label(),
        },
        label: r.name,
    }
}

/// Whether a conversations menu with this filter lists the team's public channels.
pub(crate) fn takes_public(filter: Option<&ConversationFilterRecord>) -> bool {
    filter.is_none_or(|f| f.include.is_empty() || f.include.iter().any(|k| k == "public"))
}

fn fits(c: &ConversationRecord, f: Option<&ConversationFilterRecord>, names: &Names<'_>) -> bool {
    let Some(f) = f else { return true };
    let kind = match c.kind {
        ConversationKind::Channel if c.is_private => "private",
        ConversationKind::Channel => "public",
        ConversationKind::Im => "im",
        ConversationKind::Mpim => "mpim",
    };
    let bot = c.dm_peer.as_deref().is_some_and(|p| names.is_bot(p));
    // Which conversations are shared with others is not known here: `exclude_external` is not
    // applied.
    (f.include.is_empty() || f.include.iter().any(|k| k == kind)) && !(f.exclude_bots && bot)
}

impl Model {
    /// The app behind a control of `rec`; its id may only be known from the bot.
    pub fn app_of(&self, rec: &MessageRecord, attachment: Option<i64>) -> Option<AppRef> {
        let mut app = app_ref(rec, attachment, &self.team_key())?;
        if app.app_id.is_none() {
            let bot = self.slash.bots.get(&app.bot_id);
            app.app_id = bot.and_then(|b| b.app_id.clone());
        }
        Some(app)
    }

    /// The control a menu opens on.
    pub fn menu_target(&self, id: &ControlId) -> Option<Target> {
        let Place::Message { conversation, ts } = &id.place else {
            return self.dialogs.menu_target(id, &self.team_key());
        };
        let (rec, element) = self.copies(conversation, ts).find_map(|rec| {
            let mut all = message_controls(rec).into_iter();
            all.find(|(i, _)| i == id).map(|(_, e)| (rec, e))
        })?;
        let held = self.uses.held(rec).and_then(|h| h.get(id)).cloned();
        Some(Target {
            stamp: Stamp::of(element)?,
            element: element.clone(),
            held: held.unwrap_or_else(Held::default),
            app: self.app_of(rec, id.attachment)?,
            rec: Some(rec.clone()),
        })
    }

    /// The control is still there, as the menu shows it.
    fn menu_stands(&self, id: &ControlId, stamp: Stamp) -> bool {
        let Place::Message { conversation, ts } = &id.place else {
            return self.dialogs.stands(id, stamp);
        };
        self.copies(conversation, ts)
            .any(|rec| drawn(rec, id, stamp).is_some())
    }

    /// The open menu, drawn again only when what it shows may have changed.
    pub(super) fn menu_view(&mut self) -> Option<Arc<OpenMenu>> {
        let mut menu = self.uses.menu.take()?;
        if menu.open && !self.menu_stands(&menu.id, menu.stamp) {
            menu.open = false;
        }
        let view = menu.open.then(|| {
            let key = MenuViewKey {
                rev: menu.rev,
                users: self.users.generation,
                names: self.channel_names.1,
                display: self.display_gen,
                channels: (
                    self.channels.generation(),
                    self.channels.open.loading,
                    self.channels.open.error.is_some(),
                ),
            };
            if let Some((k, v)) = &menu.view
                && *k == key
            {
                return v.clone();
            }
            let names = Names::new(
                &self.users,
                &self.convs,
                &self.groups,
                &self.emoji,
                self.self_id.as_deref(),
                self.display,
            );
            let source = menu.select().source.clone();
            let (rows, fetch) =
                self.menu_rows(&source, &menu.query.0, &menu.people, menu.fetch, &names);
            let new = menu.draw(rows, fetch, &names);
            let view = match menu.view.take() {
                Some((_, old)) if *old == new => old,
                _ => Arc::new(new),
            };
            menu.view = Some((key, view.clone()));
            view
        });
        self.uses.menu = Some(menu);
        view
    }

    /// The people, channels or conversations that fit `query`: those the app has first, then
    /// what Slack adds.
    fn menu_rows(
        &self,
        source: &SelectSourceRecord,
        query: &str,
        found: &[UserRecord],
        fetch: Fetch,
        names: &Names<'_>,
    ) -> (Vec<IdRow>, Fetch) {
        use SelectSourceRecord as S;
        let filter = match source {
            S::Static | S::External { .. } => return (Vec::new(), fetch),
            S::Users => {
                let known = self.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]);
                let mut all: HashMap<&str, &UserRecord> =
                    known.iter().map(|u| (u.id.as_str(), u)).collect();
                // Loaded users are the newest.
                all.extend(self.users.values().map(|u| (u.id.as_str(), u)));
                let people = all
                    .values()
                    .filter(|u| offered(u))
                    .map(|u| (person(u, names.form()), 0));
                let mut rows = ranked(people, query, |r| {
                    let u = all[r.id.as_str()];
                    vec![u.display_name.clone(), u.real_name.clone(), u.name.clone()]
                });
                for u in found.iter().filter(|u| offered(u)) {
                    if !rows.iter().any(|r| r.id == u.id) {
                        let u = all.get(u.id.as_str()).copied().unwrap_or(u);
                        rows.push(person(u, names.form()));
                    }
                }
                return (rows, fetch);
            }
            S::Channels => ConversationFilterRecord {
                include: vec!["public".into()],
                ..Default::default()
            },
            S::Conversations { filter } => filter.clone().unwrap_or_default(),
        };
        let filter = Some(&filter);
        let recent = |id: &str| {
            let at = self.recents.iter().position(|r| r == id);
            at.unwrap_or(usize::MAX)
        };
        let both = |r: &IdRow| vec![r.label.clone(), r.detail.clone().unwrap_or_default()];
        let mine = self
            .convs
            .iter()
            .filter(|c| fits(c, filter, names))
            .map(|c| (conversation(c, names), recent(&c.id)));
        let mut rows = ranked(mine, query, both);
        if !takes_public(filter) {
            return (rows, Fetch::Done);
        }
        let others = self.channels.list().unwrap_or_default().iter();
        let others = others
            .filter(|c| !c.is_archived && !c.is_private)
            .filter(|c| !self.convs.iter().any(|mine| mine.id == c.id))
            .map(|c| {
                let lead = RowLead {
                    kind: JumpKind::Channel,
                    avatar: None,
                    tile: crate::view::initial(&c.name),
                };
                let row = IdRow {
                    id: c.id.clone(),
                    label: c.name.clone(),
                    detail: None,
                    lead,
                };
                (row, 0)
            });
        rows.extend(ranked(others, query, both));
        let fetch = if self.channels.open.loading {
            Fetch::Waiting
        } else if self.channels.open.error.is_some() {
            Fetch::Failed
        } else {
            Fetch::Done
        };
        (rows, fetch)
    }
}
