//! Realtime gateway against a local websocket server on 127.0.0.1. No network.
//! Intervals are a few milliseconds through the config; waits are bounded by `WAIT`.

mod support;

mod connection;
mod dialogs;
mod events;
mod recovery;
mod sections;
