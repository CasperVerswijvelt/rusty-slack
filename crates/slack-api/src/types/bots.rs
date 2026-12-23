//! What a message says about its bot, `bots.info`, and a press of a bot message's button.

use serde_json::Value;

use super::ElementValue;
use super::value::str_at;

/// The avatar a bot message shows: `icons` (chosen for the message) before the app's own in
/// `bot_profile.icons`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageIcons {
    /// An emoji's `:name:`.
    pub emoji: Option<String>,
    /// An image's URL.
    pub image: Option<String>,
}

impl MessageIcons {
    pub(super) fn read(icons: Option<&Value>, profile: Option<&Value>) -> Self {
        let own = profile.and_then(|p| p.get("icons"));
        Self {
            emoji: icons.and_then(|v| str_at(v, "emoji")),
            image: icons
                .and_then(icon_image)
                .or_else(|| own.and_then(icon_image)),
        }
    }
}

fn icon_image(icons: &Value) -> Option<String> {
    ["image_72", "image_64", "image_48", "image_36"]
        .iter()
        .find_map(|k| str_at(icons, k))
}

/// A press of an [`super::Element::Button`] on an ephemeral message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonPress {
    pub channel: String,
    pub ts: String,
    pub attachment_id: i64,
    pub bot_id: String,
    pub app_id: Option<String>,
    pub team_id: String,
    /// The button as received with its `block_id`, as JSON.
    pub action: ElementValue,
    pub client_token: String,
}

/// An app's bot (`bots.info`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bot {
    pub name: Option<String>,
    pub app_id: Option<String>,
    pub image: Option<String>,
}

impl Bot {
    pub(crate) fn from_value(v: &Value) -> Self {
        Self {
            name: str_at(v, "name"),
            app_id: str_at(v, "app_id"),
            image: v.get("icons").and_then(icon_image),
        }
    }
}
