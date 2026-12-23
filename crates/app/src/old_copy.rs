//! macOS runs 0.2.0-beta.3 (the old bundle id) beside this build, both on the same data. A start
//! gives way to it instead. Can go once beta 3 is no longer around.

/// Whether this start gives way: a real run from an app bundle while the old copy runs.
pub fn gives_way(real: bool, bundled: bool, old_running: impl FnOnce() -> bool) -> bool {
    real && bundled && old_running()
}

/// Whether an app with the old bundle id is running.
#[cfg(target_os = "macos")]
pub fn old_copy_running() -> bool {
    let id = objc2_foundation::NSString::from_str(crate::INSTANCE_LOCK);
    objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(&id)
        .firstObject()
        .is_some()
}

/// Says why this start ends, in a blocking alert. Never quits the old copy.
#[cfg(target_os = "macos")]
pub fn warn() {
    rune::MessageDialog::warning("An older Rusty Slack is still running")
        .detail("Quit it from its menu bar or Dock icon, then open this version again.")
        .show();
}
