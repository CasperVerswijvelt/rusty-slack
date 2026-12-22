//! Records of attachments and blocks from the API types. Image and control URLs on Slack hosts lose the
//! `t` file token query parameter like every stored media URL; other hosts' URLs stay whole
//! (their `t` is theirs).

use super::users::drop_token as drop_slack_token;
use slack_api::{
    Attachment, Block, BlockImage, BlockText, Confirm, ContextElement, Element, ElementOption,
};
use slack_store::{
    AttachmentFieldRecord, AttachmentRecord, BlockImageRecord, BlockRecord, BlockTextRecord,
    ConfirmRecord, ContextElementRecord, ElementOptionRecord, ElementRecord, ElementValue,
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
        blocks: a.blocks.into_iter().map(block_record).collect(),
    }
}

fn text(t: BlockText) -> BlockTextRecord {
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

fn option(o: ElementOption) -> ElementOptionRecord {
    ElementOptionRecord {
        text: text(o.text),
        value: o.value.map(|v| ElementValue(v.0)),
        url: o.url.map(drop_token),
    }
}

fn confirm_record(c: Confirm) -> ConfirmRecord {
    ConfirmRecord {
        title: c.title,
        text: c.text.map(text),
        confirm: c.confirm,
        deny: c.deny,
        style: c.style,
    }
}

fn element_record(e: Element) -> ElementRecord {
    match e {
        Element::Button {
            action_id,
            text,
            value,
            url,
            style,
            confirm,
            // Only an ephemeral message can be pressed, and none is stored.
            raw: _,
        } => ElementRecord::Button {
            action_id,
            text: self::text(text),
            value: value.map(|v| ElementValue(v.0)),
            url: url.map(drop_token),
            style,
            confirm: confirm.map(|c| Box::new(confirm_record(*c))),
        },
        Element::StaticSelect {
            action_id,
            placeholder,
            options,
            initial,
            confirm,
        } => ElementRecord::StaticSelect {
            action_id,
            placeholder: placeholder.map(text),
            options: options.into_iter().map(option).collect(),
            initial: initial.map(option),
            confirm: confirm.map(|c| Box::new(confirm_record(*c))),
        },
        Element::Overflow {
            action_id,
            options,
            confirm,
        } => ElementRecord::Overflow {
            action_id,
            options: options.into_iter().map(option).collect(),
            confirm: confirm.map(|c| Box::new(confirm_record(*c))),
        },
        Element::Unsupported { label } => ElementRecord::Unsupported { label: text(label) },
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
        Block::Actions { block_id, elements } => BlockRecord::Actions {
            block_id,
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
        Block::Other => BlockRecord::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_urls_lose_slacks_file_token() {
        let button = |url: &str| {
            element_record(Element::Button {
                action_id: None,
                text: "Open".into(),
                value: None,
                url: Some(url.into()),
                style: None,
                confirm: None,
                raw: None,
            })
        };
        let url = |e: ElementRecord| match e {
            ElementRecord::Button { url, .. } => url.unwrap(),
            e => panic!("{e:?}"),
        };
        let slack = "https://files.slack.com/a.png?t=xoxe-1";
        assert_eq!(url(button(slack)), "https://files.slack.com/a.png");
        // Another host's `t` is its own.
        let other = "https://grafana.example.com/d?t=5m";
        assert_eq!(url(button(other)), other);
        let o = option(ElementOption {
            text: "File".into(),
            value: None,
            url: Some(slack.into()),
        });
        assert_eq!(o.url.as_deref(), Some("https://files.slack.com/a.png"));
    }
}
