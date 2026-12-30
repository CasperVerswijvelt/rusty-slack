//! What the audit finds and what stays, grouped by why. One entry per line: its rule, the key
//! (or `role: detail`) and a scene.

use super::{Known, known};
use rune::A11yAuditRule::*;

pub(super) const KNOWN: &[&[Known]] = &[
    TEXT_FIELDS,
    GRIPS,
    ACTIVE_OPTIONS,
    PICTURE_EMOJI,
    FIELD_VALUES,
    START_TITLES,
];

// Lasting: a text field is one line of text, and the box drawn round it is larger.
#[rustfmt::skip]
const TEXT_FIELDS: &[Known] = &[
    known(SmallTarget, "files-pick-field", "files-picker"),
    known(SmallTarget, "forward-to", "t12-forward-dropdown"),
    known(SmallTarget, "add-people-field", "add_people"),
    known(SmallTarget, "app-dialog-1-title-title", "app-dialog"),
    known(SmallTarget, "app-dialog-1-agenda-link-agenda-link", "app-dialog-controls"),
    known(SmallTarget, "app-dialog-1-contact-contact", "app-dialog-controls"),
    known(SmallTarget, "app-dialog-1-seats-seats", "app-dialog-controls"),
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
    known(SmallTarget, "section-find-field", "section-find"),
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
    known(FocusRoleMismatch, "section-find-row-*", "section-find"),
    known(FocusRoleMismatch, "new-person-*", "new-message-chips"),
    known(FocusRoleMismatch, "vip-match-*", "vip-prefs-small"),
];

// Lasting: a dialog that opens with nothing to use yet starts on its title, as WAI-ARIA asks.
#[rustfmt::skip]
const START_TITLES: &[Known] = &[
    known(FocusRoleMismatch, "group-title", "group-dialog"),
];

// Lasting: a field of an app's dialog shows its value in the box and its label above; the name
// starts with the label.
#[rustfmt::skip]
const FIELD_VALUES: &[Known] = &[
    known(LabelInNameMismatch, "app-dialog-1-room-room", "app-dialog"),
    known(LabelInNameMismatch, "app-dialog-1-day-day", "app-dialog"),
    known(LabelInNameMismatch, "app-dialog-1-announce-in-announce-in", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-attendees-attendees", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-backup-backup", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-channel-channel", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-conversation-conversation", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-doors-open-doors-open", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-equipment-equipment", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-floor-floor", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-host-host", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-project-project", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-projects-projects", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-remind-remind", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-starts-starts", "app-dialog-controls"),
    known(LabelInNameMismatch, "app-dialog-1-tell-tell", "app-dialog-controls"),
];

// Lasting: a custom emoji's picture reads :name:, its control says the name.
#[rustfmt::skip]
const PICTURE_EMOJI: &[Known] = &[
    known(LabelInNameMismatch, "emoji-*", "emoji-add-footer"),
    known(LabelInNameMismatch, "reaction-*", "compact-day-line"),
    known(LabelInNameMismatch, "section-header-*", "arrange-custom-emoji"),
];
