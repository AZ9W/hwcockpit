// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What wakes the window when something it draws has changed (ADR-0226).
//!
//! The bridge's thread fills the model and has the window drawn again; how
//! a window is woken is the business of whatever draws it - an event loop's
//! proxy in `hwcockpit-ui` (`window.rs`), nothing at all in a test. A
//! function, so that this side names no event loop.

use std::sync::Arc;

/// Wakes the window: called from whatever thread changed what it draws, as
/// often as that changes. A window that has gone has nobody left to wake,
/// and the function then does nothing.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A wake that wakes nobody: for a model filled before anything draws it,
/// or watched in a test.
pub fn nobody() -> Wake {
    Arc::new(|| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A wake is called as often as it is asked, from any thread.
    #[test]
    fn a_wake_reaches_its_window_from_another_thread() {
        let woken = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&woken);
        let wake: Wake = Arc::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        let other = Arc::clone(&wake);
        std::thread::spawn(move || other())
            .join()
            .expect("the thread ends");
        wake();
        assert_eq!(woken.load(Ordering::Relaxed), 2);
        nobody()();
    }
}
