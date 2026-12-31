//! Mrkdwn parsing, view rows, cache-first sync and demo data. No Rune.

mod a11y;
mod absent;
mod activity;
mod add_list;
mod alt_reminder;
mod announce;
pub mod arrange;
pub mod autocomplete;
mod background;
mod bookmarks;
mod bulk;
mod channel_admin;
mod channel_files;
mod channels;
mod cleanup;
pub mod clip;
mod compose;
mod composer_bar;
mod composer_fit;
mod copy_image;
mod custom_emoji;
mod cut;
mod date_token;
mod day_chip;
mod demo;
mod details;
pub mod dialogs;
mod display;
mod dm_notice;
mod drafts;
mod drafts_view;
mod outbox;
pub use drafts_view::{
    DraftRecording, DraftRow, DraftsCommand, SavedRef, SentList, UnsentRecording,
};
pub use saved_drafts::{DraftRevert, SavedBox, SavedDraftCommand, SavedEntry};
mod due;
mod emoji_add;
mod emoji_names;
mod emoji_use;
pub mod emoticons;
mod failed_edits;
mod file_edit;
mod file_lists;
mod files;
mod files_filter;
mod files_recent;
mod find_section;
mod folds;
mod follows;
mod gallery;
mod gifs;
mod grid;
mod groups;
mod header;
mod header_tabs;
mod hex_color;
mod hidden_files;
pub use hex_color::hex_colors;
mod idle;
mod image_fold;
mod in_turn;
pub mod interact;
mod join_bar;
mod jump;
mod kept_edits;
mod latest_pill;
mod left_off;
mod link_route;
mod login_start;
mod markdown;
mod media;
mod menu_bar;
mod menu_fit;
mod min_window;
mod model;
mod mrkdwn;
mod nav;
mod nav_prefs;
mod notices;
mod notify;
mod notify_prefs;
mod notify_sound;
mod on_view;
mod pane_width;
mod pdf;
mod pending_edits;
mod people_view;
mod permalink;
mod pins;
mod presence;
mod profile;
mod quick_reactions;
mod refusal;
mod refused_forms;
mod reminders;
pub use emoji_use::{FREQUENT, picker_groups};
pub use quick_reactions::{OneClick, base as emoji_base};
mod rail_tab;
mod reactors;
mod read_state;
mod realtime;
mod realtime_messages;
mod realtime_sections;
pub mod record;
mod replies;
mod richtext;
mod rows;
mod said;
mod saved;
mod saved_drafts;
mod schedule;
mod scheduled;
mod search;
mod search_filters;
mod search_menu;
mod search_state;
mod search_tabs;
mod search_ui;
mod section_rules;
mod send_check;
mod seq_list;
mod settings;
pub mod shortcuts;
mod slash;
mod snippet;
mod source;
mod spelling;
mod stand_in;
pub mod status;
mod status_dialog;
mod sync;
mod take_back;
mod text_files;
mod theme;
mod thread_line;
mod toolbar_place;
mod top_slots;
mod tray;
mod type_select;
mod typing;
mod tz;
mod underline;
mod unread_bar;
mod unsent;
mod update;
mod uploads;
mod user_lookup;
mod view;
mod view_rows;
mod view_sidebar;
mod vip;
mod vip_section;
pub use vip::{VIP_MAX, VIP_WRITES_AVAILABLE, VipRow, VipView, vip_writable};
pub use vip_section::RealSection;
mod viewer;
mod views;
mod window;
mod window_memory;
mod words;
mod workspaces;

pub use a11y::message::{FileButton, file_button_label, message_removed};
pub use a11y::reply_line::ReplyLine;
pub use a11y::rows::{failed_action_label, has_links};
pub use a11y::said::{
    DRAFT_OPENED, DRAFT_SAVED, LimitSaid, chars_left_label, chosen_said, emoji_button_label,
    file_said_name, link_problem, moved_to_more_said, muted_said, pending_said_name,
    recipient_said, show_said, sort_said, unreads_filter_said, unreads_sort_said,
};
pub use a11y::{
    ListCount, ListNoun, OPENS_CONVERSATION, SEND_FAILED, TAB_IS_TEXT, bell_label, bell_name,
    card_open_label, details_label, feed_label, gif_count_label, later_item_label,
    menu_value_label, more_item_label, option_label, page_said, person_label, picture_name,
    place_said, rail_item_label, rail_self_label, rail_tile_label, row_actions, schedule_time_name,
    spans_text, spoken_emoji, thread_line_label, top_item_label, upload_bar_label, upload_label,
    zoom_said,
};
pub use absent::{
    Absent, AbsentInvite, AbsentPerson, AbsentWords, InviteState, Roster, mentioned_people,
};
pub use activity::{ActivityItem, ActivityKind, ActivityList, Headline};
pub use announce::unread_summary;
pub use background::{CloseAction, DockBadge, close_action, dock_badge};
pub use bookmarks::{
    BOOKMARK_ORDER_AVAILABLE, BookmarkAdd, BookmarkIcon, BookmarkKind, BookmarkRow,
    bar_change as bookmarks_bar_change, bookmark_find, bookmark_remove_title,
    bookmark_remove_words, bookmark_step, same_bookmarks, split_visible,
};
pub use bulk::{BulkEntry, BulkSelection, BulkTarget, bulk_entries, bulk_sections, selected_label};
pub use channel_admin::{
    CONVERT_PRIVATE_AVAILABLE, ChannelSwitches, POSTING_PERMISSIONS_AVAILABLE, Posting, PostingWho,
    SettingRight,
};
pub use channel_files::{ChannelFileRow, ChannelFilesView, ChannelTab, LinkItem};
pub use channels::{
    ADD_PEOPLE_LIMIT, AddPersonRow, BrowseChoices, BrowseKind, BrowseSort, Browser, BrowserRow,
    CHANNEL_NAME_MAX, CreateChannelState, NameError, PEOPLE_LIMIT, PersonRow, live_channel_name,
    normalize_channel_name, validate_channel_name,
};
pub use cleanup::{
    CleanupAction, CleanupAge, CleanupConfirm, CleanupData, CleanupPicks, CleanupProgress,
    CleanupRow,
};
pub use clip::{ClipKind, ClipRow};
pub use compose::{
    EmojiGroup, edit_changed, edit_doc, edit_text, emoji_groups, encode_outgoing, search_emoji,
};
pub use composer_bar::{ArchivedBar, ComposerBar};
pub use sync::CleanupCommand;
mod composer_assist;
mod conversation_window;
pub use add_list::{AddMany, ManyFrom, PeopleMany, list_paste, list_rest, list_text};
pub use alt_reminder::picture_to_describe;
pub use composer_assist::{
    LONG_PASTE_OFFER, PLUS_NEW_MESSAGE, PLUS_NONE, PLUS_UNKNOWN, PlusTarget, find_part,
    inserted_range, is_long_paste, plus_card_target, plus_reaction, plus_reaction_said,
    plus_target,
};
pub use composer_fit::{COMPOSER_MAX_LINES, ComposerFit, composer_fit};
pub use conversation_window::{
    conversation_window_corner, conversation_window_size, min_conversation_window,
    thread_window_key, window_parts,
};
pub use copy_image::{CopyImage, IMAGE_COPIED, IMAGE_COPY_FAILED, IMAGE_TOO_BIG, copy_image_items};
pub use custom_emoji::{CustomEmoji, CustomTarget};
pub use day_chip::{
    JumpPoint, JumpTarget, ListItem, day_chip_label, day_in, ends_day, header_items, jump_point,
    list_items, next_midnight, today_in,
};
pub use demo::LOOKED_FILES as DEMO_LOOKED_FILES;
#[cfg(feature = "test-support")]
pub use demo::dialog_submits as demo_dialog_submits;
pub use demo::media_dir as demo_media_dir;
pub use demo::remove_media as remove_demo_media;
#[cfg(feature = "test-support")]
pub use demo::set_hold as set_demo_hold;
#[cfg(feature = "test-support")]
pub use demo::set_latency as set_demo_latency;
#[cfg(feature = "test-support")]
pub use demo::set_older_activity as set_demo_older_activity;
pub use demo::video as demo_video;
pub use details::{
    AppRow, DetailsTab, DetailsView, DmPeer, Loadable, MemberNames, MemberRow,
    normalize_rename_name, validate_rename_name,
};
pub use display::{Display, HourClock, NameForm};
pub use dm_notice::{DmNotice, NoticeIcon, NoticeId};
pub use drafts::{composer_key, split_composer_key};
pub use due::{RemindTime, due_label, remind_options, remind_options_now};
pub use emoji_add::{
    AddPhase, AddSource, ChosenPicture, EMOJI_ADD_AVAILABLE, EMOJI_FRAMES_MAX, EMOJI_NAME_MAX,
    EMOJI_PICTURE_MAX, EmojiAddView, EmojiPicture, NameProblem, NewEmoji, PickedFile, PictureKind,
    PictureProblem, check_name, check_picture, emoji_addable, typed_name,
};
pub use emoji_names::{in_tone, skin_tone_choices};
pub use failed_edits::FailedEdit;
pub use file_edit::{DESCRIPTION_MAX, PendingMove, description_left, description_problem};
pub use files::{FileClass, FileItem, LargeView};
pub use files_filter::{FileKind, FilesBar, FilesFilter, FilesPeople};
pub use files_recent::FilesTab;
pub use find_section::find_in_section;
pub use folds::Folds;
pub use gallery::{
    BlockPictureIds, Gallery, GalleryButton, GalleryList, GalleryStep, PageState, Toward,
    attachment_picture_id, picture_key,
};
pub use gifs::{GifOpen, GifResults, GifStatus, GifTile};
pub use grid::{GridAt, GridKey, grid_first, grid_step};
pub use groups::GroupView;
pub use header::{
    APP_NAME, ChannelHeader, HEADER_FACES, HeaderFace, HeaderPeople, TitleRoom, fit_leading,
    title_room,
};
pub use header_tabs::{HeaderTab, TabChange, TabLayout, TabRow};
#[cfg(feature = "test-support")]
pub use idle::{core_delay, set_command_hold, set_core_delay};
pub use image_fold::{FILES_FOLD_ID, FoldAll, ImageFold, image_fold};
pub use join_bar::JoinBar;
pub use jump::{
    JUMP_LIMIT, JUMP_RECENTS, JumpItem, JumpKind, JumpRow, RECENT_LIMIT, jump_results, recent_items,
};
pub use kept_edits::KeptEdit;
pub use latest_pill::{LatestPill, PillList, PillPlace, SeenTo, first_new, pill};
pub use link_route::{
    LinkRoute, LinkWorkspace, channel_link, group_link, is_mention_link, route_link, user_link,
};
pub use login_start::{
    LoginRow, LoginStart, LoginState, TRAY_START_GRACE, login_row, not_installed,
    start_needs_window,
};
pub use media::{
    ClipKey, ClipLoad, ClipLoadState, DEFAULT_CACHE_CAP, DEFAULT_MEMORY_CAP, DownloadFolder,
    DownloadState, FolderRow, MediaKey, MediaOptions, MediaState, OpenAction, Opener, Resolved,
    folder_name_ok,
};
pub use menu_bar::{MenuBarCommand, MenuBarItem, MenuBarState, menu_bar};
pub use menu_fit::{PeekRow, peek_height};
pub use min_window::{
    LowWindow, MIN_WINDOW, Undersized, grown_to_min, low_window, min_window, screen_points,
    start_size, zoom_factor,
};
pub use mrkdwn::{
    EmojiRef, NameLookup, Span, TextStyle, emoji_ref, one_line, parse_mrkdwn, starts_with_paragraph,
};
pub use nav::{
    HISTORY_CAP, History, NavDir, NavTarget, Place, first_unread_ts, next_row, next_unread,
};
pub use nav_prefs::{
    NavRow, hidden_tabs, move_tab, move_workspace, nav_rows, ordered_workspaces, rail_split,
    rail_tile_rows, set_tab_shown, shown_tabs, step_tab,
};
pub use notify::{NoticeTarget, Notification, NotifyKind, batch_sounds, flash, flash_switch};
pub use notify_prefs::{
    BellChoice, ChannelBell, ChannelPrefs, Choice, DayFrom, DayMode, DayRowView, DaySchedule, Days,
    DndMenu, DndSchedule, DndState, ExceptionRow, HoursView, Level, NotifyPane, NotifyPrefs,
    PauseFor, PauseOption, SCHEDULE_DAYS, ScheduleView, TempMuteFor, TempMuteOption, TimeSelect,
    half_hours, keyword_ranges, parse_keywords, pause_options, snooze_minutes, time_label,
};
pub use notify_sound::{NotifyChoices, SEND_SOUND, SOUND_RATE, Sound, SoundChoices};
pub use on_view::{Choices, OnView, Prefs};
pub use pane_width::{SidePane, list_has_room, list_over_width, pane_widths, saved_width};
pub use pdf::{PdfDraw, PdfPages, PdfPicture, PdfView};
pub use people_view::{GroupRow, PeopleTab, PeopleView, PersonHit};
pub use permalink::{channel_url, copied_link, permalink, profile_url};
pub use pins::{PinsStatus, PinsView};
pub use profile::ProfileView;
pub use profile::edit::{
    EditField, EditForm, FieldId, InputKind, PROFILE_FIELDS_AVAILABLE, ProfileEdit, SaveAnswer,
    SaveState,
};
pub use profile::full::{AboutGroup, Contact, FieldView, FullProfileView};
pub use rail_tab::RailTab;
pub use read_state::ts_before;
pub use realtime::Realtime;
pub use refused_forms::{FormKey, FormText};
pub use reminders::Reminder;
pub use replies::{LastReply, Replier};
pub use richtext::{
    Broadcast, Doc, DocBlock, Inline, MarkdownConversion, PillNames, Style, fence_trigger,
    link_url, list_trigger, markdown_trigger, pasted_url, quote_trigger, unknown_label,
};
pub use rows::card_pictures::{card_block_id, card_image_id, card_thumb_id};
pub use rows::content::{
    AccessoryImage, AttachmentKind, AttachmentRow, BlockRow, ContextItem, ControlPress, ControlRow,
    ControlStyle, FieldRow, ForwardCard, IconLabel, Picture,
};
pub use rows::table::{TableAlign, TableColumnView, TableFold, TableLine, TableView, table_fold};
pub use saved::{LaterList, SavedItem};
pub use schedule::{
    Purpose, ScheduleOption, check_custom_now, custom_default, custom_default_now, date_choices,
    date_choices_now, date_field_label, date_label, parse_custom, quarter_hours,
    remind_custom_default, schedule_options, schedule_options_now, validate_custom, when_label,
};
pub use scheduled::{
    ComposerCleared, EditOutcome, EditStatus, ScheduledRow, ScheduledView, THREAD_UNKNOWN,
};
pub use search::{
    DateRange, Filter, LocalMsg, SearchQuery, Term, api_query, highlight, matches_local, parse,
    parse_at,
};
pub use search_filters::{
    DateChoice, DmPerson, FilterChip, FilterChoice, FilterEdit, FilterKind, HasKind, PeopleOptions,
    PersonOption, PickOption, set_filter,
};
pub use search_menu::{
    MenuAction, MenuItem, MenuLead, MenuModifier, MenuOpen, MenuRow, SearchMenu, search_menu,
};
pub use search_state::left_out::{
    Hidden, LeftOut, LeftOutChannel, LeftOutCommand, left_out_channels, left_out_matches,
    left_out_said,
};
pub use search_state::{SearchRow, SearchSpan};
pub use search_tabs::{
    SearchStatus, SearchTab, SearchTabs, SearchView, TabState, TabView, search_placeholder,
};
pub use search_ui::{HINT_LIMIT, HintKind, SearchHint, search_hints};
pub use section_rules::{SectionDrop, drop_on};
pub use send_check::{ASK_FROM, Audience, BroadcastAsk, Sending};
pub use settings::{
    Appearance, EnterKey, MessageLayout, Rgb, Settings, ThemeChoice, ThemeId, UiFont, UpArrow,
    ZOOM_STEPS,
};
pub use slack_api::SearchSort;
pub use slack_api::{BookmarkChange, FieldKind, Gif, Presence, ProfileChange};
pub use slack_pdf::{PageText, PdfError, Rgba, child_entry as pdf_child_entry, set_child_program};
pub use slash::{
    DndArg, EphemeralRow, FEEDBACK_URL, PaneCommand, SlashInput, SlashOpen, SlashOpened,
    dnd_minutes, is_slash_command, pane_command, parse as parse_slash, runs_beside_files,
};
pub use snippet::{
    SNIPPET_MAX_BYTES, SNIPPET_TYPES, SnippetDraft, SnippetPhase, SnippetProblem, SnippetSend,
    SnippetType, snippet_file_name, snippet_problem,
};
pub use source::{AppSource, ChannelAdminSource, DemoWorkspace, PeopleSource, SlackSource, Source};
pub use spelling::{spell_applied, spell_automatic, spell_skip, spell_toggled};
pub use status::{ClearAfter, SelfStatus, StatusChip};
pub use status_dialog::{StatusDialog, StatusSuggestion};
pub use sync::APP_ACTIONS_AVAILABLE;
pub use sync::MPIM_MAX;
pub use sync::SCHEDULING_AVAILABLE;
pub use sync::quit_question;
#[cfg(feature = "test-support")]
pub use sync::team_media_dir;
pub use sync::{
    Availability, BookmarkCommand, ChannelAdminCommand, Command, ConvView, Core, EmojiAddCommand,
    FilesCommand, ForwardTarget, GifCommand, NoticeCommand, PdfCommand, RailBadge,
    ScheduledCommand, ShareCommand, SnippetCommand, Status, TextFilesCommand, ThreadsCommand,
    Toast, ViewState, VipCommand, Win, WindowCommand,
};
pub use text_files::{TextDoc, TextLine, TextLoad, TextPreview, TextView};
pub use theme::{
    APP_BADGE, APP_PRESENCE, APP_PRESENCE_DARK, CUSTOM_SWATCHES, CustomTheme, HexInput, PRESETS,
    Palette, RailInks, SharedTheme, ThemeSlot, ThemeStringError, can_import, effective_theme,
    hex_input, ink_on_ground, palette, parse_theme, ring_on, text_on_ground, theme_in_text,
    theme_string,
};
pub use toolbar_place::{
    BesideEdit, Block, VSpan, beside_edit, bridge, bridge_above, clear_of_chip, clear_of_pill,
    may_meet_chip, next_day_chip, rise_off_edit, toolbar_rise,
};
pub use top_slots::TopSlot;
pub use tray::{
    TRAY_HOST_GRACE, TrayCommand, TrayEntry, TrayGlyph, TrayGrace, TrayInput, TrayView, can_reopen,
    must_reopen, tray_live, tray_setting_label, tray_view,
};
pub use type_select::TypeSelect;
pub use typing::TypingEntry;
pub use tz::{system_tz, tz_from};
pub use unread_bar::{BarSight, UnreadBar};
pub use unsent::KeptNewMessage;
#[cfg(feature = "test-support")]
pub use update::{Clock, Fetch, Timing};
pub use update::{UpdateChecker, UpdateNotice, newer};
pub use uploads::{
    ComposerRestore, MAX_FILE_BYTES, MAX_FILES, NEW_MESSAGE_KEY, NewMessageOutcome, PendingFileRow,
    PendingGif, PendingStrip, RecordingOutcome, merge_restore, merge_restore_doc,
    new_message_can_send,
};
pub use view::{
    ChannelKind, ChannelRow, FileLook, FileRow, ImagePreview, JoinRun, Membership, MessageRow,
    ReactionRow, RowContext, SendState, SidebarSection, ThreadView, badge_text, day_neighbour,
    initial, message_neighbours, message_rows, newest_message, oldest_message, page_neighbour,
    reply_label, size_label,
};
pub use view_sidebar::{SectionKind, Show, SidebarLayout, Sort, out_of_sight, sidebar};
pub use viewer::{FullImage, ImageViewer, ViewerKind, pinch_factor, wheel_factor};
pub use views::{
    ActivityFilter, ActivityKinds, DmList, DmRow, DraftsTab, LaterTab, SideChoice, SideEmpty,
    ThreadItem, ThreadList, TopItem, UnreadEmpty, UnreadFilter, UnreadGroup, UnreadList,
    UnreadScope, UnreadSection, UnreadSort, ViewBody, ViewData, ViewKind, ViewStatus, Visible,
    name_matches,
};
pub use window::{DayScroll, HighlightPane, LatestJump};
pub use window_memory::{SavedWindow, fitted_to_screen, moved_onto_screen, window_onto_screen};
pub use words::word_at;
pub use workspaces::{
    RailKey, RailPolicy, active_after_remove, count_label, rail_policy, rail_target,
    session_ended_text, signed_in_count, tile_badge,
};
