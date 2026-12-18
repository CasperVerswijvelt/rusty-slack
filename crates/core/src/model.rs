//! In-memory state behind the view, and name lookup from it.

use crate::mrkdwn::NameLookup;
use crate::sync::{Status, ViewState};
use crate::view::{ChannelKind, message_rows, sidebar};
use slack_store::{ConversationRecord, MessageRecord, UserRecord};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Model {
    pub workspace_name: String,
    pub status: Status,
    pub convs: Vec<ConversationRecord>,
    pub users: HashMap<String, UserRecord>,
    pub selected: Option<String>,
    /// Messages of the selected conversation, oldest first.
    pub messages: Vec<MessageRecord>,
}

impl Model {
    pub fn view(&self, tz: chrono_tz::Tz) -> ViewState {
        let names = Names::new(&self.users, &self.convs);
        let sections = sidebar(&self.convs, &names);
        let channel_title = self
            .selected
            .as_deref()
            .and_then(|id| sections.iter().flat_map(|s| &s.rows).find(|r| r.id == id))
            .map(|r| match r.kind {
                ChannelKind::Channel | ChannelKind::PrivateChannel => format!("#{}", r.name),
                ChannelKind::Im | ChannelKind::Mpim => r.name.clone(),
            })
            .unwrap_or_default();
        ViewState {
            status: self.status.clone(),
            workspace_name: self.workspace_name.clone(),
            sections,
            selected: self.selected.clone(),
            channel_title,
            messages: message_rows(&self.messages, &names, tz),
        }
    }
}

/// Names from cached users and conversations. A user shows as display name,
/// then real name, then handle; `None` when nothing is known.
pub(crate) struct Names<'a> {
    users: &'a HashMap<String, UserRecord>,
    channels: HashMap<&'a str, &'a str>,
}

impl<'a> Names<'a> {
    pub fn new(users: &'a HashMap<String, UserRecord>, convs: &'a [ConversationRecord]) -> Self {
        let channels = convs
            .iter()
            .filter(|c| !c.name.is_empty())
            .map(|c| (c.id.as_str(), c.name.as_str()))
            .collect();
        Self { users, channels }
    }
}

impl NameLookup for Names<'_> {
    fn user(&self, id: &str) -> Option<String> {
        let u = self.users.get(id)?;
        [&u.display_name, &u.real_name, &u.name]
            .into_iter()
            .find(|s| !s.is_empty())
            .cloned()
    }
    fn channel(&self, id: &str) -> Option<String> {
        self.channels.get(id).map(|s| s.to_string())
    }
}
