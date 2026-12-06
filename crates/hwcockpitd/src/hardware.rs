// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Adapter between the hardware library and the engine.
//!
//! `hwcockpit-hw` knows nothing about the engine and the engine knows nothing
//! about registers; this is where the two meet (ADR-0001,
//! `docs/02-architecture/components.md`). It turns the readings of a Super I/O
//! chip into sensors with stable identifiers and hands them to the control
//! loop through [`Backend`].
//!
//! # Writing, behind the gate
//!
//! A fan output is offered as a control, saved, taken over and handed back
//! only on a chip whose writing allows it: a family proven on hardware
//! (ADR-0014) - the banked Nuvoton group, proven on the NCT6779D - or one
//! written before it is proven, with ADR-0173's safeguards. Two gates say
//! so: the chip's `writable` here, and the table itself in `hwcockpit-hw`
//! (`ChipModel::writing`), which refuses a takeover whatever a `ChipInfo`
//! claims.
//!
//! What stays open is the way back. A state an earlier run saved is adopted
//! and handed back whatever the gate says, and an output with such a state is
//! offered - as not writable - so that the stop hands it back with everything
//! else. A build that no longer trusts a family must not leave a fan where a
//! build before it put it.
//!
//! Every takeover follows AGENTS.md, rule 1: [`Backend::prepare`] saves the
//! raw bytes (`motherboard::takeover`), the service persists them, and only
//! then does [`Backend::write`] touch the chip. At `debug`, every register
//! written is logged with the byte it held before.
//!
//! # The fan outputs at `debug`
//!
//! At the log's most detailed level the adapter also reads the raw bytes of
//! every fan output - mode, setpoint, reported duty - and writes them down on
//! every enumeration and whenever one of them changes. They are the bytes a
//! takeover would save and put back (ADR-0014), and the way to see what the
//! firmware does with a header before anything here ever writes to it. A few
//! more register reads per cycle, so only while somebody wants them.

use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_engine::Wired;
use hwcockpit_engine::backend::{
    Backend, BackendError, ControlDescriptor, Inventory, OriginalState, Readings, SensorDescriptor,
    SensorSource,
};
use hwcockpit_engine::model::{ControlId, Duty, SensorId, SensorKind, SensorValue};
use hwcockpit_hw::motherboard::board::Wiring;
use hwcockpit_hw::motherboard::bus_lock::{BusLock, Wait};
use hwcockpit_hw::motherboard::superio::{LpcIo, Verification, Writing};
use hwcockpit_hw::motherboard::takeover::{self, Afterwards, Applied, SavedState, Watch, Written};
use hwcockpit_hw::pawnio::Library;
use hwcockpit_hw::sensors::{Origin, OutputRegisters, Sensors, Verdict};
use hwcockpit_hw::{ChipInfo, HwError};
use tracing::{debug, info, warn};

use crate::eventlog::{Event, report};

/// A hardware error as the engine sees it: a bus another program holds as
/// [`BackendError::Busy`], which the service reports as a state of its own
/// (ADR-0083), and everything else as an access that failed.
///
/// An EC window another program holds is a held bus as well (ADR-0209): the
/// one `HwError::Busy` a Super I/O chip can give is that of the NCT6683D,
/// NCT6686D and NCT6687D, whose window did not come free (`wait_for_window`
/// in `hwcockpit-hw`'s `hwm.rs`). A driver that is busy is not this
/// backend's to see, and stays the stale read of ADR-0140 where it is.
fn failed(error: &HwError, said: String) -> BackendError {
    match error {
        HwError::BusBusy { .. } | HwError::Busy(_) => BackendError::Busy(said),
        _ => BackendError::Access(said),
    }
}

/// What the backend needs from a Super I/O chip: the real one through PawnIO,
/// or in tests a register file that behaves like one.
///
/// There is no way to write an arbitrary register through here. The only
/// writes are a takeover and a hand-back, carried out by
/// `motherboard::takeover` in `hwcockpit-hw`.
pub(crate) trait Superio: Send {
    /// Every reading of the chip.
    fn read_sensors(&self, chip: &ChipInfo) -> Result<Sensors, HwError>;
    /// Every reading, and the chip's own verdict on the map they were read with -
    /// in one register session, because the checks look at registers the
    /// sensor layout never touches (ADR-0043).
    fn read_and_check(
        &self,
        chip: &ChipInfo,
    ) -> Result<(Sensors, hwcockpit_hw::sensors::SelfCheck), HwError>;
    /// The raw bytes of every fan output, for the log.
    fn read_output_registers(
        &self,
        chip: &ChipInfo,
    ) -> Result<Option<Vec<OutputRegisters>>, HwError>;
    /// Saves the original state of one output. Reads only.
    fn save_output(&self, chip: &ChipInfo, index: usize) -> Result<SavedState, HwError>;
    /// Looks at a taken-over output again after a wake. Reads only (ADR-0067).
    fn look_at_output_again(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        ours: Option<Written>,
    ) -> Result<Afterwards, HwError>;
    /// Takes an output over at a duty in counts of 255 - behind the gate.
    fn drive_output(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        index: usize,
        duty: u8,
        ours: Option<Written>,
        watch: Option<Watch<'_>>,
    ) -> Result<Applied, HwError>;
    /// Puts an output back as it was saved - never behind the gate.
    fn restore_output(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        watch: Option<Watch<'_>>,
        wait: Wait,
    ) -> Result<(), HwError>;
    /// Takes several outputs over, in one request where the chip has one
    /// (ADR-0199). By default one after the other.
    fn drive_outputs(
        &self,
        chip: &ChipInfo,
        wanted: &[takeover::Wanted<'_>],
        watch: Option<Watch<'_>>,
    ) -> Result<Vec<Result<Applied, HwError>>, HwError> {
        let _ = watch;
        Ok(wanted
            .iter()
            .map(|one| self.drive_output(chip, one.saved, one.index, one.duty, one.ours, None))
            .collect())
    }
    /// Puts several outputs back, in one request where the chip has one
    /// (ADR-0199). By default one after the other.
    fn restore_outputs(
        &self,
        chip: &ChipInfo,
        saved: &[&SavedState],
        watch: Option<Watch<'_>>,
        wait: Wait,
    ) -> Result<Vec<Result<(), HwError>>, HwError> {
        let _ = watch;
        Ok(saved
            .iter()
            .map(|one| self.restore_output(chip, one, None, wait))
            .collect())
    }
    /// Whether a handed-back output holds what was saved. Reads only
    /// (ADR-0173).
    fn output_as_found(&self, chip: &ChipInfo, saved: &SavedState) -> Result<bool, HwError>;
}

impl Superio for LpcIo<'static> {
    fn read_sensors(&self, chip: &ChipInfo) -> Result<Sensors, HwError> {
        LpcIo::read_sensors(self, chip)
    }

    fn read_and_check(
        &self,
        chip: &ChipInfo,
    ) -> Result<(Sensors, hwcockpit_hw::sensors::SelfCheck), HwError> {
        LpcIo::read_and_check(self, chip)
    }

    fn read_output_registers(
        &self,
        chip: &ChipInfo,
    ) -> Result<Option<Vec<OutputRegisters>>, HwError> {
        LpcIo::read_output_registers(self, chip)
    }

    fn save_output(&self, chip: &ChipInfo, index: usize) -> Result<SavedState, HwError> {
        LpcIo::save_output(self, chip, index)
    }

    fn look_at_output_again(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        ours: Option<Written>,
    ) -> Result<Afterwards, HwError> {
        LpcIo::look_at_output_again(self, chip, saved, ours)
    }

    fn drive_output(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        index: usize,
        duty: u8,
        ours: Option<Written>,
        watch: Option<Watch<'_>>,
    ) -> Result<Applied, HwError> {
        LpcIo::drive_output(self, chip, saved, index, duty, ours, watch)
    }

    fn restore_output(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        watch: Option<Watch<'_>>,
        wait: Wait,
    ) -> Result<(), HwError> {
        LpcIo::restore_output(self, chip, saved, watch, wait)
    }

    fn output_as_found(&self, chip: &ChipInfo, saved: &SavedState) -> Result<bool, HwError> {
        LpcIo::output_as_found(self, chip, saved)
    }

    fn drive_outputs(
        &self,
        chip: &ChipInfo,
        wanted: &[takeover::Wanted<'_>],
        watch: Option<Watch<'_>>,
    ) -> Result<Vec<Result<Applied, HwError>>, HwError> {
        LpcIo::drive_outputs(self, chip, wanted, watch)
    }

    fn restore_outputs(
        &self,
        chip: &ChipInfo,
        saved: &[&SavedState],
        watch: Option<Watch<'_>>,
        wait: Wait,
    ) -> Result<Vec<Result<(), HwError>>, HwError> {
        LpcIo::restore_outputs(self, chip, saved, watch, wait)
    }
}

/// Which reading of a chip a sensor identifier stands for.
#[derive(Debug, Clone, Copy)]
enum Pick {
    /// Pin voltage at this index.
    Voltage(usize),
    /// Temperature slot at this index.
    Temperature(usize),
    /// Fan header at this index.
    Fan(usize),
    /// Duty a fan output is driving, at this index.
    Duty(usize),
}

/// A sensor this adapter offers, and where its value comes from.
#[derive(Debug, Clone)]
struct Binding {
    id: SensorId,
    kind: SensorKind,
    name: String,
    pick: Pick,
    /// What the board's table says of it (ADR-0159).
    wired: Option<Wired>,
}

/// The firmware's names for the board, as SMBIOS type 2 gives them - the key to
/// the board table (ADR-0159).
#[derive(Debug, Clone, Default)]
pub(crate) struct Firmware {
    maker: Option<String>,
    product: Option<String>,
}

impl Firmware {
    /// Read once, from the table the firmware wrote at boot. A table that
    /// cannot be read is a board without names: the chip's own row stands.
    fn read() -> Self {
        match hwcockpit_hw::memory::firmware::read_board() {
            Ok(Some(board)) => Self {
                maker: board.maker,
                product: board.product,
            },
            Ok(None) => Self::default(),
            Err(problem) => {
                debug!(%problem, "the board's names could not be read for the board table");
                Self::default()
            }
        }
    }
}

/// Sensors and fan outputs of one Super I/O chip, as a backend.
pub(crate) struct LpcBackend {
    io: Box<dyn Superio>,
    chip: ChipInfo,
    /// The level the chip was detected with, before its own registers had a
    /// say (`settle_trust`): what an agreeing check leaves it at, and what a
    /// chip proven by a dump goes back to once it stops contradicting.
    detected: Verification,
    prefix: String,
    /// The chips proven on this machine (ADR-0173): one of them is regulated
    /// without waiting for a calibration.
    proven: crate::proven::Proven,
    bindings: Vec<Binding>,
    /// The board's names, for the board table.
    firmware: Firmware,
    /// The board table's row for this chip on this board, as of the last
    /// enumeration (ADR-0159).
    wiring: Option<Wiring>,
    /// The fan outputs the chip has, by index, as of the last enumeration.
    fan_outputs: Vec<usize>,
    /// The original state of every output taken over or adopted, by index.
    saved: BTreeMap<usize, SavedState>,
    /// What this run last wrote to each output, by index.
    ///
    /// Kept so that the next write can tell whether the output still holds it.
    /// An entry appears with the first write of a takeover and goes when the
    /// output is handed back - a comparison against what was written before
    /// the output was given away would call the firmware a foreign writer.
    written: BTreeMap<usize, Written>,
    /// Which outputs were found holding somebody else's value last time.
    ///
    /// So that the report is one line per occasion and not one per cycle: two
    /// tools writing to one output do it every second, and a line a second
    /// would bury the log in a minute (ADR-0030's reasoning, applied here).
    displaced: BTreeSet<usize>,
    /// The controls newly found that way, waiting to be collected.
    ///
    /// Drained by [`Backend::displaced`]. Kept apart from the set above
    /// because the two answer different questions: the set is what is still
    /// contested, this is what the service has not been told about yet.
    newly_displaced: Vec<ControlId>,
    /// The fan output registers as last written to the log; empty while the
    /// log does not want them.
    outputs: Vec<OutputRegisters>,
}

impl LpcBackend {
    /// Puts one output back as it was saved, taking the bus lock as `wait`
    /// says: once from the control loop and before a suspend, until a deadline
    /// on the clean stop.
    fn restore_with(&mut self, control: &ControlId, wait: Wait) -> Result<(), BackendError> {
        let index = self.output_of(control)?;
        // Nothing saved means nothing was ever written, so there is nothing
        // to put back - and a restore with nothing to do must not look like a
        // failure. Not behind the gate: giving back needs no permission.
        let Some(saved) = self.saved.get(&index) else {
            return Ok(());
        };
        let log = register_log(&self.prefix);
        self.io
            .restore_output(&self.chip, saved, watching(&log), wait)
            .map_err(|error| failed(&error, format!("{control}: {error}")))?;
        // Forgotten only once it is back: a hand-back that failed keeps its
        // state for the next attempt, and in the file.
        self.saved.remove(&index);
        // And what this run wrote goes with it. The firmware sets these
        // registers the moment it has the output back; comparing the next
        // takeover against a value written before giving it away would report
        // the firmware as a foreign writer.
        self.written.remove(&index);
        self.displaced.remove(&index);
        Ok(())
    }

    /// Whether several outputs of this chip are worth writing together: a
    /// chip behind an EC window takes each change inside a request of 100 ms
    /// under the bus lock, and several in one request hold it once (ADR-0199).
    fn in_requests(&self) -> bool {
        takeover::in_requests(self.chip.layout_id)
    }

    /// Puts several outputs back as they were saved, in one call to the chip
    /// (one request where it has requests, ADR-0199), each with its own
    /// answer in the order given.
    fn restore_many_with(
        &mut self,
        controls: &[ControlId],
        wait: Wait,
    ) -> Vec<Result<(), BackendError>> {
        let mut answers: Vec<Result<(), BackendError>> = Vec::with_capacity(controls.len());
        // Which of them have something to put back, by their place.
        let mut asked: Vec<(usize, usize)> = Vec::new();
        for (at, control) in controls.iter().enumerate() {
            match self.output_of(control) {
                Ok(index) if self.saved.contains_key(&index) => {
                    asked.push((at, index));
                    answers.push(Ok(()));
                }
                // Nothing saved, nothing to put back: see `restore_with`.
                Ok(_) => answers.push(Ok(())),
                Err(error) => answers.push(Err(error)),
            }
        }
        if asked.is_empty() {
            return answers;
        }
        let said = {
            let log = register_log(&self.prefix);
            let saved: Vec<&SavedState> = asked
                .iter()
                .filter_map(|(_, index)| self.saved.get(index))
                .collect();
            self.io
                .restore_outputs(&self.chip, &saved, watching(&log), wait)
        };
        match said {
            Ok(said) => {
                for (&(at, index), answer) in asked.iter().zip(said) {
                    match answer {
                        // Forgotten only once it is back, as `restore_with`
                        // forgets it.
                        Ok(()) => {
                            self.saved.remove(&index);
                            self.written.remove(&index);
                            self.displaced.remove(&index);
                        }
                        Err(error) => {
                            if let (Some(slot), Some(control)) =
                                (answers.get_mut(at), controls.get(at))
                            {
                                *slot = Err(failed(&error, format!("{control}: {error}")));
                            }
                        }
                    }
                }
            }
            Err(error) => {
                for &(at, _) in &asked {
                    if let (Some(slot), Some(control)) = (answers.get_mut(at), controls.get(at)) {
                        *slot = Err(failed(&error, format!("{control}: {error}")));
                    }
                }
            }
        }
        answers
    }

    /// Opens the driver and binds to every chip whose sensors can be read, in
    /// the order detection found them (ADR-0228).
    ///
    /// Returns no backend when the machine has no such chip. That is a
    /// normal outcome, not a failure: notebooks usually have none, and the
    /// service carries on without mainboard sensors (F-046).
    ///
    /// **Every chip with a map, not only the first** (D2). Until ADR-0228 the
    /// first chip with a map was bound and a second was named in the report
    /// only; on a board with two chips, the headers and temperatures wired
    /// to the second did not appear. Each chip is read, and written under
    /// the rules of its own family exactly as a single chip is - the gates
    /// of [`LpcBackend::may_write`] and of `hwcockpit-hw`, the mark and the
    /// proof run of ADR-0173, the consent behind an EC window - each by its
    /// own prefix, with its own saved states and its own proof.
    ///
    /// **One module instance per chip.** The `LpcIO` module keeps the port
    /// ranges it serves for the slot selected last (`arm_ports` in
    /// `crates/hwcockpit-hw/src/motherboard/superio.rs`); one instance serving
    /// two slots would select and arm afresh at every change of chip, which
    /// enters configuration mode every cycle - and that is what is taken out.
    /// So the first chip keeps the instance detection ran in, and every further
    /// chip gets an instance of its own, as LibreHardwareMonitor gives each
    /// port its own module and selects the slot once (`LpcPort.cs`, lines
    /// 11-18, `new PawnIo.LpcIo()` and `SelectSlot`).
    ///
    /// **Identifiers:** a chip keeps `lpc/<model>` (`slug`), so the chip a
    /// single-chip build bound - the first with a map, in detection order -
    /// keeps every identifier it had. Only a further chip of the same model
    /// gets a number, `lpc/<model>-1`, `-2` ([`prefixes`]): the slots are
    /// walked in a fixed order (index port 0x2E, then 0x4E), so the number
    /// names the same chip at every start.
    pub(crate) fn open() -> Result<Vec<Self>, HwError> {
        // The library stays loaded for the life of the process, which is what a
        // `&'static` says here - the one load the whole process shares
        // (`Library::shared`). The alternative is a self-referential struct
        // holding both the library and the borrow of it.
        let library: &'static Library = Library::shared()?;
        let lpc = LpcIo::open(library)?;

        // Said out loud, because until now it was not. This is the module that
        // reads and writes the Super I/O chip, and a replacement for it is the
        // one thing in this program that runs code in the kernel that did not
        // ship with it. `modules.rs` says of itself that this "must never be
        // silent"; for the processor and the graphics it reaches the interface,
        // and for this one it reached nobody.
        match lpc.module_source() {
            hwcockpit_hw::modules::ModuleSource::Embedded => {
                debug!(
                    module = hwcockpit_hw::modules::LPC_IO.name,
                    "embedded module"
                );
            }
            hwcockpit_hw::modules::ModuleSource::File { path, sha256 } => {
                warn!(
                    module = hwcockpit_hw::modules::LPC_IO.name,
                    file = %path.display(),
                    sha256 = sha256.as_str(),
                    "a replacement module is in use instead of the embedded one"
                );
            }
        }

        // Taken patiently and held through detection and the first reading.
        // Both happen once, before the control loop and its watchdog, and a
        // process that happened to be mid-update for longer than one attempt
        // used to cost the mainboard for the whole run. A named mutex is taken
        // again at once by the thread that holds it, so the single attempts
        // inside `discover` still take it, and get it.
        let _patient = BusLock::acquire_patiently()?;
        let detected = lpc.detect()?;

        let chips = readable(detected.chips);
        let firmware = Firmware::read();
        let mut io: Option<Box<dyn Superio>> = Some(Box::new(lpc));
        let mut bound = Vec::with_capacity(chips.len());
        for (chip, prefix) in prefixes(chips) {
            // The first chip in the instance detection ran in; every further
            // one in an instance of its own (above).
            let access: Box<dyn Superio> = match io.take() {
                Some(first) => first,
                None => Box::new(LpcIo::open(library)?),
            };
            match Self::bound_as(access, chip, firmware.clone(), prefix) {
                Ok(backend) => bound.push(backend),
                // A further chip that cannot be bound costs that chip, not
                // the ones before it: they are read and written as before.
                Err(problem) if !bound.is_empty() => warn!(
                    problem = %problem,
                    "a further Super I/O chip could not be bound - the others are"
                ),
                Err(problem) => return Err(problem),
            }
        }
        Ok(bound)
    }

    /// Binds to a chip through the given access - the real one, or in tests a
    /// simulated register file - under `lpc/<model>`, as a single chip is.
    #[cfg(test)]
    fn bound(io: Box<dyn Superio>, chip: ChipInfo, firmware: Firmware) -> Result<Self, HwError> {
        let prefix = format!("lpc/{}", slug(&chip.model));
        Self::bound_as(io, chip, firmware, prefix)
    }

    /// Binds to a chip under the prefix [`prefixes`] gave it.
    fn bound_as(
        io: Box<dyn Superio>,
        chip: ChipInfo,
        firmware: Firmware,
        prefix: String,
    ) -> Result<Self, HwError> {
        let mut backend = Self {
            io,
            detected: chip.verification,
            chip,
            prefix,
            proven: crate::proven::Proven::default(),
            bindings: Vec::new(),
            firmware,
            wiring: None,
            fan_outputs: Vec::new(),
            saved: BTreeMap::new(),
            written: BTreeMap::new(),
            displaced: BTreeSet::new(),
            newly_displaced: Vec::new(),
            outputs: Vec::new(),
        };
        backend.bindings = backend.discover()?;
        Ok(backend)
    }

    /// The chip this backend speaks to.
    pub(crate) fn chip(&self) -> &ChipInfo {
        &self.chip
    }

    /// The prefix of its identifiers, `lpc/<model>` or, for a further chip of
    /// the same model, `lpc/<model>-<n>` (ADR-0228).
    pub(crate) fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Asks these proofs, from the next enumeration on (ADR-0173).
    pub(crate) fn remember(&mut self, proven: crate::proven::Proven) {
        self.proven = proven;
    }

    /// Whether a proof run passed on this chip on this board.
    fn proven_here(&self) -> bool {
        self.proven.holds(&self.prefix, &self.board())
    }

    /// Whether somebody agreed to the first takeover of this chip on this board
    /// (ADR-0173).
    fn consented_here(&self) -> bool {
        self.proven.consented(&self.prefix, &self.board())
    }

    /// Whether the chip is one whose first takeover is asked for: a chip behind
    /// an EC window (ADR-0173).
    pub(crate) fn asks_consent(&self) -> bool {
        self.chip.access == Some(hwcockpit_hw::motherboard::hwm::AccessScheme::EcSpace)
    }

    /// The board, as the registry of proofs names it.
    fn board(&self) -> crate::proven::Board {
        crate::proven::Board {
            maker: self.firmware.maker.clone().unwrap_or_default(),
            product: self.firmware.product.clone().unwrap_or_default(),
        }
    }

    /// Reads the chip once and derives which sensors and outputs it offers.
    fn discover(&mut self) -> Result<Vec<Binding>, HwError> {
        // One session for both: the checks look at registers the sensor
        // layout never touches, and asking for them separately would let
        // the two disagree about a fan that changed speed in between.
        let (sensors, check) = self.io.read_and_check(&self.chip)?;
        self.fan_outputs = sensors
            .controls
            .iter()
            .map(|control| control.index)
            .collect();

        // On the first reading and on every one after a rediscovery, which is
        // every start of the service (ADR-0043). It costs nothing: the check
        // looks at what was just read and touches no register of its own, so
        // there is nothing to cache and nothing that can go stale while a board
        // is swapped underneath the service.
        self.settle_trust(&check);

        // The board table's row (ADR-0159): named once per enumeration, so that
        // the log says which row the names came from.
        self.wiring = Wiring::of(
            &self.chip,
            self.firmware.maker.as_deref(),
            self.firmware.product.as_deref(),
            &sensors,
        );
        if let Some(wiring) = &self.wiring {
            let (maker, model) = wiring.recognised();
            info!(
                row = wiring.row(),
                maker = maker.unwrap_or("-"),
                model = model.unwrap_or("-"),
                "board table"
            );
        }

        bindings_of(&self.prefix, &sensors, self.wiring.as_ref())
    }

    /// Lets the chip's own registers decide how far its readings are trusted
    /// (ADR-0043).
    ///
    /// Raises nothing that a dump has already settled: a family with a
    /// fixture is `ReadVerified` or better, and a check of the chip against
    /// itself is the weaker evidence of the two. It only raises where nothing
    /// stronger has spoken.
    ///
    /// **It lowers at every level.** A dump proves the family, not the chip on
    /// this board: a board variant of a proven family wired differently (the
    /// NCT6687D-R is the pattern, ADR-0173) answers with the family's id and is
    /// read with the family's map. Its own registers are the only thing on the
    /// machine that can say so, and a chip that contradicts its map is never
    /// written, whatever its family's release says (AGENTS.md rule 2;
    /// ADR-0173). Skipping the check for a proven family made `Contradicted`
    /// unreachable for exactly the chips that are written without asking
    /// anybody.
    fn settle_trust(&mut self, check: &hwcockpit_hw::sensors::SelfCheck) {
        for note in &check.notes {
            debug!(
                chip = self.chip.model,
                check = note.key,
                passed = note.passed,
                saw = note.detail,
                "self check"
            );
        }

        self.chip.verification = match check.verdict {
            // An agreeing check is the weaker evidence: it lifts a chip from
            // the tables, and leaves a chip a dump proved where the dump put
            // it - also after an earlier enumeration found it contradicting.
            Verdict::Agrees => self.detected.max(Verification::SelfChecked),
            Verdict::Contradicts => Verification::Contradicted,
            // Nothing to check against is not a pass (ADR-0043), and a chip
            // that could not be asked this time is not cleared of what it
            // said last time either: it keeps the level it has.
            Verdict::Impossible => self.chip.verification,
        };

        match check.verdict {
            Verdict::Agrees => info!(
                chip = self.chip.model,
                "the chip's own registers agree with the map"
            ),
            // Said out loud, and the readings are offered anyway (F3): whoever
            // knows this board sees a wrong number at once, and that is the
            // only way this is ever found on a machine out of the project's
            // reach.
            Verdict::Contradicts => warn!(
                chip = self.chip.model,
                why = check
                    .notes
                    .iter()
                    .filter(|note| !note.passed)
                    .map(|note| note.detail.as_str())
                    .collect::<Vec<_>>()
                    .join("; "),
                "the chip contradicts the register map it is read with"
            ),
            Verdict::Impossible => info!(
                chip = self.chip.model,
                level = self.chip.verification.name(),
                "this family offers nothing to check the map against"
            ),
        }
    }

    /// Whether this chip's outputs may be taken over (ADR-0014).
    ///
    /// The first of two gates; `hwcockpit-hw` asks the verification table
    /// again before anything is written.
    fn may_write(&self) -> bool {
        // And never a chip whose own registers contradict its map, whatever its
        // family's release says (ADR-0173), nor the NCT6687D-R, which answers
        // as an NCT6687D and is told apart by its board alone.
        self.chip.writable
            && !self.chip.verification.contradicted()
            && !hwcockpit_hw::motherboard::board::is_nct6687d_r(
                self.chip.layout_id,
                self.firmware.maker.as_deref(),
                self.firmware.product.as_deref(),
            )
    }

    /// The identifier of a fan output as a control.
    fn control_id(&self, index: usize) -> Result<ControlId, BackendError> {
        let text = format!("{}/control/{index}", self.prefix);
        ControlId::new(text.clone())
            .map_err(|error| BackendError::Access(format!("identifier {text}: {error}")))
    }

    /// Which output a control identifier names, if it names one of this
    /// backend's.
    fn output_of(&self, control: &ControlId) -> Result<usize, BackendError> {
        control
            .as_str()
            .strip_prefix(&self.prefix)
            .and_then(|rest| rest.strip_prefix("/control/"))
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|index| self.fan_outputs.contains(index) || self.saved.contains_key(index))
            .ok_or_else(|| BackendError::Unknown(control.to_string()))
    }

    /// The identifier of one output, the way `output_of` reads it.
    fn control_of(&self, index: usize) -> Option<ControlId> {
        ControlId::new(format!("{}/control/{index}", self.prefix)).ok()
    }

    /// The refusal for a chip whose outputs may not be taken over.
    fn not_writable(&self, control: &ControlId) -> BackendError {
        BackendError::Unsupported(format!(
            "{control} - {} is not verified for writing (ADR-0014)",
            self.chip.model
        ))
    }

    /// Writes the fan output registers to the log, those that changed since
    /// the last time - and all of them after an enumeration, which forgets
    /// what was written before.
    ///
    /// Reads nothing unless `debug` is wanted - asked of the setting, not of
    /// `tracing` (`logging::debug_wanted` says why). Forgetting while it is
    /// not means that turning the level up shows every output at once, rather
    /// than only those that happen to change afterwards.
    fn watch_outputs(&mut self) {
        if !crate::logging::debug_wanted() {
            self.outputs.clear();
            return;
        }
        match self.io.read_output_registers(&self.chip) {
            Ok(Some(now)) => {
                for output in changed(&self.outputs, &now) {
                    debug!(
                        backend = self.prefix.as_str(),
                        output = output.index,
                        registers = %output,
                        "fan output registers"
                    );
                }
                self.outputs = now;
            }
            // No output map for this chip: nothing to show, and nothing to
            // say about it every cycle.
            Ok(None) => {}
            Err(error) => debug!(
                backend = self.prefix.as_str(),
                problem = %error,
                "fan output registers could not be read"
            ),
        }
    }
}

/// The outputs of `now` that differ from what `before` said about them.
fn changed<'a>(
    before: &'a [OutputRegisters],
    now: &'a [OutputRegisters],
) -> impl Iterator<Item = &'a OutputRegisters> + 'a {
    now.iter().filter(move |output| {
        before
            .iter()
            .find(|earlier| earlier.index == output.index)
            .is_none_or(|earlier| earlier != *output)
    })
}

impl SensorSource for LpcBackend {
    fn id(&self) -> &str {
        &self.prefix
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.bindings = self
            .discover()
            .map_err(|error| failed(&error, error.to_string()))?;
        self.outputs.clear();
        self.watch_outputs();

        Ok(Inventory {
            sensors: self
                .bindings
                .iter()
                .map(|binding| SensorDescriptor {
                    wiring: binding.wired.clone(),
                    id: binding.id.clone(),
                    kind: binding.kind,
                    name: binding.name.clone(),
                })
                .collect(),
            controls: self.controls()?,
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let sensors = self
            .io
            .read_sensors(&self.chip)
            .map_err(|error| failed(&error, error.to_string()))?;

        fill(&self.bindings, &sensors, self.wiring.as_ref(), out);
        self.watch_outputs();
        Ok(())
    }
}

impl Backend for LpcBackend {
    fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError> {
        let index = self.output_of(control)?;
        // Not "unimplemented" but "not permitted": the refusal is the
        // verification gate, in front of the write path rather than beside it.
        if !self.may_write() {
            return Err(self.not_writable(control));
        }
        // In a block of its own, so that the borrow of the saved state ends
        // before what follows records what was written.
        let applied = {
            // Rule 1, enforced rather than assumed: see `MockBackend::write`.
            let Some(saved) = self.saved.get(&index) else {
                return Err(BackendError::Unsupported(format!(
                    "{control} - nothing may be written before the original state is saved"
                )));
            };
            let log = register_log(&self.prefix);
            let ours = self.written.get(&index).copied();
            let applied =
                self.io
                    .drive_output(&self.chip, saved, index, counts(duty), ours, watching(&log));
            match applied {
                Ok(applied) => applied,
                Err(error) => {
                    // A takeover that failed may have failed halfway: the mode
                    // is written before the duty, and whether the output drives
                    // it is checked last. What this run last wrote is then no
                    // longer what the registers hold, and comparing the next
                    // write against it reported a foreign writer that did not
                    // exist - and handed the output to its board for good
                    // (ADR-0065). Not knowing what is there, the next write
                    // compares against nothing, as the first one does.
                    self.written.remove(&index);
                    return Err(failed(&error, format!("{control}: {error}")));
                }
            }
        };

        self.written.insert(index, applied.ours);
        self.report_foreign_write(control, index, applied.displaced);
        Ok(())
    }

    /// One call to the chip for every duty of a pass - on a chip behind an
    /// EC window one request, held once (ADR-0199). Every other chip writes
    /// each output as before: its writes cost nothing to keep apart, and one
    /// lock for all would make a busy bus cost every output its pass.
    fn write_many(&mut self, writes: &[(ControlId, Duty)]) -> Vec<Result<(), BackendError>> {
        if !self.in_requests() || writes.len() < 2 {
            return writes
                .iter()
                .map(|(control, duty)| self.write(control, *duty))
                .collect();
        }
        let mut answers: Vec<Result<(), BackendError>> = Vec::with_capacity(writes.len());
        // Which of them go to the chip, by their place, with their output.
        let mut asked: Vec<(usize, usize, u8)> = Vec::new();
        for (at, (control, duty)) in writes.iter().enumerate() {
            let index = match self.output_of(control) {
                Ok(index) => index,
                Err(error) => {
                    answers.push(Err(error));
                    continue;
                }
            };
            if !self.may_write() {
                answers.push(Err(self.not_writable(control)));
                continue;
            }
            // Rule 1, as `write` holds it.
            if !self.saved.contains_key(&index) {
                answers.push(Err(BackendError::Unsupported(format!(
                    "{control} - nothing may be written before the original state is saved"
                ))));
                continue;
            }
            asked.push((at, index, counts(*duty)));
            answers.push(Ok(()));
        }
        if asked.is_empty() {
            return answers;
        }
        let said = {
            let log = register_log(&self.prefix);
            let wanted: Vec<takeover::Wanted<'_>> = asked
                .iter()
                .filter_map(|&(_, index, duty)| {
                    self.saved.get(&index).map(|saved| takeover::Wanted {
                        saved,
                        index,
                        duty,
                        ours: self.written.get(&index).copied(),
                    })
                })
                .collect();
            self.io.drive_outputs(&self.chip, &wanted, watching(&log))
        };
        let said = match said {
            Ok(said) => said,
            // The gate or the bus lock: no output of the pass was reached.
            Err(error) => {
                for &(at, index, _) in &asked {
                    self.written.remove(&index);
                    if let (Some(slot), Some((control, _))) = (answers.get_mut(at), writes.get(at))
                    {
                        *slot = Err(failed(&error, format!("{control}: {error}")));
                    }
                }
                return answers;
            }
        };
        for (&(at, index, _), answer) in asked.iter().zip(said) {
            // `at` is a position in `writes`, as in `answers`.
            let Some((control, _)) = writes.get(at) else {
                continue;
            };
            match answer {
                Ok(applied) => {
                    self.written.insert(index, applied.ours);
                    self.report_foreign_write(control, index, applied.displaced);
                }
                // As `write` forgets it: a request that failed may have failed
                // halfway, and the next write compares against nothing.
                Err(error) => {
                    self.written.remove(&index);
                    if let Some(slot) = answers.get_mut(at) {
                        *slot = Err(failed(&error, format!("{control}: {error}")));
                    }
                }
            }
        }
        answers
    }

    fn restore_many(
        &mut self,
        controls: &[ControlId],
        deadline: Option<std::time::Instant>,
    ) -> Vec<Result<(), BackendError>> {
        let wait = deadline.map_or(Wait::Once, Wait::Until);
        if !self.in_requests() || controls.len() < 2 {
            return controls
                .iter()
                .map(|control| self.restore_with(control, wait))
                .collect();
        }
        self.restore_many_with(controls, wait)
    }

    fn displaced(&mut self) -> Vec<ControlId> {
        std::mem::take(&mut self.newly_displaced)
    }

    fn recapture(&mut self) -> Vec<ControlId> {
        let mut afresh = Vec::new();
        // Collected first: the loop below borrows `self.saved` mutably.
        let taken: Vec<usize> = self.saved.keys().copied().collect();
        for index in taken {
            let Some(saved) = self.saved.get(&index) else {
                continue;
            };
            let ours = self.written.get(&index).copied();
            let looked = match self.io.look_at_output_again(&self.chip, saved, ours) {
                Ok(looked) => looked,
                Err(error) => {
                    // Said and not acted on. A register that will not answer is
                    // no reason to throw away the only record of how the output
                    // stood - and the next write will meet the same refusal and
                    // say so again.
                    warn!(
                        output = index,
                        problem = %error,
                        "could not look at the output again after the wake - the saved state stands"
                    );
                    continue;
                }
            };
            match looked {
                // Nothing to do, and the second of the two is the one worth
                // naming: the hand-back before the sleep did not get through,
                // and capturing now would record this run's own duty as the
                // original.
                Afterwards::Untouched | Afterwards::StillOurs => {}
                Afterwards::Reset(fresh) => {
                    let Some(control) = self.control_of(index) else {
                        continue;
                    };
                    info!(
                        control = control.as_str(),
                        output = index,
                        "the firmware has set this output since the sleep - the original state is saved afresh"
                    );
                    self.saved.insert(index, fresh);
                    // With it: what this run wrote before the sleep is not what
                    // the registers hold, and comparing the next write against
                    // it would report the firmware as a foreign writer.
                    self.written.remove(&index);
                    self.displaced.remove(&index);
                    afresh.push(control);
                }
            }
        }
        afresh
    }

    fn restore(&mut self, control: &ControlId) -> Result<(), BackendError> {
        self.restore_with(control, Wait::Once)
    }

    fn restore_until(
        &mut self,
        control: &ControlId,
        deadline: std::time::Instant,
    ) -> Result<(), BackendError> {
        self.restore_with(control, Wait::Until(deadline))
    }

    fn prepare(&mut self, control: &ControlId) -> Result<(), BackendError> {
        let index = self.output_of(control)?;
        if !self.may_write() {
            return Err(self.not_writable(control));
        }
        // Only the first call records anything: see [`Backend::prepare`].
        if self.saved.contains_key(&index) {
            return Ok(());
        }
        let saved = self
            .io
            .save_output(&self.chip, index)
            .map_err(|error| failed(&error, format!("{control}: {error}")))?;
        self.saved.insert(index, saved);
        Ok(())
    }

    fn saved_states(&self) -> Vec<(ControlId, OriginalState)> {
        self.saved
            .iter()
            .filter_map(|(&index, saved)| match self.control_id(index) {
                Ok(control) => Some((control, original_state(saved))),
                // Not to be reached: a state is saved only for a control that
                // was named by this very identifier. But a state left out here
                // is left out of the file, and a fan whose original nobody kept
                // is the one thing rule 1 is about - so it is said, not dropped
                // in silence.
                Err(error) => {
                    tracing::error!(
                        output = index,
                        problem = %error,
                        "a saved original state has no identifier and cannot be persisted"
                    );
                    None
                }
            })
            .collect()
    }

    fn adopt(&mut self, control: &ControlId, state: &OriginalState) -> Result<(), BackendError> {
        // Not behind the gate either: an adopted state is there to be handed
        // back, and that needs no permission.
        let index = control
            .as_str()
            .strip_prefix(&self.prefix)
            .and_then(|rest| rest.strip_prefix("/control/"))
            .and_then(|index| index.parse::<usize>().ok())
            .ok_or_else(|| BackendError::Unknown(control.to_string()))?;
        let saved = saved_state(self.chip.layout_id, index, state)
            .map_err(|problem| BackendError::Unsupported(format!("{control} - {problem}")))?;
        self.saved.insert(index, saved);
        Ok(())
    }

    fn as_found(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<bool, BackendError> {
        // Reads only, so not behind the gate: whether a hand-back worked is
        // a question about any output this backend ever took over.
        let index = self.output_of(control)?;
        let saved = saved_state(self.chip.layout_id, index, state)
            .map_err(|problem| BackendError::Unsupported(format!("{control} - {problem}")))?;
        self.io
            .output_as_found(&self.chip, &saved)
            .map_err(|error| failed(&error, format!("{control}: {error}")))
    }
}

impl LpcBackend {
    /// Says it when an output was holding somebody else's value.
    ///
    /// `security-model.md` has promised this since it was written: a second
    /// process writing to the same chip is noticed. Two of them then set the
    /// same output every cycle, the fan swings between two opinions, and -
    /// worse - the bytes `restore()` puts back are the ones *the service*
    /// displaced, not the ones the other process is expecting.
    ///
    /// A **Meldung** and not an Ereignis (ADR-0063): it carries a code, so the
    /// interface's event page keeps it whatever the log level says, and it does
    /// not go to the Windows application log. Which of the two it should be is
    /// a decision and not a detail - this is the machine in front of somebody,
    /// not a server nobody watches - and the security model promises a warning
    /// and no more.
    ///
    /// Once per occasion, not once per cycle: said when an output starts
    /// holding a foreign value and again only after it has held the service's
    /// own in between. A line a second would bury the log within a minute.
    fn report_foreign_write(
        &mut self,
        control: &ControlId,
        index: usize,
        displaced: Option<Written>,
    ) {
        let Some(found) = displaced else {
            self.displaced.remove(&index);
            return;
        };
        if !self.displaced.insert(index) {
            return;
        }
        self.newly_displaced.push(control.clone());
        // An **event** and not a message (ADR-0063): nobody at this machine
        // chose it, and what follows is an output this service stops driving -
        // which also takes it out of the emergency rule (ADR-0028). That is the
        // kind of thing an administrator has to be able to find again, which is
        // the line ADR-0030 draws.
        report!(
            Event::ForeignWrite,
            control = control.as_str(),
            mode = found.mode,
            duty = found.duty,
            "another program has written to this fan output - it goes back to the firmware and is not driven again until somebody says so"
        );
    }

    /// The fan outputs offered as controls.
    ///
    /// All of them on a chip whose outputs may be taken over. On any other,
    /// only those with a saved state - as not writable - so that the stop,
    /// which hands back every control there is, hands them back too.
    fn controls(&self) -> Result<Vec<ControlDescriptor>, BackendError> {
        let writable = self.may_write();
        let mut indices: Vec<usize> = if writable {
            self.fan_outputs.clone()
        } else {
            Vec::new()
        };
        for index in self.saved.keys() {
            if !indices.contains(index) {
                indices.push(*index);
            }
        }
        let board = self.board();
        // The chip's consent behind an EC window counts for every output of it
        // (ADR-0252).
        let chip_consented = self.asks_consent() && self.consented_here();
        indices
            .into_iter()
            .map(|index| {
                let id = self.control_id(index)?;
                // Somebody agreed to this output's takeover, which nothing
                // can check beforehand where it is a pump or has no speed
                // sensor (ADR-0252) - asked of the plan only while the chip
                // is marked `calibrate_first`.
                let consented = chip_consented || self.proven.output_consented(id.as_str(), &board);
                Ok(ControlDescriptor {
                    id,
                    // The board's name for the header where its table has one
                    // (ADR-0159).
                    name: self
                        .wiring
                        .as_ref()
                        .and_then(|wiring| wiring.control(index))
                        .map_or_else(|| format!("Fan {} output", index + 1), str::to_owned),
                    // What a header can really do is the calibration's to
                    // find out (F-004); nothing is assumed here.
                    min_duty: Duty::new(0.0),
                    supports_zero: true,
                    // A mainboard header at nought is off, and that is what a
                    // curve at nought asks for (`security-model.md`, 2.3).
                    stopping_needs_release: false,
                    automatic_of_its_own: false,
                    no_firmware_automatic: false,
                    // Calibrated before it is regulated, on a chip of an
                    // unproven family (ADR-0173) - unless a proof run passed on
                    // it here (S4).
                    calibrate_first: self.chip.writing == Writing::Unproven && !self.proven_here(),
                    // And behind an EC window, not written at all until
                    // somebody agreed to its first takeover here.
                    consent_first: self.asks_consent() && !self.consented_here(),
                    prove_first: false,
                    consented,
                    writable,
                    tachometer: self.tachometer_of(index),
                })
            })
            .collect()
    }
}

impl LpcBackend {
    /// The speed sensor the chip itself pairs with an output: fan input `n`
    /// for output `n`, if the chip reports that input.
    ///
    /// The chip's own speed regulation of an output keeps its target in that
    /// output's register block and counts it with the divisor of the fan
    /// input of the same number; the template numbers outputs and inputs the
    /// same way. A candidate, not a pairing: the cable decides what really
    /// turns, so it is offered to be confirmed (F-003) and never stored on
    /// its own (`data-model.md`, section 3).
    fn tachometer_of(&self, index: usize) -> Option<SensorId> {
        let id = SensorId::new(format!("{}/fan/{index}", self.prefix)).ok()?;
        self.bindings
            .iter()
            .any(|binding| binding.id == id)
            .then_some(id)
    }
}

/// A duty in the chip's counts of 255.
fn counts(duty: Duty) -> u8 {
    let percent = duty.percent().clamp(0.0, 100.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100 above, so the result is within 0..=255"
    )]
    let counts = (percent * 255.0 / 100.0).round() as u8;
    counts
}

/// How a saved state is persisted: its bytes, and the kind that names them.
fn original_state(saved: &SavedState) -> OriginalState {
    OriginalState {
        // The family's shape (ADR-0173): a Nuvoton chip's states are still
        // `superio-nct-v1`, so a file from a build before this one reads.
        kind: saved.kind().unwrap_or(takeover::STATE_KIND).to_owned(),
        bytes: saved
            .registers()
            .iter()
            .map(|&(address, value)| (u32::from(address), value))
            .collect(),
    }
}

/// A persisted state back as a saved one - or why it cannot be.
///
/// Refused whole if its kind or its registers are not what this build saves:
/// see [`OriginalState::kind`] and `SavedState::from_persisted`.
fn saved_state(chip: u16, index: usize, state: &OriginalState) -> Result<SavedState, String> {
    if Some(state.kind.as_str()) != takeover::state_kind(chip) {
        return Err(format!(
            "saved state of kind {} cannot be read by this backend",
            state.kind
        ));
    }
    #[expect(
        clippy::map_err_ignore,
        reason = "an address that does not fit a `u16` is all the conversion says, and the message says it"
    )]
    let registers = state
        .bytes
        .iter()
        .map(|&(address, value)| u16::try_from(address).map(|address| (address, value)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "saved state names a register outside the chip".to_owned())?;
    SavedState::from_persisted(chip, index, registers).map_err(|problem| problem.to_string())
}

/// The log line for one register written by a takeover or a hand-back.
fn register_log(prefix: &str) -> impl Fn(u16, Option<u8>, u8) + '_ {
    move |address, before, after| {
        debug!(
            backend = prefix,
            register = %format_args!("0x{address:04X}"),
            before = %before.map_or_else(|| "--".to_owned(), |value| format!("0x{value:02X}")),
            after = %format_args!("0x{after:02X}"),
            "register written"
        );
    }
}

/// The log as a watch, while somebody wants its lines - nothing otherwise,
/// which spares the extra read of every register's old byte.
fn watching<'a>(log: &'a (impl Fn(u16, Option<u8>, u8) + 'a)) -> Option<Watch<'a>> {
    if crate::logging::debug_wanted() {
        Some(log)
    } else {
        None
    }
}

/// Derives the sensors a chip offers from one pass over its registers.
///
/// A temperature slot with no reading is left out: the chip has more slots than
/// a board wires up, and listing two dozen permanently empty channels would
/// bury the handful that carry something. Fan headers are listed even at zero,
/// because an empty header and a stopped fan are the same thing from here and
/// both are real headers.
fn bindings_of(
    prefix: &str,
    sensors: &Sensors,
    wiring: Option<&Wiring>,
) -> Result<Vec<Binding>, HwError> {
    let id = |kind: &str, index: usize| {
        let text = format!("{prefix}/{kind}/{index}");
        SensorId::new(text.clone())
            .map_err(|error| HwError::Access(format!("identifier {text}: {error}")))
    };

    let mut bindings = Vec::new();
    for temperature in &sensors.temperatures {
        if temperature.celsius.is_none() {
            continue;
        }
        // The two kinds get different identifier shapes, because they mean
        // different things: a named input is a sensor of the board, while a fan
        // channel is "whatever fan N is regulating on" and changes meaning when
        // the board is reconfigured.
        let segment = match temperature.origin {
            Origin::Input => format!("temp/{}", temperature.index),
            Origin::FanChannel { fan, .. } => format!("temp/fan{fan}"),
        };
        let text = format!("{prefix}/{segment}");
        let board = wiring.and_then(|wiring| wiring.temperature(temperature));
        bindings.push(Binding {
            id: SensorId::new(text.clone())
                .map_err(|error| HwError::Access(format!("identifier {text}: {error}")))?,
            kind: SensorKind::Temperature,
            name: board.unwrap_or(temperature.name).to_owned(),
            pick: Pick::Temperature(temperature.index),
            wired: board.map(|_| Wired {
                pin: temperature.name.to_owned(),
                unconnected: false,
                divided: false,
            }),
        });
    }
    for voltage in &sensors.voltages {
        // The chip's name for the input where the hardware layer knows it, its
        // number otherwise - and the board's, where its table has one
        // (ADR-0159).
        let pin = voltage
            .name
            .map_or_else(|| format!("Voltage {}", voltage.index), str::to_owned);
        let rail = wiring.and_then(|wiring| wiring.voltage(voltage));
        bindings.push(Binding {
            id: id("volt", voltage.index)?,
            kind: SensorKind::Voltage,
            name: rail
                .and_then(|rail| rail.name)
                .map_or_else(|| pin.clone(), str::to_owned),
            pick: Pick::Voltage(voltage.index),
            wired: rail.map(|rail| Wired {
                pin,
                unconnected: rail.unconnected,
                divided: rail.divided,
            }),
        });
    }
    for fan in &sensors.fans {
        let pin = format!("Fan {}", fan.index + 1);
        let board = wiring.and_then(|wiring| wiring.fan(fan.index));
        bindings.push(Binding {
            id: id("fan", fan.index)?,
            kind: SensorKind::Speed,
            name: board.map_or_else(|| pin.clone(), str::to_owned),
            pick: Pick::Fan(fan.index),
            wired: board.map(|_| Wired {
                pin,
                unconnected: false,
                divided: false,
            }),
        });
    }

    // The duty an output is driving is a measurement like any other, and it is
    // the one reading that shows whether the board's own regulation is doing
    // anything. The output as a control is a different matter, offered behind
    // the gate (`LpcBackend::controls`).
    for control in &sensors.controls {
        let pin = format!("Fan {} output", control.index + 1);
        let board = wiring.and_then(|wiring| wiring.control(control.index));
        bindings.push(Binding {
            id: id("pwm", control.index)?,
            kind: SensorKind::Load,
            name: board.map_or_else(|| pin.clone(), str::to_owned),
            pick: Pick::Duty(control.index),
            wired: board.map(|_| Wired {
                pin,
                unconnected: false,
                divided: false,
            }),
        });
    }

    Ok(bindings)
}

/// Stores this pass's value for every bound sensor.
///
/// A reading that is missing this cycle becomes [`SensorValue::unavailable`] -
/// never zero and never simply left out, because the engine has to be able to
/// see that a sensor stopped answering.
fn fill(bindings: &[Binding], sensors: &Sensors, wiring: Option<&Wiring>, out: &mut Readings) {
    for binding in bindings {
        let value = match binding.pick {
            // Through the board's divider where its table has one (ADR-0159);
            // the pin's voltage otherwise.
            Pick::Voltage(index) => sensors
                .voltages
                .iter()
                .find(|voltage| voltage.index == index)
                .map(|voltage| {
                    wiring
                        .and_then(|wiring| wiring.voltage(voltage))
                        .map_or(voltage.volts, |rail| rail.volts)
                })
                .map(f64::from),
            Pick::Temperature(index) => sensors
                .temperatures
                .iter()
                .find(|temperature| temperature.index == index)
                .and_then(|temperature| temperature.celsius)
                .map(f64::from),
            Pick::Fan(index) => sensors
                .fans
                .iter()
                .find(|fan| fan.index == index)
                .and_then(|fan| fan.rpm)
                .map(f64::from),
            Pick::Duty(index) => sensors
                .controls
                .iter()
                .find(|control| control.index == index)
                .and_then(|control| control.duty_percent)
                .map(f64::from),
        };
        out.set(
            binding.id.clone(),
            value.map_or_else(SensorValue::unavailable, SensorValue::valid),
        );
    }
}

/// Turns a chip designation into an identifier segment, e.g. `nct6791d`.
///
/// Identifiers allow only lower case letters, digits and `._-`
/// (`docs/02-architecture/data-model.md`), so anything else is dropped. The
/// chips that can be read: a map and somewhere to read it from, and nothing
/// more (ADR-0043), in the order detection found them. The verification level
/// used to decide whether a chip was read at all; it now decides how far a
/// reading is to be trusted, which the interface says at the number. A chip
/// that can be read is read - every one of them since ADR-0228.
fn readable(chips: Vec<ChipInfo>) -> Vec<ChipInfo> {
    chips
        .into_iter()
        .filter(|chip| {
            hwcockpit_hw::sensors::supports(chip.layout_id) && chip.base_address.is_some()
        })
        .collect()
}

/// Each chip with the prefix of its identifiers (ADR-0228): `lpc/<model>` for
/// the first chip of a model, `lpc/<model>-1`, `-2` for a further chip of the
/// same model, in the order given - detection's, which walks the slots in a
/// fixed order. No identifier a single chip had changes: the first chip of each
/// model keeps its name.
fn prefixes(chips: Vec<ChipInfo>) -> Vec<(ChipInfo, String)> {
    let named = prefixes_of(chips.iter().map(|chip| chip.model.as_str()));
    chips.into_iter().zip(named).collect()
}

/// The prefixes [`prefixes`] gives chips of these models, in this order -
/// for whoever names the chips without binding them (`facts_about` in
/// `crates/hwcockpitd/src/startup.rs`), so that `system.info` names each chip
/// by the prefix its identifiers carry.
pub(crate) fn prefixes_of<'a>(models: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    models
        .into_iter()
        .map(|model| {
            let model = slug(model);
            let before = seen.iter().filter(|other| **other == model).count();
            let prefix = if before == 0 {
                format!("lpc/{model}")
            } else {
                format!("lpc/{model}-{before}")
            };
            seen.push(model);
            prefix
        })
        .collect()
}

pub(crate) fn slug(model: &str) -> String {
    let last = model.split_whitespace().last().unwrap_or(model);
    last.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use hwcockpit_hw::sensors::{ControlMode, Fan, RegisterByte, Role, Temperature, Voltage};

    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, PoisonError};

    /// ADR-0209: a held EC window reaches the engine as a busy source, as a
    /// held bus does (ADR-0083), and the status names it; a register access
    /// that failed is not one.
    #[test]
    fn a_held_ec_window_is_a_busy_source() {
        let said = || "lpc/nct6687d".to_owned();
        let window = HwError::Busy(
            "EC space stayed busy for 500 ms - another program is holding it".to_owned(),
        );
        let bus = HwError::BusBusy {
            mutex: "Global\\Access_ISABUS.HTP.Method",
            waited_ms: 200,
        };
        assert!(matches!(failed(&window, said()), BackendError::Busy(_)));
        assert!(matches!(failed(&bus, said()), BackendError::Busy(_)));
        assert!(matches!(
            failed(&HwError::Access("no answer".to_owned()), said()),
            BackendError::Access(_)
        ));
        assert!(matches!(
            failed(&HwError::Denied("refused".to_owned()), said()),
            BackendError::Access(_)
        ));
    }

    use hwcockpit_hw::motherboard::hwm::{AccessScheme, RegisterAccess, RegisterWrite};
    use hwcockpit_hw::motherboard::superio::{Verification, Writing};
    use hwcockpit_hw::motherboard::takeover::Watched;

    /// The fan outputs of an NCT6791D: mode, setting and report registers.
    const OUTPUTS: [(u16, u16, u16); 6] = [
        (0x102, 0x109, 0x001),
        (0x202, 0x209, 0x003),
        (0x302, 0x309, 0x011),
        (0x802, 0x809, 0x013),
        (0x902, 0x909, 0x015),
        (0xA02, 0xA09, 0xA09),
    ];

    /// The pulse counters of the fans on those outputs, high byte first.
    const FAN_COUNTERS: [u16; 6] = [0x4B0, 0x4B2, 0x4B4, 0x4B6, 0x4B8, 0x4BA];

    /// Duty, in counts, at which a standing fan starts - about 30 %.
    const START_COUNTS: u8 = 77;

    /// Duty below which a turning fan stops - 20 %.
    const STOP_COUNTS: u8 = 51;

    /// What a turning fan does at a duty: 300 rpm, plus 1500 across the scale.
    fn rpm_at(duty: u8) -> u32 {
        300 + u32::from(duty) * 1500 / 255
    }

    /// A register file that behaves like those outputs and the fans on them.
    ///
    /// Simulated rather than stubbed: the reported duty follows the setting
    /// only while an output is in manual mode, as on the chip, and each fan
    /// turns with what its output reports - starting above one duty and
    /// stopping below a lower one, as a real fan does. A stub that echoed
    /// every write would let a hand-back that put nothing back still look
    /// successful (`motherboard::takeover`, tests).
    #[derive(Clone, Default)]
    struct Board {
        registers: Arc<Mutex<HashMap<u16, u8>>>,
        /// Which output drives the fan on each header - the cable. `None`
        /// for a header with no fan, or one without a tachometer signal.
        wiring: Arc<Mutex<[Option<usize>; 6]>>,
        /// How each hand-back asked for the bus, in order.
        waits: Arc<Mutex<Vec<Wait>>>,
        /// Whether the outputs stop reporting what they are set to - a report
        /// that lags the write, as a real chip's can.
        lagging: Arc<Mutex<bool>>,
        /// Every call that took several outputs at once, by what it did and
        /// how many it took (ADR-0199).
        batches: Arc<Mutex<Vec<(&'static str, usize)>>>,
    }

    impl Board {
        /// Every output under the board's own regulation, Smart Fan IV at
        /// 0x9E - the way the validation board runs its headers.
        fn under_board_control() -> Self {
            Self::wired([Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)])
        }

        /// The same board with the fans cabled as given.
        fn wired(wiring: [Option<usize>; 6]) -> Self {
            let board = Self {
                wiring: Arc::new(Mutex::new(wiring)),
                ..Self::default()
            };
            for (mode, setting, report) in OUTPUTS {
                board.put(mode, 0x40);
                board.put(setting, 0x9E);
                board.put(report, 0x9E);
            }
            board.put(0x004, 0x00);
            board.settle();
            board
        }

        /// A chip behind an EC window (the NCT6686D of `nct6686d`), three
        /// outputs present and under the board's regulation - at the
        /// addresses of `nuvoton_ec.rs` in `hwcockpit-hw`: the output bits at
        /// `0xA00`, each output's configuration from `0x1D0`, the duty
        /// written from `0xA28` and reported from `0x160`.
        fn behind_an_ec_window() -> Self {
            let board = Self::default();
            board.put(0x0A00, 0x00);
            // One fan input, the first (`0x1C0`); the other outputs have none.
            board.put(0x01C0, 0x80);
            for output in 0..3 {
                board.put(0x01D0 + output, 0x80);
                board.put(0x0A28 + output, 0x9E);
                board.put(0x0160 + output, 0x9E);
            }
            board
        }

        /// Sets a fan's pulse counter to a speed, or to "no pulses".
        fn spin(&self, fan: usize, rpm: Option<u32>) {
            let count = rpm.map_or(0x1FFF, |rpm| 1_350_000 / rpm);
            let [high, low] = [
                u8::try_from(count >> 5).unwrap_or(0xFF),
                u8::try_from(count & 0x1F).unwrap_or(0x1F),
            ];
            self.put(FAN_COUNTERS[fan], high);
            self.put(FAN_COUNTERS[fan] + 1, low);
        }

        /// Whether a fan's counter says it is turning.
        fn turning(&self, fan: usize) -> bool {
            !(self.value(FAN_COUNTERS[fan]) == 0xFF
                && self.value(FAN_COUNTERS[fan] + 1) & 0x1F == 0x1F)
        }

        /// The output registers only - what a takeover touches and a
        /// hand-back has to put back.
        fn outputs(&self) -> Vec<u8> {
            let mut bytes: Vec<u8> = OUTPUTS
                .iter()
                .flat_map(|&(mode, setting, report)| {
                    [self.value(mode), self.value(setting), self.value(report)]
                })
                .collect();
            bytes.push(self.value(0x004));
            bytes
        }

        fn registers(&self) -> std::sync::MutexGuard<'_, HashMap<u16, u8>> {
            self.registers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        }

        fn wiring(&self) -> [Option<usize>; 6] {
            *self.wiring.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn put(&self, address: u16, value: u8) {
            self.registers().insert(address, value);
        }

        fn value(&self, address: u16) -> u8 {
            self.registers().get(&address).copied().unwrap_or(0)
        }

        /// The calls that took several outputs at once (`batches`).
        fn batches(&self) -> Vec<(&'static str, usize)> {
            self.batches
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        /// Everything the board holds, to compare before and after.
        fn snapshot(&self) -> HashMap<u16, u8> {
            self.registers().clone()
        }

        /// What each output reports - its setting in manual mode, whatever
        /// the board's regulation had it at otherwise - and what its fan
        /// makes of that.
        fn settle(&self) {
            let lagging = *self.lagging.lock().unwrap_or_else(PoisonError::into_inner);
            // A chip behind an EC window reports the duty it was given
            // (`behind_an_ec_window`); a board without those registers has
            // nothing to report there.
            for output in 0..8 {
                let written = self.registers().get(&(0x0A28 + output)).copied();
                if let Some(duty) = written
                    && !lagging
                {
                    self.put(0x0160 + output, duty);
                }
            }
            for (mode, setting, report) in OUTPUTS {
                if !lagging && self.value(mode) & 0x70 == 0 {
                    let driven = self.value(setting);
                    self.put(report, driven);
                }
            }
            for (fan, output) in self.wiring().into_iter().enumerate() {
                let Some(output) = output else {
                    self.spin(fan, None);
                    continue;
                };
                let duty = self.value(OUTPUTS[output].2);
                let turns = if self.turning(fan) {
                    duty >= STOP_COUNTS
                } else {
                    duty >= START_COUNTS
                };
                self.spin(fan, turns.then(|| rpm_at(duty)));
            }
        }
    }

    impl RegisterAccess for Board {
        fn byte(&self, address: u16) -> Option<u8> {
            self.registers().get(&address).copied()
        }
    }

    impl RegisterWrite for Board {
        fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
            self.put(address, value);
            self.settle();
            Ok(())
        }
    }

    /// The chip access of the backend, through the same takeover functions
    /// the real one uses - minus the verification table, which is
    /// `hwcockpit-hw`'s gate and tested there.
    impl Superio for Board {
        fn read_sensors(&self, chip: &ChipInfo) -> Result<Sensors, HwError> {
            hwcockpit_hw::sensors::read(chip.layout_id, self)
                .ok_or_else(|| HwError::Unsupported("no layout".to_owned()))
        }

        /// The same registers answer both, as on a real chip: this board is
        /// a `RegisterAccess` itself, so the check reads what the sensors
        /// were read from rather than a second copy of it.
        fn read_and_check(
            &self,
            chip: &ChipInfo,
        ) -> Result<(Sensors, hwcockpit_hw::sensors::SelfCheck), HwError> {
            let sensors = Superio::read_sensors(self, chip)?;
            let check = hwcockpit_hw::sensors::self_check(chip.layout_id, self, &sensors);
            Ok((sensors, check))
        }

        fn read_output_registers(
            &self,
            chip: &ChipInfo,
        ) -> Result<Option<Vec<OutputRegisters>>, HwError> {
            Ok(hwcockpit_hw::sensors::read_outputs(chip.layout_id, self))
        }

        fn save_output(&self, chip: &ChipInfo, index: usize) -> Result<SavedState, HwError> {
            Ok(takeover::save(self, chip.layout_id, index)?)
        }

        fn output_as_found(&self, _chip: &ChipInfo, saved: &SavedState) -> Result<bool, HwError> {
            Ok(takeover::as_found(self, saved)?)
        }

        fn look_at_output_again(
            &self,
            _chip: &ChipInfo,
            saved: &SavedState,
            ours: Option<Written>,
        ) -> Result<Afterwards, HwError> {
            Ok(takeover::look_again(self, saved, ours)?)
        }

        fn drive_output(
            &self,
            _chip: &ChipInfo,
            saved: &SavedState,
            index: usize,
            duty: u8,
            ours: Option<Written>,
            watch: Option<Watch<'_>>,
        ) -> Result<Applied, HwError> {
            Ok(takeover::apply(
                &Watched::new(self, watch),
                saved,
                index,
                duty,
                ours,
            )?)
        }

        fn restore_output(
            &self,
            _chip: &ChipInfo,
            saved: &SavedState,
            watch: Option<Watch<'_>>,
            wait: Wait,
        ) -> Result<(), HwError> {
            self.waits
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(wait);
            Ok(takeover::restore(&Watched::new(self, watch), saved)?)
        }

        /// Through the chip's own takeover of several outputs, as the real
        /// one goes (`LpcIo::drive_outputs` in `hwcockpit-hw`), and counted.
        fn drive_outputs(
            &self,
            _chip: &ChipInfo,
            wanted: &[takeover::Wanted<'_>],
            watch: Option<Watch<'_>>,
        ) -> Result<Vec<Result<Applied, HwError>>, HwError> {
            self.batches
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(("drive", wanted.len()));
            Ok(takeover::apply_all(&Watched::new(self, watch), wanted)
                .into_iter()
                .map(|answer| answer.map_err(HwError::from))
                .collect())
        }

        /// The same for the hand-back (`LpcIo::restore_outputs`).
        fn restore_outputs(
            &self,
            _chip: &ChipInfo,
            saved: &[&SavedState],
            watch: Option<Watch<'_>>,
            wait: Wait,
        ) -> Result<Vec<Result<(), HwError>>, HwError> {
            self.waits
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(wait);
            self.batches
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(("restore", saved.len()));
            Ok(takeover::restore_all(&Watched::new(self, watch), saved)
                .into_iter()
                .map(|answer| answer.map_err(HwError::from))
                .collect())
        }
    }

    /// A chip behind an EC window, which takes several outputs in one
    /// request (ADR-0199): the NCT6686D, writable.
    fn nct6686d() -> ChipInfo {
        ChipInfo {
            model: "Nuvoton NCT6686D".to_owned(),
            id: 0xD440,
            layout_id: 0xD440,
            access: Some(AccessScheme::EcSpace),
            ..nct6791d(true)
        }
    }

    /// The chip as detection would describe it, with the gate open or shut.
    fn nct6791d(writable: bool) -> ChipInfo {
        ChipInfo {
            model: "Nuvoton NCT6791D".to_owned(),
            id: 0xC803,
            layout_id: 0xC803,
            slot: 0,
            base_address: Some(0x0290),
            access: Some(AccessScheme::Banked),
            verification: if writable {
                Verification::WriteVerified
            } else {
                Verification::ReadVerified
            },
            writing: if writable {
                Writing::Proven
            } else {
                Writing::Never
            },
            writable,
            problem: None,
        }
    }

    fn backend(board: &Board, writable: bool) -> LpcBackend {
        LpcBackend::bound(
            Box::new(board.clone()),
            nct6791d(writable),
            Firmware::default(),
        )
        .expect("bound")
    }

    /// A mainboard goes into the half that may be written, and into no other
    /// (ADR-0070).
    ///
    /// The test lives here and not beside `backends_with`, because this is
    /// where the simulated chip already is. A private item of the crate root
    /// is visible to every module under it, so the function under test is
    /// reachable from here - and moving the simulation to reach it would have
    /// been a refactor of a test module done *before* the thing that guards
    /// refactors, which is the wrong way round.
    ///
    /// What it pins is the split: a source that can be written is read under
    /// the hardware lock, in the loop; a source that can only be read goes onto
    /// a thread of its own. Put a writable backend in the second half and a
    /// hand-back could wait behind a drive spinning up.
    #[test]
    fn a_mainboard_lands_in_the_half_that_may_be_written() {
        let anchored = crate::slots::Anchored::default();
        let drives = crate::storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = crate::network::Kept::following(&anchored.kept, anchored.networks.clone());

        let board = Board::under_board_control();
        let devices = crate::startup::Devices::only(vec![backend(&board, true)]);

        let hardware = crate::startup::backends_with(devices, &drives, &interfaces, false)
            .expect("the sets should be built");

        assert_eq!(
            hardware.writable.prefixes(),
            vec!["lpc/nct6791d"],
            "the chip is the one thing this build drives"
        );
        assert!(
            !hardware
                .sampled
                .iter()
                .any(|source| source.id().starts_with("lpc/")),
            "and it must not also be in the half that is only read: {:?}",
            hardware
                .sampled
                .iter()
                .map(|source| source.id())
                .collect::<Vec<_>>()
        );
    }

    /// Every chip with a map is bound, in detection's order (ADR-0228): a chip
    /// without a map or without a base address is left out, as before; the
    /// first chip of a model keeps `lpc/<model>`, and only a further chip of
    /// the same model gets a number.
    #[test]
    fn every_chip_with_a_map_is_bound_and_a_second_of_one_model_is_numbered() {
        let second = ChipInfo {
            slot: 1,
            base_address: Some(0x0A20),
            ..nct6791d(true)
        };
        let unmapped = ChipInfo {
            model: "Unknown".to_owned(),
            layout_id: 0,
            slot: 1,
            ..nct6791d(true)
        };
        let unaddressed = ChipInfo {
            base_address: None,
            ..nct6686d()
        };
        let chips = readable(vec![
            nct6791d(true),
            unmapped,
            unaddressed,
            second,
            nct6686d(),
        ]);
        let named: Vec<String> = prefixes(chips)
            .into_iter()
            .map(|(_, prefix)| prefix)
            .collect();
        assert_eq!(named, ["lpc/nct6791d", "lpc/nct6791d-1", "lpc/nct6686d"]);
        // The facts name the chips as the backends do.
        assert_eq!(
            prefixes_of(["Nuvoton NCT6791D", "Nuvoton NCT6791D", "Nuvoton NCT6791D"]),
            ["lpc/nct6791d", "lpc/nct6791d-1", "lpc/nct6791d-2"]
        );
    }

    /// Two chips, each a register file of its own: two backends, both in the
    /// half that may be written under their own prefixes, each driving and
    /// handing back its own outputs only, each keeping its own saved states
    /// (ADR-0228; AGENTS.md, rule 1).
    #[test]
    fn two_chips_are_two_backends_each_with_its_own_outputs_and_saved_states() {
        let first_board = Board::under_board_control();
        let second_board = Board::under_board_control();
        let second_chip = ChipInfo {
            slot: 1,
            base_address: Some(0x0A20),
            ..nct6791d(true)
        };
        let named = prefixes(vec![nct6791d(true), second_chip]);
        let mut backends: Vec<LpcBackend> = named
            .into_iter()
            .zip([first_board.clone(), second_board.clone()])
            .map(|((chip, prefix), board)| {
                LpcBackend::bound_as(Box::new(board), chip, Firmware::default(), prefix)
                    .expect("bound")
            })
            .collect();
        let first_before = first_board.snapshot();
        let second_before = second_board.snapshot();

        let ids: Vec<String> = backends[1]
            .enumerate()
            .expect("enumerated")
            .controls
            .iter()
            .map(|control| control.id.as_str().to_owned())
            .collect();
        assert_eq!(ids[0], "lpc/nct6791d-1/control/0");
        assert_eq!(
            backends[1].enumerate().expect("enumerated").controls[2]
                .tachometer
                .as_ref()
                .map(SensorId::as_str),
            Some("lpc/nct6791d-1/fan/2")
        );

        let theirs = ControlId::new("lpc/nct6791d-1/control/0").expect("id");
        assert!(
            backends[0].prepare(&theirs).is_err(),
            "the first chip does not take the second's output"
        );
        backends[1].prepare(&theirs).expect("saved");
        backends[1].write(&theirs, Duty::new(50.0)).expect("driven");
        assert_eq!(second_board.value(0x109), 128, "50 % on the second chip");
        assert_eq!(first_board.snapshot(), first_before, "the first untouched");
        assert!(
            backends[0].saved_states().is_empty(),
            "the first chip saved nothing"
        );
        assert_eq!(
            backends[1]
                .saved_states()
                .into_iter()
                .map(|(control, _)| control.as_str().to_owned())
                .collect::<Vec<_>>(),
            ["lpc/nct6791d-1/control/0"]
        );

        backends[1].restore(&theirs).expect("handed back");
        assert_eq!(second_board.snapshot(), second_before, "back to the byte");
        assert!(
            backends[1].saved_states().is_empty(),
            "nothing left to hand back"
        );

        let anchored = crate::slots::Anchored::default();
        let drives = crate::storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = crate::network::Kept::following(&anchored.kept, anchored.networks.clone());
        let hardware = crate::startup::backends_with(
            crate::startup::Devices::only(backends),
            &drives,
            &interfaces,
            false,
        )
        .expect("the sets should be built");
        assert_eq!(
            hardware.writable.prefixes(),
            vec!["lpc/nct6791d", "lpc/nct6791d-1"]
        );
    }

    /// Each chip is written under its own family's rules (ADR-0173): a
    /// second chip of an unproven family calibrates first and carries the
    /// mark, whatever the first is, and a proof run on the first lifts
    /// nothing on the second - a proof is per chip, by its prefix (S4). A
    /// second chip whose map is not confirmed for writing is only read
    /// (rule 2).
    #[test]
    fn each_chip_is_written_under_the_rules_of_its_own_family() {
        let scratch = crate::testing::Scratch::new();
        let firmware = Firmware {
            maker: Some("ASUSTeK COMPUTER INC.".to_owned()),
            product: Some("P8Z77-I DELUXE".to_owned()),
        };
        let mut unproven = nct6791d(true);
        unproven.writing = Writing::Unproven;
        unproven.slot = 1;
        let named = prefixes(vec![unproven.clone(), unproven]);
        let proven = crate::proven::Proven::at(scratch.path().join("proven.json"));
        let mut backends: Vec<LpcBackend> = named
            .into_iter()
            .map(|(chip, prefix)| {
                let mut backend = LpcBackend::bound_as(
                    Box::new(Board::under_board_control()),
                    chip,
                    firmware.clone(),
                    prefix,
                )
                .expect("bound");
                backend.remember(proven.clone());
                backend
            })
            .collect();
        proven
            .add(crate::proven::Entry {
                prefix: "lpc/nct6791d".to_owned(),
                model: "Nuvoton NCT6791D".to_owned(),
                maker: "ASUSTeK COMPUTER INC.".to_owned(),
                product: "P8Z77-I DELUXE".to_owned(),
                output: "lpc/nct6791d/control/0".to_owned(),
                date: "2026-11-12".to_owned(),
            })
            .expect("kept");

        let first = backends[0].enumerate().expect("enumerated").controls;
        let second = backends[1].enumerate().expect("enumerated").controls;
        assert!(first.iter().all(|control| !control.calibrate_first));
        assert!(
            second
                .iter()
                .all(|control| control.calibrate_first && control.writable),
            "the proof on the first chip is not the second's"
        );

        let mut read_only = LpcBackend::bound_as(
            Box::new(Board::under_board_control()),
            ChipInfo {
                slot: 1,
                ..nct6791d(false)
            },
            Firmware::default(),
            "lpc/nct6791d-1".to_owned(),
        )
        .expect("bound");
        assert!(
            read_only
                .enumerate()
                .expect("enumerated")
                .controls
                .is_empty(),
            "a chip not confirmed for writing offers nothing to write"
        );
        assert!(
            read_only
                .prepare(&ControlId::new("lpc/nct6791d-1/control/0").expect("id"))
                .is_err()
        );
    }

    /// A chip that may only be read is not driven either (rule 2).
    ///
    /// `nct6791d(false)` is a chip whose register map is not confirmed. Rule 2
    /// of AGENTS.md says such a chip is read and never written - and the place
    /// that decides it is the same function, so it is asserted in the same
    /// shape.
    #[test]
    fn a_chip_that_is_only_read_is_still_not_in_the_other_half() {
        let anchored = crate::slots::Anchored::default();
        let drives = crate::storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = crate::network::Kept::following(&anchored.kept, anchored.networks.clone());

        let board = Board::under_board_control();
        let devices = crate::startup::Devices::only(vec![backend(&board, false)]);

        let mut hardware = crate::startup::backends_with(devices, &drives, &interfaces, false)
            .expect("the sets should be built");

        // It is still a `Backend` - the type cannot say "read only" for a chip
        // that merely has no confirmed map - so it is where a backend goes.
        // What keeps it from being written is the gate inside it
        // (`LpcBackend::controls`), which has its own tests above.
        assert_eq!(hardware.writable.prefixes(), vec!["lpc/nct6791d"]);
        let (inventory, problems) = hardware.writable.enumerate();
        assert!(problems.is_empty(), "{problems:?}");
        assert!(
            inventory.controls.is_empty(),
            "an unconfirmed chip offers nothing to drive: {:?}",
            inventory.controls
        );
        assert!(
            !inventory.sensors.is_empty(),
            "but it is read all the same (rule 2)"
        );
    }

    /// What the report says about a machine, and what it warns about
    /// (ADR-0070).
    ///
    /// `facts_about` is the other half of what the cut moves into
    /// `startup.rs`, and it is the function a diagnostic report is built from
    /// (ADR-0068). A warning that went missing in a move would be a report
    /// that looks healthier than the machine.
    #[test]
    fn the_facts_say_which_chip_and_warn_when_the_driver_is_missing() {
        let chip = nct6791d(true);

        let without = hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: None,
            library_version: None,
            problem: Some("not installed".to_owned()),
            refusal: None,
            revocation_unchecked: false,
            too_new: false,
        };
        let facts = crate::startup::facts_about(&[&chip], &without, (None, &[]), None);
        assert!(
            facts
                .warnings
                .iter()
                .any(|code| code == "driver_unavailable"),
            "a machine without the driver has to say so: {:?}",
            facts.warnings
        );
        assert_eq!(
            facts.chips.len(),
            1,
            "and the chip it did find is still named"
        );

        let with = hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: Some(hwcockpit_hw::MINIMUM_PAWNIO.to_owned()),
            library_version: Some("2.0.0".to_owned()),
            problem: None,
            refusal: None,
            revocation_unchecked: false,
            too_new: false,
        };
        let facts = crate::startup::facts_about(&[&chip], &with, (None, &[]), None);
        assert!(
            !facts
                .warnings
                .iter()
                .any(|code| code.starts_with("driver_")),
            "and with it there is nothing to warn about: {:?}",
            facts.warnings
        );
        assert_eq!(
            facts.driver.minimum.as_deref(),
            Some(hwcockpit_hw::MINIMUM_PAWNIO)
        );
    }

    /// ADR-0013: a package older than the minimum is there and not used, and
    /// the facts say which of the two it is - with both versions, for the
    /// sentence that names them.
    #[test]
    fn an_older_driver_is_its_own_warning() {
        let chip = nct6791d(true);
        let older = hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: Some("2.1.0.0".to_owned()),
            library_version: Some("2.0.0".to_owned()),
            problem: None,
            refusal: None,
            revocation_unchecked: false,
            too_new: false,
        };
        let facts = crate::startup::facts_about(&[&chip], &older, (None, &[]), None);
        assert!(facts.warnings.iter().any(|code| code == "driver_outdated"));
        assert!(
            !facts
                .warnings
                .iter()
                .any(|code| code == "driver_unavailable")
        );
        assert!(!facts.driver.usable);
        assert_eq!(facts.driver.installed.as_deref(), Some("2.1.0.0"));
    }

    /// ADR-0234: a library refused for its signature is a warning of its
    /// own, in place of `driver_unavailable`, and the facts carry the
    /// reason.
    #[test]
    fn a_refused_library_is_its_own_warning() {
        let chip = nct6791d(true);
        let refused = hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: Some(hwcockpit_hw::MINIMUM_PAWNIO.to_owned()),
            library_version: None,
            problem: Some("it carries no Authenticode signature".to_owned()),
            refusal: Some(hwcockpit_hw::pawnio::Refusal::Replaced),
            revocation_unchecked: false,
            too_new: false,
        };
        let facts = crate::startup::facts_about(&[&chip], &refused, (None, &[]), None);
        let driver: Vec<&String> = facts
            .warnings
            .iter()
            .filter(|code| code.starts_with("driver_"))
            .collect();
        assert_eq!(driver, ["driver_untrusted"]);
        assert!(!facts.driver.usable);
        assert_eq!(
            facts.driver.problem.as_deref(),
            Some("it carries no Authenticode signature")
        );
    }

    /// ADR-0269: a refused library is warned by what helps - the file that
    /// is not PawnIO's publisher's as `driver_untrusted`, a certificate of
    /// the publisher this build does not know as `driver_certificate_new`,
    /// an older library as `driver_library_outdated` -, each in place of
    /// `driver_unavailable` and alone, with the reason in the facts; an
    /// older package still comes first (ADR-0013).
    #[test]
    fn a_refused_library_is_warned_by_what_helps() {
        use hwcockpit_hw::pawnio::Refusal;

        let chip = nct6791d(true);
        let refused = |refusal, problem: &str| hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: Some(hwcockpit_hw::MINIMUM_PAWNIO.to_owned()),
            library_version: None,
            problem: Some(problem.to_owned()),
            refusal: Some(refusal),
            revocation_unchecked: false,
            too_new: false,
        };
        let renewed = "it is not PawnIO's library as pinned - key \"00\", not \"01\"";
        let older = "it is not PawnIO's library as pinned - version 2.1.0.0, older than 2.2.0.0";
        for (status, code, problem) in [
            (
                refused(Refusal::Replaced, "it carries no Authenticode signature"),
                "driver_untrusted",
                "it carries no Authenticode signature",
            ),
            (
                refused(Refusal::CertificateNew, renewed),
                "driver_certificate_new",
                renewed,
            ),
            (
                refused(Refusal::LibraryOutdated, older),
                "driver_library_outdated",
                older,
            ),
        ] {
            let facts = crate::startup::facts_about(&[&chip], &status, (None, &[]), None);
            let driver: Vec<&String> = facts
                .warnings
                .iter()
                .filter(|said| said.starts_with("driver_"))
                .collect();
            assert_eq!(driver, [code]);
            assert!(!facts.driver.usable, "{code}");
            assert_eq!(facts.driver.problem.as_deref(), Some(problem));
        }

        let older_package = hwcockpit_hw::DriverStatus {
            installed_version: Some("2.1.0.0".to_owned()),
            ..refused(Refusal::CertificateNew, renewed)
        };
        let facts = crate::startup::facts_about(&[&chip], &older_package, (None, &[]), None);
        let driver: Vec<&String> = facts
            .warnings
            .iter()
            .filter(|said| said.starts_with("driver_"))
            .collect();
        assert_eq!(driver, ["driver_outdated"]);
    }

    /// A library refused for a newer interface than this build speaks is a
    /// warning of its own, in place of `driver_unavailable`, and the facts
    /// carry the reason with the version.
    #[test]
    fn a_library_too_new_is_its_own_warning() {
        let chip = nct6791d(true);
        let newer = hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: Some("3.0.0.0".to_owned()),
            library_version: None,
            problem: Some(
                "PawnIOLib speaks interface 3.0.0, and this build speaks interface 2.x only"
                    .to_owned(),
            ),
            refusal: None,
            revocation_unchecked: false,
            too_new: true,
        };
        let facts = crate::startup::facts_about(&[&chip], &newer, (None, &[]), None);
        let driver: Vec<&String> = facts
            .warnings
            .iter()
            .filter(|code| code.starts_with("driver_"))
            .collect();
        assert_eq!(driver, ["driver_too_new"]);
        assert!(!facts.driver.usable);
        assert!(
            facts
                .driver
                .problem
                .as_deref()
                .is_some_and(|problem| problem.contains("3.0.0"))
        );
    }

    /// The three answers to "is this run elevated", and what each is worth.
    ///
    /// The middle one is the occasion this exists for. The other two are the
    /// ways it could go wrong: a line on every ordinary start, which would
    /// teach everybody to read past it, and a line on a machine where
    /// everything works, which is worse than silence because it is read as
    /// "that is why nothing works".
    #[test]
    fn a_run_without_rights_says_so_and_an_unsure_one_does_not() {
        use hwcockpit_config::LogLevel;
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::registry::Registry;

        let said = |answer| {
            let buffer = crate::logbuffer::Buffer::default();
            buffer.keep_from(LogLevel::Info);
            tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
                crate::startup::report_elevation(answer);
            });
            buffer.tail(tracing::Level::INFO, 10, true)
        };

        assert!(
            said(Ok(true)).is_empty(),
            "an elevated start is the ordinary one and says nothing"
        );

        let without = said(Ok(false));
        assert_eq!(without.len(), 1, "{without:?}");
        assert_eq!(
            without[0].code.as_deref(),
            Some("not_elevated"),
            "by its code, so the window has something to translate: {without:?}"
        );

        // Reported as something, because a question that cannot be answered is
        // worth a line - but never as the occasion, which claims an answer.
        let unsure = said(Err(hwcockpit_platform::PlatformError::Call {
            call: "OpenProcessToken",
            source: std::io::Error::from_raw_os_error(5),
        }));
        assert_eq!(unsure.len(), 1, "{unsure:?}");
        assert_eq!(
            unsure[0].code, None,
            "not knowing is not the same as knowing: {unsure:?}"
        );
    }

    fn control(index: usize) -> ControlId {
        ControlId::new(format!("lpc/nct6791d/control/{index}")).expect("identifier")
    }

    /// The gate shut: no control offered, nothing saved, nothing written.
    #[test]
    fn a_chip_not_verified_for_writing_offers_nothing_and_writes_nothing() {
        let board = Board::under_board_control();
        let before = board.snapshot();
        let mut lpc = backend(&board, false);

        assert_eq!(
            lpc.enumerate().expect("enumerated").controls,
            [] as [ControlDescriptor; 0]
        );
        assert!(matches!(
            lpc.prepare(&control(0)),
            Err(BackendError::Unsupported(_))
        ));
        assert!(matches!(
            lpc.write(&control(0), Duty::new(50.0)),
            Err(BackendError::Unsupported(_))
        ));
        assert_eq!(lpc.saved_states(), [] as [(ControlId, OriginalState); 0]);
        assert_eq!(board.snapshot(), before);
    }

    /// The gate open: every output of the chip, as a writable control.
    #[test]
    fn a_chip_verified_for_writing_offers_its_outputs() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);

        let controls = lpc.enumerate().expect("enumerated").controls;
        let ids: Vec<&str> = controls.iter().map(|control| control.id.as_str()).collect();
        assert_eq!(
            ids,
            (0..6)
                .map(|index| format!("lpc/nct6791d/control/{index}"))
                .collect::<Vec<_>>()
        );
        assert!(controls.iter().all(|control| control.writable));
        // Each output offers the fan input of its own number as the
        // candidate to confirm.
        assert_eq!(
            controls[3].tachometer.as_ref().map(SensorId::as_str),
            Some("lpc/nct6791d/fan/3")
        );
    }

    /// A chip proven on a machine regulates at once; one of an unproven family
    /// calibrates first (ADR-0173).
    #[test]
    fn an_unproven_chip_calibrates_its_outputs_first() {
        let board = Board::under_board_control();
        let proven = backend(&board, true)
            .enumerate()
            .expect("enumerated")
            .controls;
        assert!(proven.iter().all(|control| !control.calibrate_first));

        let mut chip = nct6791d(true);
        chip.writing = Writing::Unproven;
        let mut lpc =
            LpcBackend::bound(Box::new(board.clone()), chip, Firmware::default()).expect("bound");
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert!(controls.iter().all(|control| control.calibrate_first));
        assert!(controls.iter().all(|control| control.writable));
    }

    /// A chip behind an EC window waits for consent until somebody agreed to
    /// its first takeover on this board, and not after (ADR-0173).
    #[test]
    fn a_chip_behind_an_ec_window_waits_for_consent_until_it_is_given() {
        let scratch = crate::testing::Scratch::new();
        let board = Board::under_board_control();
        let mut chip = nct6791d(true);
        chip.access = Some(AccessScheme::EcSpace);
        let mut lpc =
            LpcBackend::bound(Box::new(board.clone()), chip, Firmware::default()).expect("bound");
        let proven = crate::proven::Proven::at(scratch.path().join("proven.json"));
        lpc.remember(proven.clone());
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert!(controls.iter().all(|control| control.consent_first));
        assert!(controls.iter().all(|control| !control.consented));

        proven
            .consent(crate::proven::Consent {
                prefix: "lpc/nct6791d".to_owned(),
                model: "Nuvoton NCT6791D".to_owned(),
                maker: String::new(),
                product: String::new(),
                date: "2026-10-18".to_owned(),
            })
            .expect("kept");
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert!(controls.iter().all(|control| !control.consent_first));
        // And it counts as the consent to every output nothing can check
        // (ADR-0252): no second question.
        assert!(controls.iter().all(|control| control.consented));

        let mut banked = backend(&board, true);
        let controls = banked.enumerate().expect("enumerated").controls;
        assert!(
            controls.iter().all(|control| !control.consent_first),
            "a banked chip is not asked about"
        );
    }

    /// ADR-0252: a consent to one output of an unproven chip is said of that
    /// output alone, on the board it was given on - every other output of the
    /// chip, one added later among them, is asked about again -, and is read
    /// from where the proofs are kept.
    #[test]
    fn a_consent_to_one_output_is_said_of_that_output_alone() {
        let scratch = crate::testing::Scratch::new();
        let board = Board::under_board_control();
        let mut chip = nct6791d(true);
        chip.writing = Writing::Unproven;
        let mut lpc =
            LpcBackend::bound(Box::new(board.clone()), chip, Firmware::default()).expect("bound");
        let proven = crate::proven::Proven::at(scratch.path().join("proven.json"));
        lpc.remember(proven.clone());
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert!(controls.iter().all(|control| !control.consented));

        let pump = "lpc/nct6791d/control/3";
        proven
            .consent_output(crate::proven::OutputConsent {
                output: pump.to_owned(),
                prefix: "lpc/nct6791d".to_owned(),
                model: "Nuvoton NCT6791D".to_owned(),
                maker: String::new(),
                product: String::new(),
                date: "2026-11-19".to_owned(),
            })
            .expect("kept");
        let controls = lpc.enumerate().expect("enumerated").controls;
        let consented: Vec<&str> = controls
            .iter()
            .filter(|control| control.consented)
            .map(|control| control.id.as_str())
            .collect();
        assert_eq!(consented, [pump]);
        assert!(
            controls.iter().all(|control| control.calibrate_first),
            "the chip is still unproven"
        );

        // On another board the same chip is asked about afresh.
        let firmware = Firmware {
            maker: Some("Gigabyte".to_owned()),
            product: Some("Z390 UD".to_owned()),
        };
        let mut chip = nct6791d(true);
        chip.writing = Writing::Unproven;
        let mut elsewhere =
            LpcBackend::bound(Box::new(board.clone()), chip, firmware).expect("bound");
        elsewhere.remember(proven);
        let controls = elsewhere.enumerate().expect("enumerated").controls;
        assert!(controls.iter().all(|control| !control.consented));
    }

    /// A chip whose registers contradict its map is not written, whatever its
    /// gate says (ADR-0173).
    #[test]
    fn a_contradicted_chip_is_not_written() {
        let board = Board::under_board_control();
        let mut chip = nct6791d(true);
        chip.verification = Verification::Contradicted;
        let mut lpc =
            LpcBackend::bound(Box::new(board.clone()), chip, Firmware::default()).expect("bound");
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert!(controls.iter().all(|control| !control.writable));
    }

    /// Rule 1 in its bluntest form, here too.
    #[test]
    fn nothing_is_written_before_the_original_state_is_saved() {
        let board = Board::under_board_control();
        let before = board.snapshot();
        let mut lpc = backend(&board, true);

        assert!(matches!(
            lpc.write(&control(0), Duty::new(50.0)),
            Err(BackendError::Unsupported(_))
        ));
        assert_eq!(board.snapshot(), before);
    }

    /// The test AGENTS.md, rule 1 asks for: taken over, driven, handed back -
    /// and every byte of the board is what it was.
    #[test]
    fn a_takeover_is_handed_back_to_the_byte() {
        let board = Board::under_board_control();
        let before = board.snapshot();
        let mut lpc = backend(&board, true);

        lpc.prepare(&control(0)).expect("saved");
        assert_eq!(board.snapshot(), before, "saving reads only");

        lpc.write(&control(0), Duty::new(50.0)).expect("driven");
        assert_eq!(board.value(0x102) & 0x70, 0, "manual");
        assert_eq!(board.value(0x109), 128, "50 % in counts of 255");
        assert_eq!(board.value(0x001), 128, "and driving it");
        assert_eq!(board.value(0x202), 0x40, "the other outputs untouched");

        lpc.restore(&control(0)).expect("handed back");
        assert_eq!(board.snapshot(), before);
        assert!(lpc.saved_states().is_empty(), "nothing left to hand back");
    }

    /// A takeover that fails halfway - the duty and the mode written, the
    /// report not following yet - leaves no reliable record of what this run
    /// wrote, and the next write must not take its own earlier write for
    /// somebody else's. It used to: the output was reported as written by
    /// another program and handed to its board for good.
    #[test]
    fn a_takeover_that_failed_halfway_is_not_taken_for_a_foreign_write() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);
        lpc.prepare(&control(0)).expect("saved");
        lpc.write(&control(0), Duty::new(50.0)).expect("driven");

        *board.lagging.lock().unwrap_or_else(PoisonError::into_inner) = true;
        lpc.write(&control(0), Duty::new(75.0))
            .expect_err("the report did not follow the write");
        assert_eq!(board.value(0x109), 191, "and yet the duty is on the chip");

        *board.lagging.lock().unwrap_or_else(PoisonError::into_inner) = false;
        lpc.write(&control(0), Duty::new(75.0))
            .expect("driven again");
        assert!(lpc.displaced().is_empty(), "nobody else wrote to it");
    }

    /// The control loop's hand-back tries the bus once - a refusal there runs
    /// the fan at full and is asked again on the next pass (ADR-0078). The
    /// clean stop's waits until its deadline, because nothing asks after it
    /// (ADR-0083).
    #[test]
    fn a_hand_back_takes_the_bus_the_way_its_caller_says() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);
        for output in [0, 1] {
            lpc.prepare(&control(output)).expect("saved");
            lpc.write(&control(output), Duty::new(50.0))
                .expect("driven");
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);

        lpc.restore(&control(0)).expect("handed back");
        lpc.restore_until(&control(1), deadline)
            .expect("handed back");

        assert_eq!(
            *board.waits.lock().unwrap_or_else(PoisonError::into_inner),
            vec![Wait::Once, Wait::Until(deadline)]
        );
    }

    /// A restart within the same boot: the next run adopts what this one
    /// saved and hands it back - even with the gate shut, because giving back
    /// never needs permission.
    #[test]
    fn a_saved_state_is_handed_back_by_the_next_run_even_behind_a_shut_gate() {
        let board = Board::under_board_control();
        let before = board.snapshot();

        let mut first = backend(&board, true);
        first.prepare(&control(2)).expect("saved");
        first.write(&control(2), Duty::new(100.0)).expect("driven");
        let states = first.saved_states();
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].1.kind, takeover::STATE_KIND);
        drop(first);

        let mut next = backend(&board, false);
        next.adopt(&states[0].0, &states[0].1).expect("adopted");
        // Offered, as not writable, so the stop hands it back.
        let controls = next.enumerate().expect("enumerated").controls;
        assert_eq!(controls.len(), 1);
        assert!(!controls[0].writable);

        next.restore(&control(2)).expect("handed back");
        assert_eq!(board.snapshot(), before);
    }

    /// A persisted state of another shape is refused whole.
    #[test]
    fn a_foreign_saved_state_is_refused() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);

        let foreign_kind = OriginalState {
            kind: "mock-v1".to_owned(),
            bytes: vec![(0x102, 0x40), (0x109, 0x9E), (0x004, 0x00)],
        };
        assert!(matches!(
            lpc.adopt(&control(0), &foreign_kind),
            Err(BackendError::Unsupported(_))
        ));

        let foreign_bytes = OriginalState {
            kind: takeover::STATE_KIND.to_owned(),
            bytes: vec![(0x102, 0x40)],
        };
        assert!(matches!(
            lpc.adopt(&control(0), &foreign_bytes),
            Err(BackendError::Unsupported(_))
        ));
        assert_eq!(lpc.saved_states(), [] as [(ControlId, OriginalState); 0]);
    }

    /// A hand-back of an output nobody took over has nothing to do and says
    /// so by succeeding - and a control that is not this backend's is unknown.
    #[test]
    fn handing_back_what_was_never_taken_changes_nothing() {
        let board = Board::under_board_control();
        let before = board.snapshot();
        let mut lpc = backend(&board, true);

        lpc.restore(&control(1)).expect("nothing to do");
        assert_eq!(board.snapshot(), before);
        assert!(matches!(
            lpc.restore(&ControlId::new("lpc/nct6791d/control/9").expect("identifier")),
            Err(BackendError::Unknown(_))
        ));
        assert!(matches!(
            lpc.restore(&ControlId::new("mock/board/control/1").expect("identifier")),
            Err(BackendError::Unknown(_))
        ));
    }

    /// The whole way through the service's own write path: saved to the
    /// file before the first duty, adopted from the file by the next run of
    /// the boot, handed back at the stop - and the board as it was, the file
    /// gone.
    #[test]
    fn the_state_file_carries_a_takeover_across_a_restart() {
        use crate::restore::{Driver, Loaded, Start, Store};
        use crate::testing::Scratch;
        use hwcockpit_engine::Backends;

        let scratch = Scratch::new();
        let board = Board::under_board_control();
        let before = board.snapshot();
        let backends_on = |board: &Board| {
            let mut backends = Backends::new();
            backends
                .add(Box::new(backend(board, true)))
                .expect("one backend");
            backends
        };

        let mut backends = backends_on(&board);
        let (mut driver, start) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        assert!(matches!(start, Start::Fresh));
        driver
            .write(&mut backends, &control(1), Duty::new(75.0))
            .expect("driven");
        assert_eq!(board.value(0x209), 191, "75 % in counts of 255");
        let Loaded::Saved(states) = Store::at(scratch.store_path(), 1_700_000_000)
            .load()
            .expect("load")
        else {
            panic!("the file should hold the saved state");
        };
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].1.kind, takeover::STATE_KIND);
        drop((driver, backends));

        // The next run of the same boot: the state comes back from the file.
        let mut backends = backends_on(&board);
        let (mut driver, start) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        assert!(
            matches!(&start, Start::Adopted { controls, refused } if controls.len() == 1 && refused.is_empty()),
            "{start:?}"
        );
        let (failed, leftover) =
            driver.finish(&mut backends, &[control(1)], std::time::Instant::now());
        assert!(failed.is_empty(), "{failed:?}");
        assert!(leftover.is_none(), "{leftover:?}");

        assert_eq!(board.snapshot(), before);
        assert!(matches!(
            Store::at(scratch.store_path(), 1_700_000_000)
                .load()
                .expect("load"),
            Loaded::Nothing
        ));
    }

    /// A mainboard output measured the whole way through the control loop
    /// (F-004): taken over, ramped, its fan's start and stop found, the
    /// result stored with the control - and the output handed back to the
    /// board exactly as it was.
    #[test]
    fn a_mainboard_output_is_calibrated_and_handed_back() {
        use crate::calibrating;
        use crate::machine::{Machine, Shared};
        use crate::restore::{Driver, Store};
        use crate::settings::{self, Settings};
        use crate::testing::{Scratch, run_a_calibration};
        use hwcockpit_engine::Backends;

        let scratch = Scratch::new();
        let board = Board::under_board_control();
        let before = board.outputs();
        let mut backends = Backends::new();
        backends
            .add(Box::new(backend(&board, true)))
            .expect("one backend");
        let (driver, _) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        let machine = Shared::new(Machine::new(backends, driver));
        let (inventory, _) = machine.lock().enumerate();
        let settings = Settings::new(
            settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        );
        let tachometer = inventory.controls[0]
            .tachometer
            .clone()
            .expect("the chip's own candidate");

        let watched = run_a_calibration(
            &machine,
            &inventory,
            &settings,
            calibrating::Run {
                control: control(0),
                tachometer,
                procedure: crate::testing::quick_procedure(),
                session: 1,
                by: "PC\\Bediener".to_owned(),
            },
            None,
        );

        let last = watched.last.expect("the calibration should have ended");
        assert_eq!(
            last.state,
            hwcockpit_ipc::CalibrationState::Done,
            "{last:?}"
        );
        assert_eq!(last.control, "lpc/nct6791d/control/0");
        // What a window was told while it ran: this output, running, at a
        // duty (found by `cargo mutants` on 2026-10-25 - no test read it).
        assert_ne!(
            watched.running,
            [] as [hwcockpit_ipc::CalibrationProgress; 0]
        );
        for news in &watched.running {
            assert_eq!(news.control, "lpc/nct6791d/control/0", "{news:?}");
            assert_eq!(
                news.state,
                hwcockpit_ipc::CalibrationState::Running,
                "{news:?}"
            );
            assert!(news.duty.is_some(), "{news:?}");
        }
        let result = last.result.expect("a finished calibration has a result");
        // The procedure steps in 5 %. At 30 % the output gets 77 counts and
        // the fan starts; at 20 % it still gets 51 and keeps turning, at 15 %
        // it stops - which is the duty the result names, as it does for the
        // simulator's fan.
        assert!((result.start - 30.0).abs() < 0.01, "{result:?}");
        assert!((result.stop - 15.0).abs() < 0.01, "{result:?}");
        assert_eq!((result.rpm_min, result.rpm_max), (600, 1800), "{result:?}");
        assert_eq!(
            settings
                .current()
                .controls
                .get("lpc/nct6791d/control/0")
                .and_then(|entry| entry.calibration.as_ref()),
            Some(&result)
        );

        assert_eq!(board.outputs(), before, "handed back to the byte");
        assert!(machine.lock().held().is_empty(), "nothing left taken over");
    }

    /// Identifies an output of a board cabled as given, through the whole
    /// loop, and returns the sensors that followed - after checking that the
    /// output went back as it was.
    fn identify_on(wiring: [Option<usize>; 6], output: usize) -> Vec<String> {
        use crate::machine::{Machine, Shared};
        use crate::restore::{Driver, Store};
        use crate::settings::{self, Settings};
        use crate::testing::Scratch;
        use hwcockpit_engine::Backends;

        let scratch = Scratch::new();
        let board = Board::wired(wiring);
        let before = board.outputs();
        let mut backends = Backends::new();
        backends
            .add(Box::new(backend(&board, true)))
            .expect("one backend");
        let (driver, _) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        let machine = Shared::new(Machine::new(backends, driver));
        let (inventory, _) = machine.lock().enumerate();
        let settings = Settings::new(
            settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        );

        let (last, running) = crate::testing::run_an_identification_seen(
            &machine,
            &inventory,
            &settings,
            control(output),
        );
        let last = last.expect("the identification should have ended");

        assert_eq!(last.state, hwcockpit_ipc::IdentifyState::Done, "{last:?}");
        // What a window was told: this output, running at a duty, then done.
        let named = format!("lpc/nct6791d/control/{output}");
        assert_eq!(last.control, named);
        assert_ne!(running, [] as [hwcockpit_ipc::IdentifyProgress; 0]);
        for news in &running {
            assert_eq!(news.control, named, "{news:?}");
            assert_eq!(
                news.state,
                hwcockpit_ipc::IdentifyState::Running,
                "{news:?}"
            );
            assert!(news.duty.is_some(), "{news:?}");
        }
        assert_eq!(board.outputs(), before, "handed back to the byte");
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);
        last.followers
            .expect("a done identification names them")
            .into_iter()
            .map(|follower| follower.sensor)
            .collect()
    }

    /// As cabled: output 2 drives the fan on header 2, and that is the one
    /// found - of six that all turn.
    #[test]
    fn an_identification_finds_the_fan_on_an_output() {
        let straight = [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)];
        assert_eq!(identify_on(straight, 2), vec!["lpc/nct6791d/fan/2"]);
    }

    /// The case the chip's candidate gets wrong: the fan on header 4 is
    /// cabled to output 2. The identification follows the cable.
    #[test]
    fn an_identification_follows_the_cable_not_the_numbers() {
        let crossed = [Some(0), Some(1), Some(4), Some(3), Some(2), Some(5)];
        assert_eq!(identify_on(crossed, 2), vec!["lpc/nct6791d/fan/4"]);
    }

    /// A Y-cable: two fans on output 2, both named.
    #[test]
    fn an_identification_names_both_fans_on_a_y_cable() {
        let y_cable = [Some(0), Some(1), Some(2), Some(2), Some(4), Some(5)];
        let mut found = identify_on(y_cable, 2);
        found.sort();
        assert_eq!(found, vec!["lpc/nct6791d/fan/2", "lpc/nct6791d/fan/3"]);
    }

    /// Nothing on the output, or a fan without a tachometer signal: an empty
    /// answer, not a guess.
    #[test]
    fn an_identification_of_an_empty_output_names_nothing() {
        let empty = [Some(0), Some(1), None, Some(3), Some(4), Some(5)];
        assert_eq!(identify_on(empty, 2), [] as [String; 0]);
    }

    /// An output of the chip behind an EC window, by its place.
    fn ec(index: usize) -> ControlId {
        ControlId::new(format!("lpc/nct6686d/control/{index}")).expect("identifier")
    }

    /// ADR-0199: a chip behind an EC window takes a pass's duties in one
    /// request and hands several outputs back in one - only those with a
    /// saved state, each with its own answer. One output alone is no batch.
    /// Until 2026-10-25 no test reached this path; `cargo mutants` could
    /// turn every condition in it round unnoticed.
    #[test]
    fn a_chip_behind_an_ec_window_takes_a_pass_in_one_request() {
        let board = Board::behind_an_ec_window();
        let mut lpc = LpcBackend::bound(Box::new(board.clone()), nct6686d(), Firmware::default())
            .expect("bound");
        lpc.enumerate().expect("enumerated");
        assert!(lpc.in_requests());
        for index in [0, 1] {
            lpc.prepare(&ec(index)).expect("saved");
        }
        let saved = lpc.saved_states();

        let written = lpc.write_many(&[(ec(0), Duty::new(40.0)), (ec(1), Duty::new(60.0))]);
        assert!(written.iter().all(Result::is_ok), "{written:?}");
        assert_eq!(board.batches(), vec![("drive", 2)]);

        let alone = lpc.write_many(&[(ec(0), Duty::new(45.0))]);
        assert!(alone.iter().all(Result::is_ok), "{alone:?}");
        assert_eq!(
            board.batches(),
            vec![("drive", 2)],
            "one output is no batch"
        );

        let back = lpc.restore_many(&[ec(0), ec(1)], None);
        assert!(back.iter().all(Result::is_ok), "{back:?}");
        assert_eq!(board.batches(), vec![("drive", 2), ("restore", 2)]);
        for (control, state) in &saved {
            assert!(lpc.as_found(control, state).expect("asked"), "{control}");
        }
        assert_eq!(lpc.saved_states(), [] as [(ControlId, OriginalState); 0]);

        // Taken over again, and handed back with an output never taken over
        // named first: that one is not put back, and every answer stays
        // with its own output - both back, nothing left saved.
        for index in [0, 1] {
            lpc.prepare(&ec(index)).expect("saved");
        }
        let _ = lpc.write_many(&[(ec(0), Duty::new(40.0)), (ec(1), Duty::new(60.0))]);
        let back = lpc.restore_many(&[ec(2), ec(0), ec(1)], None);
        assert_eq!(back.len(), 3);
        assert!(back.iter().all(Result::is_ok), "{back:?}");
        assert_eq!(board.batches().last(), Some(&("restore", 2)));
        assert!(lpc.saved_states().is_empty(), "{:?}", lpc.saved_states());
    }

    /// An output whose number has no fan input is offered without a
    /// candidate for its fan, rather than with somebody else's (F-003).
    #[test]
    fn an_output_without_a_fan_input_of_its_number_offers_none() {
        let board = Board::behind_an_ec_window();
        let mut lpc = LpcBackend::bound(Box::new(board.clone()), nct6686d(), Firmware::default())
            .expect("bound");
        let controls = lpc.enumerate().expect("enumerated").controls;

        let tachometer = |index: usize| {
            controls
                .iter()
                .find(|control| control.id == ec(index))
                .and_then(|control| control.tachometer.clone())
                .map(|sensor| sensor.as_str().to_owned())
        };
        assert_eq!(tachometer(0).as_deref(), Some("lpc/nct6686d/fan/0"));
        assert_eq!(tachometer(1), None);
    }

    /// Any other chip writes and hands back each output alone: its writes
    /// cost nothing to keep apart (ADR-0199).
    #[test]
    fn a_chip_without_requests_writes_each_output_alone() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);
        assert!(!lpc.in_requests());
        for output in [0, 1] {
            lpc.prepare(&control(output)).expect("saved");
        }

        let written =
            lpc.write_many(&[(control(0), Duty::new(40.0)), (control(1), Duty::new(60.0))]);
        let back = lpc.restore_many(&[control(0), control(1)], None);

        assert!(written.iter().chain(&back).all(Result::is_ok));
        assert!(board.batches().is_empty(), "{:?}", board.batches());
    }

    /// ADR-0065 on the chip: a value another program wrote between two of
    /// the service's writes is reported once, as displaced - and not again
    /// while that program keeps at it.
    #[test]
    fn another_program_s_write_to_an_output_is_reported_once() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);
        lpc.prepare(&control(0)).expect("saved");
        lpc.write(&control(0), Duty::new(50.0)).expect("driven");
        assert!(lpc.displaced().is_empty(), "nobody else wrote yet");

        board.put(0x109, 0x40);
        lpc.write(&control(0), Duty::new(50.0)).expect("driven");
        assert_eq!(lpc.displaced(), vec![control(0)]);

        board.put(0x109, 0x40);
        lpc.write(&control(0), Duty::new(50.0)).expect("driven");
        assert!(lpc.displaced().is_empty(), "said once, not every pass");
    }

    /// After a wake, an output the firmware set meanwhile has its original
    /// saved afresh, and is named for it (ADR-0067).
    #[test]
    fn an_output_the_firmware_set_while_asleep_is_saved_afresh() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);
        lpc.prepare(&control(0)).expect("saved");
        lpc.write(&control(0), Duty::new(50.0)).expect("driven");
        let before = lpc.saved_states();

        // What a firmware does on resume: its own regulation, its own duty.
        board.put(0x102, 0x40);
        board.put(0x109, 0x80);
        assert_eq!(lpc.recapture(), vec![control(0)]);

        assert_ne!(
            lpc.saved_states(),
            before,
            "the original is the firmware's now"
        );
        assert!(lpc.recapture().is_empty(), "and only once");
    }

    /// What a proof run compares with after its hand-back (ADR-0173): an output
    /// at the service's duty is not as found, and one handed back is.
    #[test]
    fn an_output_is_as_found_once_it_is_handed_back() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);
        lpc.prepare(&control(0)).expect("saved");
        lpc.write(&control(0), Duty::new(50.0)).expect("driven");
        let (_, saved) = lpc.saved_states().into_iter().next().expect("one saved");

        assert!(!lpc.as_found(&control(0), &saved).expect("asked"));
        lpc.restore(&control(0)).expect("handed back");
        assert!(lpc.as_found(&control(0), &saved).expect("asked"));
    }

    /// Each output is offered with the speed sensor of its own number as the
    /// candidate for its fan (F-003).
    #[test]
    fn each_output_offers_the_fan_input_of_its_own_number() {
        let board = Board::under_board_control();
        let mut lpc = backend(&board, true);
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert!(controls.len() > 1);
        for (index, control) in controls.iter().enumerate() {
            assert_eq!(
                control.tachometer.as_ref().map(SensorId::as_str),
                Some(format!("lpc/nct6791d/fan/{index}").as_str()),
                "{}",
                control.id
            );
        }
    }

    /// A chip that is not checked by a dump is checked against itself, and
    /// takes the level the check gives (ADR-0043).
    #[test]
    fn a_chip_without_a_dump_takes_the_level_its_own_check_gives() {
        let board = Board::under_board_control();
        // The chip names itself as another vendor's: what a map that slipped
        // reads (`identity_note` in `hwcockpit-hw`'s `nct.rs`).
        for (address, value) in [(0x004F, 0x00), (0x804F, 0x00), (0x0058, 0x00)] {
            board.put(address, value);
        }
        board.put(0x004E, 0x00);
        board.put(0x804E, 0x80);
        let mut chip = nct6791d(true);
        chip.verification = Verification::FromTables;
        let mut lpc =
            LpcBackend::bound(Box::new(board.clone()), chip, Firmware::default()).expect("bound");

        lpc.enumerate().expect("enumerated");

        assert_eq!(lpc.chip.verification, Verification::Contradicted);
    }

    /// The registers of `identity_note` and `bank_note` in `hwcockpit-hw`'s
    /// `nct.rs`, as a chip of the banked Nuvoton family answers them - or,
    /// with `slipped`, as a map that reads somewhere else does.
    fn name_the_chip(board: &Board, slipped: bool) {
        let (low, high, family) = if slipped {
            (0x00, 0x00, 0x00)
        } else {
            (0xA3, 0x5C, 0xC1)
        };
        for (address, value) in [(0x004F, low), (0x804F, high), (0x0058, family)] {
            board.put(address, value);
        }
        board.put(0x004E, 0x00);
        board.put(0x804E, 0x80);
    }

    /// A chip of a family a dump proved is checked against itself all the same,
    /// and one that contradicts its map is not written, whatever its family's
    /// release says (AGENTS.md rule 2; ADR-0173). Until 2026-11-11 the check
    /// stopped at `ReadVerified`, and `Contradicted` could not be reached by
    /// the very chips written without asking.
    #[test]
    fn a_chip_of_a_proven_family_that_contradicts_its_map_is_not_written() {
        let board = Board::under_board_control();
        name_the_chip(&board, true);
        let before = board.snapshot();
        let mut lpc = backend(&board, true);

        let controls = lpc.enumerate().expect("enumerated").controls;

        assert_eq!(lpc.chip.verification, Verification::Contradicted);
        assert!(controls.is_empty(), "no output is offered: {controls:?}");
        assert!(matches!(
            lpc.prepare(&control(0)),
            Err(BackendError::Unsupported(_))
        ));
        assert!(matches!(
            lpc.write(&control(0), Duty::new(50.0)),
            Err(BackendError::Unsupported(_))
        ));
        assert_eq!(board.snapshot(), before, "nothing was written");
    }

    /// An agreeing check takes nothing from a chip a dump proved, and gives
    /// back what an earlier contradiction took: the level is settled anew at
    /// every enumeration (ADR-0043), from the level of the detection. An output
    /// taken over before the chip contradicted is written no more, and handed
    /// back all the same - giving back needs no permission (rule 1).
    #[test]
    fn a_proven_chip_keeps_its_level_while_it_agrees_and_regains_it() {
        let board = Board::under_board_control();
        name_the_chip(&board, false);
        let mut lpc = backend(&board, true);
        assert_eq!(lpc.chip.verification, Verification::WriteVerified);
        lpc.prepare(&control(0)).expect("saved");
        lpc.write(&control(0), Duty::new(50.0)).expect("driven");
        let (_, saved) = lpc.saved_states().into_iter().next().expect("one saved");

        name_the_chip(&board, true);
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert_eq!(lpc.chip.verification, Verification::Contradicted);
        assert_eq!(
            controls
                .iter()
                .map(|control| control.id.clone())
                .collect::<Vec<_>>(),
            vec![control(0)],
            "only the output still to be handed back"
        );
        assert!(matches!(
            lpc.write(&control(0), Duty::new(80.0)),
            Err(BackendError::Unsupported(_))
        ));
        lpc.restore(&control(0)).expect("handed back");
        assert!(lpc.as_found(&control(0), &saved).expect("asked"));

        name_the_chip(&board, false);
        let controls = lpc.enumerate().expect("enumerated").controls;
        assert_eq!(lpc.chip.verification, Verification::WriteVerified);
        assert!(controls.iter().all(|control| control.writable));
    }

    /// A chip of an unproven family stops asking for a calibration first once a
    /// proof run passed on it on this board - the board as its firmware names
    /// it (ADR-0173).
    #[test]
    fn a_proof_on_this_board_lifts_the_calibration_first() {
        let scratch = crate::testing::Scratch::new();
        let board = Board::under_board_control();
        let mut chip = nct6791d(true);
        chip.writing = Writing::Unproven;
        let firmware = Firmware {
            maker: Some("ASUSTeK COMPUTER INC.".to_owned()),
            product: Some("P8Z77-I DELUXE".to_owned()),
        };
        let mut lpc = LpcBackend::bound(Box::new(board.clone()), chip, firmware).expect("bound");
        let proven = crate::proven::Proven::at(scratch.path().join("proven.json"));
        lpc.remember(proven.clone());
        assert!(
            lpc.enumerate()
                .expect("enumerated")
                .controls
                .iter()
                .all(|control| control.calibrate_first)
        );

        proven
            .add(crate::proven::Entry {
                prefix: "lpc/nct6791d".to_owned(),
                model: "Nuvoton NCT6791D".to_owned(),
                maker: "ASUSTeK COMPUTER INC.".to_owned(),
                product: "P8Z77-I DELUXE".to_owned(),
                output: "lpc/nct6791d/control/0".to_owned(),
                date: "2026-10-25".to_owned(),
            })
            .expect("kept");

        assert!(
            lpc.enumerate()
                .expect("enumerated")
                .controls
                .iter()
                .all(|control| !control.calibrate_first)
        );
    }

    /// Every voltage and every output's duty lands under its own number,
    /// beside others of its kind.
    #[test]
    fn voltages_and_duties_land_under_their_own_numbers() {
        let mut sensors = sample();
        sensors.voltages.push(Voltage {
            index: 1,
            volts: 1.2,
            name: Some("AVSB"),
        });
        sensors.controls.push(hwcockpit_hw::sensors::Control {
            index: 1,
            duty_percent: Some(30.0),
            mode: ControlMode::Manual,
            dc_output: false,
        });
        let bindings = bindings_of("lpc/nct6791d", &sensors, None).expect("bindings");
        let mut readings = Readings::new();
        fill(&bindings, &sensors, None, &mut readings);

        let value = |id: &str| {
            readings
                .get(&SensorId::new(id).expect("id"))
                .and_then(SensorValue::as_valid)
        };
        assert_eq!(value("lpc/nct6791d/volt/0"), Some(f64::from(0.872_f32)));
        assert_eq!(value("lpc/nct6791d/volt/1"), Some(f64::from(1.2_f32)));
        assert_eq!(value("lpc/nct6791d/pwm/0"), Some(f64::from(75.7_f32)));
        assert_eq!(value("lpc/nct6791d/pwm/1"), Some(30.0));
    }

    #[test]
    fn a_duty_becomes_counts_of_255() {
        assert_eq!(counts(Duty::new(0.0)), 0);
        assert_eq!(counts(Duty::new(50.0)), 128);
        assert_eq!(counts(Duty::new(100.0)), 255);
    }

    /// One fan output as the chip holds it, with the given mode byte.
    fn output(index: usize, mode: u8) -> OutputRegisters {
        let byte = |address, value| RegisterByte {
            address,
            value: Some(value),
        };
        OutputRegisters {
            index,
            decoded: ControlMode::SmartFan4,
            registers: vec![
                (Role::Mode, byte(0x102, mode)),
                (Role::Setpoint, byte(0x109, 0xB7)),
                (Role::Reported, byte(0x001, 0xB7)),
            ],
        }
    }

    /// After an enumeration everything is news; after that only an output
    /// whose bytes moved - the firmware switching schemes, say.
    #[test]
    fn only_outputs_whose_bytes_changed_are_written_down_again() {
        let first = [output(0, 0x40), output(1, 0x40)];
        assert_eq!(changed(&[], &first).count(), 2);
        assert_eq!(changed(&first, &first).count(), 0);

        let switched = [output(0, 0x40), output(1, 0x00)];
        let news: Vec<usize> = changed(&first, &switched)
            .map(|output| output.index)
            .collect();
        assert_eq!(news, vec![1]);
    }

    /// A chip that reports one live temperature, one dead slot, one voltage and
    /// two fan headers - one turning, one silent. A board the template's table
    /// knows: its names stand on the sensors, the chip's beside them, and the
    /// outputs are named after the headers (ADR-0159).
    #[test]
    fn a_known_board_names_the_chip_s_sensors() {
        let chip = nct6791d(false);
        let sensors = sample();
        let wiring = Wiring::of(
            &chip,
            Some("ASUSTeK COMPUTER INC."),
            Some("P8Z77-V"),
            &sensors,
        )
        .expect("a row");
        let bindings = bindings_of("lpc/nct6791d", &sensors, Some(&wiring)).expect("bindings");
        let named = |id: &str| {
            bindings
                .iter()
                .find(|binding| binding.id.as_str() == id)
                .unwrap_or_else(|| panic!("{id}"))
        };

        let vcore = named("lpc/nct6791d/volt/0");
        assert_eq!(vcore.name, "Vcore");
        assert_eq!(
            vcore.wired.as_ref().map(|wired| wired.pin.as_str()),
            Some("CPUVC")
        );
        // CPUTIN is the template's "Auxiliary" on this board.
        let cputin = named("lpc/nct6791d/temp/0");
        assert_eq!(cputin.name, "Auxiliary");
        assert_eq!(
            cputin.wired.as_ref().map(|wired| wired.pin.as_str()),
            Some("CPUTIN")
        );
        // What a fan channel regulates on keeps its own name.
        assert_eq!(named("lpc/nct6791d/temp/fan0").name, "Fan 1 source");
        assert!(named("lpc/nct6791d/temp/fan0").wired.is_none());
        assert_eq!(named("lpc/nct6791d/fan/1").name, "CPU Fan");
        assert_eq!(named("lpc/nct6791d/pwm/0").name, "Chassis Fan #1");

        // And without a table the chip's names stand, with nothing beside.
        let plain = bindings_of("lpc/nct6791d", &sensors, None).expect("bindings");
        assert!(plain.iter().all(|binding| binding.wired.is_none()));
    }

    fn sample() -> Sensors {
        Sensors {
            voltages: vec![Voltage {
                index: 0,
                volts: 0.872,
                name: Some("CPUVC"),
            }],
            temperatures: vec![
                Temperature {
                    index: 0,
                    name: "CPUTIN",
                    origin: Origin::Input,
                    celsius: Some(43.0),
                },
                Temperature {
                    index: 4,
                    name: "AUXTIN1",
                    origin: Origin::Input,
                    celsius: None,
                },
                Temperature {
                    index: 6,
                    name: "Fan 1 source",
                    origin: Origin::FanChannel {
                        fan: 0,
                        follows: Some("PECI_0"),
                    },
                    celsius: Some(46.5),
                },
            ],
            controls: vec![hwcockpit_hw::sensors::Control {
                index: 0,
                duty_percent: Some(75.7),
                mode: ControlMode::SmartFan4,
                dc_output: false,
            }],
            fans: vec![Fan::speed_only(0, Some(1200)), Fan::speed_only(1, Some(0))],
        }
    }

    #[test]
    fn a_slot_without_a_reading_is_not_offered_as_a_sensor() {
        let bindings = bindings_of("lpc/nct6791d", &sample(), None).expect("bindings");
        let ids: Vec<&str> = bindings.iter().map(|b| b.id.as_str()).collect();
        assert!(ids.contains(&"lpc/nct6791d/temp/0"), "{ids:?}");
        assert!(!ids.contains(&"lpc/nct6791d/temp/4"), "{ids:?}");
        // A fan channel gets its own identifier shape: it is not a sensor of
        // the board but "whatever fan 1 is regulating on".
        assert!(ids.contains(&"lpc/nct6791d/temp/fan0"), "{ids:?}");
    }

    #[test]
    fn a_silent_fan_header_is_still_offered() {
        // Zero means no pulses, which covers an empty header and a stopped
        // fan alike. Both are real headers and both may start turning later.
        let bindings = bindings_of("lpc/nct6791d", &sample(), None).expect("bindings");
        let ids: Vec<&str> = bindings.iter().map(|b| b.id.as_str()).collect();
        assert!(ids.contains(&"lpc/nct6791d/fan/1"), "{ids:?}");
    }

    #[test]
    fn a_fan_output_is_offered_as_a_reading_not_as_a_control() {
        // Its duty is measurable and worth showing. Offering it as a
        // control would promise something HardwareCockpit cannot do yet.
        let bindings = bindings_of("lpc/nct6791d", &sample(), None).expect("bindings");
        let pwm = bindings
            .iter()
            .find(|binding| binding.id.as_str() == "lpc/nct6791d/pwm/0")
            .expect("pwm sensor");
        assert_eq!(pwm.kind, SensorKind::Load);
    }

    #[test]
    fn identifiers_follow_the_documented_shape() {
        let bindings = bindings_of("lpc/nct6791d", &sample(), None).expect("bindings");
        for binding in &bindings {
            let segments: Vec<&str> = binding.id.as_str().split('/').collect();
            assert_eq!(segments.len(), 4, "{}", binding.id.as_str());
            assert_eq!(segments[0], "lpc");
            // `pwm` is the duty a fan output is driving, read back from the
            // chip. It is a reading like any other and keeps its own kind
            // rather than borrowing `fan`, which is the tachometer.
            assert!(
                matches!(segments[2], "temp" | "volt" | "fan" | "pwm"),
                "{}",
                binding.id.as_str()
            );
        }
    }

    #[test]
    fn a_reading_lands_under_its_own_identifier() {
        let bindings = bindings_of("lpc/nct6791d", &sample(), None).expect("bindings");
        let mut readings = Readings::new();
        fill(&bindings, &sample(), None, &mut readings);

        let temperature = SensorId::new("lpc/nct6791d/temp/0").expect("id");
        let fan = SensorId::new("lpc/nct6791d/fan/0").expect("id");
        assert_eq!(
            readings.get(&temperature).and_then(SensorValue::as_valid),
            Some(43.0)
        );
        assert_eq!(
            readings.get(&fan).and_then(SensorValue::as_valid),
            Some(1200.0)
        );
    }

    #[test]
    fn a_sensor_that_stops_answering_is_reported_as_unavailable() {
        // The failure this guards against: a sensor that drops out silently
        // looks to the engine like a steady reading of whatever came last, or
        // worse, like zero degrees.
        let bindings = bindings_of("lpc/nct6791d", &sample(), None).expect("bindings");
        let mut gone = sample();
        gone.temperatures[0].celsius = None;
        gone.fans[0].rpm = None;

        let mut readings = Readings::new();
        fill(&bindings, &gone, None, &mut readings);

        for id in ["lpc/nct6791d/temp/0", "lpc/nct6791d/fan/0"] {
            let id = SensorId::new(id).expect("id");
            let value = readings.get(&id).expect("reading present");
            assert_eq!(
                value.status,
                hwcockpit_engine::model::SensorStatus::Unavailable
            );
            assert_eq!(value.as_valid(), None);
        }
    }

    #[test]
    fn a_chip_designation_becomes_an_identifier_segment() {
        assert_eq!(slug("Nuvoton NCT6791D"), "nct6791d");
        assert_eq!(slug("ITE IT8688E"), "it8688e");
        // The dash has to go: it is allowed inside an identifier, but keeping
        // it would make NCT6796D and NCT6796D-R two different prefixes for
        // what a user sees as one chip family.
        assert_eq!(slug("Nuvoton NCT6796D-R"), "nct6796dr");
    }

    #[test]
    fn identifiers_built_from_a_slug_are_valid() {
        for model in ["Nuvoton NCT6791D", "ITE IT8688E", "Winbond W83627DHG-P"] {
            let text = format!("lpc/{}/temp/0", slug(model));
            assert!(SensorId::new(text.clone()).is_ok(), "{text}");
        }
    }
}
