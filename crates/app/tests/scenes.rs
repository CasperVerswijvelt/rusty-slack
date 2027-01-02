//! Scene snaps for critique (D24). `RUSTY_SLACK_SCENES=<dir> cargo nextest run -p rusty-slack
//! --test scenes --run-ignored only` writes `<name>-light.png` and `<name>-dark.png` of the
//! message pane (or the window) for each scene below. To add a scene: write a function that sets
//! the state up and add it to `SCENES`.
//!
//! Settings, all optional:
//! - `RUSTY_SLACK_ONLY=theme-|join-runs`: the scenes whose name contains one of the parts.
//! - `RUSTY_SLACK_THEMES=light`: one theme (`light`, `dark`, or both as `light|dark`).
//! - `RUSTY_SLACK_VARIANT=narrow|zoom200`: the whole window with the app's fonts, at 732x540,
//!   or at 1280x775 zoomed to 200% before the setup. Files are `<name>-<variant>-<theme>.png`.
//!   A scene whose setup does not open there what it opens in its own window is set up in that
//!   window and then shrunk (`resized-<variant>.txt`). One where neither does is shot anyway
//!   and listed in `unsure-<variant>.txt`; one that cannot be shot is in `failed-<variant>.txt`.
use messaging::*;
use rune::{ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use settings::*;
use shell::*;
use shell_sidebar::*;
use sizes::{HELD, NARROW, WHOLE_WINDOW};
use slack_core::{Command, Doc, DocBlock, Inline, LeftOutCommand, SendState, Style};
use snap::{scene, scene_with};
use states::keyed;
use support::step;
use unreads::*;
#[path = "scenes/a11y.rs"]
mod a11y;
#[path = "scenes/add_emoji.rs"]
mod add_emoji;
#[path = "scenes/app_dialogs.rs"]
mod app_dialogs;
#[path = "scenes/arrange.rs"]
mod arrange;
#[path = "scenes/autocomplete.rs"]
mod autocomplete;
#[path = "scenes/bulk_manage.rs"]
mod bulk_manage;
#[path = "scenes/channels.rs"]
mod channels;
#[path = "scenes/cleanup.rs"]
mod cleanup;
#[path = "clip_rig/mod.rs"]
mod clip_rig;
#[path = "scenes/compact.rs"]
mod compact;
#[path = "scenes/details.rs"]
mod details;
#[path = "scenes/drafts.rs"]
mod drafts;
#[path = "scenes/emoji.rs"]
mod emoji;
#[path = "scenes/failures.rs"]
mod failures;
#[path = "scenes/fifth_gaps.rs"]
mod fifth_gaps;
#[path = "scenes/files.rs"]
mod files;
#[path = "scenes/forward.rs"]
mod forward;
#[path = "scenes/list_over.rs"]
mod list_over;
#[path = "scenes/messaging.rs"]
mod messaging;
#[path = "scenes/navigation.rs"]
mod navigation;
#[path = "scenes/new_message.rs"]
mod new_message;
#[path = "scenes/notify.rs"]
mod notify;
#[path = "scenes/pending_files.rs"]
mod pending_files;
#[path = "scenes/people.rs"]
mod people;
#[path = "scenes/pictures.rs"]
mod pictures;
#[path = "scenes/pins.rs"]
mod pins;
#[path = "scenes/profile.rs"]
mod profile;
#[path = "scenes/schedule.rs"]
mod schedule;
#[path = "scenes/search_controls.rs"]
mod search_controls;
#[path = "scenes/settings.rs"]
mod settings;
#[path = "scenes/shell.rs"]
mod shell;
#[path = "scenes/shell_sidebar.rs"]
mod shell_sidebar;
#[path = "scenes/sidebar_drag.rs"]
mod sidebar_drag;
#[path = "scenes/sizes.rs"]
mod sizes;
#[path = "scenes/slash.rs"]
mod slash;
#[path = "scenes/snap.rs"]
mod snap;
#[path = "scenes/snippet_dialog.rs"]
mod snippet_dialog;
#[path = "scenes/snippets.rs"]
mod snippets;
#[path = "scenes/states.rs"]
mod states;
mod support;
#[path = "scenes/tables.rs"]
mod tables;
#[path = "scenes/threads_cards.rs"]
mod threads_cards;
#[path = "scenes/unreads.rs"]
mod unreads;
#[cfg(target_os = "macos")]
#[path = "scenes/viewer_pdf.rs"]
mod viewer_pdf;
#[path = "scenes/viewer_text.rs"]
mod viewer_text;
#[path = "scenes/vip.rs"]
mod vip;
type Scene = fn(&mut Runtime<State>);
const SCENES: &[(&str, Scene)] = &[
    ("emoji-add-footer", add_emoji::footer),
    ("emoji-add-empty", add_emoji::empty),
    ("emoji-add-filled", add_emoji::filled),
    ("emoji-add-error", add_emoji::error),
    ("emoji-add-alias", add_emoji::alias),
    ("emoji-add-small", add_emoji::small),
    ("arrange-emoji", arrange::emoji),
    ("bulk-checked", bulk_manage::checked),
    ("bulk-menu", bulk_manage::menu),
    ("cleanup", cleanup::checked),
    ("cleanup-confirm", cleanup::confirm),
    ("section-find", fifth_gaps::section_find),
    ("alt-reminder", fifth_gaps::alt_reminder),
    ("files-recent", fifth_gaps::files_recent),
    ("unread-sections", fifth_gaps::unread_sections),
    ("add-people-pasted", fifth_gaps::add_people_pasted),
    ("snippet-edit-menu", fifth_gaps::snippet_edit_menu),
    ("arrange-custom-emoji", arrange::custom_emoji),
    ("arrange-header-sort", arrange::header_sort),
    ("arrange-manage-sort", arrange::manage_sort),
    ("arrange-row-menu", arrange::row_menu),
    ("arrange-rename", arrange::rename),
    ("navigation-pane", navigation::pane),
    ("navigation-rail", navigation::rail),
    ("navigation-more", navigation::more),
    ("people", people::everyone),
    ("people-search", people::search),
    ("people-groups", people::groups),
    ("composer-empty", |_| {}),
    ("tables", tables::top),
    ("tables-long", tables::long),
    ("tables-fewer", tables::fewer),
    ("attachment-opened", states::attachment_opened),
    ("unread-bar", states::unread_bar),
    ("file-downloading", states::downloading),
    ("file-download-failed", states::download_failed),
    ("list-over", list_over::list),
    ("list-over-row-menu", list_over::row_menu),
    ("list-over-add-channels", list_over::add_channels),
    ("list-over-vip", list_over::vip_rows),
    ("join-runs", shell::join_runs),
    ("compact-thread", compact::thread),
    ("compact-narrow", compact::narrow),
    ("compact-prefs", compact::prefs),
    ("compact-pictures", compact::pictures),
    ("compact-file-card", compact::file_card),
    ("compact-new-line", compact::new_line),
    ("compact-saved", compact::saved),
    ("compact-toolbar", compact::toolbar),
    ("compact-follow-up", compact::follow_up),
    ("compact-twelve", compact::twelve),
    ("compact-edit", compact::edit),
    ("compact-ephemeral", compact::ephemeral),
    ("compact-unreads", compact::unreads),
    ("compact-threads", compact::threads),
    ("compact-links", compact::links),
    ("compact-day-line", compact::day_line),
    ("emoji-only", emoji::only),
    ("emoji-only-compact", emoji::only_compact),
    ("emoji-only-thread", emoji::only_thread),
    ("prefs-emoji", emoji::prefs),
    ("prefs-emoji-small", emoji::prefs_small),
    ("composer-text", composer_text),
    ("composer_rich", composer_rich),
    ("link_dialog", link_dialog),
    ("upload-strip", upload_strip),
    ("upload-strip-failed", upload_strip_failed),
    ("failed-send", failed_send),
    ("dm-notice", dm_notice),
    ("channel-preview", channels::preview),
    ("hover-toolbar", hover_toolbar),
    ("more-menu", more_menu),
    ("inline-edit", inline_edit),
    ("delete-confirm", delete_confirm),
    ("broadcast-confirm", broadcast_confirm),
    ("absent-confirm", absent_confirm),
    ("send-confirm", send_confirm),
    ("workspace-menu", workspace_menu),
    ("sign-out-confirm", sign_out_confirm),
    ("rail-unread", rail_unread),
    ("presence-typing", presence_typing),
    ("search-empty", |_| {}),
    ("search-hints", search_hints),
    ("search-hints-people", search_hints_people),
    ("search-hints-empty", search_hints_empty),
    ("search-hints-with", search_hints_with),
    ("search-hints-is", search_hints_is),
    ("search-hints-on", search_hints_on),
    ("search-hints-during", search_hints_during),
    ("search-results", |rt| search_for(rt, "deploy")),
    ("search-left-out", search_left_out),
    ("search-none", |rt| search_for(rt, "zzzqqqxxx")),
    ("search-error", search_error),
    ("search-result-hover", search_result_hover),
    ("jump-channel", jump_channel),
    ("jump-thread", jump_thread),
    ("jump-mention", jump_mention),
    ("new-divider", new_divider),
    ("connecting-banner", connecting_banner),
    ("older-loaded", older_loaded),
    ("live-event", live_event),
    ("thread-open", thread_open),
    ("thread-broadcast-checked", thread_broadcast_checked),
    ("thread-resized", thread_resized),
    ("thread-typing", thread_typing),
    ("thread-edit", thread_edit),
    ("reactions", reactions),
    ("emoji-picker", emoji_picker),
    ("emoji-picker-composer", emoji_picker_composer),
    ("emoji-picker-scrolled", emoji_picker_scrolled),
    ("gif-picker", pictures::gif_picker),
    ("gif-picked", pictures::gif_picked),
    ("design-images", design_images),
    ("design-file-card", design_file_card),
    ("design-emoji", design_emoji),
    ("design-emoji-reaction", design_emoji_reaction),
    ("design-file-card-downloaded", design_file_card_downloaded),
    ("design-image-hover", design_image_hover),
    ("image-viewer", image_viewer),
    ("switcher-query", switcher_query),
    ("switcher-recents", switcher_recents),
    ("switcher-zoom-recents", switcher_zoom_recents),
    ("nav-recent", nav_recent),
    ("sidebar-draft", |_| {}),
    ("zoom-125", zoom_125),
    ("prefs", |rt| cmd(rt, ',')),
    ("prefs-custom", prefs_custom),
    ("prefs-messages", prefs_messages),
    ("prefs-messages-small", prefs_messages_small),
    ("prefs-spelling-small", prefs_spelling_small),
    ("prefs-mark-read", prefs_mark_read),
    ("prefs-mark-read-small", prefs_mark_read_small),
    ("mark-all-confirm", mark_all_confirm),
    ("quit-unsaved", quit_unsaved),
    ("prefs-sidebar", prefs_sidebar),
    ("rail-icons", rail_icons),
    ("shortcuts", shortcut_list),
    ("settings-12h-full", twelve_hour_full_names),
    ("settings-folded", pictures_folded),
    ("files-as-cards", files_as_cards),
    ("theme-aubergine", |rt| theme(rt, "aubergine")),
    ("theme-clementine", |rt| theme(rt, "clementine")),
    ("theme-banana", |rt| theme(rt, "banana")),
    ("theme-jade", |rt| theme(rt, "jade")),
    ("theme-lagoon", |rt| theme(rt, "lagoon")),
    ("theme-barbra", |rt| theme(rt, "barbra")),
    ("theme-gray", |rt| theme(rt, "gray")),
    ("theme-moodindigo", |rt| theme(rt, "moodindigo")),
    ("theme-custom-yellow", |rt| custom_theme(rt, "#f2c744")),
    ("menu-submenu", menu_submenu),
    ("form-modal-error", form_modal_error),
    ("long-paste-offer", snippet_dialog::offer),
    ("snippet-dialog-empty", snippet_dialog::empty),
    ("snippet-dialog-filled", snippet_dialog::filled),
    ("snippet-dialog-types", snippet_dialog::types),
    ("snippet-dialog-sending", snippet_dialog::sending),
    ("snippet-dialog-error", snippet_dialog::error),
    ("snippet-dialog-low", snippet_dialog::too_large),
    ("snippet-dialog-menu", snippet_dialog::plus_menu),
    ("toast-undo", toast_undo),
    ("sidebar-sections", sidebar_sections),
    ("sidebar-collapsed", sidebar_collapsed),
    ("sidebar-manage-menu", sidebar_manage_menu),
    ("sidebar-unreads", sidebar_unreads),
    ("sidebar-mentions", sidebar_mentions),
    ("sidebar-quiet", sidebar_quiet),
    ("sidebar-active", sidebar_active),
    ("sidebar-section-filter", sidebar_section_filter),
    ("sidebar-narrow", sidebar_narrow),
    ("sidebar-row-menu", sidebar_row_menu),
    (
        "sidebar-row-menu-notifications",
        sidebar_row_menu_notifications,
    ),
    ("sidebar-row-menu-dm", sidebar_row_menu_dm),
    ("sidebar-header-menu", sidebar_header_menu),
    ("header-more-menu", header_more_menu),
    ("create-section-modal", create_section_modal),
    ("sidebar-drag-row", sidebar_drag::row),
    ("sidebar-drag-section", sidebar_drag::section),
    ("sidebar-drag-tall", sidebar_drag::tall),
    ("rail-drag-tile", sidebar_drag::tile),
    ("navigation-drag-row", sidebar_drag::tab),
    ("view-unreads", view_unreads),
    ("view-unreads-empty", view_unreads_empty),
    ("view-unreads-filtered", view_unreads_filtered),
    ("view-unreads-filtered-empty", view_unreads_filtered_empty),
    ("view-unreads-sort-menu", view_unreads_sort_menu),
    ("view-unreads-filter-menu", view_unreads_filter_menu),
    // The row the arrows marked, without the real focus.
    ("keyed-unreads", |rt| keyed(rt, view_unreads)),
    ("keyed-activity", |rt| keyed(rt, view_activity)),
    ("keyed-drafts", |rt| keyed(rt, drafts::list)),
    ("keyed-sent", |rt| keyed(rt, drafts::sent)),
    ("keyed-scheduled", |rt| keyed(rt, schedule::view)),
    ("view-threads", view_threads),
    ("view-threads-reply", view_threads_reply),
    ("view-threads-row", threads_cards::row),
    ("view-threads-edit", threads_cards::edit),
    ("view-threads-suggest", threads_cards::suggest),
    ("view-threads-bars", threads_cards::bars),
    ("view-threads-twins", threads_cards::twins),
    ("view-loading", view_loading),
    ("view-dms", view_dms),
    ("view-activity", view_activity),
    ("view-activity-mentions", view_activity_mentions),
    ("side-dms-with-thread", side_dms_with_thread),
    ("side-dms-picked", view_dms_picked),
    ("rail-activity-badge", rail_activity_badge),
    ("side-later", side_later),
    ("view-files", view_files),
    ("files-filtered", files::filtered),
    ("files-picker", files::picker),
    ("files-no-match", files::no_match),
    ("files-narrow", files::filtered),
    ("files-row-menu", files::menu),
    ("files-share", files::share),
    ("tab-files", files::tab),
    ("tab-files-empty", files::tab_empty),
    ("tab-files-failed", files::tab_failed),
    ("tab-files-hover", files::tab_hover),
    ("tab-files-narrow", files::tab),
    ("file-delete-menu", files::delete_menu),
    ("file-delete-confirm", files::delete_confirm),
    ("file-delete-confirm-viewer", files::delete_confirm_viewer),
    ("file-deleted-line", files::deleted_line),
    ("rail-more-menu", rail_more_menu),
    ("message-saved", message_saved),
    ("remind-menu", remind_menu),
    ("remind-menu-more", remind_menu_more),
    ("browser", channels::browser),
    ("browser-search", channels::browser_search),
    ("browser-sort-menu", channels::browser_sort_menu),
    ("browser-archived", channels::browser_archived),
    ("browser-empty", channels::browser_empty),
    ("create-channel", channels::create_channel),
    ("create-channel-error", channels::create_channel_error),
    ("sidebar-add-channels-menu", channels::add_channels_menu),
    ("new-message", new_message::new_message),
    ("new-message-chips", new_message::new_message_chips),
    ("new-message-files", new_message::new_message_files),
    ("pending-tiles", pending_files::tiles),
    ("pending-failed-picture", pending_files::failed_picture),
    ("pending-edit", pending_files::edit),
    ("profile", profile::profile),
    ("group-dialog", profile::group),
    ("full-profile", profile::full_profile),
    ("full-profile-end", profile::full_profile_end),
    ("full-profile-narrow", profile::full_profile),
    ("full-profile-edit", profile::full_profile_edit),
    ("full-profile-edit-error", profile::full_profile_edit_error),
    ("full-profile-edit-narrow", profile::full_profile_edit),
    ("full-profile-edit-end", profile::full_profile_edit_end),
    ("status-modal", profile::status),
    ("status-custom", profile::status_custom),
    ("status-calendar", profile::status_calendar),
    ("status-past", profile::status_past),
    ("status-low", profile::open_status),
    ("status-low-custom", profile::status_low_custom),
    ("status-low-calendar", profile::status_low_calendar),
    ("names-status", profile::names),
    ("status-dms", profile::status_dms),
    ("status-members", profile::status_members),
    ("status-menu-active", profile::profile_menu),
    ("profile-menu-paused", profile::profile_menu_paused),
    ("profile-menu-small", profile::profile_menu_small),
    ("status-menu-away", profile::status_menu_away),
    ("status-narrow-sidebar", profile::status_narrow_sidebar),
    ("picture-gif", pictures::gif),
    ("picture-gif-folded", pictures::folded),
    ("picture-collapsed", pictures::collapsed),
    ("picture-upload", pictures::upload),
    ("picture-viewer", pictures::viewer),
    ("viewer-sequence", pictures::viewer_sequence),
    ("download-all", pictures::download_all),
    ("clips", pictures::clips),
    ("clips-one-name", pictures::clips_one_name),
    ("clip-player-voice", pictures::voice_away),
    ("clip-player-video", pictures::video_away),
    ("text-cards", viewer_text::cards),
    ("snippet-expanded", snippets::expanded),
    ("snippet-failed", snippets::failed),
    ("snippet-thread", snippets::thread),
    ("text-viewer", viewer_text::snippet),
    ("text-viewer-log", viewer_text::log),
    ("text-viewer-narrow", viewer_text::snippet),
    #[cfg(target_os = "macos")]
    ("pdf-viewer", viewer_pdf::page),
    #[cfg(target_os = "macos")]
    ("pdf-viewer-error", viewer_pdf::error),
    ("t10-channel", pins::channel),
    ("t10-pins", pins::list),
    ("t10-add", pins::add),
    ("edit-tabs", pins::edit_tabs),
    ("tabs-pins-hidden", pins::pins_hidden),
    ("bookmark-chip-menu", pins::chip_menu),
    ("bookmark-folder-menu", pins::folder_menu),
    ("bookmark-folder-link-menu", pins::folder_link_menu),
    ("bookmark-edit", pins::edit),
    ("bookmark-remove", pins::remove),
    ("t12-toolbar", forward::toolbar),
    ("t12-forward-dropdown", forward::dropdown),
    ("t12-forward", forward::picked),
    ("t14-view", schedule::view),
    ("scheduled-edit", schedule::edit),
    ("autocomplete_people", autocomplete::people),
    ("autocomplete_emoji", autocomplete::emoji),
    ("autocomplete_channels", autocomplete::channels),
    ("autocomplete_commands", autocomplete::commands),
    ("ephemeral", slash::ephemeral),
    ("channel-admin-settings", details::settings_tab),
    ("channel-admin-settings-off", details::settings_off),
    (
        "channel-admin-settings-archived",
        details::settings_archived,
    ),
    ("channel-admin-posting", details::posting),
    ("channel-admin-convert", details::convert_confirm),
    ("channel-admin-unarchive", details::unarchive_confirm),
    ("channel-admin-archived", details::archived_bar),
    (
        "channel-admin-archived-narrow",
        details::archived_bar_long_name,
    ),
    ("channel-admin-archived-thread", details::archived_thread),
    ("details_about", details::about),
    ("details_settings", details::settings_tab),
    ("details_dm", details::dm),
    ("edit_topic", details::edit_topic),
    ("archive_confirm", details::archive_confirm),
    ("remove_confirm", details::remove_confirm),
    ("details_members", details::members_tab),
    ("details_members_menu", details::members_menu),
    ("add_people", details::add_people),
    ("details_integrations", details::integrations_tab),
    ("bell_menu", notify::bell_menu),
    ("pause_menu", notify::pause_menu),
    ("rail_paused", notify::rail_paused),
    ("prefs_notifications", notify::prefs_notifications),
    (
        "prefs_notification_exceptions",
        notify::prefs_notification_exceptions,
    ),
    (
        "prefs_notifications_sound",
        notify::prefs_notifications_sound,
    ),
    ("prefs_reminder_menu", notify::prefs_reminder_menu),
    ("keyword_highlight", notify::keyword_highlight),
    ("search-controls-rest", search_controls::rest),
    ("search-controls-from-picker", search_controls::from_picker),
    ("search-controls-in-picker", search_controls::in_picker),
    ("search-controls-date-menu", search_controls::date_menu),
    ("search-controls-calendar", search_controls::calendar),
    ("search-controls-sort-menu", search_controls::sort_menu),
    ("search-controls-filters-set", search_controls::filters_set),
    ("search-controls-narrow", search_controls::narrow),
    ("search-controls-no-results", search_controls::no_results),
    ("drafts-list", drafts::list),
    ("drafts-hover", drafts::hover),
    ("drafts-delete", drafts::delete),
    ("drafts-narrow", drafts::list),
    ("drafts-box-saved", drafts::saved),
    ("drafts-box-menu", drafts::saved_menu),
    ("drafts-sent", drafts::sent),
    ("drafts-sent-narrow", drafts::sent),
    ("vip-prefs", vip::prefs),
    ("vip-prefs-search", vip::prefs_search),
    ("vip-prefs-no-match", vip::prefs_no_match),
    ("vip-prefs-locked", vip::prefs_locked),
    ("vip-prefs-small", vip::prefs_small),
    ("vip-card", vip::card),
    ("vip-card-small", vip::card_small),
    ("vip-full", vip::full),
    ("vip-full-small", vip::full_small),
    ("vip-row-menu", vip::row_menu),
    ("vip-sidebar", vip::sidebar),
    ("vip-sidebar-small", vip::sidebar_small),
    ("vip-activity-menu", vip::activity_menu),
    ("app-dialog", app_dialogs::form),
    ("app-dialog-controls", app_dialogs::controls),
    ("schedule-modal", app_dialogs::schedule),
    ("toast-info", app_dialogs::toast),
    ("sign-in", app_dialogs::sign_in),
    ("record-refused", failures::record_refused),
    ("record-preview", failures::record_preview),
    ("gif-picker-empty", failures::gif_none),
    ("gif-picker-failed", failures::gif_failed),
    ("link-dialog-invalid", failures::link_invalid),
    ("banner-offline", failures::offline),
    ("banner-session-ended", failures::session_ended),
    ("search-results-files", failures::search_files),
    ("search-results-channels", failures::search_channels),
    ("search-results-people", failures::search_people),
    ("prefs-advanced", failures::prefs_advanced),
    ("prefs-accessibility", failures::prefs_accessibility),
    ("status-emoji", failures::status_emoji),
];
