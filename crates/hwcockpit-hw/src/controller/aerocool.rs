// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Controller/AeroCool/: AeroCoolGroup.cs and
// P7-H1.cs.
// Copyright (C) LibreHardwareMonitor and Contributors.

//! AeroCool's P7-H1 fan hub (ADR-0182), read; it has nothing to write.
//!
//! Up to eight hubs, told apart by their product identifier: `0x1000` plus
//! the hub's number, one to eight, and the readings on interface 2
//! (`AeroCoolGroup.cs`, lines 22-27). A hub pushes a 16-byte report without
//! a report id - the id is nought - that carries five fans' speeds as big
//! endian words at `2 + 3 n` (`P7-H1.cs`, lines 14 and 66-71). Nothing is
//! sent to it.

use crate::controller::{Entry, Quantity, ReportError, entry};

/// USB vendor identifier of AeroCool (`AeroCoolGroup.cs`, line 22).
pub const VENDOR_ID: u16 = 0x2E97;

/// The product identifier of hub number one; hub `n` is this plus `n - 1`
/// (`AeroCoolGroup.cs`, line 24).
pub const FIRST_PRODUCT_ID: u16 = 0x1001;

/// The interface the readings come on (`AeroCoolGroup.cs`, line 25:
/// `mi_02`).
pub const INTERFACE: i32 = 2;

/// Length of the report, its id of nought included (`P7-H1.cs`, line 66).
const REPORT_LENGTH: usize = 16;

/// One fan's speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fan(usize);

use Quantity::Speed;

const FANS: &[Entry<Fan>] = &[
    entry("fan/0", "Fan 1", Speed, Fan(0)),
    entry("fan/1", "Fan 2", Speed, Fan(1)),
    entry("fan/2", "Fan 3", Speed, Fan(2)),
    entry("fan/3", "Fan 4", Speed, Fan(3)),
    entry("fan/4", "Fan 5", Speed, Fan(4)),
];

/// Its sensors, in the order [`decode`] fills them.
pub(crate) fn sensors() -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(FANS)
}

/// Decodes a report as the template counts it, the id of nought first.
pub(crate) fn decode(report: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
    if report.len() < REPORT_LENGTH {
        return Err(ReportError::TooShort {
            got: report.len(),
            need: REPORT_LENGTH,
        });
    }
    let first = report.first().copied().unwrap_or_default();
    if first != 0 {
        return Err(ReportError::WrongReport {
            got: first,
            expected: 0,
        });
    }
    crate::controller::fill(FANS, out, |Fan(fan)| {
        let at = 2 + 3 * fan;
        crate::controller::pair(report, at).map(|pair| f32::from(u16::from_be_bytes(pair)))
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_speeds_three_bytes_apart() {
        let mut report = vec![0u8; REPORT_LENGTH];
        for (fan, speed) in [800u16, 900, 1000, 0, 1250].into_iter().enumerate() {
            report[2 + 3 * fan..4 + 3 * fan].copy_from_slice(&speed.to_be_bytes());
        }
        let mut values = vec![None; 5];
        decode(&report, &mut values).expect("decodes");
        assert_eq!(
            values,
            vec![
                Some(800.0),
                Some(900.0),
                Some(1000.0),
                Some(0.0),
                Some(1250.0)
            ]
        );
    }

    #[test]
    fn a_report_without_its_id_is_refused() {
        // What the transport hands over when it drops the id of nought: one
        // byte short, and every offset one off.
        let mut values = vec![None; 5];
        assert!(matches!(
            decode(&[0u8; 15], &mut values),
            Err(ReportError::TooShort { got: 15, .. })
        ));
    }
}
