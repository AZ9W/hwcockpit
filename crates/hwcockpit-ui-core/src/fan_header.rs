// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a speed sensor says this cycle about the fan on its header: `Spin` and
//! `spin_of`, which "Lüfter dieser Kurve" reads for each fan of a curve
//! (`fans.rs` of the curve editor).
//!
//! The setup's step that measures the fans marks each port with it as well
//! (`pages/setup_wizard/calibrate.rs`). What an hour of a header says
//! (`fan_doubt`) stands with the board's values that ask it
//! (`pages/overview/board.rs`, `fan_doubt`), which the outputs' page asks
//! as well (`pages/control/hour.rs`).

/// It turns, above nought; it stands, at nought - stopped, or no fan there,
/// which only a measurement tells apart; or the sensor has no value at all,
/// as a counter the chip has switched off reads (`Spin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spin {
    Turns,
    Stands,
    Unread,
}

/// The [`Spin`] of one reading of a speed sensor; nothing read is
/// [`Spin::Unread`].
pub fn spin_of(rpm: Option<f64>) -> Spin {
    match rpm {
        Some(rpm) if rpm.is_finite() && rpm > 0.0 => Spin::Turns,
        Some(rpm) if rpm.is_finite() => Spin::Stands,
        _ => Spin::Unread,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A speed turns, nought stands, nothing and no number is unread.
    #[test]
    fn a_reading_says_whether_the_fan_turns() {
        assert_eq!(spin_of(Some(877.0)), Spin::Turns);
        assert_eq!(spin_of(Some(0.0)), Spin::Stands);
        assert_eq!(spin_of(None), Spin::Unread);
        assert_eq!(spin_of(Some(f64::NAN)), Spin::Unread);
    }
}
