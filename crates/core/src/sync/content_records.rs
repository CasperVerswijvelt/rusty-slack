//! Records of attachments and blocks from the API types. Image URLs on Slack hosts lose the
//! `t` file token query parameter like every stored media URL; other hosts' URLs stay whole
//! (their `t` is theirs).

use super::element_records::element_record;
use super::users::{drop_token as drop_slack_token, file_record};
use slack_api::{
    Attachment, Block, BlockImage, BlockText, ContextElement, Table, TableAlign, TableCell,
};
use slack_store::{
    AttachmentFieldRecord, AttachmentRecord, BlockImageRecord, BlockRecord, BlockTextRecord,
    ContextElementRecord, TableAlignRecord, TableCellRecord, TableColumnRecord, TableRecord,
};

/// `u` without Slack's file token when it is a Slack URL.
pub(crate) fn drop_token(u: String) -> String {
    let slack = url::Url::parse(&u)
        .ok()
        .and_then(|p| p.host_str().map(slack_api::is_media_host))
        .unwrap_or(false);
    if slack { drop_slack_token(u) } else { u }
}

pub(crate) fn attachment_records(list: Option<Vec<Attachment>>) -> Vec<AttachmentRecord> {
    list.into_iter().flatten().map(attachment_record).collect()
}

pub(crate) fn block_records(list: Option<Vec<Block>>) -> Vec<BlockRecord> {
    list.into_iter().flatten().map(block_record).collect()
}

fn attachment_record(a: Attachment) -> AttachmentRecord {
    let url = |u: Option<String>| u.map(drop_token);
    AttachmentRecord {
        id: a.id,
        fallback: a.fallback,
        pretext: a.pretext,
        title: a.title,
        title_link: a.title_link,
        text: a.text,
        footer: a.footer,
        footer_icon: url(a.footer_icon),
        ts: a.ts,
        color: a.color,
        from_url: a.from_url,
        original_url: a.original_url,
        service_name: a.service_name,
        service_icon: url(a.service_icon),
        author_name: a.author_name,
        author_icon: url(a.author_icon),
        author_link: a.author_link,
        author_id: a.author_id,
        image_url: url(a.image_url),
        image_width: a.image_width,
        image_height: a.image_height,
        thumb_url: url(a.thumb_url),
        thumb_width: a.thumb_width,
        thumb_height: a.thumb_height,
        fields: a
            .fields
            .into_iter()
            .map(|f| AttachmentFieldRecord {
                title: f.title,
                value: f.value,
                short: f.short,
            })
            .collect(),
        is_share: a.is_share,
        is_msg_unfurl: a.is_msg_unfurl,
        is_reply_unfurl: a.is_reply_unfurl,
        channel_id: a.channel_id,
        channel_name: a.channel_name,
        message_blocks: a.message_blocks.into_iter().map(block_record).collect(),
        bot_id: a.bot_id,
        app_id: a.app_id,
        callback_id: a.callback_id,
        blocks: a.blocks.into_iter().map(block_record).collect(),
        files: a.files.into_iter().map(file_record).collect(),
    }
}

pub(super) fn text(t: BlockText) -> BlockTextRecord {
    BlockTextRecord {
        text: t.text,
        mrkdwn: t.mrkdwn,
        emoji: t.emoji,
    }
}

fn image(i: BlockImage) -> BlockImageRecord {
    BlockImageRecord {
        url: drop_token(i.url),
        alt: i.alt,
    }
}

fn block_record(b: Block) -> BlockRecord {
    match b {
        Block::Section {
            text: t,
            fields,
            accessory_image,
            accessory,
        } => BlockRecord::Section {
            text: t.map(text),
            fields: fields.into_iter().map(text).collect(),
            accessory_image: accessory_image.map(image),
            accessory: accessory.map(element_record),
        },
        Block::Actions { elements } => BlockRecord::Actions {
            elements: elements.into_iter().map(element_record).collect(),
        },
        Block::Header { text: t } => BlockRecord::Header { text: text(t) },
        Block::Context { elements } => BlockRecord::Context {
            elements: elements
                .into_iter()
                .map(|e| match e {
                    ContextElement::Image { url, alt } => ContextElementRecord::Image {
                        url: drop_token(url),
                        alt,
                    },
                    ContextElement::Text(t) => ContextElementRecord::Text(text(t)),
                })
                .collect(),
        },
        Block::Divider => BlockRecord::Divider,
        Block::Markdown(t) => BlockRecord::Markdown(t),
        Block::Table(t) => BlockRecord::Table(Box::new(table_record(*t))),
        Block::Image {
            url,
            alt,
            title,
            width,
            height,
        } => BlockRecord::Image {
            url: drop_token(url),
            alt,
            title: title.map(text),
            width,
            height,
        },
        Block::RichText(b) => {
            serde_json::to_value(b).map_or(BlockRecord::Other, BlockRecord::RichText)
        }
        Block::Other => BlockRecord::Other,
    }
}

fn table_record(t: Table) -> TableRecord {
    let cell = |c| match c {
        TableCell::Text(t) => TableCellRecord::Text(t),
        TableCell::Mrkdwn(t) => TableCellRecord::Mrkdwn(t),
        TableCell::Rich(b) => serde_json::to_value(b).map_or_else(
            |_| TableCellRecord::Text(String::new()),
            TableCellRecord::Rich,
        ),
    };
    let columns = t.columns.into_iter().map(|c| TableColumnRecord {
        align: match c.align {
            TableAlign::Left => TableAlignRecord::Left,
            TableAlign::Center => TableAlignRecord::Center,
            TableAlign::Right => TableAlignRecord::Right,
        },
        wrapped: c.wrapped,
    });
    TableRecord {
        words: t.words,
        caption: t.caption,
        columns: columns.collect(),
        rows: (t.rows.into_iter())
            .map(|r| r.into_iter().map(cell).collect())
            .collect(),
        row_header: t.row_header,
    }
}
