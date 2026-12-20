//! The words for a command that did not run. Slack's own copy is not known beyond its codes
//! (reference, "Slash commands"), so these are plain sentences naming the command as typed.

/// What a failed command shows, or `None` for nothing (`silence_error`). `disp` is the command
/// as typed.
pub(crate) fn command_error(e: &slack_api::Error, disp: &str) -> Option<String> {
    let slack_api::Error::Slack { code } = e else {
        return Some(format!("{disp} could not run. Try again."));
    };
    Some(match code.as_str() {
        "silence_error" => return None,
        "restricted_action" => format!(
            "You are not allowed to use {disp}. Talk to your Workspace Owner for more information."
        ),
        "unknown_command" => unknown(disp),
        "restricted_in_threads" => in_threads(disp),
        "dispatch_failed" => format!("{disp} failed: the app did not respond."),
        "dlp_user_warning" => format!("{disp} was blocked by your organization's policy."),
        other => {
            let code: String = other
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(60)
                .collect();
            format!("{disp} failed with the error \"{code}\".")
        }
    })
}

pub(crate) fn unknown(disp: &str) -> String {
    format!("Sorry, {disp} is not a valid command.")
}

pub(crate) fn in_threads(disp: &str) -> String {
    format!("{disp} can't be used in threads.")
}

/// A built-in used without what it needs: its usage line.
pub(crate) fn usage(disp: &str, usage: &str) -> String {
    format!("Usage: {disp} {usage}").trim_end().to_string()
}
