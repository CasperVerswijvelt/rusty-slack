//! Headless benchmarks on demo data, all `#[ignore]`d.

// Reads CPU clocks through `clock_gettime`, which MSVC does not have.
#[cfg(unix)]
mod action_bench;
mod memory_bench;
mod scroll_bench;
#[cfg(unix)]
mod size_bench;
#[path = "../support/mod.rs"]
mod support;
