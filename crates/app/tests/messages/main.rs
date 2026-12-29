//! Messages in a channel or thread: rows, the toolbar, editing, reactions and threads.

mod compact;
mod custom_emoji;
mod day_chip;
mod day_menu;
mod edit_focus_return;
mod edit_layout;
mod edit_motion;
mod editing;
mod editing_parked;
mod f6_messages;
mod formatting;
mod forward;
mod group;
mod join_runs;
mod late_bar_save;
mod lost_text;
mod me_message;
mod message_a11y;
mod message_focus;
mod message_keys;
mod message_links;
mod mount_runs;
mod reactions;
mod reply_in_thread;
mod row_time;
mod save_while_loading;
mod saved_motion;
mod show_more_motion;
#[path = "../support/mod.rs"]
mod support;
mod tables;
mod thread;
mod thread_cards;
mod thread_layout;
mod thread_line;
mod thread_reply;
