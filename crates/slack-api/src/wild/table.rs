//! Which reader takes which fixture, and what each cannot do without.

use std::fmt::{Debug, Formatter};

use serde_json::Value;

use crate::decode::Read;
use crate::gateway::{Event, parse_event};
use crate::methods::{by_channel, gif_pref, users_of};
use crate::types::*;

/// `None` when the answer cannot be used at all.
pub(super) type Reader = fn(&Value) -> Option<String>;

/// A reader, and the keys (dotted, list positions left out) that identify an item or the
/// answer: without one of them that item, or the answer, is lost.
pub(super) type Row = (Reader, &'static [&'static str]);

fn show(v: impl Debug) -> Option<String> {
    Some(format!("{v:#?}"))
}

fn read<T: Read + Debug>(v: &Value) -> Option<String> {
    T::read(v).and_then(show)
}

/// The fields of a type whose own `Debug` hides them.
struct Open<'a>(Vec<(&'static str, Box<dyn Debug + 'a>)>);

impl Debug for Open<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("Open");
        for (name, value) in &self.0 {
            s.field(name, value);
        }
        s.finish()
    }
}

macro_rules! open {
    ($v:ident: $($field:ident),* $(; $name:ident = $value:expr)*) => {{
        let mut fields: Vec<(&'static str, Box<dyn Debug + '_>)> = Vec::new();
        $(fields.push((stringify!($field), Box::new(&$v.$field)));)*
        $(fields.push((stringify!($name), Box::new($value)));)*
        Open(fields)
    }};
}

fn view(v: &View) -> Open<'_> {
    let blocks: Vec<_> = v.blocks.iter().map(view_block).collect();
    open!(v: id, root_id, previous_id, app_id, bot_id, app_team_id, title, submit, close,
        clear_on_close, notify_on_close, submit_disabled; blocks = blocks)
}

fn view_block(b: &ViewBlock) -> Box<dyn Debug + '_> {
    match b {
        ViewBlock::Block(b) => Box::new(b),
        ViewBlock::RichText(r) => Box::new(r),
        ViewBlock::Input(i) => {
            let element: Box<dyn Debug> = match &i.element {
                InputElement::Text(t) => Box::new(t),
                InputElement::Control(e) => Box::new(e),
                InputElement::Unsupported => Box::new("unsupported"),
            };
            Box::new(open!(i: block_id, label, hint, optional, dispatch_action;
                element = element))
        }
    }
}

fn event(v: &Value) -> Option<String> {
    match parse_event(v)? {
        Event::Unknown => None,
        Event::ViewOpened(o) => show(open!(o: view_id, root_id, previous_id, client_token,
            timeout, view_type, title, submit, close, app_id, app_team_id, channel;
            view = o.view.as_ref().map(view))),
        Event::ViewUpdated(u) => show(open!(u: view_id, app_id, app_team_id;
            view = u.view.as_ref().map(view))),
        event => show(event),
    }
}

/// Every event of `events.json`; what each needs is written next to it there.
pub(super) const EVENT: Reader = event;

fn full_profile(v: &Value) -> Option<String> {
    let p = FullProfile::from_value(v.get("profile").filter(|p| p.is_object() || p.is_array())?);
    let fields: std::collections::BTreeMap<_, _> = (p.fields.iter())
        .map(|(id, f)| (id, (&f.value, &f.alt)))
        .collect();
    show(
        open!(p: real_name, display_name, title, phone, email, pronouns, start_date,
        status_text, status_emoji, status_expiration, avatar_url; fields = fields),
    )
}

fn submit(v: &Value) -> Option<String> {
    match SubmitReply::errors(v).or_else(|| SubmitReply::from_ok(v))? {
        SubmitReply::Close => show("close"),
        SubmitReply::Clear => show("clear"),
        SubmitReply::Update(v) => show(("update", view(&v))),
        SubmitReply::Push(v) => show(("push", view(&v))),
        SubmitReply::Errors(e) => show(e),
    }
}

fn sent() -> Message {
    Message {
        text: "as sent".into(),
        ..Message::default()
    }
}

const PAGE: Row = (
    |v| {
        let mut page = HistoryPage::read(v)?;
        // `rich_text` has these too: a field lost there is lost once.
        let own = |b: &Block| !matches!(b, Block::RichText(_));
        let blocks = page.messages.iter_mut().filter_map(|m| m.blocks.as_mut());
        blocks.for_each(|b| b.retain(own));
        show(page)
    },
    &[
        "messages",
        "messages.ts",
        "files.id",
        "reactions.name",
        "messages.root.ts",
    ],
);
const CHANNEL: Row = (
    |v| ConversationInfo::from_reply(v).and_then(show),
    &["channel", "channel.id"],
);
const JOINED: Row = (read::<ChannelInfo>, &["channel", "channel.id"]);
const PEOPLE: Row = (
    |v| show(users_of("users/list", v).ok()?),
    &["results", "results.id"],
);
const BOOT: Row = (
    read::<UserBoot>,
    &[
        "self",
        "self.id",
        "team",
        "team.id",
        "channels",
        "channels.id",
        "ims.id",
    ],
);
const COMMANDS: Row = (
    |v| SlashCommand::list_from(v).and_then(show),
    &["commands.name"],
);
const FILES_FOUND: Row = (|v| show(FilePage::read(v, 1, 20)), &["items.id"]);
const COUNTS: Row = (read::<Counts>, &["channels.id", "ims.id", "mpims.id"]);
const SECTIONS: Row = (
    read::<SectionsPage>,
    &["channel_sections.channel_section_id"],
);
const SAVED: Row = (
    read::<SavedPage>,
    &["saved_items.item_id", "saved_items.ts"],
);
const ACTIVITY: Row = (
    read::<ActivityPage>,
    &[
        "items.key",
        "items.feed_ts",
        "items.item",
        "items.item.type",
    ],
);

/// The reader of each file in `tests/fixtures`.
pub(super) fn fixture(name: &str) -> Option<Row> {
    Some(match name {
        "activity_feed" | "activity_feed_other" => ACTIVITY,
        "app_commands" | "commands_list" => COMMANDS,
        "auth_test" => (read::<AuthTest>, &["user_id", "team_id", "url"]),
        "bookmarks_list" => (|v| Bookmark::list_from(v).and_then(show), &["bookmarks.id"]),
        "channel_info" | "channel_info_dm" => CHANNEL,
        "compose_messages" | "content_messages" | "history" | "history_files" | "replies" => PAGE,
        "conversations_open" => (
            |v| need_obj(v, "channel").and_then(|c| show(need_str(c, "id")?)),
            &["channel", "channel.id"],
        ),
        "conversations_page1" | "conversations_page2" => (read::<ChannelsPage>, &["channels.id"]),
        "counts" | "counts_real" => COUNTS,
        "edge_users_list_page1" | "edge_users_list_page2" | "edge_users_search" => PEOPLE,
        "elements_message" => (read::<Message>, &["ts"]),
        "emoji_list" => (read::<EmojiList>, &["emoji"]),
        "files_list" => (
            read::<FilesPage>,
            &[
                "files.id",
                "shares.public.C0GENERAL.ts",
                "shares.private.G0PRIV.ts",
            ],
        ),
        "messages_list" => (
            |v| {
                show(
                    by_channel(v)
                        .into_iter()
                        .collect::<std::collections::BTreeMap<_, _>>(),
                )
            },
            &["messages.ts", "reactions.name"],
        ),
        "ok" => (|_| show("ok"), &[]),
        "pins_list" => (
            |v| PinnedItem::list_from(v).and_then(show),
            &["items.message", "items.message.ts"],
        ),
        "post_message" => (|v| show(PostedMessage::read(v, "C0SENT", sent())), &[]),
        "saved_item" => (
            |v| show(SavedItem::added(v, "C0SENT", "1700000000.000100", None)),
            &["item", "item.item_id", "item.ts"],
        ),
        "saved_page1" | "saved_page2" => SAVED,
        "search_files" => (|v| show(FilePage::read_files(v, 1, 20)), &["matches.id"]),
        "search_messages" => (
            read::<SearchPage>,
            &["matches.ts", "matches.channel", "matches.channel.id"],
        ),
        "search_modules_files" | "search_modules_files_empty" => FILES_FOUND,
        "sections_page1" | "sections_page2" | "sections_real" => SECTIONS,
        "threads_view" => (
            read::<ThreadsView>,
            &[
                "root_msg",
                "root_msg.ts",
                "root_msg.channel",
                "latest_replies.ts",
                "unread_replies.ts",
            ],
        ),
        "user_boot" | "user_boot_enterprise" | "user_boot_prefs" | "user_boot_real" => BOOT,
        "user_info" | "user_info_status" => (
            |v| need_obj(v, "user").and_then(User::read).and_then(show),
            &["user", "user.id"],
        ),
        "usergroups_list" => (
            |v| UserGroup::list_from(v).and_then(show),
            &["usergroups.id"],
        ),
        "view" => (|v| show(view(&View::from_value(v)?)), &["id"]),
        _ => return None,
    })
}

/// The lists of an answer that take the place of what is cached. An unreadable one has to fail
/// the answer; so has a missing one that the answer needs.
pub(super) fn replaces(name: &str) -> &'static [&'static str] {
    match name {
        "compose_messages" | "content_messages" | "history" | "history_files" | "replies" => {
            &["messages"]
        }
        "user_boot" | "user_boot_enterprise" | "user_boot_prefs" | "user_boot_real" => {
            &["channels", "ims"]
        }
        "counts" | "counts_real" => &["channels", "ims", "mpims"],
        "emoji_list" => &["emoji"],
        "sections_page1" | "sections_page2" | "sections_real" => &["channel_sections"],
        "stars.list" | "pins_list" => &["items"],
        "saved_page1" | "saved_page2" => &["saved_items"],
        "activity_feed" | "activity_feed_other" => &["items"],
        "threads_view" => &["threads"],
        "bookmarks_list" => &["bookmarks"],
        "chat.scheduledMessages.list" => &["scheduled_messages"],
        "usergroups_list" => &["usergroups"],
        "app_commands" | "commands_list" => &["commands"],
        _ => &[],
    }
}

/// The reader of each reply in `methods.json`.
pub(super) fn method(name: &str) -> Option<Row> {
    Some(match name {
        "bookmarks.add" | "bookmarks.edit" => (
            |v| show(v.get("bookmark").and_then(Bookmark::from_value)),
            &["bookmark", "bookmark.id"],
        ),
        "bots.info" => (
            |v| need_obj(v, "bot").map(Bot::from_value).and_then(show),
            &["bot"],
        ),
        "chat.meMessage" | "chat.shareMessage" => {
            (|v| show(ts_at(v, "ts").unwrap_or_default()), &[])
        }
        "chat.scheduleMessage" => (
            |v| show(ScheduledMessage::from_schedule(v, "C0SENT", 1, "as sent")),
            &[],
        ),
        "chat.scheduledMessages.list" => (
            |v| ScheduledMessage::page_from(v).and_then(show),
            &[
                "scheduled_messages.id",
                "scheduled_messages.channel_id",
                "scheduled_messages.post_at",
            ],
        ),
        "conversations.info" => CHANNEL,
        "conversations.create" | "conversations.join" => JOINED,
        "conversations.members" => (|v| show((strs_at(v, "members"), next_cursor(v))), &[]),
        "conversations.rename" => (
            |v| show(v.get("channel").and_then(|c| str_at(c, "name"))),
            &["channel"],
        ),
        "dnd.info" | "dnd.setSnooze" => (|v| show(DndInfo::from_status(v)), &[]),
        "files.completeUploadExternal" => (
            |v| show(CompletedUpload::from_json(v, Some("C0GENERAL"))),
            &["files.id"],
        ),
        "files.getUploadURLExternal" => (
            |v| UploadSlot::read(v).and_then(|s| show((s.upload_url, s.file_id))),
            &["upload_url", "file_id"],
        ),
        "files.info" => (
            |v| FileInfo::read(v).and_then(|f| show(f.0)),
            &["file", "file.id", "ts"],
        ),
        "team.profile.get" => (
            |v| {
                need_obj(v, "profile")
                    .map(TeamProfile::from_value)
                    .and_then(show)
            },
            &["profile", "fields.id", "sections.id"],
        ),
        "users.lookupByEmail" => (
            |v| need_obj(v, "user").and_then(User::read).and_then(show),
            &["user", "user.id"],
        ),
        "usergroups.users.list" => (|v| show(strs_at(v, "users")), &[]),
        "users.getPresence" => (
            |v| OwnPresence::from_reply(v).and_then(show),
            &["presence", "manual_away"],
        ),
        "users.prefs.get" => (|v| show(v.get("prefs").and_then(Value::as_object)), &[]),
        "users.profile.get" | "users.profile.set" => (full_profile, &["profile"]),
        "views.get" => (
            |v| {
                v.get("view")
                    .and_then(View::from_value)
                    .and_then(|v| show(view(&v)))
            },
            &["view", "view.id"],
        ),
        // Not documented: the shapes below are what the web client was seen to read.
        "blocks.suggestions" => (|v| show(suggested(v, "label")), &[]),
        "chat.attachmentSuggestion" => (|v| show(suggested(v, "text")), &[]),
        "chat.command" => (|v| show(str_at(v, "response")), &[]),
        "client.extras" => (|v| gif_pref(v, "T0EXAMPLE").and_then(show), &["team_prefs"]),
        "enterprise.prefs.get" => (
            |v| {
                show(
                    v.get("locked_prefs")
                        .is_some_and(|p| bool_at(p, "allow_native_gif_picker")),
                )
            },
            &[],
        ),
        "files.share" => (|v| show(ts_at(v, "file_msg_ts").unwrap_or_default()), &[]),
        "gif.featured" | "gif.search" => (
            |v| Gif::list_from(v).and_then(show),
            &[
                "gifs",
                "gifs.media_formats",
                "gifs.media_formats.tinygif",
                "tinygif.url",
            ],
        ),
        "permissions.info" => (|v| show(strs_at(v, "allowed")), &[]),
        "stars.list" => (read::<StarsPage>, &["items.type", "items.channel"]),
        "users.channelSections.create" => (
            |v| need_str(v, "channel_section_id").and_then(show),
            &["channel_section_id"],
        ),
        "views.submit push" | "views.submit errors" => {
            (submit, &["response_action", "view", "view.id", "errors"])
        }
        _ => return None,
    })
}
