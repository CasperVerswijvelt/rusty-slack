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

impl Posting {
    /// As Slack keeps it: when everyone may post, everyone may reply.
    pub fn normal(self) -> Self {
        let threads = match self.post {
            PostingWho::Everyone => PostingWho::Everyone,
            PostingWho::Admins => self.threads,
        };
        Self { threads, ..self }
    }

    /// One line for the settings row.
    pub fn summary(self) -> &'static str {
        let (post, threads) = (self.normal().post, self.normal().threads);
        match (post, threads, self.mentions) {
            (PostingWho::Everyone, _, true) => "Everyone can post",
            (PostingWho::Everyone, _, false) => {
                "Everyone can post, @here and @channel are turned off"
            }
            (PostingWho::Admins, PostingWho::Everyone, _) => {
                "Only workspace admins can post, everyone can reply in threads"
            }
            (PostingWho::Admins, PostingWho::Admins, _) => {
                "Only workspace admins can post and reply"
            }
        }
    }
}

/// Whether you may change a setting that not every account can.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingRight {
    /// Not yours to change: no row.
    #[default]
    No,
    /// Yours to change, but this app cannot ([`ChannelSwitches`]): the row is drawn disabled.
    Off,
    Yes,
}

impl SettingRight {
    pub(crate) fn of(may: bool, on: bool) -> Self {
        match (may, on) {
            (false, _) => Self::No,
            (true, false) => Self::Off,
            (true, true) => Self::Yes,
        }
    }
}

/// What this app knows of a channel's posting permissions, and our changes on their way.
#[derive(Debug, Default)]
pub(crate) struct PostingState {
    /// As Slack has it; `None` until read.
    pub held: Option<Posting>,
    /// What is shown: `held`, or the change Slack has not answered.
    pub shown: Option<Posting>,
    /// A change is being sent.
    pub sending: bool,
    /// Counts our changes: a read that crosses one is dropped.
    pub writes: u64,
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
