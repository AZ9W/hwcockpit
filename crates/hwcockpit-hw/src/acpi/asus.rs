// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An ASUS notebook's fans, read through its firmware's ATK interface
//! (ADR-0185).
//!
//! ASUS notebooks carry an ACPI-WMI device whose ACPI `_UID` is `ATK`
//! (`ACPI\PNP0C14\ATK`). Windows' own mapper publishes its method block in
//! `ROOT\WMI` as the class `AsusAtkWmi_WMNB`, whose methods take a device ID
//! and are all evaluated by one serialised ACPI method, `WMNB`. One of them
//! is the status query `DSTS`: a device ID in, a 32-bit status out.
//!
//! # Reading only, by construction
//!
//! The same ID that reads a fan's speed through the status query sets the
//! fan through the class's setter: what keeps a read a read is the method,
//! not the ID (ADR-0185, "What keeps a read a read"). So:
//!
//! - **One method.** The only method name this crate can send is
//!   [`METHOD`], the status query; it is a constant, and no other method of
//!   the class is named anywhere in the crate's code.
//! - **Four IDs.** A device ID is a variant of [`Device`] - the CPU fan,
//!   the second fan, the middle fan and the fan mode - never a number from a
//!   caller, the configuration, the protocol or the window. [`Device::call`]
//!   is the one way to a [`Call`], and [`Atk::status`] takes a [`Device`].
//!   Which of them a machine is asked is [`asked`]'s: a listed model its
//!   row's, another ASUS model behind the switch [`UNLISTED_FANS`], the
//!   closed set of ADR-0185.
//! - **One place.** `ExecMethod` is called in `wmi.rs` alone, from
//!   [`Atk::status`], with the [`Call`] of its [`Device`].
//! - **Tests** go through every [`Device`] and every [`Call`]; and they fail
//!   on the setter's or the initialiser's name, or a second `ExecMethod`,
//!   anywhere in the crate's code or its examples.
//!
//! On the notebook the branches of `DSTS` for the CPU fan, the second fan
//! and the mode were read in its DSDT (firmware `S5606MA.318`, read on
//! 2026-10-20): each reads two bytes or one of a system memory region the EC
//! keeps and returns them, and writes nothing but the ID asked into the
//! firmware's field `MBDC`, as it does for every caller. The middle fan's ID
//! has no branch there and goes to the firmware's system management mode,
//! so the notebook's row does not name it. On another firmware nobody here
//! has read the branches; there the fans are asked only at the owner's
//! choice ([`gate`]).
//!
//! # The answers
//!
//! - **A fan** ([`fan`]): the speed in hundreds of rpm in the low 16 bits,
//!   bit 16 set where the firmware reports the fan, bit 19 a flag whose
//!   meaning is not known. `0xFFFF_FFFE` is the firmware's "unsupported".
//!   More than [`MOST_HUNDREDS`] hundreds is shown as missing, not as a
//!   value.
//! - **The fan mode** ([`mode`]): the mode in the low four bits under fixed
//!   flags, kept raw for the reports and given no name (ADR-0185).
//!
//! # Which machines (ADR-0185)
//!
//! A model whose tables were read is in [`MODELS`] and is asked without a
//! switch. Another ASUS machine with the interface is asked only behind the
//! switch the service offers; any other machine never. [`asked`] says
//! which IDs, for each.

use std::time::Duration;

use crate::motherboard::board::maker_of;

#[cfg(windows)]
mod wmi;

#[cfg(windows)]
pub use wmi::Atk;

// --- The interface ---------------------------------------------------------

/// The WMI namespace Windows' ACPI-WMI mapper publishes the class in.
pub const NAMESPACE: &str = "ROOT\\WMI";

/// The class of the ATK device's method block.
pub const CLASS: &str = "AsusAtkWmi_WMNB";

/// The ATK device, by its device instance path; WMI names the class's
/// instance after it with a suffix `_0`.
pub const DEVICE: &str = "ACPI\\PNP0C14\\ATK";

/// The status query: the one method of the class this crate calls.
pub const METHOD: &str = "DSTS";

/// The status query's input, the device ID.
pub const INPUT: &str = "Device_ID";

/// The status query's output, the device's status.
pub const OUTPUT: &str = "device_status";

/// The device IDs HardwareCockpit asks the status of - a closed set (ADR-0185).
///
/// Never built from a number: there is no conversion from `u32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Device {
    /// The CPU fan, `0x0011_0013`.
    CpuFan,
    /// The second fan, `0x0011_0014` - the "GPU fan" by the ID's public
    /// description; on the notebook, which has no graphics card of its own,
    /// "fan 2".
    SecondFan,
    /// The middle fan, `0x0011_0031`, by the ID's public description. Asked
    /// only behind the switch, on a model not listed (ADR-0185's
    /// closed set): on the notebook's firmware its status query has no
    /// branch of its own and goes to the system management mode, so the
    /// notebook's row in [`MODELS`] does not name it (test
    /// `no_listed_model_asks_the_middle_fan`).
    MidFan,
    /// The fan mode, `0x0011_0019`; for the reports only.
    FanMode,
}

impl Device {
    /// Every device ID there is to ask.
    pub const ALL: [Self; 4] = [Self::CpuFan, Self::SecondFan, Self::MidFan, Self::FanMode];

    /// The firmware's device ID.
    #[must_use]
    pub const fn id(self) -> u32 {
        match self {
            Self::CpuFan => 0x0011_0013,
            Self::SecondFan => 0x0011_0014,
            Self::MidFan => 0x0011_0031,
            Self::FanMode => 0x0011_0019,
        }
    }

    /// The end of its identifier, by what the firmware names it:
    /// `acpi/asus/fan/cpu`, `acpi/asus/fan/gpu`, `acpi/asus/fan/mid`
    /// (ADR-0185); `mode` for the mode, which is no sensor.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::CpuFan => "cpu",
            Self::SecondFan => "gpu",
            Self::MidFan => "mid",
            Self::FanMode => "mode",
        }
    }

    /// Its suggested name, in English as every service name is; the window
    /// writes it in its own language. The second fan is "Fan 2", not named
    /// after a graphics card the notebook does not have (ADR-0185).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::CpuFan => "CPU Fan",
            Self::SecondFan => "Fan 2",
            Self::MidFan => "Middle Fan",
            Self::FanMode => "Fan Mode",
        }
    }

    /// Whether its answer is a fan's ([`fan`]) rather than the mode's
    /// ([`mode`]).
    #[must_use]
    pub const fn is_fan(self) -> bool {
        matches!(self, Self::CpuFan | Self::SecondFan | Self::MidFan)
    }

    /// The call that asks its status: [`METHOD`] with its ID, and nothing
    /// else.
    #[must_use]
    pub const fn call(self) -> Call {
        Call {
            method: METHOD,
            device_id: self.id(),
        }
    }
}

/// One status query, as it goes to WMI: the method's name and the device ID.
///
/// Built by [`Device::call`] alone; its fields cannot be set from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call {
    method: &'static str,
    device_id: u32,
}

impl Call {
    /// The method's name: always [`METHOD`].
    #[must_use]
    pub const fn method(&self) -> &'static str {
        self.method
    }

    /// The device ID: always one of [`Device::ALL`]'s.
    #[must_use]
    pub const fn device_id(&self) -> u32 {
        self.device_id
    }
}

/// Whether a WMI instance name belongs to the ATK device: [`DEVICE`],
/// without regard to case, an underscore and an index.
#[must_use]
pub fn is_atk_instance(name: &str) -> bool {
    let Some((device, index)) = name.trim().rsplit_once('_') else {
        return false;
    };
    !index.is_empty()
        && index.bytes().all(|byte| byte.is_ascii_digit())
        && device.eq_ignore_ascii_case(DEVICE)
}

// --- The answers -----------------------------------------------------------

/// The firmware's answer for an ID it does not know.
pub const UNSUPPORTED: u32 = 0xFFFF_FFFE;

/// Bit 16 of a fan's answer: the firmware reports the fan.
const PRESENT: u32 = 1 << 16;

/// Bit 19 of a fan's answer, `CFAN` or `GFAN` on the notebook; its meaning is
/// not known.
const FLAG_19: u32 = 1 << 19;

/// The speed's field, in hundreds of rpm.
const SPEED: u32 = 0xFFFF;

/// Every bit a fan's answer can carry on the firmware that was read.
const FAN_BITS: u32 = SPEED | PRESENT | FLAG_19;

/// The most hundreds of rpm taken as a speed; more is shown as missing
/// (ADR-0185).
pub const MOST_HUNDREDS: u16 = 200;

/// A fan's answer, decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fan {
    /// `0xFFFF_FFFE`: the firmware does not know the ID.
    Unsupported,
    /// Bit 16 clear - nought among such answers: the firmware reports no
    /// fan.
    Absent,
    /// A bit set that no branch of the firmware read sets - all ones among
    /// such answers: not taken as a reading.
    Unexpected,
    /// Bit 16 set: the firmware reports the fan.
    Present {
        /// The speed field as given, in hundreds of rpm.
        hundreds: u16,
        /// The speed in rpm, in steps of 100; `None` above
        /// [`MOST_HUNDREDS`] hundreds.
        rpm: Option<u32>,
        /// Bit 19.
        flag_19: bool,
    },
}

impl Fan {
    /// The speed to show, where there is one.
    #[must_use]
    pub const fn rpm(self) -> Option<u32> {
        match self {
            Self::Present { rpm, .. } => rpm,
            _ => None,
        }
    }
}

/// Decodes a fan's answer (ADR-0185): on the firmware read,
/// `(FA1H · 256 + FA1L) / 100`, plus the flag shifted to bit 19, plus
/// `0x0001_0000`.
#[must_use]
pub fn fan(raw: u32) -> Fan {
    if raw == UNSUPPORTED {
        return Fan::Unsupported;
    }
    if raw & !FAN_BITS != 0 {
        return Fan::Unexpected;
    }
    if raw & PRESENT == 0 {
        return Fan::Absent;
    }
    let hundreds = u16::try_from(raw & SPEED).unwrap_or(u16::MAX);
    let rpm = (hundreds <= MOST_HUNDREDS).then(|| u32::from(hundreds) * 100);
    Fan::Present {
        hundreds,
        rpm,
        flag_19: raw & FLAG_19 != 0,
    }
}

/// The fixed flags the firmware read puts over the fan mode.
pub const MODE_FLAGS_READ: u32 = 0x0A07_0000;

/// The fan mode's answer, decoded - for the reports, with no name for the
/// value (ADR-0185).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `0xFFFF_FFFE`: the firmware does not know the ID.
    Unsupported,
    /// The word as given.
    Word {
        /// The low four bits.
        value: u8,
        /// The bits above them.
        flags: u32,
        /// Whether the flags are those of the firmware read,
        /// [`MODE_FLAGS_READ`].
        as_read: bool,
    },
}

/// Decodes the fan mode's answer.
#[must_use]
pub fn mode(raw: u32) -> Mode {
    if raw == UNSUPPORTED {
        return Mode::Unsupported;
    }
    let flags = raw & !0xF;
    let value = u8::try_from(raw & 0xF).unwrap_or(u8::MAX);
    Mode::Word {
        value,
        flags,
        as_read: flags == MODE_FLAGS_READ,
    }
}

// --- Which machines --------------------------------------------------------

/// A model whose firmware tables were read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// The firmware's baseboard product (SMBIOS type 2, 05h): `S5606MA`.
    pub product: &'static str,
    /// The firmware version the tables were read on (SMBIOS type 0, 05h).
    pub firmware_read: &'static str,
    /// The fans whose status branch was read and found a pure read.
    pub fans: &'static [Device],
    /// The ID of its fan mode.
    pub mode: Device,
}

/// The models whose tables were read (ADR-0185).
///
/// The second fan's branch is a pure read like the first's; whether the
/// notebook has that fan at all, the tables do not say - the probe settles
/// it before the service ships.
pub const MODELS: [Model; 1] = [Model {
    product: "S5606MA",
    firmware_read: "S5606MA.318",
    fans: &[Device::CpuFan, Device::SecondFan],
    mode: Device::FanMode,
}];

/// The maker every row is for, as `motherboard::board` names it.
const MAKER: &str = "ASUS";

/// Whether a machine's fans may be asked of its firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// A model whose tables were read: asked without a switch.
    Listed {
        /// Its row.
        model: &'static Model,
        /// Whether the firmware is the version the tables were read on. A
        /// record, not a condition: a firmware update could change a branch
        /// unseen (ADR-0185, "Negative / cost").
        same_firmware: bool,
    },
    /// An ASUS machine whose model is not in [`MODELS`]: asked only behind
    /// the switch.
    Unlisted,
    /// Another maker's machine, or one whose firmware names no maker: never
    /// asked.
    Other,
}

/// The gate for a machine, by its firmware's baseboard maker and product
/// (SMBIOS type 2) and its firmware version (type 0): the product matched
/// whole, without regard to case, as ADR-0181's boards are, and the maker
/// ASUS. Touches no hardware.
#[must_use]
pub fn gate(maker: Option<&str>, product: Option<&str>, firmware: Option<&str>) -> Gate {
    if maker.and_then(maker_of) != Some(MAKER) {
        return Gate::Other;
    }
    let Some(product) = product.map(str::trim) else {
        return Gate::Unlisted;
    };
    match MODELS
        .iter()
        .find(|model| model.product.eq_ignore_ascii_case(product))
    {
        Some(model) => Gate::Listed {
            model,
            same_firmware: firmware
                .is_some_and(|firmware| firmware.trim().eq_ignore_ascii_case(model.firmware_read)),
        },
        None => Gate::Unlisted,
    }
}

/// The fans asked of a model not listed, with the switch on: the closed set
/// of ADR-0185, which takes it for the switch path -
/// the CPU fan, the second fan and the middle fan. No mode: a mode ID is a
/// row's, and an unlisted model has none.
pub const UNLISTED_FANS: [Device; 3] = [Device::CpuFan, Device::SecondFan, Device::MidFan];

/// What a machine is asked (ADR-0185, "What the service does"): the fans,
/// and the mode for the reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// The fans, each asked once at start and kept where bit 16 is set.
    pub fans: &'static [Device],
    /// The fan mode, asked for the reports alone; `None` on a model not
    /// listed.
    pub mode: Option<Device>,
}

impl Asked {
    /// Nothing at all.
    pub const NOTHING: Self = Self {
        fans: &[],
        mode: None,
    };

    /// Whether anything is asked.
    #[must_use]
    pub const fn any(&self) -> bool {
        !self.fans.is_empty() || self.mode.is_some()
    }
}

/// What a machine behind `gate` is asked, with the switch for models not
/// listed `switched_on`: a listed model its row, whatever the switch says;
/// another ASUS model [`UNLISTED_FANS`] with the switch on and nothing with
/// it off; any other machine nothing.
#[must_use]
pub const fn asked(gate: &Gate, switched_on: bool) -> Asked {
    match gate {
        Gate::Listed { model, .. } => Asked {
            fans: model.fans,
            mode: Some(model.mode),
        },
        Gate::Unlisted if switched_on => Asked {
            fans: &UNLISTED_FANS,
            mode: None,
        },
        Gate::Unlisted | Gate::Other => Asked::NOTHING,
    }
}

// --- Errors ----------------------------------------------------------------

/// Why the ATK device's status could not be asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AtkError {
    /// `ROOT\WMI` has no class `AsusAtkWmi_WMNB`: not an ASUS notebook with
    /// this interface.
    #[error("the class AsusAtkWmi_WMNB is not in ROOT\\WMI")]
    NoClass,
    /// The class is there without the status query.
    #[error("the class AsusAtkWmi_WMNB has no status query")]
    NoStatusQuery,
    /// The class has no instance of the ATK device; the names it has.
    #[error("no instance of AsusAtkWmi_WMNB belongs to the ATK device (found {found:?})")]
    NoAtkInstance {
        /// The instance names found.
        found: Vec<String>,
    },
    /// WMI refused: the class's instances are not given to an unelevated
    /// process.
    #[error("WMI refused access to AsusAtkWmi_WMNB - is the process elevated?")]
    AccessDenied,
    /// A call did not answer within its time; the evaluation itself goes on.
    #[error("{call} did not answer within {waited_ms} ms")]
    TimedOut {
        /// What was asked.
        call: &'static str,
        /// How long it was waited for.
        waited_ms: u128,
    },
    /// The last status query has not answered yet; no second is sent behind
    /// it.
    #[error("the last status query has not answered yet")]
    Busy,
    /// The status query answered without a status.
    #[error("the status query answered without a device status")]
    NoStatus,
    /// A COM or WMI call failed.
    #[error("{call} failed (0x{code:08X})")]
    Com {
        /// The call.
        call: &'static str,
        /// Its HRESULT.
        code: i32,
    },
    /// Not available outside Windows (ADR-0002).
    #[error("WMI on Windows only")]
    NotWindows,
}

/// Milliseconds for a WMI timeout, at most `i32::MAX` - never the
/// `WBEM_INFINITE` of -1.
#[must_use]
pub fn timeout_millis(timeout: Duration) -> i32 {
    i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX)
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
#[derive(Debug)]
pub struct Atk;

#[cfg(not(windows))]
impl Atk {
    /// Not available outside Windows (ADR-0002).
    ///
    /// # Errors
    ///
    /// Always [`AtkError::NotWindows`].
    pub fn open(_timeout: Duration) -> Result<Self, AtkError> {
        Err(AtkError::NotWindows)
    }

    /// Not available outside Windows.
    #[must_use]
    pub fn instance(&self) -> &str {
        ""
    }

    /// Not available outside Windows (ADR-0002).
    ///
    /// # Errors
    ///
    /// Always [`AtkError::NotWindows`].
    pub fn status(&mut self, _device: Device, _timeout: Duration) -> Result<u32, AtkError> {
        Err(AtkError::NotWindows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every call there is - exhaustive by the match - is the status query
    /// with one of the four IDs of ADR-0185, and no two devices share an ID.
    #[test]
    fn every_call_is_the_status_query_of_one_of_four_ids() {
        for device in Device::ALL {
            let call = device.call();
            assert_eq!(call.method(), "DSTS");
            assert_eq!(call.method(), METHOD);
            let expected = match device {
                Device::CpuFan => 0x0011_0013,
                Device::SecondFan => 0x0011_0014,
                Device::MidFan => 0x0011_0031,
                Device::FanMode => 0x0011_0019,
            };
            assert_eq!(call.device_id(), expected, "{device:?}");
            assert_eq!(device.id(), expected);
        }
        let mut ids: Vec<u32> = Device::ALL.iter().map(|device| device.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids, [0x0011_0013, 0x0011_0014, 0x0011_0019, 0x0011_0031]);
        // The IDs the notebook's firmware writes for, hands to SMM for a
        // reason other than not knowing them, or other models use for their
        // mode are not in the set.
        for foreign in [0x0012_0075, 0x0010_0023, 0x0006_00B1, 0x0006_00B2] {
            assert!(!ids.contains(&foreign), "{foreign:#010x}");
        }
    }

    #[test]
    fn the_keys_name_what_the_firmware_names() {
        assert_eq!(Device::CpuFan.key(), "cpu");
        assert_eq!(Device::SecondFan.key(), "gpu");
        assert_eq!(Device::MidFan.key(), "mid");
        assert_eq!(Device::FanMode.key(), "mode");
        assert_eq!(Device::SecondFan.name(), "Fan 2");
        assert!(Device::CpuFan.is_fan() && Device::SecondFan.is_fan() && Device::MidFan.is_fan());
        assert!(!Device::FanMode.is_fan());
    }

    /// The middle fan's status query goes to SMM on the notebook's firmware:
    /// no row asks it, and a listed model is asked its row and nothing else,
    /// whatever the switch says.
    #[test]
    fn no_listed_model_asks_the_middle_fan() {
        for model in &MODELS {
            assert!(!model.fans.contains(&Device::MidFan), "{}", model.product);
        }
        let asus = Some("ASUSTeK COMPUTER INC.");
        let notebook = gate(asus, Some("S5606MA"), Some("S5606MA.318"));
        for switched_on in [false, true] {
            let asked = asked(&notebook, switched_on);
            assert_eq!(asked.fans, [Device::CpuFan, Device::SecondFan]);
            assert_eq!(asked.mode, Some(Device::FanMode));
        }
    }

    /// Another ASUS model is asked the closed set with the
    /// switch on - three fans, no mode - and nothing with it off; another
    /// maker's machine nothing at all.
    #[test]
    fn an_unlisted_model_is_asked_only_behind_the_switch() {
        let asus = Some("ASUSTeK COMPUTER INC.");
        let other = gate(asus, Some("UX3405MA"), None);
        assert_eq!(asked(&other, false), Asked::NOTHING);
        assert!(!asked(&other, false).any());
        let on = asked(&other, true);
        assert_eq!(on.fans, UNLISTED_FANS);
        assert_eq!(on.fans, [Device::CpuFan, Device::SecondFan, Device::MidFan]);
        assert_eq!(on.mode, None);
        assert!(on.fans.iter().all(|device| device.is_fan()));
        let foreign = gate(Some("Micro-Star International Co., Ltd."), Some("X"), None);
        for switched_on in [false, true] {
            assert_eq!(asked(&foreign, switched_on), Asked::NOTHING);
        }
    }

    /// The crate's code and its examples, without the tests at the end of
    /// each file and without comment lines.
    fn code() -> Vec<(std::path::PathBuf, String)> {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    found.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        sources(&root.join("src"), &mut files);
        sources(&root.join("examples"), &mut files);
        assert!(files.len() > 20, "{files:?}");
        files
            .into_iter()
            .map(|file| {
                let text = std::fs::read_to_string(&file)
                    .expect("readable")
                    .replace("\r\n", "\n");
                // The tests are at the end of a file, after this line.
                let code = text
                    .split("#[cfg(test)]\nmod tests")
                    .next()
                    .unwrap_or("")
                    .lines()
                    .filter(|line| !line.trim_start().starts_with("//"))
                    .collect::<Vec<_>>()
                    .join("\n");
                (file, code)
            })
            .collect()
    }

    /// The class's setter and initialiser appear in none of the crate's code
    /// or its examples - only in documentation and tests: a WMI method
    /// is called by its name, a string, and the string is not there to be
    /// passed. Their four-letter names are written here in two halves, so
    /// that this test's own file holds them only in its tests.
    #[test]
    fn no_other_method_is_named_in_the_code() {
        let setter = format!("\"{}{}\"", "DE", "VS");
        let initialiser = format!("\"{}{}\"", "IN", "IT");
        for (file, code) in code() {
            for name in [&setter, &initialiser] {
                assert!(
                    !code.contains(name.as_str()),
                    "{name} in {}",
                    file.display()
                );
            }
        }
    }

    /// `ExecMethod` - the one way to evaluate a WMI method - is called in
    /// one place in the crate: the status query of `wmi.rs`.
    #[test]
    fn exec_method_is_called_in_one_place() {
        let calls: Vec<_> = code()
            .into_iter()
            .flat_map(|(file, code)| {
                let count = code.matches(".ExecMethod(").count()
                    + code.matches(".ExecMethodAsync(").count();
                std::iter::repeat_n(file, count)
            })
            .collect();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(calls[0].ends_with("acpi/asus/wmi.rs") || calls[0].ends_with("acpi\\asus\\wmi.rs"));
    }

    #[test]
    fn a_fan_s_speed_is_its_hundreds_with_bit_16() {
        assert_eq!(
            fan(0x0001_0017),
            Fan::Present {
                hundreds: 23,
                rpm: Some(2300),
                flag_19: false
            }
        );
        // Standing still, as a notebook's fan does when idle.
        assert_eq!(
            fan(0x0001_0000),
            Fan::Present {
                hundreds: 0,
                rpm: Some(0),
                flag_19: false
            }
        );
        assert_eq!(fan(0x0001_0017).rpm(), Some(2300));
    }

    #[test]
    fn bit_19_is_kept_beside_the_speed() {
        assert_eq!(
            fan(0x0009_0020),
            Fan::Present {
                hundreds: 32,
                rpm: Some(3200),
                flag_19: true
            }
        );
    }

    #[test]
    fn a_speed_above_bounds_is_missing() {
        assert_eq!(
            fan(0x0001_00C8),
            Fan::Present {
                hundreds: 200,
                rpm: Some(20_000),
                flag_19: false
            }
        );
        assert_eq!(
            fan(0x0001_00C9),
            Fan::Present {
                hundreds: 201,
                rpm: None,
                flag_19: false
            }
        );
        assert_eq!(fan(0x0001_FFFF).rpm(), None);
    }

    #[test]
    fn unsupported_nought_and_all_ones_are_no_reading() {
        assert_eq!(fan(UNSUPPORTED), Fan::Unsupported);
        assert_eq!(fan(0xFFFF_FFFE), Fan::Unsupported);
        assert_eq!(fan(0), Fan::Absent);
        // A speed without bit 16 is no fan the firmware reports.
        assert_eq!(fan(0x0000_0017), Fan::Absent);
        assert_eq!(fan(u32::MAX), Fan::Unexpected);
        // Bits no branch read sets.
        assert_eq!(fan(0x0003_0017), Fan::Unexpected);
        assert_eq!(fan(0x8001_0017), Fan::Unexpected);
        for raw in [UNSUPPORTED, 0, u32::MAX, 0x0003_0017] {
            assert_eq!(fan(raw).rpm(), None, "{raw:#010x}");
        }
    }

    #[test]
    fn the_mode_is_kept_raw_with_its_flags() {
        assert_eq!(
            mode(0x0A07_0000),
            Mode::Word {
                value: 0,
                flags: 0x0A07_0000,
                as_read: true
            }
        );
        assert_eq!(
            mode(0x0A07_0003),
            Mode::Word {
                value: 3,
                flags: 0x0A07_0000,
                as_read: true
            }
        );
        assert_eq!(
            mode(0x0001_0002),
            Mode::Word {
                value: 2,
                flags: 0x0001_0000,
                as_read: false
            }
        );
        assert_eq!(mode(UNSUPPORTED), Mode::Unsupported);
    }

    #[test]
    fn the_atk_instance_is_the_device_and_an_index() {
        assert!(is_atk_instance("ACPI\\PNP0C14\\ATK_0"));
        assert!(is_atk_instance("acpi\\pnp0c14\\atk_12"));
        assert!(!is_atk_instance("ACPI\\PNP0C14\\ATK"));
        assert!(!is_atk_instance("ACPI\\PNP0C14\\ATK_"));
        assert!(!is_atk_instance("ACPI\\PNP0C14\\AHWM_0"));
        assert!(!is_atk_instance("ACPI\\PNP0C14\\ASUSWMI_0"));
        assert!(!is_atk_instance("ACPI\\PNP0C14\\ATK_x"));
    }

    #[test]
    fn the_notebook_is_listed_and_others_are_not() {
        let asus = Some("ASUSTeK COMPUTER INC.");
        match gate(asus, Some("S5606MA"), Some("S5606MA.318")) {
            Gate::Listed {
                model,
                same_firmware,
            } => {
                assert_eq!(model.product, "S5606MA");
                assert_eq!(model.fans, [Device::CpuFan, Device::SecondFan]);
                assert_eq!(model.mode, Device::FanMode);
                assert!(same_firmware);
            }
            other => panic!("{other:?}"),
        }
        // Another firmware version is listed, and says so.
        assert!(matches!(
            gate(asus, Some(" s5606ma "), Some("S5606MA.320")),
            Gate::Listed {
                same_firmware: false,
                ..
            }
        ));
        assert!(matches!(
            gate(asus, Some("S5606MA"), None),
            Gate::Listed {
                same_firmware: false,
                ..
            }
        ));
        // Another ASUS model, or none named: behind the switch.
        assert_eq!(gate(asus, Some("UX3405MA"), None), Gate::Unlisted);
        assert_eq!(gate(asus, Some("S5606MAX"), None), Gate::Unlisted);
        assert_eq!(gate(asus, None, None), Gate::Unlisted);
        // Another maker's machine of the same name, or no maker: never.
        assert_eq!(
            gate(
                Some("Micro-Star International Co., Ltd."),
                Some("S5606MA"),
                None
            ),
            Gate::Other
        );
        assert_eq!(gate(None, Some("S5606MA"), None), Gate::Other);
    }

    /// Every listed model asks only fans of the set, and its mode is the
    /// mode.
    #[test]
    fn every_listed_model_asks_within_the_set() {
        for model in &MODELS {
            assert_ne!(model.fans, []);
            assert!(model.fans.iter().all(|device| device.is_fan()));
            assert!(!model.fans.contains(&Device::MidFan));
            assert!(!model.mode.is_fan());
        }
    }

    #[test]
    fn a_timeout_is_never_infinite() {
        assert_eq!(timeout_millis(Duration::from_millis(1500)), 1500);
        assert_eq!(timeout_millis(Duration::ZERO), 0);
        assert_eq!(timeout_millis(Duration::from_secs(u64::MAX)), i32::MAX);
    }
}
