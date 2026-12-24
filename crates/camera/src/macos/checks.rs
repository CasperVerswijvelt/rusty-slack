//! The decisions of the backend, with no AVFoundation call.

use crate::{CameraError, FinishReason};

/// What must hold before a session exists. Later checks do not run when an earlier one fails:
/// without the usage texts macOS ends an app that touches the devices.
pub(super) fn preflight<C, M>(
    usage_texts: [Option<String>; 2],
    allowed: impl FnOnce() -> bool,
    devices: impl FnOnce() -> (Option<C>, Option<M>),
) -> Result<(C, M), CameraError> {
    let missing = |text: &Option<String>| text.as_deref().is_none_or(|t| t.trim().is_empty());
    if usage_texts.iter().any(missing) {
        return Err(CameraError::MissingUsageString);
    }
    // Opening a device would ask by itself, and a refused one records black or silence.
    if !allowed() {
        return Err(CameraError::Start("no permission".into()));
    }
    match devices() {
        (None, _) => Err(CameraError::NoCamera),
        (_, None) => Err(CameraError::NoMicrophone),
        (Some(camera), Some(microphone)) => Ok((camera, microphone)),
    }
}

/// The error a file was closed with.
pub(super) struct FinishError {
    /// The time limit ended it.
    pub limit: bool,
    /// `AVErrorRecordingSuccessfullyFinishedKey`: the file is whole all the same.
    pub playable: Option<bool>,
    /// Domain and code. The system's own text can hold a path.
    pub detail: String,
}

/// Why the file was closed, and whether it is whole.
pub(super) fn ending(
    asked: bool,
    error: Option<FinishError>,
) -> (FinishReason, Result<(), CameraError>) {
    let reason = match &error {
        Some(e) if e.limit => FinishReason::Limit,
        _ if asked => FinishReason::Asked,
        _ => FinishReason::Other,
    };
    let result = match error {
        Some(e) if e.playable != Some(true) => Err(CameraError::Save(e.detail)),
        _ => Ok(()),
    };
    (reason, result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts() -> [Option<String>; 2] {
        [Some("camera".into()), Some("microphone".into())]
    }

    #[test]
    fn missing_usage_strings_fail_before_capture() {
        let text = |t: &str| Some(t.to_string());
        for texts in [
            [None, text("microphone")],
            [text("camera"), None],
            [text("camera"), text(" ")],
        ] {
            let found = preflight::<(), ()>(
                texts,
                || panic!("asked for the permission"),
                || panic!("looked for devices"),
            );
            assert_eq!(found, Err(CameraError::MissingUsageString));
        }
    }

    #[test]
    fn no_permission_fails_before_a_device_is_touched() {
        let found = preflight::<(), ()>(texts(), || false, || panic!("looked for devices"));
        assert!(matches!(found, Err(CameraError::Start(_))));
    }

    #[test]
    fn no_microphone_fails_before_capture() {
        let with = |camera, microphone| preflight(texts(), || true, || (camera, microphone));
        assert_eq!(with(Some(1), None::<i32>), Err(CameraError::NoMicrophone));
        assert_eq!(with(None, Some(2)), Err(CameraError::NoCamera));
        assert_eq!(with(None, None), Err(CameraError::NoCamera));
        assert_eq!(with(Some(1), Some(2)), Ok((1, 2)));
    }

    fn error(limit: bool, playable: Option<bool>) -> Option<FinishError> {
        Some(FinishError {
            limit,
            playable,
            detail: "domain -1".into(),
        })
    }

    #[test]
    fn a_finish_says_why_and_whether_the_file_is_whole() {
        use FinishReason::*;
        let failed = || Err(CameraError::Save("domain -1".into()));
        // Asked for.
        assert_eq!(ending(true, None), (Asked, Ok(())));
        assert_eq!(ending(true, error(false, Some(true))), (Asked, Ok(())));
        assert_eq!(ending(true, error(false, None)), (Asked, failed()));
        // The time limit.
        assert_eq!(ending(false, error(true, Some(true))), (Limit, Ok(())));
        assert_eq!(ending(true, error(true, Some(true))), (Limit, Ok(())));
        assert_eq!(ending(false, error(true, Some(false))), (Limit, failed()));
        // Nobody asked: whole or not, it is no normal end.
        assert_eq!(ending(false, None), (Other, Ok(())));
        assert_eq!(ending(false, error(false, Some(true))), (Other, Ok(())));
        // A plain error.
        assert_eq!(ending(false, error(false, Some(false))), (Other, failed()));
        assert_eq!(ending(false, error(false, None)), (Other, failed()));
    }
}
