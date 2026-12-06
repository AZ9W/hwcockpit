// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What every card of the overview works its figures out with: [`Lookup`],
//! [`valid`] and [`said`].
//!
//! The rest - the core band, the adapters, the drives, the links, the
//! amounts - stands with the card that draws it (`processor.rs`,
//! `graphics.rs`, `memory.rs`, `drives.rs`, `network.rs`), each with its
//! tests.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::HashMap;

use hwcockpit_ipc::ValueQuality;

use crate::model::Model;
use crate::words::Words;

/// What the identifiers of the sensors HardwareCockpit computes begin with
/// (ADR-0022).
pub(crate) const CUSTOM_PREFIX: &str = "custom/";

/// Whether a sensor is one HardwareCockpit computes.
pub(crate) fn is_custom(id: &str) -> bool {
    id.starts_with(CUSTOM_PREFIX)
}

/// The last two parts of an identifier, where the layout has no name.
pub(crate) fn short(id: &str) -> String {
    let parts: Vec<&str> = id.split('/').collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// A reading, where it is one: a finite number (`valid`).
pub(crate) fn valid(sample: Option<f64>) -> Option<f64> {
    sample.filter(|value| value.is_finite())
}

/// A reading with the unit its kind reads in, "47,3 °C"; a dash and nothing
/// else where there is none (`said`).
pub(crate) fn said(value: Option<f64>, kind: &str, words: &dyn Words) -> String {
    match value {
        None => words.reading(None, kind),
        Some(value) => format!(
            "{} {}",
            words.reading(Some(value), kind),
            words.unit(kind, Some(value))
        )
        .trim()
        .to_owned(),
    }
}

/// The three lookups of a layout and a frame: built
/// once a frame and read by every card.
pub(crate) struct Lookup<'a> {
    model: &'a Model,
    /// Where each sensor stands in the layout; the first place of an
    /// identifier the layout has twice.
    places: HashMap<&'a str, usize>,
}

impl<'a> Lookup<'a> {
    /// The lookups of the model's layout and latest frame.
    pub(crate) fn of(model: &'a Model) -> Self {
        let mut places = HashMap::new();
        for (at, sensor) in model.sensors.iter().enumerate() {
            places.entry(sensor.id.as_str()).or_insert(at);
        }
        Self { model, places }
    }

    /// Where a sensor stands in the layout.
    pub(crate) fn place(&self, id: &str) -> Option<usize> {
        self.places.get(id).copied()
    }

    /// A sensor's reading in the current frame; none where it has none
    /// (`now`).
    pub(crate) fn now(&self, id: Option<&str>) -> Option<f64> {
        let at = self.place(id?)?;
        valid(self.model.now.get(at).copied().flatten())
    }

    /// What the current frame says of a reading that is not valid
    /// (`quality`).
    pub(crate) fn quality(&self, id: Option<&str>) -> Option<&'a ValueQuality> {
        let at = self.place(id?)?;
        self.model.qualities.get(&at)
    }

    /// A sensor's name as the layout gives it; the end of its identifier
    /// where the layout does not have it (`named`).
    pub(crate) fn named(&self, id: &str) -> String {
        self.place(id)
            .and_then(|at| self.model.sensors.get(at))
            .map_or_else(|| short(id), |sensor| sensor.name.clone())
    }

    /// An engine's name without the "GPU" every sensor of its adapter
    /// begins with.
    pub(crate) fn engine_name(&self, id: &str) -> String {
        let named = self.named(id);
        match named.strip_prefix("GPU") {
            Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start().to_owned(),
            _ => named,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_the_layout_does_not_have_is_the_end_of_the_identifier() {
        assert_eq!(short("lpc/nct6798d/fan/2"), "fan/2");
        assert_eq!(short("fan"), "fan");
    }

    #[test]
    fn only_a_finite_number_is_a_reading() {
        assert_eq!(valid(Some(3.5)), Some(3.5));
        assert_eq!(valid(Some(f64::NAN)), None);
        assert_eq!(valid(Some(f64::INFINITY)), None);
        assert_eq!(valid(None), None);
    }

    /// A measured nought is kept, and a nought is not nothing: a reading of
    /// nought is a reading.
    #[test]
    fn keeps_a_measured_nought() {
        assert_eq!(valid(Some(0.0)), Some(0.0));
        assert_eq!(valid(Some(-0.0)), Some(0.0));
    }

    #[test]
    fn the_lookups_read_the_layout_and_the_frame() {
        let model = Model {
            sensors: serde_json::from_value(serde_json::json!([
                { "id": "gpu/0/load/3d", "name": "GPU 3D", "kind": "load", "unit": "%" },
                { "id": "cpu/0/temperature/package", "name": "CPU Package", "kind": "temperature", "unit": "°C" },
                { "id": "gpu/0/load/3d", "name": "twice", "kind": "load", "unit": "%" }
            ]))
            .expect("sensors"),
            now: vec![Some(61.5), Some(f64::NAN), Some(1.0)],
            ..Model::default()
        };
        let look = Lookup::of(&model);
        assert_eq!(look.now(Some("gpu/0/load/3d")), Some(61.5));
        assert_eq!(look.now(Some("cpu/0/temperature/package")), None);
        assert_eq!(look.now(None), None);
        assert_eq!(look.engine_name("gpu/0/load/3d"), "3D");
        assert_eq!(look.named("cpu/0/temperature/package"), "CPU Package");
        assert_eq!(look.named("x/y/z"), "y/z");
    }

    /// It reads nothing before the first frame: a layout
    /// with no frame yet reads nothing, at any place.
    #[test]
    fn the_lookups_read_nothing_before_the_first_frame() {
        let model = Model {
            sensors: serde_json::from_value(serde_json::json!([
                { "id": "a/temp/0", "name": "A", "kind": "temperature" },
                { "id": "b/temp/0", "name": "B", "kind": "temperature" }
            ]))
            .expect("sensors"),
            now: Vec::new(),
            ..Model::default()
        };
        let look = Lookup::of(&model);
        assert_eq!(look.place("b/temp/0"), Some(1));
        assert_eq!(look.now(Some("a/temp/0")), None);
        assert_eq!(look.now(Some("b/temp/0")), None);
    }
}
