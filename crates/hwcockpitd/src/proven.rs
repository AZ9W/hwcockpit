// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The chips a proof run passed on, on this machine (ADR-0173).
//!
//! A chip of an unproven family carries a mark and has its outputs
//! calibrated before they are regulated (S2, S3). A proof run that passes
//! lifts both **on this machine**, for that chip on that board -
//! ADR-0043's "the machine proves itself". This is where that is kept:
//! `state\proven.json` under the data directory, beside the restore file,
//! read at the start and written when a run passes.
//!
//! The board is named by what its firmware says, maker and product
//! (ADR-0159). Another board with the same chip is another proof;
//! a board whose firmware names nothing is a board without a name, and a
//! proof on it holds for that chip on any such board.
//!
//! # A firmware update (ADR-0289, ADR-0294)
//!
//! The version of the board's firmware is no part of the key, and a proof
//! stays through an update. A proof is about the chip's map on the board,
//! and an update changes neither; what it can change - how the firmware
//! sets the outputs up - is read afresh at every boot and never carried
//! over (`crate::restore`). The version is read elsewhere, for an ASUS
//! notebook's fans and for the reports
//! (`hwcockpit_hw::memory::firmware::firmware_version`); nothing here uses
//! it. The same holds for the other two keys below: a USB device's proof
//! stays through an update of the device's firmware and a graphics card's
//! through an update of the card's. A Kraken X is written only at one
//! firmware version, proven or not, and that is not decided here
//! (ADR-0288, `crate::usb::outputs`).
//!
//! Shared: the backend asks it when it lists its outputs, the window's marks
//! when the layout goes out, and both see a run that has just passed without
//! a restart.
//!
//! # USB devices (ADR-0182)
//!
//! A USB cooler or fan controller is proven as a device, not as a chip on a
//! board: by its model and a fingerprint of its serial number
//! (`hwcockpit_hw::controller::writing::Identity::word`), kept beside the
//! chips' proofs ([`DeviceProof`]). Another device of the same model is
//! another proof - a device's outputs are regulated only once its own proof
//! run has passed.
//!
//! # An output nothing can check (ADR-0252)
//!
//! On a chip of an unproven family with no proof on its board, a pump and an
//! output without a speed sensor wait until somebody agrees to their
//! takeover. That consent is kept per output, for that output on that board
//! ([`OutputConsent`]), beside the chip's proofs and consents: an output
//! added later is asked about again. A file written before such consents
//! is read with none.
//!
//! # NVIDIA cards (ADR-0188)
//!
//! A card's coolers are proven per card model (ADR-0175): by the card's
//! PCI device and subsystem, `nvidia:<device>:<subsystem>`
//! (`crate::nvidia::identity_of`), kept as a [`DeviceProof`] beside the USB
//! devices'. Every card of a proven model is written from then on.
//!
//! # The output on the bench
//!
//! Until its proof has passed, an NVIDIA card's cooler is offered
//! `writable: false` (ADR-0177), and its backend takes it over for one
//! writer only: the proof run that holds it. The run says so here when it
//! begins and when it ends ([`Proven::bench`]), and the backend asks
//! ([`Proven::on_the_bench`]) - one registry, shared by both, as the proofs
//! themselves are.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use serde::{Deserialize, Serialize};
use tracing::warn;

/// One passed proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// The chip's prefix, e.g. `lpc/it8688e`: what its outputs' identifiers
    /// start with.
    pub(crate) prefix: String,
    /// The chip as detection named it.
    pub(crate) model: String,
    /// The board's maker, as its firmware says it; empty where it says none.
    pub(crate) maker: String,
    /// The board's product, likewise.
    pub(crate) product: String,
    /// The output the proof was run on.
    pub(crate) output: String,
    /// When it passed, `YYYY-MM-DD` in UTC.
    pub(crate) date: String,
}

/// The board a chip sits on, as its firmware names it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Board {
    /// The maker; empty where the firmware names none.
    pub(crate) maker: String,
    /// The product; likewise.
    pub(crate) product: String,
}

impl Board {
    /// The board of the system information, or one without a name.
    pub(crate) fn of(info: Option<&hwcockpit_ipc::BoardInfo>) -> Self {
        Self {
            maker: info
                .and_then(|board| board.maker.clone())
                .unwrap_or_default(),
            product: info
                .and_then(|board| board.product.clone())
                .unwrap_or_default(),
        }
    }
}

/// Somebody agreed to the first takeover of a chip behind an EC window on
/// this machine (ADR-0173).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Consent {
    /// The chip's prefix.
    pub(crate) prefix: String,
    /// The chip as detection named it.
    pub(crate) model: String,
    /// The board's maker, as its firmware says it.
    pub(crate) maker: String,
    /// The board's product, likewise.
    pub(crate) product: String,
    /// When, `YYYY-MM-DD` in UTC.
    pub(crate) date: String,
}

/// Somebody agreed on this machine to the takeover of one output that nothing
/// can check beforehand: a pump, or an output without a speed sensor, of a
/// chip of an unproven family with no proof on this board (ADR-0252).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OutputConsent {
    /// The output, e.g. `lpc/it8688e/control/2`.
    pub(crate) output: String,
    /// Its chip's prefix, e.g. `lpc/it8688e`.
    pub(crate) prefix: String,
    /// The chip as detection named it.
    pub(crate) model: String,
    /// The board's maker, as its firmware says it; empty where it says none.
    pub(crate) maker: String,
    /// The board's product, likewise.
    pub(crate) product: String,
    /// When, `YYYY-MM-DD` in UTC.
    pub(crate) date: String,
}

/// One passed proof on a USB device (ADR-0182), or on an NVIDIA
/// card's model (ADR-0188).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DeviceProof {
    /// The device, `1E71:170E:<fingerprint>` - its model and a fingerprint
    /// of its serial number, never the number itself; for a card, its model,
    /// `nvidia:<device>:<subsystem>`.
    pub(crate) identity: String,
    /// The model, as the window names it: `NZXT Kraken X`, `NVIDIA GeForce
    /// GTX 1650`.
    pub(crate) model: String,
    /// The output the proof was run on.
    pub(crate) output: String,
    /// When it passed, `YYYY-MM-DD` in UTC.
    pub(crate) date: String,
}

/// The file on disk, and what it holds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct File {
    proven: Vec<Entry>,
    /// Absent from a file written before there were consents.
    #[serde(default)]
    consented: Vec<Consent>,
    /// The USB devices proven here; absent from a file written before
    /// ADR-0182's writes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    devices: Vec<DeviceProof>,
    /// The outputs whose takeover somebody agreed to although nothing can
    /// check them (ADR-0252); absent from a file written before there were
    /// such consents, and from one that holds none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    consented_outputs: Vec<OutputConsent>,
}

/// The chips proven on this machine, and the ones whose takeover somebody
/// agreed to.
#[derive(Debug, Clone, Default)]
pub(crate) struct Proven {
    /// Where they are kept; none in a test that keeps them in memory.
    path: Option<PathBuf>,
    file: Arc<RwLock<File>>,
    /// Held by whoever changes the file, and by nobody else.
    ///
    /// The disk write - a fresh file flushed to the disk, then a rename - is
    /// the slow part, and it used to happen under `file`'s write lock. The
    /// NVIDIA coolers' backend asks `file` for a card's proof while it holds
    /// the hardware lock, so the control loop waited for the disk. Now a
    /// change copies under the read lock, writes the file under no lock of
    /// the readers' at all, and holds the write lock only to swap the copy
    /// in - the way `Settings` keeps its writers from its readers.
    ///
    /// This one keeps two changes from crossing: both would build on the
    /// same copy, and the second would write the first away - or fail
    /// outright, both writing `proven.json.new` at once. Taken before
    /// `file`, never the other way round.
    writing: Arc<Mutex<()>>,
    /// Counts what was kept since the start, so that a connection can tell
    /// its window that `system.info` says something new.
    changes: Arc<AtomicU64>,
    /// The output a proof run holds now, while one does (the module's head).
    /// Not kept on disk: a run does not outlive the service.
    bench: Arc<RwLock<Option<String>>>,
}

impl Proven {
    /// The registry at its documented place, read once. A file that cannot be
    /// read is said and taken as empty: the marks stay where they were, which
    /// is the side to err on.
    ///
    /// In the `state` folder preparing made the service's own
    /// (`folders::own`, ADR-0221). Without one, nothing is read from
    /// there and nothing remembered: a proof lifts a chip's mark, and a file
    /// another account may have put there would lift it for them. Such a run
    /// takes nothing over in any case.
    pub(crate) fn open() -> Self {
        if let Some(own) = crate::folders::own() {
            Self::at(own.state.join("proven.json"))
        } else {
            warn!("no data directory of the service's own - no proof is remembered");
            Self::default()
        }
    }

    /// The registry kept in this file.
    pub(crate) fn at(path: PathBuf) -> Self {
        let file = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<File>(&bytes) {
                Ok(file) => file,
                Err(problem) => {
                    warn!(
                        path = %path.display(),
                        problem = %problem,
                        "the proofs on this machine cannot be read - their marks stay"
                    );
                    File::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => File::default(),
            Err(problem) => {
                warn!(
                    path = %path.display(),
                    problem = %problem,
                    "the proofs on this machine cannot be read - their marks stay"
                );
                File::default()
            }
        };
        Self {
            path: Some(path),
            file: Arc::new(RwLock::new(file)),
            writing: Arc::new(Mutex::new(())),
            changes: Arc::new(AtomicU64::new(0)),
            bench: Arc::new(RwLock::new(None)),
        }
    }

    /// A proof run takes `output` onto the bench, or - with `None` - lets go
    /// of whatever it held (the module's head).
    pub(crate) fn bench(&self, output: Option<&str>) {
        *self.bench.write().unwrap_or_else(PoisonError::into_inner) = output.map(str::to_owned);
    }

    /// Whether a proof run holds `output` now.
    pub(crate) fn on_the_bench(&self, output: &str) -> bool {
        self.bench
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref()
            == Some(output)
    }

    /// How many proofs and consents were kept since the start.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    /// Whether the chip with this prefix has passed a proof on this board.
    pub(crate) fn holds(&self, prefix: &str, board: &Board) -> bool {
        self.file
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .proven
            .iter()
            .any(|entry| {
                entry.prefix == prefix
                    && entry.maker == board.maker
                    && entry.product == board.product
            })
    }

    /// Whether the USB device with this identity has passed a proof here
    /// (ADR-0182).
    pub(crate) fn holds_device(&self, identity: &str) -> bool {
        self.file
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .devices
            .iter()
            .any(|proof| proof.identity == identity)
    }

    /// Keeps a passed proof on a USB device, the way [`Proven::add`] keeps a
    /// chip's.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; nothing is changed then.
    pub(crate) fn add_device(&self, proof: DeviceProof) -> std::io::Result<()> {
        self.change(|file| {
            file.devices.retain(|kept| kept.identity != proof.identity);
            file.devices.push(proof);
        })
    }

    /// Whether somebody agreed to the takeover of the chip with this prefix
    /// on this board.
    pub(crate) fn consented(&self, prefix: &str, board: &Board) -> bool {
        self.file
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .consented
            .iter()
            .any(|consent| {
                consent.prefix == prefix
                    && consent.maker == board.maker
                    && consent.product == board.product
            })
    }

    /// Whether somebody agreed to the takeover of this output on this board
    /// although nothing can check it (ADR-0252).
    pub(crate) fn output_consented(&self, output: &str, board: &Board) -> bool {
        self.file
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .consented_outputs
            .iter()
            .any(|consent| {
                consent.output == output
                    && consent.maker == board.maker
                    && consent.product == board.product
            })
    }

    /// Keeps a consent to one output, the way [`Proven::consent`] keeps a
    /// chip's: a second one for the same output on the same board replaces
    /// the first.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; nothing is changed then.
    pub(crate) fn consent_output(&self, consent: OutputConsent) -> std::io::Result<()> {
        self.change(|file| {
            file.consented_outputs.retain(|kept| {
                !(kept.output == consent.output
                    && kept.maker == consent.maker
                    && kept.product == consent.product)
            });
            file.consented_outputs.push(consent);
        })
    }

    /// Keeps a passed proof - on disk first, so that what the window is told
    /// is what the next start reads.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; nothing is changed then.
    pub(crate) fn add(&self, entry: Entry) -> std::io::Result<()> {
        self.change(|file| {
            file.proven.retain(|kept| {
                !(kept.prefix == entry.prefix
                    && kept.maker == entry.maker
                    && kept.product == entry.product)
            });
            file.proven.push(entry);
        })
    }

    /// Keeps a consent, the same way.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; nothing is changed then.
    pub(crate) fn consent(&self, consent: Consent) -> std::io::Result<()> {
        self.change(|file| {
            file.consented.retain(|kept| {
                !(kept.prefix == consent.prefix
                    && kept.maker == consent.maker
                    && kept.product == consent.product)
            });
            file.consented.push(consent);
        })
    }

    /// Changes the file on disk and then here.
    ///
    /// Under the writer's turn from the first look to the swap, and under
    /// the readers' lock only for the copy and the swap (`writing`):
    /// nothing changes `file` between the two but a writer, and there is
    /// only ever one.
    fn change(&self, how: impl FnOnce(&mut File)) -> std::io::Result<()> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = self
            .file
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        how(&mut next);
        if let Some(path) = &self.path {
            let bytes = serde_json::to_vec_pretty(&next).map_err(std::io::Error::other)?;
            let fresh = path.with_extension("json.new");
            crate::folders::write_fresh(&fresh, &bytes)?;
            std::fs::rename(&fresh, path)?;
        }
        *self.file.write().unwrap_or_else(PoisonError::into_inner) = next;
        self.changes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    fn entry(prefix: &str, product: &str) -> Entry {
        Entry {
            prefix: prefix.to_owned(),
            model: "ITE IT8688E".to_owned(),
            maker: "Gigabyte".to_owned(),
            product: product.to_owned(),
            output: format!("{prefix}/control/1"),
            date: "2026-10-18".to_owned(),
        }
    }

    fn board(product: &str) -> Board {
        Board {
            maker: "Gigabyte".to_owned(),
            product: product.to_owned(),
        }
    }

    /// A proof holds for its chip on its board, and is read back at the
    /// next start.
    #[test]
    fn a_proof_holds_for_its_chip_on_its_board_across_a_restart() {
        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        let proven = Proven::at(path.clone());
        assert!(!proven.holds("lpc/it8688e", &board("Z390 UD")));

        proven.add(entry("lpc/it8688e", "Z390 UD")).expect("kept");
        assert!(proven.holds("lpc/it8688e", &board("Z390 UD")));
        assert!(
            !proven.holds("lpc/it8688e", &board("Z390 AORUS")),
            "another board"
        );
        assert!(
            !proven.holds("lpc/it8686e", &board("Z390 UD")),
            "another chip"
        );

        let again = Proven::at(path);
        assert!(again.holds("lpc/it8688e", &board("Z390 UD")));
    }

    /// A second proof of the same chip on the same board replaces the first.
    #[test]
    fn a_second_proof_replaces_the_first() {
        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        let proven = Proven::at(path.clone());
        proven.add(entry("lpc/it8688e", "Z390 UD")).expect("kept");
        proven.add(entry("lpc/it8688e", "Z390 UD")).expect("kept");
        let file: File = serde_json::from_slice(&std::fs::read(path).expect("read")).expect("json");
        assert_eq!(file.proven.len(), 1);
    }

    /// The bench holds one output at a time, is shared by every clone, and
    /// is let go of.
    #[test]
    fn the_bench_holds_the_output_a_run_took() {
        let proven = Proven::default();
        let shared = proven.clone();
        assert!(!shared.on_the_bench("gpu/nvidia/0/cooler/0"));
        proven.bench(Some("gpu/nvidia/0/cooler/0"));
        assert!(shared.on_the_bench("gpu/nvidia/0/cooler/0"));
        assert!(!shared.on_the_bench("gpu/nvidia/0/cooler/1"));
        proven.bench(None);
        assert!(!shared.on_the_bench("gpu/nvidia/0/cooler/0"));
    }

    /// A file that cannot be read keeps every mark where it was.
    #[test]
    fn an_unreadable_file_proves_nothing() {
        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        std::fs::write(&path, b"not json").expect("written");
        assert!(!Proven::at(path).holds("lpc/it8688e", &board("Z390 UD")));
    }

    /// A USB device's proof holds for that device alone, beside the chips',
    /// and a file from before such proofs is read with none.
    #[test]
    fn a_device_s_proof_holds_for_that_device_across_a_restart() {
        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        std::fs::write(&path, br#"{"proven":[],"consented":[]}"#).expect("an older file");
        let proven = Proven::at(path.clone());
        let kraken = "1E71:170E:0123456789ABCDEF";
        assert!(!proven.holds_device(kraken));

        let proof = DeviceProof {
            identity: kraken.to_owned(),
            model: "NZXT Kraken X".to_owned(),
            output: "hid/kraken-x/0/control/0".to_owned(),
            date: "2026-10-20".to_owned(),
        };
        proven.add_device(proof.clone()).expect("kept");
        proven.add_device(proof).expect("kept again");
        assert!(proven.holds_device(kraken));
        assert!(
            !proven.holds_device("1E71:170E:FEDCBA9876543210"),
            "another one"
        );

        let again = Proven::at(path.clone());
        assert!(again.holds_device(kraken));
        let file: File = serde_json::from_slice(&std::fs::read(path).expect("read")).expect("json");
        assert_eq!(file.devices.len(), 1, "a second proof replaces the first");
    }

    /// A consent holds for its chip on its board, beside the proofs, and a
    /// file from before there were consents is read with none.
    #[test]
    fn a_consent_is_kept_beside_the_proofs() {
        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        std::fs::write(&path, br#"{"proven":[]}"#).expect("an older file");
        let proven = Proven::at(path.clone());
        assert!(!proven.consented("lpc/nct6687d", &board("MAG B650")));

        proven
            .consent(Consent {
                prefix: "lpc/nct6687d".to_owned(),
                model: "Nuvoton NCT6687D".to_owned(),
                maker: "Gigabyte".to_owned(),
                product: "MAG B650".to_owned(),
                date: "2026-10-18".to_owned(),
            })
            .expect("kept");
        proven.add(entry("lpc/it8688e", "Z390 UD")).expect("kept");

        let again = Proven::at(path);
        assert!(again.consented("lpc/nct6687d", &board("MAG B650")));
        assert!(!again.consented("lpc/nct6687d", &board("Z390 UD")));
        assert!(again.holds("lpc/it8688e", &board("Z390 UD")));
        assert_eq!(proven.changes(), 2);
    }

    /// ADR-0252: a consent to an output holds for that output on
    /// its board - not for another output of the chip, added later or not,
    /// nor on another board, nor for the chip -, is read back at the next
    /// start beside the proofs and the chips' consents, and a second one
    /// replaces the first. A file written before such consents - with the
    /// chips' consents and the devices' proofs - loads, and keeps what it
    /// held.
    #[test]
    fn a_consent_to_an_output_is_kept_per_output_and_an_older_file_loads() {
        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        std::fs::write(
            &path,
            br#"{"proven":[{"prefix":"lpc/it8688e","model":"ITE IT8688E","maker":"Gigabyte",
                "product":"Z390 UD","output":"lpc/it8688e/control/1","date":"2026-10-18"}],
                "consented":[{"prefix":"lpc/nct6687d","model":"Nuvoton NCT6687D",
                "maker":"Gigabyte","product":"MAG B650","date":"2026-10-18"}],
                "devices":[{"identity":"1E71:170E:0123456789ABCDEF","model":"NZXT Kraken X",
                "output":"hid/kraken-x/0/control/0","date":"2026-10-20"}]}"#,
        )
        .expect("a file from before the consents to an output");
        let proven = Proven::at(path.clone());
        assert!(proven.holds("lpc/it8688e", &board("Z390 UD")), "kept");
        assert!(proven.consented("lpc/nct6687d", &board("MAG B650")), "kept");
        assert!(proven.holds_device("1E71:170E:0123456789ABCDEF"), "kept");
        let pump = "lpc/it8686e/control/3";
        assert!(!proven.output_consented(pump, &board("Z390 AORUS")));

        let consent = OutputConsent {
            output: pump.to_owned(),
            prefix: "lpc/it8686e".to_owned(),
            model: "ITE IT8686E".to_owned(),
            maker: "Gigabyte".to_owned(),
            product: "Z390 AORUS".to_owned(),
            date: "2026-11-19".to_owned(),
        };
        proven.consent_output(consent.clone()).expect("kept");
        proven.consent_output(consent).expect("kept again");
        assert!(proven.output_consented(pump, &board("Z390 AORUS")));
        assert!(
            !proven.output_consented("lpc/it8686e/control/4", &board("Z390 AORUS")),
            "another output of the chip"
        );
        assert!(
            !proven.output_consented(pump, &board("Z390 UD")),
            "another board"
        );
        assert!(
            !proven.consented("lpc/it8686e", &board("Z390 AORUS")),
            "not the chip's consent"
        );

        let again = Proven::at(path.clone());
        assert!(again.output_consented(pump, &board("Z390 AORUS")));
        assert!(again.holds("lpc/it8688e", &board("Z390 UD")));
        assert!(again.consented("lpc/nct6687d", &board("MAG B650")));
        let file: File = serde_json::from_slice(&std::fs::read(path).expect("read")).expect("json");
        assert_eq!(
            file.consented_outputs.len(),
            1,
            "a second consent replaces the first"
        );
    }

    /// A file that holds no consent to an output is written without the
    /// field, as an older build wrote it.
    #[test]
    fn a_file_without_a_consent_to_an_output_is_written_as_before() {
        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        Proven::at(path.clone())
            .add(entry("lpc/it8688e", "Z390 UD"))
            .expect("kept");
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).expect("read")).expect("json");
        assert!(written.get("consented_outputs").is_none(), "{written}");
    }

    /// A reader does not wait for a change on its way to the disk.
    ///
    /// The NVIDIA coolers' backend asks for a card's proof while it holds
    /// the hardware lock. The writer here stops in the middle of its change,
    /// in the stretch that held the write lock until 2026-11-14 - the
    /// change, the fresh file and its flush, the rename -, and the readers
    /// must come back while it does. Put the stretch back under the lock and
    /// this does not fail but hangs, which is why the reading is done on a
    /// thread of its own and given a deadline.
    #[test]
    fn a_reader_does_not_wait_for_a_change_being_written() {
        let scratch = Scratch::new();
        let proven = Proven::at(scratch.path().join("proven.json"));
        let card = "nvidia:1F82:12345678";

        let (inside, waiting) = std::sync::mpsc::channel();
        let (go, carry_on) = std::sync::mpsc::channel::<()>();
        let writer = {
            let proven = proven.clone();
            std::thread::spawn(move || {
                proven.change(|file| {
                    let _ = inside.send(());
                    let _ = carry_on.recv_timeout(std::time::Duration::from_secs(10));
                    file.devices.push(DeviceProof {
                        identity: card.to_owned(),
                        model: "NVIDIA GeForce GTX 1650".to_owned(),
                        output: "gpu/nvidia/0/cooler/0".to_owned(),
                        date: "2026-11-14".to_owned(),
                    });
                })
            })
        };
        waiting
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the writer should get that far");

        let (read, readings) = std::sync::mpsc::channel();
        let reader = {
            let proven = proven.clone();
            std::thread::spawn(move || {
                let seen = (
                    proven.holds_device(card),
                    proven.holds("lpc/it8688e", &board("Z390 UD")),
                    proven.consented("lpc/nct6687d", &board("MAG B650")),
                );
                let _ = read.send(seen);
            })
        };
        let seen = readings.recv_timeout(std::time::Duration::from_secs(5));
        let _ = go.send(());
        let written = writer.join().expect("the writer");
        reader.join().expect("the reader");

        let seen = seen.expect("a reader waited for a writer");
        assert_eq!(seen, (false, false, false), "not kept yet");
        written.expect("kept");
        assert!(proven.holds_device(card), "and then it is");
        assert!(Proven::at(scratch.path().join("proven.json")).holds_device(card));
    }

    /// The other half: two changes still queue. Without the writer's turn
    /// both build on the same copy and the second writes the first away, or
    /// both reach `proven.json.new` at once and one fails.
    #[test]
    fn two_writers_do_not_lose_each_other_s_proof() {
        const WRITERS: usize = 4;
        const EACH: usize = 10;

        let scratch = Scratch::new();
        let path = scratch.path().join("proven.json");
        let proven = Proven::at(path.clone());
        let hands: Vec<_> = (0..WRITERS)
            .map(|writer| {
                let proven = proven.clone();
                std::thread::spawn(move || {
                    for each in 0..EACH {
                        proven
                            .add_device(DeviceProof {
                                identity: format!("1E71:170E:{writer:02}{each:02}"),
                                model: "NZXT Kraken X".to_owned(),
                                output: "hid/kraken-x/0/control/0".to_owned(),
                                date: "2026-11-14".to_owned(),
                            })
                            .expect("kept");
                    }
                })
            })
            .collect();
        for hand in hands {
            hand.join().expect("a writer");
        }

        let file: File = serde_json::from_slice(&std::fs::read(path).expect("read")).expect("json");
        assert_eq!(file.devices.len(), WRITERS * EACH, "on disk");
        assert_eq!(
            u64::try_from(WRITERS * EACH).expect("a small count"),
            proven.changes()
        );
        for writer in 0..WRITERS {
            for each in 0..EACH {
                assert!(proven.holds_device(&format!("1E71:170E:{writer:02}{each:02}")));
            }
        }
    }
}
