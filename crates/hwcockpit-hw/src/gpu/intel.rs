// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Hardware/Gpu/IntelGpuGroup.cs
//            - lines 108-160: the integrated graphics found through D3D, by
//              the Intel vendor number and the integrated flag
//          LibreHardwareMonitorLib/Hardware/Gpu/IntelIntegratedGpu.cs
//            - constructor, lines 36-110: which sensors there are
//            - Update(), lines 112-180: memory, and power from the PP1
//              energy counter
//            - GetName(), lines 265-280: the name from the registry
//          LibreHardwareMonitorLib/Hardware/Cpu/IntelCpu.cs
//            - lines 137-156: the Silvermont and Airmont models
//            - lines 482-488: the energy unit from MSR_RAPL_POWER_UNIT
//
//! The graphics in an Intel processor, read only (ADR-0024).
//!
//! Three sources, each optional but the first:
//!
//! - **D3DKMT** ([`d3dkmt`], through [`Adapter`]): the engines, their load
//!   and the memory. Without it there is no adapter to speak of.
//! - **RAPL**: the power, from the energy the processor counts for its
//!   graphics - `MSR_PP1_ENERGY_STATUS` (`0x641`) in units that
//!   `MSR_RAPL_POWER_UNIT` (`0x606`) gives in bits 12:8, 1/2ⁿ joule, or 2ⁿ
//!   microjoule on Silvermont and Airmont. The counter is 32 bits wide and
//!   runs over, so a power is a difference over time and the first reading
//!   has none. Read through PawnIO's `IntelMSR`, which the processor's
//!   temperature already loads (ADR-0020); both registers are on its list.
//! - **IGCL** ([`igcl`]): clock, temperature and voltage, where Intel's
//!   library is installed and the adapter reports them.

use super::adapter::{Adapter, Engine};
use super::{d3dkmt, igcl};
use crate::HwError;
use crate::cpu::{Processor, Vendor};
use crate::modules::ModuleSource;
use crate::pawnio::Library;
use crate::rapl::{Domain, EnergyCounter};

/// Intel's PCI vendor number.
const INTEL: u16 = 0x8086;

/// Where a machine keeps what it knows about a device.
const DEVICE_KEYS: &str = r"SYSTEM\CurrentControlSet\Enum\";

/// One reading of the whole adapter.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// The load of each engine in percent, in the order of
    /// [`IntelGraphics::engines`]; `None` for the first reading.
    pub engines: Vec<Option<f32>>,
    /// The highest of them (ADR-0024).
    pub total: Option<f32>,
    /// System memory resident for the graphics, in bytes.
    pub shared_used: Option<u64>,
    /// System memory the graphics may use, in bytes.
    pub shared_total: Option<u64>,
    /// Memory of its own resident, in bytes - where it has any.
    pub dedicated_used: Option<u64>,
    /// Watts; `None` for the first reading and without the module.
    pub power_watts: Option<f64>,
    /// What Intel's library says.
    pub telemetry: igcl::Telemetry,
}

/// The graphics of an Intel processor.
pub struct IntelGraphics {
    adapter: Adapter,
    name: String,
    power: Option<EnergyCounter>,
    telemetry: Option<igcl::Library>,
}

impl std::fmt::Debug for IntelGraphics {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IntelGraphics")
            .field("name", &self.name)
            .field("engines", &self.adapter.engines().len())
            .field("power", &self.power.is_some())
            .field("telemetry", &self.telemetry)
            .finish_non_exhaustive()
    }
}

impl IntelGraphics {
    /// The graphics in this machine's processor, where Intel made both.
    ///
    /// Usually one or none. `library` is PawnIO, for the power; without it
    /// the rest is still read. A failure to reach D3DKMT at all is an error;
    /// an adapter that cannot be described is left out.
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the Plug and Play manager does not list the
    /// display adapters.
    pub fn find(library: Option<&'static Library>) -> Result<Vec<Self>, HwError> {
        let processor = Processor::this_one();
        if processor.vendor != Vendor::Intel {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for interface in d3dkmt::adapters()? {
            let Ok(Some(description)) = d3dkmt::describe(&interface) else {
                continue;
            };
            if description.vendor_id != Some(INTEL) || !description.integrated {
                continue;
            }
            found.push(Self::from(description, library, &processor));
        }
        Ok(found)
    }

    fn from(
        description: d3dkmt::Description,
        library: Option<&'static Library>,
        processor: &Processor,
    ) -> Self {
        let name = crate::pawnio::registry_string(
            &format!("{DEVICE_KEYS}{}", description.instance),
            "DeviceDesc",
        )
        .as_deref()
        .and_then(device_name)
        .unwrap_or_else(|| "Intel Graphics".to_owned());
        let power = library.and_then(|library| {
            EnergyCounter::open(library, processor, Domain::Graphics)
                .ok()
                .flatten()
        });
        let telemetry = description
            .device_id
            .and_then(|device| igcl::Library::open(device).ok().flatten());
        Self {
            adapter: Adapter::new(description),
            name,
            power,
            telemetry,
        }
    }

    /// What the device manager calls it.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The digest this adapter is recognised by across restarts.
    ///
    /// Made from the device instance path, which Windows builds out of the
    /// PCI vendor, device, subsystem and revision plus where the thing sits
    /// on the bus - `PCI\VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08\3&0&0&10`.
    /// Two cards of the same model in one machine differ in the last part;
    /// the same card after a driver update does not differ at all.
    ///
    /// The enumeration order it used to be numbered by has none of that. Pull
    /// a card, and the one behind it moves up into curves that were never
    /// about it.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        crate::fingerprint::of(self.adapter.description().instance.as_bytes())
    }

    /// Its PCI vendor and device numbers.
    #[must_use]
    pub fn pci(&self) -> (Option<u16>, Option<u16>) {
        let description = self.adapter.description();
        (description.vendor_id, description.device_id)
    }

    /// Its engines, each a load sensor.
    #[must_use]
    pub fn engines(&self) -> &[Engine] {
        self.adapter.engines()
    }

    /// Whether it has memory of its own.
    #[must_use]
    pub fn dedicated(&self) -> bool {
        self.adapter.description().dedicated
    }

    /// Where the power module came from, if the power is read.
    #[must_use]
    pub fn power_source(&self) -> Option<&ModuleSource> {
        self.power.as_ref().map(EnergyCounter::module_source)
    }

    /// Which of clock, temperature and voltage Intel's library gives.
    #[must_use]
    pub fn telemetry(&self) -> igcl::Supported {
        self.telemetry
            .as_ref()
            .map(igcl::Library::supported)
            .unwrap_or_default()
    }

    /// Reads everything once.
    ///
    /// A failure of D3DKMT fails the reading: without it there is nothing
    /// of the adapter. The power and the library fail on their own - their
    /// values are missing, the rest is there.
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the adapter cannot be opened or the kernel
    /// answers one of its statistics queries with a failure status.
    pub fn read(&mut self) -> Result<Reading, HwError> {
        let load = self.adapter.read()?;
        Ok(Reading {
            engines: load.engines,
            total: load.total,
            shared_used: Some(load.shared_used),
            shared_total: load.shared_total,
            dedicated_used: load.dedicated_used,
            power_watts: self.power.as_mut().and_then(EnergyCounter::read),
            telemetry: self
                .telemetry
                .as_ref()
                .map(igcl::Library::read)
                .unwrap_or_default(),
        })
    }
}

/// What the service reads of the graphics in a processor (ADR-0024).
///
/// A seam, as [`super::nvapi::Coolers`] and [`super::amd::adl::Adl`] are, so
/// that the service's tests read an adapter that is not one: there is none
/// to open without D3DKMT. [`IntelGraphics`] is the one implementation
/// outside tests. `Send`, because the adapter is read on a sampler thread of
/// its own.
pub trait Graphics: Send {
    /// What the device manager calls it.
    fn name(&self) -> &str;

    /// The digest it is recognised by across restarts.
    fn fingerprint(&self) -> String;

    /// Its PCI vendor and device numbers.
    fn pci(&self) -> (Option<u16>, Option<u16>);

    /// Its engines, each a load sensor.
    fn engines(&self) -> &[Engine];

    /// Whether it has memory of its own.
    fn dedicated(&self) -> bool;

    /// Where the power module came from, if the power is read.
    fn power_source(&self) -> Option<&ModuleSource>;

    /// Which of clock, temperature and voltage Intel's library gives.
    fn telemetry(&self) -> igcl::Supported;

    /// Reads everything once.
    ///
    /// # Errors
    ///
    /// As [`IntelGraphics::read`].
    fn read(&mut self) -> Result<Reading, HwError>;
}

impl Graphics for IntelGraphics {
    fn name(&self) -> &str {
        Self::name(self)
    }

    fn fingerprint(&self) -> String {
        Self::fingerprint(self)
    }

    fn pci(&self) -> (Option<u16>, Option<u16>) {
        Self::pci(self)
    }

    fn engines(&self) -> &[Engine] {
        Self::engines(self)
    }

    fn dedicated(&self) -> bool {
        Self::dedicated(self)
    }

    fn power_source(&self) -> Option<&ModuleSource> {
        Self::power_source(self)
    }

    fn telemetry(&self) -> igcl::Supported {
        Self::telemetry(self)
    }

    fn read(&mut self) -> Result<Reading, HwError> {
        Self::read(self)
    }
}

/// The name in a `DeviceDesc` value, which may carry the file it came from
/// in front: `@oem12.inf,%iigd%;Intel(R) Arc(TM) Graphics`.
fn device_name(description: &str) -> Option<String> {
    let name = description.rsplit(';').next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registry_description_gives_its_name() {
        assert_eq!(
            device_name("@oem12.inf,%iigd_dch%;Intel(R) Arc(TM) Graphics").as_deref(),
            Some("Intel(R) Arc(TM) Graphics")
        );
        assert_eq!(device_name("Plain").as_deref(), Some("Plain"));
        assert_eq!(device_name("@x.inf,%y%;"), None);
    }
}
