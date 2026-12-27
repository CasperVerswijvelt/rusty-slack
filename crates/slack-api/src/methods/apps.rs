//! Using the controls of app messages and dialogs, all web-only. Shapes in the docs reference,
//! "App actions and dialogs". An action goes out once, whatever the answer:
//! [`crate::Error::may_have_run`] tells whether the app may have got it. A search is a read and
//! is retried after a rate limit like any other.

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::types::{
    AppRef, AttachmentAction, AttachmentSuggestions, BlockAction, BlockSuggestions, OptionGroup,
    suggested,
};

impl Client {
    /// `blocks.actions`. The app answers over the gateway: an edited, deleted or new message,
    /// or a dialog.
    pub async fn block_action(&self, a: &BlockAction) -> Result<()> {
        let container = a.container.to_json();
        let actions = format!("[{}]", a.action.0);
        let mut params = vec![
            ("service_id", a.app.bot_id.as_str()),
            ("service_team_id", a.app.team_id.as_str()),
            ("actions", actions.as_str()),
            ("container", container.as_str()),
            ("client_token", a.client_token.0.as_str()),
            ("state", a.state.0.as_str()),
        ];
        push_app(&mut params, &a.app);
        self.act("blocks.actions", &params).await
    }

    /// `blocks.suggestions`: the options an app has for the typed text.
    pub async fn block_suggestions(&self, s: &BlockSuggestions) -> Result<Vec<OptionGroup>> {
        let container = s.container.to_json();
        let mut params = vec![
            ("service_id", s.app.bot_id.as_str()),
            ("service_team_id", s.app.team_id.as_str()),
            ("container", container.as_str()),
            ("block_id", s.block_id.as_str()),
            ("action_id", s.action_id.as_str()),
            ("value", s.query.0.as_str()),
        ];
        push_app(&mut params, &s.app);
        let read = |v: &Value| suggested(v, "label");
        self.call_with("blocks.suggestions", &params, read).await
    }

    /// `chat.attachmentAction`: a legacy attachment button or menu.
    pub async fn attachment_action(&self, a: &AttachmentAction) -> Result<()> {
        let mut params = vec![
            ("payload", a.payload.0.as_str()),
            ("service_id", a.bot_id.as_str()),
            ("client_token", a.client_token.0.as_str()),
        ];
        if let Some(user) = &a.bot_user_id {
            params.push(("bot_user_id", user));
        }
        if let Some(app) = &a.app_id {
            params.push(("app_id", app));
        }
        self.act("chat.attachmentAction", &params).await
    }

    /// `chat.attachmentSuggestion`: as [`Self::block_suggestions`], for a legacy menu.
    pub async fn attachment_suggestions(
        &self,
        s: &AttachmentSuggestions,
    ) -> Result<Vec<OptionGroup>> {
        let params = [
            ("service_id", s.bot_id.as_str()),
            ("payload", s.payload.0.as_str()),
        ];
        let read = |v: &Value| suggested(v, "text");
        self.call_with("chat.attachmentSuggestion", &params, read)
            .await
    }

    /// One action, never repeated; its reply carries nothing past `ok`.
    pub(super) async fn act(&self, method: &str, params: &[(&str, &str)]) -> Result<()> {
        self.send_once(method, params)
            .await?
            .read::<serde::de::IgnoredAny>()
            .map(drop)
    }
}

fn push_app<'a>(params: &mut Vec<(&str, &'a str)>, app: &'a AppRef) {
    if let Some(id) = &app.app_id {
        params.push(("app_id", id));
    }
    if let Some(id) = &app.function_execution_id {
        params.push(("function_execution_id", id));
    }
}
