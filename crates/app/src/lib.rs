//! Rune UI only: draws `slack-core` view data and sends commands.

pub mod badge;
pub mod lifecycle;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod login;
pub mod microphone;
pub mod notify;
pub mod old_copy;
pub mod sound;
pub mod startup;
pub mod tray;
pub mod tray_icon;
pub mod ui;

pub use slack_core::system_tz;

/// The app's identity: bundle id on macOS, AppUserModelID on Windows and tray id
/// (Linux's window class and desktop entry are `rusty-slack`).
pub const APP_ID: &str = "be.casperverswijvelt.rustyslack";

/// The single-instance name. It keeps the id of releases up to 0.2.0-beta.3, so that on Windows
/// and Linux those and newer builds notice each other: two at once on the same data can damage
/// the cache. A bundled macOS app claims no name (Launch Services keeps one per bundle id).
pub const INSTANCE_LOCK: &str = "be.verswijvelt.rusty-slack";

/// The embedded Lato faces (OFL, `assets/fonts/OFL.txt`): the app, the tests and the benchmark
/// all load this list.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Lato-Regular.ttf"),
    include_bytes!("../assets/fonts/Lato-Bold.ttf"),
    include_bytes!("../assets/fonts/Lato-Black.ttf"),
    include_bytes!("../assets/fonts/Lato-Italic.ttf"),
    include_bytes!("../assets/fonts/Lato-BoldItalic.ttf"),
];
