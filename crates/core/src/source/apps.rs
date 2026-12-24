//! The calls for slash commands and the controls and dialogs of apps.

use slack_api::{
    AttachmentAction, AttachmentSuggestions, BlockAction, BlockSuggestions, CommandReply,
    OptionGroup, Result, RichTextBlock, SlashCommand,
};
use std::future::Future;

/// The part of [`super::SlackSource`] for slash commands and apps. A fake that needs none of
/// it writes `impl AppSource for X {}`.
pub trait AppSource: Send + Sync {
    /// `chat.meMessage`; the new message's ts.
    fn me_message(
        &self,
        _channel: &str,
        _text: &str,
    ) -> impl Future<Output = Result<String>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.command` (web-only): arguments as blocks, none when blank.
    fn chat_command(
        &self,
        _channel: &str,
        _command: &str,
        _disp: &str,
        _args: Option<&[RichTextBlock]>,
        _thread_ts: Option<&str>,
        _client_token: &str,
    ) -> impl Future<Output = Result<CommandReply>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `bots.info`.
    fn bot_info(&self, _bot: &str) -> impl Future<Output = Result<slack_api::Bot>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Whether the controls of app messages can be used.
    fn app_actions(&self) -> bool {
        crate::sync::APP_ACTIONS_AVAILABLE
    }
    /// `blocks.actions` (web-only): a use of a control, sent once.
    fn block_action(&self, _action: &BlockAction) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `blocks.suggestions` (web-only): an external menu's options.
    fn block_suggestions(
        &self,
        _search: &BlockSuggestions,
    ) -> impl Future<Output = Result<Vec<OptionGroup>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.attachmentAction` (web-only): a use of a legacy control, sent once.
    fn attachment_action(
        &self,
        _action: &AttachmentAction,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.attachmentSuggestion` (web-only): a legacy external menu's options.
    fn attachment_suggestions(
        &self,
        _search: &AttachmentSuggestions,
    ) -> impl Future<Output = Result<Vec<OptionGroup>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `views.get` (web-only): an app dialog.
    fn view_get(&self, _id: &str) -> impl Future<Output = Result<slack_api::View>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `views.submit` (web-only), sent once.
    fn view_submit(
        &self,
        _submit: &slack_api::ViewSubmit,
    ) -> impl Future<Output = Result<slack_api::SubmitReply>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `views.close` (web-only), sent once.
    fn view_close(&self, _close: &slack_api::ViewClose) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// The slash command list (`client.appCommands`, else `commands.list`), by name.
    fn app_commands(&self) -> impl Future<Output = Result<Vec<SlashCommand>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
}
