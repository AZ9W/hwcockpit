// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The graphics over time (ADR-0187): each tick what NVAPI answers of every
//! NVIDIA card - its thermal sensors, clocks, utilisations and core voltage
//! (ADR-0041, ADR-0161), and each cooler's speed and level through the
//! newer coolers' interface, `ClientFanCoolersGetStatus`; at the head its
//! cooler settings, tachometer, that status and `ClientFanCoolersGetControl`
//! once, each answer raw or its refusal -, what ADL answers of every AMD
//! card (ADR-0118), and what the graphics kernel counts of every adapter,
//! its engines' load and its memory (ADR-0024).
//!
//! # What it does to the machine
//!
//! Reads, through the same calls the service reads with. NVAPI's and ADL's
//! calls each pass their library's gate, waiting at most its patience
//! (ADR-0175). ADL is opened without a performance log, so that this never
//! puts a second log beside the running service's on the same card
//! (`Amd::open_leaving_logs`); what only a log gives stays silent. No
//! cooler is set: the writers `Nvidia::set_level` and `Nvidia::hand_back`
//! are not called anywhere in this run.

use std::fmt::Write as _;

use hwcockpit_hw::gpu::amd::{self, Amd, Quantity};
use hwcockpit_hw::gpu::nvapi::{self, Nvidia};
use hwcockpit_hw::gpu::{Adapter, d3dkmt};
use hwcockpit_hw::probe::Section;

/// The graphics' section.
#[derive(Default)]
pub(crate) struct Graphics {
    nvidia: Option<Nvidia>,
    amd: Option<Amd>,
    adapters: Vec<Adapter>,
}

impl std::fmt::Debug for Graphics {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Graphics")
            .field("nvidia", &self.nvidia.is_some())
            .field("amd", &self.amd.is_some())
            .field("adapters", &self.adapters.len())
            .finish()
    }
}

impl Graphics {
    /// The section.
    pub(crate) fn open() -> Self {
        Self::default()
    }
}

impl Section for Graphics {
    fn head(&mut self, out: &mut dyn std::fmt::Write) {
        match nvapi::within(nvapi::PATIENCE, Nvidia::open) {
            Ok(Ok(Some(nvidia))) => {
                let _ = writeln!(
                    out,
                    "NVAPI {}: {} cards",
                    nvidia.interface(),
                    nvidia.card_count()
                );
                for (index, name) in nvidia.names().iter().enumerate() {
                    let _ = writeln!(out, " nvidia[{index}] {name}");
                    for line in coolers_head(&nvidia, index) {
                        let _ = writeln!(out, "   {line}");
                    }
                }
                self.nvidia = Some(nvidia);
            }
            Ok(Ok(None)) => {
                let _ = writeln!(
                    out,
                    "No NVIDIA driver on this machine (nvapi64.dll absent)."
                );
            }
            Ok(Err(problem)) | Err(problem) => {
                let _ = writeln!(out, "NVAPI did not answer: {problem}");
            }
        }
        match amd::within(amd::PATIENCE, Amd::open_leaving_logs) {
            Ok(Ok(Some(adl))) => {
                let _ = writeln!(
                    out,
                    "ADL: {} cards, read without a performance log",
                    adl.card_count()
                );
                for index in 0..adl.card_count() {
                    if let Some(card) = adl.card(index) {
                        let _ = writeln!(out, " amd[{index}] {}", card.adapter.name);
                    }
                }
                self.amd = Some(adl);
            }
            Ok(Ok(None)) => {
                let _ = writeln!(
                    out,
                    "No AMD display library on this machine (atiadlxx.dll absent)."
                );
            }
            Ok(Err(problem)) | Err(problem) => {
                let _ = writeln!(out, "ADL did not answer: {problem}");
            }
        }
        match d3dkmt::adapters() {
            Ok(interfaces) => {
                self.adapters = interfaces
                    .iter()
                    .filter_map(|interface| d3dkmt::describe(interface).ok().flatten())
                    .map(Adapter::new)
                    .collect();
            }
            Err(problem) => {
                let _ = writeln!(out, "The graphics kernel lists no adapter: {problem}");
            }
        }
        for (index, adapter) in self.adapters.iter_mut().enumerate() {
            let description = adapter.description();
            let _ = writeln!(
                out,
                " kernel[{index}] VEN_{:04X} DEV_{:04X}, integrated {}, dedicated {}, engines {}",
                description.vendor_id.unwrap_or(0),
                description.device_id.unwrap_or(0),
                description.integrated,
                description.dedicated,
                adapter
                    .engines()
                    .iter()
                    .map(|engine| engine.slug.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            // The first reading sets where the loads are counted from.
            let _ = adapter.read();
        }
    }

    fn tick(&mut self, out: &mut dyn std::fmt::Write, _second: u64) {
        if let Some(nvidia) = &self.nvidia {
            for card in 0..nvidia.card_count() {
                let _ = writeln!(out, "{}", nvidia_line(nvidia, card));
            }
        }
        if let Some(adl) = &self.amd {
            for card in 0..adl.card_count() {
                let line = match amd::within(amd::PATIENCE, || adl.read(card)) {
                    Ok(Some(reading)) => {
                        let mut line = format!("amd[{card}]");
                        for quantity in Quantity::ALL {
                            if let Some(value) = reading.get(quantity).value() {
                                let _ = write!(line, " | {quantity:?} {value:.3}");
                            }
                        }
                        line
                    }
                    Ok(None) => format!("amd[{card}] not read"),
                    Err(problem) => format!("amd[{card}] {problem}"),
                };
                let _ = writeln!(out, "{line}");
            }
        }
        for (index, adapter) in self.adapters.iter_mut().enumerate() {
            let line = match adapter.read() {
                Ok(load) => format!(
                    "kernel[{index}] load {} engines {} | dedicated used {} | shared used {}",
                    percent(load.total),
                    load.engines
                        .iter()
                        .map(|engine| percent(*engine))
                        .collect::<Vec<_>>()
                        .join(" "),
                    load.dedicated_used
                        .map_or_else(|| "-".to_owned(), |bytes| bytes.to_string()),
                    load.shared_used
                ),
                Err(problem) => format!("kernel[{index}] {problem}"),
            };
            let _ = writeln!(out, "{line}");
        }
    }

    fn tail(&mut self, _out: &mut dyn std::fmt::Write) {}

    fn ticks(&self) -> bool {
        self.nvidia.is_some() || self.amd.is_some() || !self.adapters.is_empty()
    }
}

/// What one NVIDIA card's coolers answer at the head of the section, each
/// question with its answer or its refusal: the cooler settings, the
/// tachometer, and the newer coolers' interface - its status and its
/// control (2026-10-21). Reading calls only.
fn coolers_head(nvidia: &Nvidia, card: usize) -> Vec<String> {
    let answered = nvapi::within(nvapi::PATIENCE, || {
        let mut lines = match nvidia.fans(card) {
            Ok(fans) if fans.is_empty() => vec!["cooler settings: no cooler".to_owned()],
            Ok(fans) => fans
                .iter()
                .enumerate()
                .map(|(index, fan)| {
                    format!(
                        "cooler[{index}] level={} % range={}..{} % policy={} control={} active={}",
                        fan.level_percent,
                        fan.lowest,
                        fan.highest,
                        fan.policy,
                        fan.control,
                        i32::from(fan.active)
                    )
                })
                .collect(),
            Err(problem) => vec![format!("cooler settings: {problem}")],
        };
        lines.push(match nvidia.tachometer(card) {
            Ok(Some(rpm)) => format!("tachometer: {rpm} rpm"),
            Ok(None) => "tachometer: none".to_owned(),
            Err(problem) => format!("tachometer: {problem}"),
        });
        lines.extend(nvapi::say_fan_coolers(&nvidia.fan_coolers(card)));
        lines.extend(nvapi::say_fan_controls(&nvidia.fan_controls(card)));
        lines
    });
    answered.unwrap_or_else(|problem| vec![problem.to_string()])
}

/// One NVIDIA card's tick: its thermal sensors, then each further reading
/// or what NVAPI said instead, then the newer coolers' status - each
/// cooler's speed and level, or its refusal.
fn nvidia_line(nvidia: &Nvidia, card: usize) -> String {
    let answered = nvapi::within(nvapi::PATIENCE, || {
        (
            nvidia.thermals(card),
            nvidia.readings(card),
            nvidia.fan_coolers(card),
        )
    });
    let (thermals, readings, fan_coolers) = match answered {
        Ok(answered) => answered,
        Err(problem) => return format!("nvidia[{card}] {problem}"),
    };
    let mut line = format!("nvidia[{card}]");
    match thermals {
        Ok(thermals) => {
            let celsius: Vec<String> = thermals
                .iter()
                .map(|thermal| format!("{}:{}", thermal.target, thermal.celsius))
                .collect();
            let _ = write!(line, " temp °C [{}]", celsius.join(" "));
        }
        Err(problem) => {
            let _ = write!(line, " temp {problem}");
        }
    }
    match readings {
        Ok(readings) => {
            let _ = write!(
                line,
                " | clocks kHz {:?} | pstates % {:?} | usages % {:?} | core uV {:?} | sensors {:?}",
                readings.clocks.map(|(_, clocks)| clocks),
                readings.pstates,
                readings.usages,
                readings.core_microvolts,
                readings.thermal_sensors.map(|(_, sensors)| sensors)
            );
        }
        Err(problem) => {
            let _ = write!(line, " | {problem}");
        }
    }
    let _ = write!(line, " | {}", fan_coolers_tick(&fan_coolers));
    line
}

/// The newer coolers' status in a tick: `fan coolers [id:rpm rpm/level %]`
/// per cooler, or the refusal.
fn fan_coolers_tick(answer: &Result<Vec<nvapi::FanCooler>, hwcockpit_hw::HwError>) -> String {
    match answer {
        Ok(coolers) => {
            let each: Vec<String> = coolers
                .iter()
                .map(|cooler| format!("{}:{} rpm/{} %", cooler.id, cooler.rpm, cooler.level))
                .collect();
            format!("fan coolers [{}]", each.join(" "))
        }
        Err(problem) => format!("fan coolers: {problem}"),
    }
}

/// A load in percent, or a dash.
fn percent(value: Option<f32>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| format!("{value:.1}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tick says each cooler's id, speed and level, or the refusal with
    /// its status.
    #[test]
    fn a_tick_says_the_newer_coolers_or_their_refusal() {
        let coolers = vec![
            nvapi::FanCooler {
                id: 1,
                rpm: 1180,
                level: 33,
                lowest: 0,
                highest: 100,
            },
            nvapi::FanCooler {
                id: 2,
                rpm: 1175,
                level: 33,
                lowest: 0,
                highest: 100,
            },
        ];
        assert_eq!(
            fan_coolers_tick(&Ok(coolers)),
            "fan coolers [1:1180 rpm/33 % 2:1175 rpm/33 %]"
        );
        assert_eq!(
            fan_coolers_tick(&Err(hwcockpit_hw::HwError::Refused {
                what: "fan coolers status",
                status: -104
            })),
            "fan coolers: fan coolers status refused (status -104)"
        );
    }
}
