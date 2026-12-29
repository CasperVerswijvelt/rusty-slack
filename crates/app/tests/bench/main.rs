//! Headless benchmarks on demo data, all `#[ignore]`d.

// Reads CPU clocks through `clock_gettime`, which MSVC does not have.
#[cfg(unix)]
mod action_bench;
mod memory_bench;
// Instructions, footprint and allocation counts come from macOS calls.
#[cfg(target_os = "macos")]
mod picture_bench;
#[cfg(target_os = "macos")]
mod picture_rig;
#[cfg(target_os = "macos")]
mod picture_scene;
mod scroll_bench;
#[cfg(unix)]
mod size_bench;
#[cfg(target_os = "macos")]
mod slow_source;
#[path = "../support/mod.rs"]
mod support;
mod table_bench;
#[cfg(target_os = "macos")]
mod window_bench;
