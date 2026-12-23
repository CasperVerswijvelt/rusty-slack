//! App dialogs, web-only. Shapes in the docs reference, "Views (app dialogs)". A submit and a
//! close go out once, as the actions of `apps.rs` do; [`Client::view_get`] is a read.

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::types::{SubmitReply, View, ViewClose, ViewSubmit};

impl Client {
    /// `views.get`.
    pub async fn view_get(&self, id: &str) -> Result<View> {
        let reply: Value = self.call("views.get", &[("view_id", id)]).await?;
        reply
            .get("view")
            .and_then(View::from_value)
            .ok_or_else(|| not_read("no view in the reply"))
    }

    /// `views.submit`: the app's answer. An answer not known here is an `Err` that may have run.
    pub async fn view_submit(&self, s: &ViewSubmit) -> Result<SubmitReply> {
        let params = [
            ("client_token", s.client_token.0.as_str()),
            ("view_id", s.view_id.as_str()),
            ("state", s.state.0.as_str()),
        ];
        let (body, error) = self.send_once("views.submit", &params).await?.into_parts();
        let body = serde_json::from_slice::<Value>(&body);
        if let Some(errors) = body.as_ref().ok().and_then(SubmitReply::errors) {
            return Ok(errors);
        }
        match error {
            Some(e) => Err(e),
            None => SubmitReply::from_ok(&body?)
                .ok_or_else(|| not_read("unknown answer to a dialog submit")),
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

/// A fixed text: the reply can hold what was typed.
fn not_read(what: &str) -> crate::Error {
    <serde_json::Error as serde::de::Error>::custom(what).into()
}
