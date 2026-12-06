// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the made-up machine is doing at any second: the loads everything
//! else is derived from, and the few rules of rounding and writing the
//! made-up service's numbers depend on.
//!
//! Every function is a pure function of the time in whole seconds since the
//! epoch, computed in `f64` in a fixed order, so the same second gives the
//! same reading every time - which `parity.rs` holds against what is
//! written down.

use serde_json::Value;

const TAU: f64 = 2.0 * std::f64::consts::PI;

/// The nearest whole number, a half rounded up towards plus infinity -
/// `f64::round` rounds a half away from nought, and `-2.5` would come out
/// as `-3` where `golden.json` says `-2`.
pub(crate) fn round(value: f64) -> f64 {
    let floor = value.floor();
    // Exact: a number less its floor loses no bits.
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// Keeps a value inside its bounds: the upper bound wins where the two cross
/// (`f64::clamp` would panic there).
pub(crate) fn clamp(value: f64, low: f64, high: f64) -> f64 {
    high.min(low.max(value))
}

/// Rounds to the nearest multiple of a step, then through six decimals, so
/// that a multiple of 0.1 is the number its decimals say.
pub(crate) fn quantise(value: f64, step: f64) -> f64 {
    let rounded = round(value / step) * step;
    // `format!` writes the exact value of the number rounded to six places;
    // no tie can arise, as a binary fraction never ends in a 5 at its
    // seventh decimal.
    format!("{rounded:.6}").parse().unwrap_or(rounded)
}

/// A jitter in [-1, 1] for one second: the same second and salt give the same
/// value every time it is asked.
pub(crate) fn jitter(t: f64, salt: f64) -> f64 {
    let x = ((t.floor() + salt * 101.3) * 12.9898).sin() * 43_758.545_3;
    (x - x.floor()) * 2.0 - 1.0
}

/// A sine wave of the given period in seconds.
pub(crate) fn wave(t: f64, period: f64, phase: f64) -> f64 {
    ((TAU * t) / period + phase).sin()
}

/// The part of a wave above a threshold, as 0 to 1 (`burst`).
pub(crate) fn burst(value: f64, threshold: f64) -> f64 {
    if value <= threshold {
        0.0
    } else {
        1.0_f64.min(((value - threshold) / (1.0 - threshold)) * 1.6)
    }
}

/// How busy the processor is, 0 to 1.
pub(crate) fn cpu_load(t: f64) -> f64 {
    clamp(
        0.06 + 0.035 * wave(t, 173.0, 0.0)
            + 0.025 * wave(t, 41.0, 1.0)
            + 0.6 * burst(wave(t, 1320.0, 1.0), 0.55)
            + 0.3 * gpu_load(t)
            + 0.2 * burst(wave(t, 300.0, 2.0), 0.85)
            + 0.02 * jitter(t, 1.0),
        0.02,
        1.0,
    )
}

/// How warm the processor's load has made it, 0 to 1 (`cpu_heat`).
pub(crate) fn cpu_heat(t: f64) -> f64 {
    cpu_load(t) * 0.25
        + cpu_load(t - 4.0) * 0.3
        + cpu_load(t - 12.0) * 0.25
        + cpu_load(t - 30.0) * 0.2
}

/// How busy the graphics card is, 0 to 1.
pub(crate) fn gpu_load(t: f64) -> f64 {
    clamp(
        0.03 + 0.85 * burst(wave(t, 2700.0, -0.5), 0.35) * (0.9 + 0.1 * wave(t, 23.0, 0.0))
            + 0.015 * jitter(t, 2.0),
        0.0,
        1.0,
    )
}

/// How warm the card's load has made it, 0 to 1 (`gpu_heat`).
pub(crate) fn gpu_heat(t: f64) -> f64 {
    gpu_load(t) * 0.2
        + gpu_load(t - 10.0) * 0.3
        + gpu_load(t - 30.0) * 0.3
        + gpu_load(t - 60.0) * 0.2
}

/// How busy the system drive is, 0 to 1.
pub(crate) fn disk_activity(t: f64) -> f64 {
    clamp(
        0.05 + 0.7 * burst(wave(t, 1320.0, 1.2), 0.6) + 0.05 * jitter(t, 3.0),
        0.0,
        1.0,
    )
}

/// Bytes a second arriving over the wired link (`network_in`).
pub(crate) fn network_in(t: f64) -> f64 {
    let chatter = 14_000.0 + 6_000.0 * jitter(t, 4.0);
    let stream = 450_000.0 * burst(wave(t, 900.0, 0.7), 0.2);
    let download = 11_500_000.0 * burst(wave(t, 1800.0, 2.0), 0.82);
    0.0_f64.max(round(chatter + stream + download))
}

/// Bytes a second leaving over the wired link (`network_out`).
pub(crate) fn network_out(t: f64) -> f64 {
    let chatter = 5_000.0 + 2_500.0 * jitter(t, 5.0);
    let upload = 1_100_000.0 * burst(wave(t, 600.0, 0.3), 0.9);
    0.0_f64.max(round(chatter + upload))
}

/// The strength of the wireless interface's signal in dBm, where it is
/// associated (`--mock-wifi=`): a few dB either side of -55 as whole numbers,
/// never above -50 or below -60.
pub(crate) fn wireless_signal(t: f64) -> f64 {
    round(clamp(
        -55.0 + 2.4 * wave(t, 540.0, 0.4) + 1.3 * jitter(t, 60.0),
        -60.0,
        -50.0,
    ))
}

/// Bytes a second arriving over the wireless link, where it is associated:
/// chatter.
pub(crate) fn wireless_in(t: f64) -> f64 {
    0.0_f64.max(round(
        3_200.0 + 1_400.0 * jitter(t, 61.0) + 40_000.0 * burst(wave(t, 700.0, 1.1), 0.9),
    ))
}

/// Bytes a second leaving over the wireless link, where it is associated
/// (`wireless_out`).
pub(crate) fn wireless_out(t: f64) -> f64 {
    0.0_f64.max(round(1_300.0 + 600.0 * jitter(t, 62.0)))
}

/// A count of a few - a core, an output, a value - as a number to reckon
/// with.
pub(crate) fn float(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Whole seconds or milliseconds since the epoch as a number to reckon
/// with: exactly, as they are far under 2^53.
#[expect(
    clippy::cast_precision_loss,
    reason = "moments since the epoch are far under 2^53, where an f64 counts every one"
)]
pub(crate) fn moment(at: i64) -> f64 {
    at as f64
}

/// A number for an answer: a whole number without a fraction, `null` for
/// one that is not finite.
///
/// The made-up service reckons its readings in `f64`, and a reading of 32
/// goes out as `32`, not `32.0`. Fields the protocol holds as whole numbers
/// - a frame's `t`, the status's uptime, a size in bytes - have to arrive as
///   such, or the window's parser refuses them.
pub(crate) fn number(value: f64) -> Value {
    // 2^53: beyond it an f64 has no fraction to lose, and no longer counts
    // every whole number.
    const WHOLE: f64 = 9_007_199_254_740_992.0;
    if !value.is_finite() {
        return Value::Null;
    }
    if value.fract() == 0.0 && value.abs() < WHOLE {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a whole number under 2^53 fits an i64 exactly"
        )]
        return Value::from(value as i64);
    }
    Value::from(value)
}

/// A reading that may be missing, as [`number`] writes it.
pub(crate) fn maybe(value: Option<f64>) -> Value {
    value.map_or(Value::Null, number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_rounds_up_towards_plus_infinity() {
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(-2.6), -3.0);
        assert_eq!(round(0.49), 0.0);
    }

    #[test]
    fn a_quantised_value_has_the_decimals_its_step_gives_it() {
        assert_eq!(quantise(8.2 / 0.1 * 0.1, 0.1), 8.2);
        assert_eq!(quantise(1.0371, 0.008), 1.04);
        assert_eq!(quantise(37.81, 0.0625), 37.8125);
    }

    #[test]
    fn whole_numbers_are_written_without_a_fraction() {
        assert_eq!(number(32.0).to_string(), "32");
        assert_eq!(number(-0.0).to_string(), "0");
        assert_eq!(number(1.5).to_string(), "1.5");
        assert_eq!(number(f64::NAN), Value::Null);
    }

    #[test]
    fn the_jitter_stays_within_its_bounds() {
        for second in 0..1000 {
            let value = jitter(1_791_788_760.0 + f64::from(second), 7.0);
            assert!((-1.0..=1.0).contains(&value), "{value}");
        }
    }
}
