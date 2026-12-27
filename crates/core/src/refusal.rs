//! Why Slack refused, in plain words: one table for every write and for the status line. A
//! code without words is named in brackets, so that a report can name it.

use slack_api::Error;

/// The words for `code`; `what` ends "You don't have permission to ..." ("do this").
fn reason(code: &str, what: &str) -> Option<String> {
    let words = match code {
        // A family: `restricted_action_read_only_channel` and others.
        c if c.starts_with("restricted_action") => {
            return Some(format!("You don't have permission to {what}."));
        }
        "not_authorized" | "no_permission" | "permission_denied" => {
            return Some(format!("You don't have permission to {what}."));
        }
        "user_is_restricted" => return Some(format!("Guest accounts can't {what}.")),
        "enterprise_is_restricted" => "Your organization doesn't allow this.",
        "ekm_access_denied" => "Your organization's encryption keys don't allow this right now.",
        "team_access_not_granted" => "This app has no access to that workspace.",
        "not_allowed_token_type" => "Slack doesn't allow this from this app.",
        "team_added_to_org" => "Your workspace is moving to an organization. Try again later.",
        "org_login_required" => "Sign in to your organization again to do this.",
        "posting_to_general_channel_denied" => "You don't have permission to post in #general.",
        "cant_update_message" => "This message can't be edited.",
        "edit_window_closed" => "It is too late to edit this message.",
        "message_not_found" => "This message is no longer there.",
        "cant_delete_message" => "This message can't be deleted.",
        "thread_locked" => "This thread is locked.",
        "thread_not_found" => "This thread is no longer there.",
        "too_many_reactions" => "This message has too many reactions.",
        "too_many_pins" => "This channel has too many pins.",
        "storage_limit_reached" => "The workspace is out of file storage.",
        "cannot_dm_bot" => "This app doesn't take messages.",
        "msg_too_long" => "The message is too long.",
        "no_text" => "There is no text to send.",
        "invalid_name" => "Slack doesn't accept this name.",
        "user_not_found" => "Slack doesn't know this person.",
        "channel_not_found" => "This conversation is no longer available.",
        "is_archived" => "This channel is archived.",
        "not_in_channel" => "You are not in this channel.",
        "channel_frozen" => "This channel is frozen and can't be changed.",
        "cant_archive_general" => "You can't archive #general.",
        "cant_archive_required" => {
            "This channel is required by your organization and can't be archived."
        }
        "ratelimited" | "rate_limited" => "Slack is busy. Try again in a minute.",
        "internal_error" | "fatal_error" | "service_unavailable" | "request_timeout" => {
            "Slack had a problem. Please try again."
        }
        _ => return None,
    };
    Some(words.into())
}

/// `code` in words: the write's own `over` first, then the table, else the code in brackets.
pub(crate) fn of(code: &str, what: &str, over: &[(&str, &str)]) -> String {
    let own = over.iter().find(|(c, _)| *c == code);
    own.map(|(_, words)| words.to_string())
        .or_else(|| reason(code, what))
        .unwrap_or_else(|| {
            let code: String = code
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(60)
                .collect();
            format!("Slack returned an error ({code}).")
        })
}

/// A write's "Couldn't ... . Try again." with why Slack refused in place of "Try again.": a
/// retry cannot succeed then. Any other text is kept.
pub(crate) fn failed(e: &Error, text: &str) -> String {
    let Some(base) = text.strip_suffix(" Try again.") else {
        return text.into();
    };
    match e {
        Error::Slack { code } => format!("{base} {}", of(code, "do this", &[])),
        Error::Unsupported => base.into(),
        _ => text.into(),
    }
}

/// Slack's own trouble, which says nothing about what was asked.
fn passing(code: &str) -> bool {
    matches!(
        code,
        "internal_error"
            | "fatal_error"
            | "service_unavailable"
            | "request_timeout"
            | "ratelimited"
            | "rate_limited"
    )
}

/// The words alone when Slack's code says why `what` was refused; else [`failed`] of `other`.
pub(crate) fn why(e: &Error, what: &str, over: &[(&str, &str)], other: &str) -> String {
    match e {
        Error::Slack { code }
            if over.iter().any(|(c, _)| c == code)
                || !passing(code) && reason(code, what).is_some() =>
        {
            of(code, what, over)
        }
        _ => failed(e, other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODES: &str = "cant_update_message edit_window_closed message_not_found \
        cant_delete_message too_many_reactions ekm_access_denied team_access_not_granted \
        posting_to_general_channel_denied too_many_pins storage_limit_reached \
        not_allowed_token_type cannot_dm_bot msg_too_long no_text restricted_action \
        restricted_action_read_only_channel thread_locked internal_error fatal_error \
        service_unavailable request_timeout team_added_to_org invalid_name user_not_found \
        channel_not_found is_archived not_in_channel user_is_restricted no_permission \
        not_authorized permission_denied enterprise_is_restricted org_login_required \
        thread_not_found channel_frozen cant_archive_general cant_archive_required ratelimited \
        rate_limited";

    fn slack(code: &str) -> Error {
        Error::Slack { code: code.into() }
    }

    #[test]
    fn every_known_code_is_a_sentence_without_the_code() {
        for code in CODES.split_whitespace() {
            let said = of(code, "do this", &[]);
            assert!(
                said.ends_with('.') && !said.contains(code),
                "{code}: {said}"
            );
            assert!(!said.contains('_') && !said.contains('('), "{code}: {said}");
        }
    }

    #[test]
    fn an_unknown_code_is_kept_in_brackets() {
        assert_eq!(
            of("brand_new<x>", "do this", &[]),
            "Slack returned an error (brand_newx)."
        );
        assert_eq!(
            failed(&slack("odd"), "Couldn't pin the message. Try again."),
            "Couldn't pin the message. Slack returned an error (odd)."
        );
    }

    #[test]
    fn a_refusal_replaces_try_again() {
        let said = |e: Error| failed(&e, "No. Try again.");
        assert_eq!(said(slack("is_archived")), "No. This channel is archived.");
        assert_eq!(
            said(slack("fatal_error")),
            "No. Slack had a problem. Please try again."
        );
        assert_eq!(said(Error::Unsupported), "No.");
        let lost = Error::Decode(serde_json::from_str::<u8>("x").unwrap_err());
        assert_eq!(said(lost), "No. Try again.");
        assert_eq!(failed(&slack("odd"), "Kept as is."), "Kept as is.");
    }

    #[test]
    fn a_writes_own_words_win() {
        let over = [("is_archived", "Mine.")];
        assert_eq!(why(&slack("is_archived"), "x", &over, "No."), "Mine.");
        assert_eq!(
            why(&slack("user_is_restricted"), "rename it", &[], "No."),
            "Guest accounts can't rename it."
        );
        assert_eq!(
            why(&slack("fatal_error"), "x", &[], "No. Try again."),
            "No. Slack had a problem. Please try again."
        );
    }
}
