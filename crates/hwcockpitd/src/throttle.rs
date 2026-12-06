// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's throttling point as it stands now (ADR-0151).
//!
//! The service opens the processor once and reckons everything from what
//! the two registers said then: the throttling point it reports, the
//! emergency rule it arms by itself, the bounds of a rule somebody sets.
//! On the notebook the firmware sets the TCC offset between 25 and
//! 85 seconds after the machine comes up - after the service, which starts
//! with Windows (`docs/03-hardware/cpu.md`, section "Temperature",
//! "Measured on the notebook").
//!
//! So the part that sweeps the cores reads both registers again once a
//! minute (`Cores` in `crate::cpu`), and where they say something else it
//! puts the new point here. Everything that used the point of the start
//! asks this instead: the rule by itself (`crate::emergency::Given::now`),
//! the description `system.info` gives, the package's own reading on its
//! thread, and the sessions, which are told so that a window asks for the
//! description again.
//!
//! One value and a count of how often it changed: whoever holds a count
//! knows whether what it reckoned is still the processor's.

use std::sync::{Arc, Mutex, PoisonError};

/// Where a processor throttles, and the limit that is reckoned from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    /// `TjMax`, in degrees Celsius: what every temperature is reckoned
    /// against.
    pub(crate) tj_max: f32,
    /// Where it starts to throttle, in degrees Celsius: `TjMax` less the TCC
    /// offset.
    pub(crate) throttle: f32,
}

impl Point {
    /// The TCC offset, in kelvin.
    pub(crate) fn offset(self) -> f32 {
        self.tj_max - self.throttle
    }
}

/// The throttling point of now, shared between the thread that reads it and
/// whoever reckons from it.
///
/// Cloning it is cheap: it is a handle to the one value. Two handles are the
/// same when they point at the same value, whatever it holds.
#[derive(Debug, Clone)]
pub(crate) struct Followed(Arc<Mutex<(u64, Point)>>);

impl PartialEq for Followed {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Followed {
    /// The point the processor said when it was opened; its count is nought.
    pub(crate) fn starting_at(point: Point) -> Self {
        Self(Arc::new(Mutex::new((0, point))))
    }

    /// The point of now, and how often it has changed since the start.
    pub(crate) fn now(&self) -> (u64, Point) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes what the registers say now. Returns the point it replaces where
    /// that is another one, and nothing where they say what stood.
    pub(crate) fn take(&self, point: Point) -> Option<Point> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if held.1 == point {
            return None;
        }
        let before = held.1;
        *held = (held.0 + 1, point);
        Some(before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Point = Point {
        tj_max: 110.0,
        throttle: 110.0,
    };
    const EIGHTEEN: Point = Point {
        tj_max: 110.0,
        throttle: 92.0,
    };

    /// What the notebook did on 2026-10-14: no offset at the start,
    /// 18 K a minute later, and then the same every minute.
    #[test]
    fn a_point_that_moves_is_taken_once_and_counted() {
        let followed = Followed::starting_at(NONE);
        assert_eq!(followed.now(), (0, NONE));

        assert_eq!(followed.take(EIGHTEEN), Some(NONE));
        assert_eq!(followed.now(), (1, EIGHTEEN));
        assert_eq!(Some(followed.now().1.offset()), Some(18.0));

        assert_eq!(followed.take(EIGHTEEN), None, "the same again is no change");
        assert_eq!(followed.now().0, 1);
    }

    /// Two handles of one value are the one value.
    #[test]
    fn a_clone_sees_what_the_other_took() {
        let followed = Followed::starting_at(NONE);
        let seen = followed.clone();
        assert_eq!(seen, followed);
        assert_ne!(Followed::starting_at(NONE), followed);

        followed.take(EIGHTEEN);
        assert_eq!(seen.now(), (1, EIGHTEEN));
    }
}
