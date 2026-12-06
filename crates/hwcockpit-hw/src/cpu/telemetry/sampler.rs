// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One pass over a pair of regions (ADR-0184): the heartbeat first, then
//! the words that hold the samples asked for, turned into readings.
//!
//! - **The heartbeat.** The fixed region's crystal count (`XTAL`) is read
//!   first. Where it has not moved since the last pass - or there is no last
//!   pass to hold it against - the region is taken as standing and every
//!   reading of this pass is missing (ADR-0117): a firmware that stopped
//!   writing its samples must not leave its last temperature on screen as if
//!   it were measured now.
//! - **Temperatures** outside 1 to 125 °C are missing, not values
//!   ([`table::bounded`]).
//! - **Counters** become a rate over the time between two passes, as the
//!   energy counters of the processor's registers do (`rapl.rs`): watts from
//!   energy, bytes a second from bandwidth. The first pass, a pass sooner
//!   than 10 ms after the last, and a counter that went backwards give none.
//! - **A 64-bit counter is read as two words**: high, low, high again; where
//!   the high word moved in between, the low one is read once more, so that a
//!   carry between the two reads does not make a step of four billion.
//!
//! Each user of the region keeps a sampler of its own - the processor's, the
//! memory's and the graphics' sources each read on their own thread - and so
//! its own heartbeat and its own counters.

use std::collections::HashMap;
use std::time::Instant;

use super::discovery::Found;
use super::table::{self, Datatype, Measure, Quantity, Sample};
use crate::HwError;

/// The words of BAR0: the device, or an image in a test.
pub trait Words {
    /// The word at `offset`.
    ///
    /// # Errors
    ///
    /// Where the word cannot be read - for the device, what
    /// [`Device::bar`](super::Device::bar) reports.
    fn word(&self, offset: u32) -> Result<u32, HwError>;
}

/// Shorter than this between two passes, and no rate is worked out (as
/// `rapl::SHORTEST_SPAN_S`).
const SHORTEST_SPAN_S: f64 = 0.01;

/// The samples of one pair of regions that one user reads.
#[derive(Debug)]
pub struct Sampler {
    found: Found,
    samples: Vec<Sample>,
    /// Joules a count of the package's energy, from `MSR_RAPL_POWER_UNIT`.
    package_unit: Option<f64>,
    /// The crystal count of the last pass.
    crystal: Option<u64>,
    /// Each counter's value at the last pass, and when.
    counted: HashMap<Quantity, (u64, Instant)>,
}

impl Sampler {
    /// A sampler of the quantities in `wanted` that the pair's normal region
    /// has. The package's energy only with `package_unit`, the joules a count
    /// of `MSR_RAPL_POWER_UNIT` (ADR-0184): without it, it is not offered.
    #[must_use]
    pub fn new(found: Found, wanted: &[Quantity], package_unit: Option<f64>) -> Self {
        let package_unit = package_unit.filter(|unit| unit.is_finite() && *unit > 0.0);
        let samples = found
            .family
            .normal
            .samples
            .iter()
            .filter(|sample| wanted.contains(&sample.quantity))
            .filter(|sample| sample.datatype != Datatype::PackageEnergy || package_unit.is_some())
            .copied()
            .collect();
        Self {
            found,
            samples,
            package_unit,
            crystal: None,
            counted: HashMap::new(),
        }
    }

    /// The quantities it reads, in the region's order.
    #[must_use]
    pub fn offered(&self) -> Vec<Quantity> {
        self.samples.iter().map(|sample| sample.quantity).collect()
    }

    /// The pair it reads.
    #[must_use]
    pub fn found(&self) -> Found {
        self.found
    }

    /// One pass at `now`: every quantity offered, with its reading or none.
    pub fn read(&mut self, words: &dyn Words, now: Instant) -> Vec<(Quantity, Option<f64>)> {
        let Some(heartbeat) = self.found.family.fixed.samples.first() else {
            return self.none();
        };
        let Ok(crystal) = counter(words, self.found.fixed + u32::from(heartbeat.offset)) else {
            return self.none();
        };
        let crystal = heartbeat.bits(crystal);
        let first = self.crystal.is_none();
        let moved = self.crystal.is_some_and(|before| before != crystal);
        self.crystal = Some(crystal);
        if !moved {
            // Standing, or not yet seen to move: missing. A standing region's
            // counters start again from the next pass that moves; the first
            // pass sets where they start.
            self.counted.clear();
            if first {
                self.start_counters(words, now);
            }
            return self.none();
        }
        let mut snapshots: HashMap<u32, u32> = HashMap::new();
        let samples = self.samples.clone();
        samples
            .iter()
            .map(|sample| {
                (
                    sample.quantity,
                    self.value(words, sample, now, &mut snapshots),
                )
            })
            .collect()
    }

    /// Every quantity offered, each without a reading.
    fn none(&self) -> Vec<(Quantity, Option<f64>)> {
        self.samples
            .iter()
            .map(|sample| (sample.quantity, None))
            .collect()
    }

    /// Where each counter starts: its value now.
    fn start_counters(&mut self, words: &dyn Words, now: Instant) {
        for sample in &self.samples {
            if !matches!(
                sample.quantity.measure(),
                Measure::Power | Measure::Throughput
            ) {
                continue;
            }
            if let Ok(word) = counter(words, self.found.normal + u32::from(sample.offset)) {
                self.counted
                    .insert(sample.quantity, (sample.bits(word), now));
            }
        }
    }

    /// One sample's reading.
    fn value(
        &mut self,
        words: &dyn Words,
        sample: &Sample,
        now: Instant,
        snapshots: &mut HashMap<u32, u32>,
    ) -> Option<f64> {
        let at = self.found.normal + u32::from(sample.offset);
        match sample.quantity.measure() {
            Measure::Temperature => {
                let word = snapshot(words, at, sample, snapshots).ok()?;
                table::bounded(table::celsius(sample.bits(word)))
            }
            Measure::Power | Measure::Throughput => {
                let Ok(word) = counter(words, at) else {
                    self.counted.remove(&sample.quantity);
                    return None;
                };
                let value = sample.bits(word);
                let before = self.counted.insert(sample.quantity, (value, now));
                let (then_value, then) = before?;
                let seconds = now.saturating_duration_since(then).as_secs_f64();
                if seconds < SHORTEST_SPAN_S {
                    self.counted.insert(sample.quantity, (then_value, then));
                    return None;
                }
                let steps = value.checked_sub(then_value)?;
                let per_count = match sample.datatype {
                    Datatype::PackageEnergy => self.package_unit?,
                    other => other.per_count()?,
                };
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "a second's steps of a counter, far inside what an f64 holds closely"
                )]
                let rate = steps as f64 * per_count / seconds;
                rate.is_finite().then_some(rate)
            }
            Measure::Heartbeat => None,
        }
    }
}

/// The word or two a snapshot's bits are in, each read once a pass.
fn snapshot(
    words: &dyn Words,
    at: u32,
    sample: &Sample,
    snapshots: &mut HashMap<u32, u32>,
) -> Result<u64, HwError> {
    let mut read = |offset: u32| -> Result<u32, HwError> {
        if let Some(word) = snapshots.get(&offset) {
            return Ok(*word);
        }
        let word = words.word(offset)?;
        snapshots.insert(offset, word);
        Ok(word)
    };
    let low = if sample.lsb < 32 { read(at)? } else { 0 };
    let high = if sample.msb >= 32 { read(at + 4)? } else { 0 };
    Ok(u64::from(low) | (u64::from(high) << 32))
}

/// A 64-bit counter as two words: high, low, high again - and the low word
/// once more where the high one moved in between.
fn counter(words: &dyn Words, at: u32) -> Result<u64, HwError> {
    let high = words.word(at + 4)?;
    let mut low = words.word(at)?;
    let again = words.word(at + 4)?;
    if again != high {
        low = words.word(at)?;
    }
    Ok(u64::from(low) | (u64::from(again) << 32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::telemetry::image::{self, discovered, notebook, notebook_later};
    use std::cell::Cell;
    use std::time::Duration;

    fn found() -> Found {
        discovered(&notebook()).found()[0]
    }

    fn values(readings: &[(Quantity, Option<f64>)]) -> HashMap<Quantity, Option<f64>> {
        readings.iter().copied().collect()
    }

    /// The first pass has no heartbeat to hold against and says nothing;
    /// the second, 1.034 s later on the notebook's second reading, gives
    /// every quantity, as worked out from the two readings by hand.
    #[test]
    fn the_notebook_s_two_readings_become_readings() {
        let mut sampler = Sampler::new(found(), &Quantity::SENSORS, Some(1.0 / 16384.0));
        assert_eq!(sampler.offered().len(), 16);
        let start = Instant::now();
        let first = sampler.read(&notebook(), start);
        assert!(first.iter().all(|(_, value)| value.is_none()), "{first:?}");
        let second = values(&sampler.read(&notebook_later(), start + Duration::from_millis(1034)));
        let near = |quantity: Quantity, expected: f64, within: f64| {
            let got = second[&quantity].expect("a value");
            assert!((got - expected).abs() <= within, "{quantity:?}: {got}");
        };
        assert_eq!(second[&Quantity::PchTemperature], Some(58.0));
        assert_eq!(second[&Quantity::DramTemperature], Some(62.0));
        assert_eq!(second[&Quantity::SystemAgentTemperature], Some(62.0));
        assert_eq!(second[&Quantity::MediaTemperature], Some(60.0));
        assert_eq!(second[&Quantity::GraphicsMinimum], Some(55.0));
        assert_eq!(second[&Quantity::GraphicsMaximum], Some(57.0));
        // 375 304 counts of 1/16384 J in 1.034 s: about 22 W, beside the
        // 21 W the MSR gave on the notebook.
        near(Quantity::PackageEnergy, 22.15, 0.01);
        // 278 057 counts of 1/16384 J: about 16.4 W of the package's 22 W;
        // 1 145 counts: about 0.07 W (the module head of `table.rs`).
        near(Quantity::IaEnergy, 16.413, 0.01);
        near(Quantity::GtEnergy, 0.067_59, 0.000_1);
        // 431 766 746 steps of 16 bytes, Meteor Lake's (the module head of
        // `table.rs`): 6.68 GB/s - at Intel's 32 it would be 13.36.
        near(Quantity::MemoryRead, 6.681e9, 0.001e9);
        near(Quantity::MemoryWrite, 0.478e9, 0.001e9);
        near(Quantity::IoRead, 131.1e6, 0.1e6);
        near(Quantity::IoWrite, 51.7e6, 0.1e6);
    }

    /// A crystal count that does not move is a region standing: every
    /// reading missing, and the counters start again.
    #[test]
    fn a_standing_heartbeat_leaves_the_readings_missing() {
        let mut sampler = Sampler::new(found(), &Quantity::SENSORS, Some(1.0 / 16384.0));
        let start = Instant::now();
        sampler.read(&notebook(), start);
        let mut stuck = notebook_later();
        stuck.put_u64(image::FIXED + 8, image::FIRST.crystal);
        let standing = sampler.read(&stuck, start + Duration::from_secs(1));
        assert!(
            standing.iter().all(|(_, value)| value.is_none()),
            "{standing:?}"
        );
        // Moving again: temperatures at once, counters from the pass after.
        let mut moving = notebook_later();
        moving.put_u64(image::FIXED + 8, image::SECOND.crystal + 1);
        let again = values(&sampler.read(&moving, start + Duration::from_secs(2)));
        assert_eq!(again[&Quantity::PchTemperature], Some(58.0));
        assert_eq!(again[&Quantity::MemoryRead], None);
    }

    /// A temperature outside 1 to 125 °C is missing: a nought, a negative
    /// byte, 126.
    #[test]
    fn a_temperature_out_of_bounds_is_missing() {
        let mut sampler = Sampler::new(
            found(),
            &[
                Quantity::PchTemperature,
                Quantity::DramTemperature,
                Quantity::VpuTemperature,
            ],
            None,
        );
        let start = Instant::now();
        sampler.read(&notebook(), start);
        let mut odd = notebook_later();
        // PCH nought, DRAM -1 (FFh), VPU 126.
        odd.put_u64(
            image::NORMAL + 19 * 8,
            (60 << 48) | (126 << 40) | (60 << 32) | (60 << 24) | (62 << 16) | (0xFF << 8),
        );
        let got = values(&sampler.read(&odd, start + Duration::from_secs(1)));
        assert_eq!(got[&Quantity::PchTemperature], None);
        assert_eq!(got[&Quantity::DramTemperature], None);
        assert_eq!(got[&Quantity::VpuTemperature], None);
    }

    /// Without the processor's energy unit the package's energy is not
    /// offered; only what was wanted is.
    #[test]
    fn only_what_is_wanted_and_can_be_reckoned_is_offered() {
        let sampler = Sampler::new(
            found(),
            &[
                Quantity::PackageEnergy,
                Quantity::GraphicsMaximum,
                Quantity::DramTemperature,
            ],
            None,
        );
        assert_eq!(
            sampler.offered(),
            [Quantity::DramTemperature, Quantity::GraphicsMaximum]
        );
    }

    /// Words that count how often they are read, and can carry the high
    /// word of a counter over between two reads.
    struct Carrying {
        image: image::Image,
        reads: Cell<u32>,
        carry_at: Option<u32>,
    }

    impl Words for Carrying {
        fn word(&self, offset: u32) -> Result<u32, HwError> {
            self.reads.set(self.reads.get() + 1);
            let word = self.image.bar(offset)?;
            // The second read of the high word sees the carry.
            if Some(offset) == self.carry_at && self.reads.get() > 2 {
                return Ok(word + 1);
            }
            Ok(word)
        }
    }

    /// A counter whose high word moves between two reads is read again, not
    /// taken as a step of four billion.
    #[test]
    fn a_carry_between_the_two_words_is_read_again() {
        let mut image = notebook();
        image.put_u64(0x100, 0x0000_0001_FFFF_FFFF);
        let words = Carrying {
            image,
            reads: Cell::new(0),
            carry_at: Some(0x104),
        };
        let value = counter(&words, 0x100).expect("read");
        assert_eq!(words.reads.get(), 4, "high, low, high, low");
        // The image's low word stays: what matters is that the high word
        // read last is the one kept with the low word read after it.
        assert_eq!(value >> 32, 2);
    }

    /// A counter that went backwards gives no reading.
    #[test]
    fn a_counter_that_went_back_gives_nothing() {
        let mut sampler = Sampler::new(found(), &[Quantity::MemoryRead], None);
        let start = Instant::now();
        sampler.read(&notebook(), start);
        sampler.read(&notebook_later(), start + Duration::from_secs(1));
        let mut back = notebook_later();
        back.put_u64(image::FIXED + 8, image::SECOND.crystal + 10);
        back.put_u64(image::NORMAL + 252 * 8, 5);
        let got = sampler.read(&back, start + Duration::from_secs(2));
        assert_eq!(got, [(Quantity::MemoryRead, None)]);
    }
}
