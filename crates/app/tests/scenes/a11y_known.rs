//! What the audit finds today, grouped by the task of `docs/plans/a11y-2.md` that fixes it, then
//! what stays and why. One entry per line: its rule, the key (or `role: detail`) and a scene.

use super::{Known, known};
use rune::A11yAuditRule::*;

pub(super) const KNOWN: &[&[Known]] = &[
    Q1,
    Q2,
    Q3,
    Q4,
    Q5,
    Q6,
    Q7,
    Q8,
    Q9,
    Q10,
    TEXT_FIELDS,
    GRIPS,
    ACTIVE_OPTIONS,
    PICTURE_EMOJI,
];

#[rustfmt::skip]
const Q1: &[Known] = &[
    known(SmallTarget, "retry-*", "failed-send"),
    known(SmallTarget, "remove-*", "failed-send"),
    known(SmallTarget, "ephemeral-dismiss-*", "compact-ephemeral"),
    known(SmallTarget, "view-message-*", "compact-links"),
    known(SmallTarget, "title-*", "compact-links"),
];

#[rustfmt::skip]
const Q2: &[Known] = &[
    known(UnnamedControl, "draft-actions-*", "drafts-hover"),
    known(UnnamedControl, "file-row-*-actions", "files-filtered"),
    known(UnnamedControl, "later-actions-*", "side-later"),
    known(UnnamedControl, "link-row-*-actions", "tab-files"),
    known(UnnamedControl, "scheduled-actions-*", "scheduled-edit"),
    known(UnnamedControl, "unread-row-*", "compact-unreads"),
    known(FocusRoleMismatch, "later-tab-progress", "side-later"),
    known(SmallTarget, "search-retry", "search-error"),
    known(SmallTarget, "tab-links-retry", "tab-files-failed"),
    known(LabelInNameMismatch, "browse-*", "browser"),
    known(LabelInNameMismatch, "dm-row-*", "side-dms-picked"),
    known(LabelInNameMismatch, "draft-open-*", "drafts-hover"),
    known(LabelInNameMismatch, "file-row-*", "files-filtered"),
    known(LabelInNameMismatch, "link-row-*", "tab-files"),
    known(LabelInNameMismatch, "later-item-*", "side-later"),
    known(LabelInNameMismatch, "people-row-*", "people"),
    known(LabelInNameMismatch, "new-person-*", "new-message-chips"),
    known(LabelInNameMismatch, "files-chip-*", "files-filtered"),
    known(LabelInNameMismatch, "search-chip-*", "search-controls-filters-set"),
    known(LabelInNameMismatch, "search-opt-*", "search-controls-from-picker"),
    known(LabelInNameMismatch, "search-tab-*", "search-controls-filters-set"),
    known(LabelInNameMismatch, "sm-conv-*", "search-hints-people"),
    known(LabelInNameMismatch, "sm-hint-*", "search-hints"),
    known(LabelInNameMismatch, "sm-show", "search-hints"),
    known(FocusRoleMismatch, "activity-tab-*", "view-activity"),
    known(LabelInNameMismatch, "activity-item-*", "view-activity"),
    known(LabelInNameMismatch, "files-opt-*", "files-picker"),
    known(LabelInNameMismatch, "pin-row-*", "t10-pins"),
];

#[rustfmt::skip]
const Q3: &[Known] = &[
    known(FocusRoleMismatch, "button: interactive button is not focusable", "arrange-custom-emoji"),
    known(FocusRoleMismatch, "rail-tile-*", "arrange-custom-emoji"),
    known(SmallTarget, "button: hit target *x13.0 pt *", "arrange-custom-emoji"),
    known(LabelInNameMismatch, "rail-self", "rail_paused"),
    known(LabelInNameMismatch, "rail-tile-*", "arrange-custom-emoji"),
    known(LabelInNameMismatch, "workspace-tile-*", "rail-drag-tile"),
];

#[rustfmt::skip]
const Q4: &[Known] = &[
    known(UnnamedControl, "viewer-panel", "text-viewer"),
    known(UnnamedControl, "viewer-stage", "image-viewer"),
    known(UnnamedImage, "viewer-image", "image-viewer"),
    known(UnnamedImage, "attachment-image-*", "picture-gif-folded"),
    known(FocusRoleMismatch, "viewer-zoom-slider", "image-viewer"),
    known(SmallTarget, "fold-card-*", "compact-links"),
    known(SmallTarget, "fold-file-*", "compact-file-card"),
    known(SmallTarget, "fold-pic-*", "compact-links"),
    known(SmallTarget, "*text-more-*", "side-dms-picked"),
    known(SmallTarget, "text-open-*", "snippet-expanded"),
    known(LabelInNameMismatch, "*file-open-*", "side-dms-picked"),
];

#[rustfmt::skip]
const Q5: &[Known] = &[
    known(SmallTarget, "author-*", "arrange-custom-emoji"),
    known(SmallTarget, "replies-*", "compact-day-line"),
    known(SmallTarget, "thread-broadcast", "emoji-only-thread"),
    known(SmallTarget, "format-*", "arrange-custom-emoji"),
    known(SmallTarget, "edit-format-*", "compact-edit"),
    known(SmallTarget, "thread-format-*", "emoji-only-thread"),
    known(SmallTarget, "scheduled-edit-format-*", "scheduled-edit"),
    known(SmallTarget, "details-edit-*", "channel-admin-settings-off"),
    known(SmallTarget, "pending-remove-*", "gif-picked"),
    known(LabelInNameMismatch, "composer-aa", "arrange-custom-emoji"),
    known(LabelInNameMismatch, "edit-aa", "compact-edit"),
    known(LabelInNameMismatch, "thread-composer-aa", "emoji-only-thread"),
    known(LabelInNameMismatch, "scheduled-edit-aa", "scheduled-edit"),
    known(LabelInNameMismatch, "ac-row-*", "autocomplete_commands"),
    known(LabelInNameMismatch, "header-avatar-button", "jump-mention"),
    known(LabelInNameMismatch, "header-name", "arrange-custom-emoji"),
    known(LabelInNameMismatch, "DDEMO*", "arrange-custom-emoji"),
    known(LabelInNameMismatch, "GDEMO*", "arrange-custom-emoji"),
    known(LabelInNameMismatch, "top-drafts", "arrange-custom-emoji"),
    known(LabelInNameMismatch, "top-scheduled", "scheduled-edit"),
    known(SmallTarget, "pin-avatar-*", "t10-pins"),
    known(SmallTarget, "pin-author-*", "t10-pins"),
    known(SmallTarget, "pending-retry-*", "upload-strip-failed"),
];

#[rustfmt::skip]
const Q6: &[Known] = &[
    known(SmallTarget, "form-toggle", "create-channel"),
    known(SmallTarget, "posting-mentions", "channel-admin-posting"),
    known(SmallTarget, "status-pause", "status-custom"),
    known(SmallTarget, "full-profile-link-*", "full-profile"),
    known(SmallTarget, "forward-chip-remove", "files-share"),
    known(SmallTarget, "new-chip-remove-*", "new-message-chips"),
    known(LabelInNameMismatch, "status-clear-after", "status-custom"),
    known(LabelInNameMismatch, "status-date", "status-custom"),
    known(LabelInNameMismatch, "status-time", "status-custom"),
    known(LabelInNameMismatch, "snippet-type", "snippet-dialog-empty"),
    known(LabelInNameMismatch, "full-profile-vip", "full-profile"),
    known(LabelInNameMismatch, "profile-vip", "vip-card"),
    known(LabelInNameMismatch, "profile-edit-*", "full-profile-edit"),
    known(LabelInNameMismatch, "member-*", "full-profile"),
    known(LabelInNameMismatch, "bulk-row-*", "bulk-checked"),
    known(LabelInNameMismatch, "vip-match-*", "vip-prefs-small"),
    known(SmallTarget, "add-people-chip-remove-*", "add_people"),
    known(LabelInNameMismatch, "add-people-person-*", "add_people"),
];

#[rustfmt::skip]
const Q7: &[Known] = &[
    known(SmallTarget, "toast-undo", "view-unreads-empty"),
];

#[rustfmt::skip]
const Q8: &[Known] = &[];

#[rustfmt::skip]
const Q9: &[Known] = &[];

#[rustfmt::skip]
const Q10: &[Known] = &[];

// Lasting: a text field is one line of text, and the box drawn round it is larger.
#[rustfmt::skip]
const TEXT_FIELDS: &[Known] = &[
    known(SmallTarget, "files-pick-field", "files-picker"),
    known(SmallTarget, "forward-to", "t12-forward-dropdown"),
    known(SmallTarget, "add-people-field", "add_people"),
    known(SmallTarget, "search-field", "arrange-custom-emoji"),
    known(SmallTarget, "search-pick-field", "search-controls-from-picker"),
    known(SmallTarget, "browser-input", "browser"),
    known(SmallTarget, "bulk-find", "bulk-checked"),
    known(SmallTarget, "details-member-search", "status-members"),
    known(SmallTarget, "dm-find", "side-dms-picked"),
    known(SmallTarget, "edit-input", "compact-edit"),
    known(SmallTarget, "scheduled-edit-input", "scheduled-edit"),
    known(SmallTarget, "emoji-add-name", "emoji-add-alias"),
    known(SmallTarget, "emoji-search", "emoji-add-footer"),
    known(SmallTarget, "files-find", "files-filtered"),
    known(SmallTarget, "form-input*", "bookmark-edit"),
    known(SmallTarget, "forward-note", "files-share"),
    known(SmallTarget, "gif-search", "gif-picker"),
    known(SmallTarget, "link-text", "link_dialog"),
    known(SmallTarget, "link-url", "link_dialog"),
    known(SmallTarget, "new-message-to", "new-message"),
    known(SmallTarget, "people-find", "people"),
    known(SmallTarget, "prefs-keywords", "prefs_notifications"),
    known(SmallTarget, "profile-edit-*", "full-profile-edit"),
    known(SmallTarget, "shortcuts-find", "shortcuts"),
    known(SmallTarget, "snippet-title", "snippet-dialog-empty"),
    known(SmallTarget, "status-input", "status-low"),
    known(SmallTarget, "theme-hex-*", "prefs"),
    known(SmallTarget, "theme-import", "prefs"),
    known(SmallTarget, "vip-search", "vip-prefs-no-match"),
];

// Lasting: Rune's own pane grips, 6 pt wide; the keys step them too.
#[rustfmt::skip]
const GRIPS: &[Known] = &[
    known(SmallTarget, "sidebar-grip", "arrange-custom-emoji"),
    known(SmallTarget, "inspector-grip", "emoji-only-thread"),
];

// Lasting: an option the arrows reach while the field keeps the keys.
#[rustfmt::skip]
const ACTIVE_OPTIONS: &[Known] = &[
    known(FocusRoleMismatch, "files-opt-*", "files-picker"),
    known(FocusRoleMismatch, "forward-target-*", "t12-forward-dropdown"),
    known(FocusRoleMismatch, "add-people-person-*", "add_people"),
    known(FocusRoleMismatch, "sm-*", "search-hints"),
    known(FocusRoleMismatch, "search-opt-*", "search-controls-from-picker"),
    known(FocusRoleMismatch, "new-person-*", "new-message-chips"),
    known(FocusRoleMismatch, "vip-match-*", "vip-prefs-small"),
];

// Lasting: a custom emoji's picture reads :name:, its control says the name.
#[rustfmt::skip]
const PICTURE_EMOJI: &[Known] = &[
    known(LabelInNameMismatch, "emoji-*", "emoji-add-footer"),
    known(LabelInNameMismatch, "reaction-*", "compact-day-line"),
    known(LabelInNameMismatch, "section-header-*", "arrange-custom-emoji"),
];
