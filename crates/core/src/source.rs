//! Where data comes from: a signed-in session or generated demo data.

use slack_api::{AuthTest, Client, Counts, HistoryPage, Result, User, UserBoot};
use slack_auth::StoredSession;
use std::future::Future;

/// The Slack read calls sync needs. Implemented for [`slack_api::Client`];
/// tests implement it with a fake. Implementors may write `async fn`.
pub trait SlackSource: Send + Sync {
    fn auth_test(&self) -> impl Future<Output = Result<AuthTest>> + Send;
    fn user_boot(&self) -> impl Future<Output = Result<UserBoot>> + Send;
    fn counts(&self) -> impl Future<Output = Result<Counts>> + Send;
    fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<HistoryPage>> + Send;
    fn user_info(&self, user: &str) -> impl Future<Output = Result<User>> + Send;
}

impl SlackSource for Client {
    fn auth_test(&self) -> impl Future<Output = Result<AuthTest>> + Send {
        Client::auth_test(self)
    }
    fn user_boot(&self) -> impl Future<Output = Result<UserBoot>> + Send {
        Client::user_boot(self)
    }
    fn counts(&self) -> impl Future<Output = Result<Counts>> + Send {
        Client::counts(self)
    }
    fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<HistoryPage>> + Send {
        Client::conversation_history(self, channel, limit, cursor)
    }
    fn user_info(&self, user: &str) -> impl Future<Output = Result<User>> + Send {
        Client::user_info(self, user)
    }
}

/// What [`crate::Core::start`] runs on.
pub enum Source {
    Session(StoredSession),
    /// Generated data: no account, no network, no cache file.
    Demo,
}
