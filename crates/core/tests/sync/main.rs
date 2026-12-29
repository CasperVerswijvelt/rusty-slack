//! One test binary for the sync suite.

#[path = "../notify_support/mod.rs"]
mod notify_support;
mod sync_support;

mod crossed_reads;
mod damaged_cache;
mod demo;
mod display;
mod dm_notice;
mod drafts;
mod drafts_view;
mod history;
mod idle;
mod join_bar;
mod jump;
mod jump_date;
mod launch;
mod launch_recording;
mod links;
mod outbox;
mod saved_drafts;
mod search;
mod sent;
mod start;
mod take_back;
mod thread_open;
mod vip;
mod vip_section;
mod writes;
