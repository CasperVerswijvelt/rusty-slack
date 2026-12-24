//! What a channel's admins set: who may post, and which settings Slack takes from this app.

/// Whether changing a public channel to private works on a real account: Slack documents only
/// `admin.conversations.convertToPrivate`, for an org admin's app. The request must be added to
/// `slack-api` from the probe before this is turned on.
pub const CONVERT_PRIVATE_AVAILABLE: bool = false;

/// Whether posting permissions can be read and set on a real account: Slack documents only
/// `admin.conversations.setConversationPrefs`, for an org admin's app. The requests must be added
/// to `slack-api` from the probe before this is turned on.
pub const POSTING_PERMISSIONS_AVAILABLE: bool = false;

/// Who may do something in a channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PostingWho {
    #[default]
    Everyone,
    /// Workspace admins and owners.
    Admins,
}

/// A channel's posting permissions. When everyone may post, everyone may reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Posting {
    pub post: PostingWho,
    /// Who may reply in threads.
    pub threads: PostingWho,
    /// `@here` and `@channel` notify people.
    pub mentions: bool,
}

/// A channel nobody restricted.
impl Default for Posting {
    fn default() -> Self {
        Self {
            post: PostingWho::Everyone,
            threads: PostingWho::Everyone,
            mentions: true,
        }
    }
}

/// Which of the undocumented writes the source takes: the app draws the others disabled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChannelSwitches {
    /// Bookmarks can be put in another order.
    pub bookmark_order: bool,
    /// A public channel can be made private.
    pub make_private: bool,
    /// Posting permissions can be read and set.
    pub posting: bool,
}
