//! App dialogs, web-only. Shapes in the docs reference, "Views (app dialogs)". A submit and a
//! close go out once, as the actions of `apps.rs` do; [`Client::view_get`] is a read.

use serde_json::Value;

use crate::client::Client;
use crate::decode::{at, missing};
use crate::error::Result;
use crate::types::{SubmitReply, View, ViewClose, ViewSubmit};

impl Client {
    /// `views.get`.
    pub async fn view_get(&self, id: &str) -> Result<View> {
        let read = |v: &Value| v.get("view").and_then(View::from_value);
        self.call_for("views.get", &[("view_id", id)], "view", read)
            .await
    }

    /// `views.submit`: the app's answer. An answer not known here is an `Err` that may have run.
    pub async fn view_submit(&self, s: &ViewSubmit) -> Result<SubmitReply> {
        let params = [
            ("client_token", s.client_token.0.as_str()),
            ("view_id", s.view_id.as_str()),
            ("state", s.state.0.as_str()),
        ];
        let (body, error) = self.send_once("views.submit", &params).await?.into_parts();
        if let Some(errors) = SubmitReply::errors(&body) {
            return Ok(errors);
        }
        match error {
            Some(e) => Err(e),
            None => at("views.submit", || SubmitReply::from_ok(&body))
                .ok_or_else(|| missing("views.submit", "known response_action")),
        }
    }

    /// `views.close`: the user closed a dialog, or its whole stack.
    pub async fn view_close(&self, c: &ViewClose) -> Result<()> {
        let mut params = vec![
            ("client_token", c.client_token.0.as_str()),
            ("view_id", c.view_id.as_str()),
        ];
        if let Some(root) = &c.root_id {
            params.push(("root_view_id", root));
        }
        self.act("views.close", &params).await
    }
}
