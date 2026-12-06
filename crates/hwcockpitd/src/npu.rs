// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's neural processing unit as a reading (ADR-0215).
//!
//! One sensor, `cpu/0/load/npu`: the busiest of the unit's engines in
//! percent, computed from their running time as a graphics engine's load is
//! (`hwcockpit_hw::gpu::Npu`). Windows' graphics kernel lists the unit as a
//! compute-only adapter; the one taken is the first of the processor's PCI
//! vendor, so that a card some driver runs in a compute mode is not called
//! the processor's NPU.
//!
//! Offered under the processor's prefix and read by the part that sweeps
//! the cores, on its thread (ADR-0140), never on the emergency rule's. No
//! elevation, no driver of HardwareCockpit's: on a machine without such a unit, or
//! a Windows that cannot list one, nothing is offered and nothing said.

use hwcockpit_engine::backend::{Readings, SensorDescriptor};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::cpu::Vendor;
use tracing::{info, warn};

/// The sensor's identifier.
const SENSOR: &str = "cpu/0/load/npu";

/// What a unit reads: the load since the reading before, `None` for the
/// first. A seam, so that a test can hand in a unit without a kernel.
pub(crate) trait Unit: Send {
    fn read(&mut self) -> Result<Option<f32>, hwcockpit_hw::HwError>;
}

impl Unit for hwcockpit_hw::gpu::Npu {
    fn read(&mut self) -> Result<Option<f32>, hwcockpit_hw::HwError> {
        hwcockpit_hw::gpu::Npu::read(self)
    }
}

/// The unit, its sensor, and whether its last read failed, so that a
/// failure is said once.
pub(crate) struct Part {
    unit: Box<dyn Unit>,
    id: SensorId,
    silent: bool,
}

impl std::fmt::Debug for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Part")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Part {
    /// A part over any unit.
    pub(crate) fn new(unit: Box<dyn Unit>) -> Option<Self> {
        Some(Self {
            unit,
            id: SensorId::new(SENSOR).ok()?,
            silent: false,
        })
    }

    /// How the sensor is described in the layout.
    pub(crate) fn descriptor(&self) -> SensorDescriptor {
        SensorDescriptor {
            wiring: None,
            id: self.id.clone(),
            kind: SensorKind::Load,
            name: "NPU".to_owned(),
        }
    }

    /// Its identifier.
    pub(crate) fn id(&self) -> SensorId {
        self.id.clone()
    }

    /// One pass: the load, or missing - the first pass, or a read that
    /// failed, which is said once until a read succeeds again.
    pub(crate) fn read(&mut self, out: &mut Readings) {
        let value = match self.unit.read() {
            Ok(load) => {
                self.silent = false;
                load.map_or_else(SensorValue::unavailable, |load| {
                    SensorValue::valid(f64::from(load))
                })
            }
            Err(error) => {
                if !self.silent {
                    warn!(%error, "the NPU's load could not be read");
                    self.silent = true;
                }
                SensorValue::unavailable()
            }
        };
        out.set(self.id.clone(), value);
    }
}

/// The PCI vendor of a processor's own units.
fn pci_vendor(vendor: Vendor) -> Option<u16> {
    match vendor {
        Vendor::Intel => Some(0x8086),
        Vendor::Amd => Some(0x1022),
        Vendor::Other => None,
    }
}

/// Which of the compute-only adapters, by their PCI vendors, is the
/// processor's unit: the first of its vendor.
fn chosen(vendor: Vendor, adapters: &[Option<u16>]) -> Option<usize> {
    let wanted = pci_vendor(vendor)?;
    adapters.iter().position(|&found| found == Some(wanted))
}

/// Finds the processor's NPU, where it has one.
pub(crate) fn open(vendor: Vendor) -> Option<Part> {
    let adapters = match hwcockpit_hw::gpu::d3dkmt::compute_adapters() {
        Ok(adapters) => adapters,
        Err(error) => {
            info!(%error, "no compute-only adapters listed; no NPU read");
            return None;
        }
    };
    let vendors: Vec<Option<u16>> = adapters.iter().map(|adapter| adapter.vendor_id).collect();
    let Some(at) = chosen(vendor, &vendors) else {
        if !adapters.is_empty() {
            info!(
                adapters = adapters.len(),
                "compute-only adapters found, none of the processor's vendor; no NPU read"
            );
        }
        return None;
    };
    let compute = adapters.into_iter().nth(at)?;
    info!(
        vendor = compute.vendor_id.map(|id| format!("{id:04X}")),
        device = compute.device_id.map(|id| format!("{id:04X}")),
        engines = compute.engines.len(),
        "the processor's NPU is read"
    );
    Part::new(Box::new(hwcockpit_hw::gpu::Npu::new(compute)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The notebook's NPU is Intel's (`VEN_8086 DEV_7D1D`); a card of
    /// another vendor in a compute mode before it is not the processor's.
    #[test]
    fn the_npu_is_the_first_of_the_processor_s_vendor() {
        let found = [Some(0x10DE), None, Some(0x8086), Some(0x8086)];
        assert_eq!(chosen(Vendor::Intel, &found), Some(2));
        assert_eq!(chosen(Vendor::Amd, &found), None);
        assert_eq!(chosen(Vendor::Amd, &[Some(0x1022)]), Some(0));
        assert_eq!(chosen(Vendor::Other, &found), None);
        assert_eq!(chosen(Vendor::Intel, &[]), None);
    }

    pub(crate) struct Answers(pub(crate) Vec<Result<Option<f32>, hwcockpit_hw::HwError>>);

    impl Unit for Answers {
        fn read(&mut self) -> Result<Option<f32>, hwcockpit_hw::HwError> {
            self.0.remove(0)
        }
    }

    /// The first pass has no load, a failed one none either, and the next
    /// that succeeds has it again.
    #[test]
    fn a_pass_without_a_load_leaves_the_sensor_missing() {
        let mut part = Part::new(Box::new(Answers(vec![
            Ok(None),
            Ok(Some(34.4)),
            Err(hwcockpit_hw::HwError::Access("gone".to_owned())),
            Ok(Some(0.0)),
        ])))
        .expect("part");
        let id = part.id();
        let mut values = Vec::new();
        for _ in 0..4 {
            let mut out = Readings::new();
            part.read(&mut out);
            values.push(out.get(&id).and_then(SensorValue::as_valid));
        }
        assert_eq!(values[0], None);
        assert!(values[1].is_some_and(|load| (load - 34.4).abs() < 1e-4));
        assert_eq!(values[2], None);
        assert_eq!(values[3], Some(0.0));
        assert!(!part.silent, "said once, and quiet again after a read");
    }
}
