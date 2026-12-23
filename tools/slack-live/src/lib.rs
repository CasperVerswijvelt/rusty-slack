//! slack-live: the live-test tool agents use on a real Slack session. Reads are redacted to
//! shape (see `redact`), writes are confined to the user's self-DM (see `policy`). The token
//! and cookie never leave memory: no value of them is printed, logged or written.

pub mod cli;
pub mod gateway;
pub mod media;
pub mod pace;
pub mod pictures;
pub mod policy;
pub mod press;
pub mod redact;
pub mod runner;
pub mod shape;
pub mod strict;
