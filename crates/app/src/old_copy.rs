//! macOS runs 0.2.0-beta.3 (the old bundle id) beside this build, both on the same data. A start
//! gives way to it instead. Can go once beta 3 is no longer around.

/// Whether this start gives way: a real run from an app bundle while the old copy runs.
pub fn gives_way(real: bool, bundled: bool, old_running: impl FnOnce() -> bool) -> bool {
    real && bundled && old_running()
}

/// Brings a running old copy to the front. False when there is none. Never quits it.
#[cfg(target_os = "macos")]
pub fn activate_old_copy() -> bool {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
    let id = objc2_foundation::NSString::from_str(crate::INSTANCE_LOCK);
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    let Some(old) = running.firstObject() else {
        return false;
    };
    old.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
    true
}
