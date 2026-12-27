//! Scene snaps for critique (D24). `RUSTY_SLACK_SCENES=<dir> cargo nextest run -p rusty-slack
//! --test scenes --run-ignored only` writes `<name>-light.png` and `<name>-dark.png` of the message pane for
//! each scene below. To add a scene: write a function that sets the state up and add it to
//! `SCENES`.

use messaging::*;
use rune::{Env, ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use settings::*;
use shell::*;
use slack_core::{DemoWorkspace, Doc, DocBlock, Inline, SendState, Source, Style};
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
#[path = "scenes/compact.rs"]
mod compact;
#[path = "scenes/details.rs"]
mod details;
#[path = "scenes/drafts.rs"]
mod drafts;
#[path = "scenes/emoji.rs"]
mod emoji;
#[path = "scenes/files.rs"]
mod files;
#[path = "scenes/forward.rs"]
mod forward;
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
#[path = "scenes/sidebar_drag.rs"]
mod sidebar_drag;
#[path = "scenes/slash.rs"]
mod slash;
#[path = "scenes/snippet_dialog.rs"]
mod snippet_dialog;
#[path = "scenes/snippets.rs"]
mod snippets;
mod support;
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
    ("prefs-mark-read", prefs_mark_read),
    ("prefs-mark-read-small", prefs_mark_read_small),
    ("mark-all-confirm", mark_all_confirm),
    ("prefs-sidebar", prefs_sidebar),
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
    ("view-threads", view_threads),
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
];

/// Scenes shot in a 700 px wide window.
const NARROW: &[&str] = &[
    "channel-admin-archived-narrow",
    "search-controls-narrow",
    "files-narrow",
    "tab-files-narrow",
    "text-viewer-narrow",
    "drafts-narrow",
    "drafts-sent-narrow",
];

/// Scenes shot a moment after their setup, before the tint of a jump has faded.
const HELD: &[&str] = &["jump-channel", "jump-thread", "jump-mention"];

/// Scenes with a layer above the pane (menu, modal) or a change outside it (the sidebar) are shot
/// as the whole window.
const WHOLE_WINDOW: &[&str] = &[
    "viewer-sequence",
    "emoji-add-footer",
    "emoji-add-empty",
    "emoji-add-filled",
    "emoji-add-error",
    "emoji-add-alias",
    "emoji-add-small",
    "drafts-list",
    "drafts-hover",
    "drafts-delete",
    "drafts-narrow",
    "drafts-sent",
    "drafts-sent-narrow",
    "vip-prefs",
    "vip-prefs-search",
    "vip-prefs-no-match",
    "vip-prefs-locked",
    "vip-prefs-small",
    "vip-card",
    "vip-card-small",
    "vip-full",
    "vip-full-small",
    "vip-row-menu",
    "vip-sidebar",
    "vip-sidebar-small",
    "vip-activity-menu",
    "app-dialog",
    "app-dialog-controls",
    "schedule-modal",
    "toast-info",
    "sign-in",
    "navigation-pane",
    "navigation-rail",
    "navigation-more",
    "people",
    "people-search",
    "people-groups",
    "sidebar-drag-row",
    "sidebar-drag-section",
    "sidebar-drag-tall",
    "rail-drag-tile",
    "navigation-drag-row",
    "picture-viewer",
    "text-cards",
    "snippet-expanded",
    "snippet-failed",
    "snippet-thread",
    "text-viewer",
    "text-viewer-log",
    "text-viewer-narrow",
    "pdf-viewer",
    "pdf-viewer-error",
    "compact-thread",
    "compact-narrow",
    "compact-prefs",
    "compact-pictures",
    "compact-file-card",
    "compact-new-line",
    "compact-saved",
    "compact-toolbar",
    "compact-follow-up",
    "compact-twelve",
    "compact-edit",
    "compact-unreads",
    "compact-threads",
    "compact-links",
    "compact-day-line",
    "t12-forward-dropdown",
    "t12-forward",
    "t14-view",
    "scheduled-edit",
    "t10-channel",
    "t10-pins",
    "t10-add",
    "bookmark-chip-menu",
    "bookmark-folder-menu",
    "bookmark-folder-link-menu",
    "bookmark-edit",
    "bookmark-remove",
    "more-menu",
    "delete-confirm",
    "file-delete-menu",
    "file-delete-confirm",
    "file-delete-confirm-viewer",
    "broadcast-confirm",
    "absent-confirm",
    "send-confirm",
    "workspace-menu",
    "sign-out-confirm",
    "rail-unread",
    "presence-typing",
    "search-empty",
    "search-hints",
    "search-hints-people",
    "search-hints-empty",
    "search-hints-with",
    "search-hints-is",
    "search-hints-on",
    "search-hints-during",
    "search-results",
    "search-none",
    "search-error",
    "search-result-hover",
    "jump-channel",
    "jump-thread",
    "jump-mention",
    "live-event",
    "thread-open",
    "thread-broadcast-checked",
    "thread-resized",
    "thread-typing",
    "thread-edit",
    "emoji-picker",
    "emoji-picker-composer",
    "emoji-picker-scrolled",
    "gif-picker",
    "design-images",
    "design-file-card",
    "design-emoji",
    "design-emoji-reaction",
    "design-file-card-downloaded",
    "image-viewer",
    "switcher-query",
    "switcher-recents",
    "switcher-zoom-recents",
    "nav-recent",
    "sidebar-draft",
    "zoom-125",
    "prefs",
    "prefs-custom",
    "prefs-messages",
    "prefs-messages-small",
    "prefs-mark-read",
    "prefs-mark-read-small",
    "mark-all-confirm",
    "emoji-only",
    "emoji-only-compact",
    "emoji-only-thread",
    "prefs-emoji",
    "prefs-emoji-small",
    "prefs-sidebar",
    "shortcuts",
    "settings-12h-full",
    "settings-folded",
    "theme-aubergine",
    "theme-clementine",
    "theme-banana",
    "theme-jade",
    "theme-lagoon",
    "theme-barbra",
    "theme-gray",
    "theme-moodindigo",
    "theme-custom-yellow",
    "menu-submenu",
    "form-modal-error",
    "link_dialog",
    "sidebar-sections",
    "sidebar-collapsed",
    "sidebar-manage-menu",
    "bulk-checked",
    "bulk-menu",
    "sidebar-unreads",
    "sidebar-mentions",
    "sidebar-quiet",
    "sidebar-active",
    "sidebar-section-filter",
    "sidebar-narrow",
    "sidebar-row-menu",
    "sidebar-row-menu-notifications",
    "sidebar-row-menu-dm",
    "sidebar-header-menu",
    "create-section-modal",
    "view-unreads",
    "view-unreads-empty",
    "view-unreads-filtered",
    "view-unreads-filtered-empty",
    "view-unreads-sort-menu",
    "view-unreads-filter-menu",
    "view-threads",
    "view-loading",
    "view-dms",
    "view-activity",
    "view-activity-mentions",
    "side-dms-with-thread",
    "side-dms-picked",
    "rail-activity-badge",
    "side-later",
    "view-files",
    "files-filtered",
    "files-picker",
    "files-no-match",
    "files-narrow",
    "files-row-menu",
    "files-share",
    "rail-more-menu",
    "message-saved",
    "remind-menu",
    "remind-menu-more",
    "browser",
    "browser-search",
    "browser-sort-menu",
    "browser-archived",
    "browser-empty",
    "create-channel",
    "create-channel-error",
    "sidebar-add-channels-menu",
    "new-message",
    "new-message-chips",
    "profile",
    "group-dialog",
    "full-profile",
    "full-profile-end",
    "full-profile-narrow",
    "full-profile-edit",
    "full-profile-edit-error",
    "full-profile-edit-narrow",
    "full-profile-edit-end",
    "status-modal",
    "status-custom",
    "status-calendar",
    "status-past",
    "status-low",
    "status-low-custom",
    "status-low-calendar",
    "names-status",
    "status-dms",
    "status-members",
    "status-menu-active",
    "profile-menu-paused",
    "profile-menu-small",
    "status-menu-away",
    "status-narrow-sidebar",
    "autocomplete_people",
    "autocomplete_emoji",
    "autocomplete_channels",
    "autocomplete_commands",
    "details_about",
    "details_settings",
    "details_dm",
    "edit_topic",
    "archive_confirm",
    "remove_confirm",
    "details_members",
    "details_members_menu",
    "add_people",
    "details_integrations",
    "bell_menu",
    "pause_menu",
    "rail_paused",
    "prefs_notifications",
    "prefs_notifications_sound",
    "prefs_reminder_menu",
];

/// The app with scene `name` set up and settled.
fn scene(name: &str, setup: Scene, dark: bool) -> Runtime<State> {
    scene_with(name, setup, dark, false, |_| {})
}

/// [`scene`], with Reduce Motion asked for by the system when `reduced`, and `opened` looking
/// at it before it settles.
fn scene_with(
    name: &str,
    setup: Scene,
    dark: bool,
    reduced: bool,
    opened: impl FnOnce(&mut Runtime<State>),
) -> Runtime<State> {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    // The smallest window: 732x540 at 150%.
    let size = if name.starts_with("status-low")
        || ["profile-menu-small", "snippet-dialog-low"].contains(&name)
    {
        (488.0, 360.0)
    } else if name == "status-narrow-sidebar"
        || name == "full-profile-narrow"
        || name == "full-profile-edit-narrow"
    {
        (732.0, 540.0)
    } else if name == "join-runs" {
        // Tall: every kind of run at once.
        (1000.0, 1300.0)
    } else if NARROW.contains(&name) {
        (700.0, 800.0)
    } else {
        (1200.0, 800.0)
    };
    let mut rt = Runtime::new(state, ui::view, size, Env::new(dark, 1.0));
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    setup(&mut rt);
    rt.invalidate();
    opened(&mut rt);
    // Let size changes finish, except where the state shown is a moment of an animation.
    if !HELD.contains(&name) {
        for _ in 0..40 {
            rt.frame(0.05);
        }
    } else {
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
    }
    rt
}

fn snap(name: &str, setup: Scene, dark: bool) -> (u32, u32, Vec<u8>) {
    let mut rt = scene(name, setup, dark);
    let root = if WHOLE_WINDOW.contains(&name)
        || name.starts_with("search-controls-")
        || name.starts_with("snippet-dialog-")
        || name == "pending-edit"
        || name.starts_with("arrange-")
        || name.starts_with("channel-admin-")
    {
        "kit-root"
    } else {
        "pane"
    };
    let (w, h, rgba) = rt
        .capture_subtree_pixels(root)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .to_rgba()
        .expect("pixels");
    (w, h, rgba.to_vec())
}

#[test]
#[ignore = "writes PNGs to RUSTY_SLACK_SCENES"]
fn scene_snaps() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("RUSTY_SLACK_SCENES").expect("set RUSTY_SLACK_SCENES to an output dir"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    // `RUSTY_SLACK_ONLY=theme-` shoots the scenes whose name contains it.
    let only = std::env::var("RUSTY_SLACK_ONLY").unwrap_or_default();
    for (name, setup) in SCENES.iter().filter(|(n, _)| n.contains(only.as_str())) {
        for (theme, dark) in [("light", false), ("dark", true)] {
            let (w, h, rgba) = snap(name, *setup, dark);
            let png = rune::encode_png_rgba8(w, h, &rgba).expect("encode png");
            std::fs::write(dir.join(format!("{name}-{theme}.png")), png).unwrap();
        }
    }
}
