//! Holds the calls of a [`super::Fake`] until a test lets them go.

use super::{Arc, Mutex, Semaphore};

/// A gate a test can put up after start: calls wait for a permit while it is set.
pub type Gate = Arc<Mutex<Option<Arc<Semaphore>>>>;

pub async fn pass(gate: &Gate) {
    let g = gate.lock().unwrap().clone();
    if let Some(g) = g {
        g.acquire().await.unwrap().forget();
    }
}

/// Holds every call behind `gate` from now on.
pub fn hold(gate: &Gate) {
    *gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
}

/// Lets held calls go and stops holding.
pub fn release(gate: &Gate) {
    if let Some(s) = gate.lock().unwrap().take() {
        s.add_permits(100);
    }
}
