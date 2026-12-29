//! How much stack the window needs.

use crate::support::{demo_state, launch};

/// The window is built by value, deep and unoptimised in a test: it once grew to the 2 MB of a
/// test thread and aborted the run with no test to blame. This fails while there is still room.
/// Dev profile only: an optimised build needs far less and would guard nothing.
#[cfg(debug_assertions)]
#[test]
fn the_first_demo_frame_fits_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(1536 * 1024)
        .spawn(|| drop(launch(demo_state(), true)))
        .unwrap()
        .join()
        .unwrap();
}
