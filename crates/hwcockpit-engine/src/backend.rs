// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Interface to every source of sensors and controls.
//!
//! Implemented by the hardware adapter inside the service, by file and external
//! sensors, by [`mock::MockBackend`] and later by a plugin host (ADR-0009).

use std::collections::HashMap;

use crate::model::{ControlId, Duty, SensorId, SensorKind, SensorValue};

/// Error reported by a backend.
#[derive(Debug, Clone, thiserror::Error)]
pub enum BackendError {
    /// The identifier does not belong to this backend or does not exist.
    #[error("unknown identifier: {0}")]
    Unknown(String),
    /// The hardware does not support the operation, e.g. writing to a
    /// read-only actuator.
    #[error("not supported by the hardware: {0}")]
    Unsupported(String),
    /// Accessing the hardware failed.
    #[error("access failed: {0}")]
    Access(String),
    /// Another program holds the bus the device is reached through, for as
    /// long as this waited (ADR-0083).
    ///
    /// Its own case rather than an access that failed: nothing is wrong with
    /// the device, somebody else is using the way to it - and may do so for
    /// as long as it likes. The service reports it as a state of its own.
    #[error("busy: {0}")]
    Busy(String),
    /// A hand-back that is under way and not yet confirmed (ADR-0175;
    /// ADR-0176).
    ///
    /// For an output written apart from the hardware lock - a graphics
    /// card's cooler, written by a thread of its own - a hand-back is asked
    /// for and done a pass later, and it counts as done only once the card
    /// reports the policy it was found with. Until then neither "as found"
    /// nor "not as found" would be true, so it is neither: not a failure,
    /// and not an answer - ask again.
    ///
    /// Returned by [`Backend::as_found`] of a card's coolers while their
    /// hand-back is not confirmed, and by their [`Backend::restore_until`]
    /// when the deadline came first (`crates/hwcockpitd/src/nvidia/coolers.rs`).
    /// The same for the USB devices' outputs, each device written by a
    /// thread of its own (ADR-0236): their hand-backs past the deadline, and
    /// their `as_found` until the thread has looked
    /// (`crates/hwcockpitd/src/usb/outputs.rs`).
    /// No caller treats it as [`BackendError::Busy`]: the check for a bus
    /// another program holds asks for that variant by name.
    #[error("pending: {0}")]
    Pending(String),
}

/// Description of a sensor as reported by a backend.
#[derive(Debug, Clone, PartialEq)]
pub struct SensorDescriptor {
    /// Stable identifier.
    pub id: SensorId,
    /// Kind, and therefore unit.
    pub kind: SensorKind,
    /// Suggested display name, e.g. from the board table.
    pub name: String,
    /// What the board's table says of it, where one says anything (ADR-0159):
    /// `None` for every sensor no board table describes.
    pub wiring: Option<Wired>,
}

/// What a board's table says of a sensor of its chip (ADR-0159).
///
/// The name the table gives it stands in [`SensorDescriptor::name`]; this
/// carries what the window shows beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wired {
    /// The chip's own name for the input: `CPUVC`, `SYSTIN`, `Fan 2`.
    pub pin: String,
    /// The table leaves the input out as not connected on this board.
    pub unconnected: bool,
    /// The value is the pin's through a divider of the table's.
    pub divided: bool,
}

/// Description of a control as reported by a backend.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "facts of the hardware, each independent of the others - not a state that \
              two-variant enums would name better"
)]
pub struct ControlDescriptor {
    /// Stable identifier.
    pub id: ControlId,
    /// Suggested display name.
    pub name: String,
    /// Smallest duty the hardware can actually apply.
    ///
    /// Typically 30 % on graphics cards; below that only standstill is
    /// possible. The curve editor draws this as an unreachable zone.
    pub min_duty: Duty,
    /// Whether the actuator may stay at 0 % (zero RPM).
    pub supports_zero: bool,
    /// Whether standing still is a decision for the user to make (F-031).
    ///
    /// On a mainboard header nought is simply off, and a case fan that stops
    /// because its curve says nought is doing what it was told. On a graphics
    /// card, zero RPM is a property of the card that somebody opts into: the
    /// fans are meant to stand still under a certain temperature, and a curve
    /// that stops them by accident is a card cooking quietly. The backend
    /// knows which of the two it is offering; the configuration cannot.
    ///
    /// It says nothing about capability - that is `supports_zero` - only
    /// about who decides (`security-model.md`, 2.3).
    pub stopping_needs_release: bool,
    /// Whether the device has an automatic control of its own, driven by
    /// its own temperature, that the control can be handed back to.
    ///
    /// A graphics card's fan has one; a mainboard header has none that the
    /// service could hand back to. Where it has one, the emergency rule hands
    /// the control back to it instead of pulling it to 100 %: the rule fires on
    /// the processor's temperature, and the card knows its own better than
    /// HardwareCockpit does (ADR-0041).
    pub automatic_of_its_own: bool,
    /// Whether nothing regulates the output once it is handed back: its
    /// device keeps the duty it was found at, whatever the temperature - a
    /// USB device's output (ADR-0182). Every other output goes back to a
    /// firmware that regulates it, a mainboard header's included, for which
    /// [`ControlDescriptor::automatic_of_its_own`] is false all the same.
    ///
    /// Where the emergency rule loses its source and the outputs go back to
    /// their firmware, such an output runs at full instead (ADR-0223); so does
    /// a curve on it that goes blind, where no fixed duty is stored (ADR-0250;
    /// `on_error` in `crates/hwcockpit-engine/src/plan.rs`). Said by the
    /// backend, which knows what its hand-back leaves, rather than read off the
    /// front of the identifier.
    pub no_firmware_automatic: bool,
    /// Whether the control is regulated only once it is calibrated on this
    /// machine, where it has a speed sensor (ADR-0173).
    ///
    /// Set for an output of a family written before it is proven on a
    /// machine: the calibration drives the fan through its duties and finds
    /// one that does not follow, or follows the wrong way, before a curve
    /// relies on it.
    pub calibrate_first: bool,
    /// Whether the control waits for somebody's consent before anything writes
    /// to it (ADR-0173): an output of a chip behind an EC window, until its
    /// first takeover on this machine has been agreed to. Meanwhile the board
    /// keeps it.
    pub consent_first: bool,
    /// Whether the control is regulated only once a proof run has passed on its
    /// device on this machine (ADR-0182): an output of a USB cooler or fan
    /// controller written on the template's word, which stays with its device
    /// until the proof (ADR-0173) has seen a fan follow a write and the device
    /// take it back. The proof run itself writes to it; the regulation does
    /// not.
    pub prove_first: bool,
    /// Whether somebody agreed on this machine to the control's takeover
    /// although nothing can check it beforehand (ADR-0252): a consent to this
    /// output, or the consent to the first takeover of its chip behind an EC
    /// window, which counts for every output of that chip (ADR-0252; ADR-0173).
    ///
    /// Read only where [`ControlDescriptor::calibrate_first`] is set: there a
    /// pump, and an output with no speed sensor, wait for it before they are
    /// regulated (`uncheckable` in `crates/hwcockpit-engine/src/plan.rs`). Said
    /// by the backend, which asks where the consents are kept; whether the
    /// output is a pump or has a sensor is the configuration's to say.
    pub consented: bool,
    /// Whether the actuator may be written at all.
    ///
    /// Unknown chips are only ever read (AGENTS.md, rule 2).
    pub writable: bool,
    /// The speed sensor the hardware says belongs to this control, if it says.
    ///
    /// The candidate of `data-model.md`, section 3: a fact of the device, not
    /// a guess - a chip that runs its own closed loop on a channel knows which
    /// tachometer that channel reads. It stays a candidate all the same. The
    /// cable on the board decides what really turns, so this is offered to be
    /// confirmed (F-003) and never stored as a pairing on its own.
    pub tachometer: Option<SensorId>,
}

/// The original state of one control, as its backend saved it.
///
/// Opaque to the engine. Every takeover this project performs comes down to
/// putting specific bytes back at specific addresses, so that is the shape
/// carried here - bytes, never meaning. A mode value no build understands
/// still returns intact, because nothing on the way interprets it (ADR-0014).
///
/// The service persists this so a restart within the same boot can hand the
/// hardware back rather than capture its own writing as the original
/// (`docs/02-architecture/security-model.md`, 2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalState {
    /// Names the shape of `bytes`, e.g. `superio-v1`.
    ///
    /// A backend that does not know the kind refuses the state instead of
    /// applying it. Restoring part of a register set would be worse than
    /// restoring none of it, and a build that changed what it saves must not
    /// silently consume a file from the build before it.
    pub kind: String,
    /// Addresses and the bytes they held, in the order they were read.
    pub bytes: Vec<(u32, u8)>,
}

/// What a backend offers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inventory {
    /// All sensors of this backend.
    pub sensors: Vec<SensorDescriptor>,
    /// All controls of this backend.
    pub controls: Vec<ControlDescriptor>,
}

/// Readings of a single cycle.
#[derive(Debug, Clone, Default)]
pub struct Readings {
    values: HashMap<SensorId, SensorValue>,
}

impl Readings {
    /// Empty set of readings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores a reading.
    pub fn set(&mut self, id: SensorId, value: SensorValue) {
        self.values.insert(id, value);
    }

    /// Returns a reading.
    pub fn get(&self, id: &SensorId) -> Option<SensorValue> {
        self.values.get(id).copied()
    }

    /// Number of stored readings.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether no readings are stored.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Clears the set but keeps the allocation.
    ///
    /// The control loop reuses one instance per cycle so that steady-state
    /// operation does not allocate (NF-004).
    pub fn clear(&mut self) {
        self.values.clear();
    }
}

/// Source of sensors, and nothing more.
///
/// The reading half of a backend. A source of readings alone - a graphics
/// card, a drive, the network interfaces - implements this and stops here,
/// and then "read only" is a fact of the type rather than a sentence in a
/// comment: there is no write to stub out and refuse.
///
/// This is also the half a sampler may hold. Reading is what hangs - a drive
/// spinning up, a vendor library that never returns - and everything that hangs
/// is now reachable without the hardware lock, because nothing on this trait
/// can change what a fan is doing (ADR-0060).
pub trait SensorSource: Send {
    /// Stable prefix of this backend's identifiers, e.g. `lpc/nct6798d`.
    fn id(&self) -> &str;

    /// Determines sensors and controls - at startup and after resume.
    ///
    /// # Errors
    ///
    /// Whatever keeps the device from answering: [`BackendError::Busy`] for a
    /// bus another program holds, [`BackendError::Access`] for any other
    /// failure to reach it.
    fn enumerate(&mut self) -> Result<Inventory, BackendError>;

    /// Reads all sensors.
    ///
    /// Missing values are stored as [`crate::SensorStatus::Unavailable`] rather
    /// than omitted, so the engine notices the failure.
    ///
    /// # Errors
    ///
    /// As [`Self::enumerate`]: the source could not be read at all.
    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError>;

    /// Hands out the part of this source that is read apart from the rest
    /// (ADR-0140).
    ///
    /// For a source that has readings somebody waits for and readings that
    /// may take long: the sampler asks once, before the first pass, and
    /// reads the part it is given on a thread of its own. From then on the
    /// source's own [`read`](Self::read) no longer reads those sensors - how
    /// long they take is nobody's business but theirs.
    ///
    /// The sensors stay in this source's inventory, in their places: the
    /// part reads, it does not enumerate. `None`, which is what nearly every
    /// source answers, means it is read whole.
    fn slow_part(&mut self) -> Option<Box<dyn SlowPart>> {
        None
    }

    /// Whether something that protects the machine waits for what this
    /// source reads itself (ADR-0141).
    ///
    /// The emergency rule's source says yes, and a sampler then asks for its
    /// thread to come before the ordinary ones
    /// ([`crate::sampling::Sampling::start_with`]). Its slow part, where it
    /// has one, is not meant: that is exactly what was taken out of the way.
    /// Nearly every source says no - a reading for the monitor may be late.
    fn waited_for(&self) -> bool {
        false
    }

    /// Whether this source's sensors have changed since it was last
    /// enumerated, so that the sampler enumerates it again before it reads.
    ///
    /// For a source whose sensors come and go by themselves - a USB device
    /// plugged in or pulled out - rather than with a wake
    /// or a rescan, which hand every fan back first. Asked on the source's
    /// own thread before every read, so it may look at the file system; it
    /// must not take long. Nearly every source says no.
    fn changed(&mut self) -> bool {
        false
    }

    /// Whether this source's controls are written apart from it, by a writer of
    /// their own under the same prefix (ADR-0175).
    ///
    /// For a source whose readings are sampled - its driver may hang - and
    /// whose outputs are written by a thread of their own rather than under
    /// the hardware lock: a graphics card, its sensors on one side and its
    /// coolers on the other, both `gpu/nvidia`. A sampler that is told so
    /// lets the writable side claim exactly this source's prefix beside it,
    /// and drops whatever controls the source itself offers - the writable
    /// side is the one that offers them
    /// ([`crate::sampling::Sampling::start_with`]).
    ///
    /// Nearly every source says no, and then two claims on one prefix are
    /// refused as before.
    fn controls_written_apart(&self) -> bool {
        false
    }
}

/// The part of a source that may take long ([`SensorSource::slow_part`]).
pub trait SlowPart: Send {
    /// What the part is called where a report names it, e.g. `cores`.
    fn name(&self) -> &str;

    /// The sensors of its source this part reads, and nothing else does.
    ///
    /// Asked once, when the part is taken: what it reads is settled for as
    /// long as it runs.
    fn sensors(&self) -> Vec<SensorId>;

    /// Reads them.
    ///
    /// Missing values are stored as [`crate::SensorStatus::Unavailable`], as
    /// in [`SensorSource::read`].
    ///
    /// # Errors
    ///
    /// The part could not be read at all.
    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError>;
}

/// Source of sensors that can also be written.
pub trait Backend: SensorSource {
    /// Applies a duty value.
    ///
    /// The original state has been saved before the first write
    /// (AGENTS.md, rule 1).
    ///
    /// # Errors
    ///
    /// [`BackendError::Unknown`] for a control this backend does not have,
    /// [`BackendError::Unsupported`] for one it may not write or whose
    /// original state is not saved, and [`BackendError::Busy`] or
    /// [`BackendError::Access`] when the hardware cannot be reached.
    fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError>;

    /// Hands a control back to the hardware.
    ///
    /// # Errors
    ///
    /// As [`Self::write`]. A control that was never taken over is not an
    /// error: there is nothing to hand back.
    fn restore(&mut self, control: &ControlId) -> Result<(), BackendError>;

    /// Hands a control back, trying until `deadline` where the backend has
    /// something to wait for (ADR-0083).
    ///
    /// For the clean stop: nothing after it asks again, so a hand-back that
    /// a moment's wait would have got must wait that moment. A backend whose
    /// hardware is never busy has nothing to do with the deadline, and the
    /// default is the ordinary [`Backend::restore`]; one behind a lock shared
    /// with other processes - the mainboard chip - waits for it until then.
    ///
    /// # Errors
    ///
    /// As [`Self::restore`]; [`BackendError::Busy`] when the bus was still
    /// held at the deadline.
    fn restore_until(
        &mut self,
        control: &ControlId,
        deadline: std::time::Instant,
    ) -> Result<(), BackendError> {
        let _ = deadline;
        self.restore(control)
    }

    /// Applies several duties, each with its own answer in the order given
    /// (ADR-0199).
    ///
    /// For hardware that takes several changes in one request - the chips
    /// behind an EC window, where every request holds a bus other processes
    /// share for 100 ms - so that a pass costs one request and not one per
    /// fan. The default applies each with [`Self::write`], which is right
    /// for every backend whose writes cost nothing to keep apart.
    fn write_many(&mut self, writes: &[(ControlId, Duty)]) -> Vec<Result<(), BackendError>> {
        writes
            .iter()
            .map(|(control, duty)| self.write(control, *duty))
            .collect()
    }

    /// Hands several controls back, each with its own answer in the order
    /// given, trying until `deadline` where there is one (ADR-0199).
    ///
    /// The default hands each back with [`Self::restore`] or
    /// [`Self::restore_until`].
    fn restore_many(
        &mut self,
        controls: &[ControlId],
        deadline: Option<std::time::Instant>,
    ) -> Vec<Result<(), BackendError>> {
        controls
            .iter()
            .map(|control| match deadline {
                Some(deadline) => self.restore_until(control, deadline),
                None => self.restore(control),
            })
            .collect()
    }

    /// Controls found holding a value this backend did not write.
    ///
    /// Another program on the same chip: the registers say something other
    /// than what was last written to them, and nobody here did it. The list is
    /// **drained** - a control appears once, when it is first noticed, and
    /// again only after this backend has held it uncontested in between.
    ///
    /// What follows is not the backend's to decide. It says what it saw; the
    /// service hands the output back and stops driving it (ADR-0065). The two
    /// are kept apart because the reason for handing back is not the fan but
    /// the saved state: from the first foreign write on, the bytes this
    /// service would put back are no longer the ones the other program
    /// expects, and every cycle it keeps fighting makes that worse.
    ///
    /// The default is empty, which is right for a backend that cannot tell -
    /// saying nothing is not the same as saying nothing happened, and a
    /// backend that cannot see a foreign writer must not claim there was none.
    fn displaced(&mut self) -> Vec<ControlId> {
        Vec::new()
    }

    /// Saves the original state of a control without changing anything.
    ///
    /// Separate from [`Backend::write`] so the service can persist the state
    /// before the first duty reaches the hardware. Saving inside the write
    /// would leave a window - short, but exactly the window a crash during
    /// the first write falls into - in which the hardware is driven and
    /// nothing on disk says how to give it back (AGENTS.md, rule 1).
    ///
    /// Idempotent: after the first call the saved state stays as it is, or a
    /// second one would record this service's own writing as the original.
    ///
    /// The default does nothing, which is right for a backend that cannot be
    /// written: its [`Backend::write`] refuses anyway.
    ///
    /// # Errors
    ///
    /// As [`Self::write`]: the state could not be read, so nothing may be
    /// written.
    fn prepare(&mut self, control: &ControlId) -> Result<(), BackendError> {
        let _ = control;
        Ok(())
    }

    /// Looks at every taken-over output again and re-saves the ones the
    /// firmware has set anew.
    ///
    /// Called after the machine wakes, before anything of this cycle is
    /// written. Out of hibernation the firmware has run through POST and set
    /// the chip afresh, so the bytes saved before the sleep describe a state
    /// the hardware no longer has - and handing those back at the stop would
    /// set a state nobody chose (ADR-0067).
    ///
    /// An output that still holds what this run last wrote is **left alone**.
    /// That is a hand-back before the sleep which did not get through, and
    /// capturing now would record this service's own duty as the original,
    /// which is the one mistake rule 1 exists to prevent.
    ///
    /// Returns the controls whose saved state was replaced, so the caller can
    /// persist the new one and say so. The default does nothing, which is
    /// right for a backend that saves no original state.
    fn recapture(&mut self) -> Vec<ControlId> {
        Vec::new()
    }

    /// The original states this backend has saved, ready to be persisted.
    ///
    /// Empty until something was written. A backend that writes has to return
    /// what it saved: a state that exists only in memory is lost exactly when
    /// it is needed, which is a service that did not come back.
    fn saved_states(&self) -> Vec<(ControlId, OriginalState)> {
        Vec::new()
    }

    /// Adopts a state an earlier run within the same boot saved.
    ///
    /// Takes the place of capturing the state again, which at that moment
    /// would record this service's own writing as the original: the hardware
    /// may still be in manual mode from the run that ended.
    ///
    /// The default refuses. A backend that cannot write has no original state
    /// to adopt, and accepting one silently would claim a restore it cannot
    /// perform.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unsupported`] for a backend that saves no original
    /// state, or a state of a shape it does not know; [`BackendError::Unknown`]
    /// for a control it does not have.
    fn adopt(&mut self, control: &ControlId, state: &OriginalState) -> Result<(), BackendError> {
        let _ = state;
        Err(BackendError::Unsupported(format!(
            "{control} - this backend saves no original state"
        )))
    }

    /// Whether a control holds again what `state` saved, as far as a hand-back
    /// puts it back - the third step of a proof run (ADR-0173). Reads only.
    ///
    /// The default refuses, as [`Backend::adopt`] does: a backend that saves
    /// no original state has nothing to compare against, and answering "yes"
    /// would claim a hand-back it never checked.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unsupported`] for a backend that saves no original
    /// state, [`BackendError::Unknown`] for a control it does not have, and
    /// [`BackendError::Busy`] or [`BackendError::Access`] when the hardware
    /// cannot be read.
    fn as_found(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<bool, BackendError> {
        let _ = state;
        Err(BackendError::Unsupported(format!(
            "{control} - this backend saves no original state"
        )))
    }
}

/// Backend without hardware - for tests, soak runs and UI development.
pub mod mock {
    use super::{
        Backend, BackendError, ControlDescriptor, ControlId, Duty, Inventory, OriginalState,
        Readings, SensorDescriptor, SensorId, SensorKind, SensorSource, SensorValue,
    };
    use std::collections::HashMap;

    /// Duty at which the simulated fan starts from standstill.
    const START_PERCENT: f32 = 35.0;

    /// Duty the simulated board drives its fan at before anyone writes.
    const BOARD_PERCENT: u8 = 100;

    /// How many reads one turn of the simulated temperature takes.
    ///
    /// Two minutes at a cycle a second. Long enough that a chart shows a shape
    /// rather than noise, short enough that somebody watching a window sees it
    /// move.
    const DRIFT_PERIOD: u32 = 120;

    /// How far the simulated temperature wanders either side of its middle.
    const DRIFT_RANGE: f64 = 7.0;

    /// Names the shape of the state this backend saves.
    ///
    /// Its single byte is the duty in percent. A real chip has registers; a
    /// simulator may say plainly what it has, as long as it says it.
    const STATE_KIND: &str = "mock-v1";

    /// The single byte this simulator saves for a duty.
    ///
    /// A real chip has counts of 255 in a register; this one says plainly what
    /// it has, which is percent (see [`STATE_KIND`]).
    fn duty_to_byte(duty: Duty) -> u8 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a duty is clamped to 0..=100 by its own constructor"
        )]
        {
            duty.percent() as u8
        }
    }

    /// Duty below which the simulated fan gives up.
    ///
    /// Lower than the start duty, because a turning fan keeps turning below
    /// the duty it needed to get going. A simulator without that property
    /// would let a calibration look correct while measuring one number twice.
    const STOP_PERCENT: f32 = 20.0;

    /// Simulates a Super I/O chip with one temperature sensor and one fan.
    ///
    /// The fan is not a constant: its speed follows whatever duty was last
    /// written, with the start and stop behaviour a real fan has. That is what
    /// makes it usable for exercising the control loop and the calibration
    /// rather than only the plumbing around them.
    #[derive(Debug)]
    #[expect(
        clippy::struct_excessive_bools,
        reason = "a simulator's switches, each a fault a test turns on by itself - not a \
                  state that two-variant enums would name better"
    )]
    pub struct MockBackend {
        temperature: f64,
        /// How many times the sensors have been read.
        ///
        /// Drives the wandering temperature. A counter rather than a clock, so
        /// that a test which reads ten times gets the same ten values however
        /// long it took.
        reads: u32,
        /// Whether the temperature still wanders.
        ///
        /// A simulator whose temperature never moves is a poor stand-in for a
        /// machine: nothing a fan controller does is visible without it, and a
        /// chart of it would be a straight line. But a test that sets a
        /// temperature means that one, so setting it stops the wandering
        /// (see [`MockBackend::set_temperature`]).
        drifting: bool,
        /// What the simulated board is driving its fan at right now.
        ///
        /// Movable, so a test can do what a firmware does across a suspend:
        /// set the output to something else while nobody is looking. A saved
        /// state that had quietly been read from the chip again would come
        /// back different, and the test would see it.
        board_percent: u8,
        written: HashMap<ControlId, Duty>,
        /// What the simulated register holds right now.
        ///
        /// The same value as `written` while nobody else is writing - and
        /// something different the moment somebody is. That difference is the
        /// whole of the foreign-write detection on a real chip, and having it
        /// here is what lets a test exercise the reaction to it without a
        /// mainboard (ADR-0065).
        register: HashMap<ControlId, Duty>,
        /// Controls found holding somebody else's value, waiting to be
        /// collected by [`Backend::displaced`].
        displaced: Vec<ControlId>,
        original: HashMap<ControlId, OriginalState>,
        turning: bool,
        rpm: f64,
        /// Counts calls to [`Backend::restore`] - used by fail-safe tests.
        pub restore_calls: usize,
        /// How many of the next calls to [`Backend::restore`] are refused, as
        /// a real chip refuses while another process holds its bus.
        ///
        /// For the fail-safe tests of a hand-back that does not go through
        /// (ADR-0078). A refused call changes nothing and is not counted in
        /// `restore_calls`.
        pub refuse_restores: usize,
        /// How many of the next enumerations fail, as a chip whose bus another
        /// process holds fails them.
        pub refuse_enumerations: usize,
        /// Whether another program holds its bus: every read and write
        /// fails with [`BackendError::Busy`] while it does (ADR-0083).
        pub busy: bool,
        /// Whether every write fails with [`BackendError::Access`] while reads
        /// and hand-backs go through: a header whose duty register no longer
        /// takes a value (ADR-0223).
        pub refuse_writes: bool,
        /// Whether the fan stands whatever it is driven at: its tachometer
        /// reads 0 rpm while writes go through as ever - a pump whose rotor is
        /// stuck, a fan whose cable came off (ADR-0105; ADR-0255). Switched
        /// off, it reads what the duty last written makes of it again.
        pub stalled: bool,
        /// How many of the next calls to [`Backend::adopt`] are refused, as
        /// a backend refuses a saved state it can no longer take - after a
        /// hand-back that went through, the state a pause puts back (the
        /// `unkept` of the service's pauses).
        pub refuse_adopts: usize,
        /// The temperature of a device with an emergency rule of its own - a
        /// graphics card, a drive (ADR-0253) -, read as
        /// [`MockBackend::device_id`] while it is set; nothing is offered or
        /// read for it while it is `None`, which it is unless a test sets it.
        /// Offered by an enumeration while set, and read on every pass while
        /// set, so a test may move it, or take it away, as it likes.
        pub device: Option<f64>,
        /// Whether the simulated fan's chip is of a family written before it is
        /// proven, with no proof on this board: the next enumeration offers its
        /// output `calibrate_first` (ADR-0173), and a pump or an output without
        /// a speed sensor on it waits for a consent of its own (ADR-0252).
        pub unproven: bool,
    }

    impl Default for MockBackend {
        fn default() -> Self {
            Self {
                temperature: 47.0,
                reads: 0,
                drifting: true,
                board_percent: BOARD_PERCENT,
                written: HashMap::new(),
                register: HashMap::new(),
                displaced: Vec::new(),
                original: HashMap::new(),
                turning: false,
                rpm: 0.0,
                restore_calls: 0,
                refuse_restores: 0,
                refuse_enumerations: 0,
                busy: false,
                refuse_writes: false,
                stalled: false,
                refuse_adopts: 0,
                device: None,
                unproven: false,
            }
        }
    }

    impl MockBackend {
        /// New backend with plausible starting values.
        pub fn new() -> Self {
            Self::default()
        }

        /// Sets the duty the simulated board drives its fan at.
        ///
        /// What a firmware does while the machine sleeps, or after it has
        /// reinitialised the chip - so it sets the register too, because that
        /// is what "the firmware set the output" means (ADR-0067). A service
        /// that looks afterwards finds a value it did not write.
        pub fn set_board_duty(&mut self, percent: u8) {
            self.board_percent = percent;
            self.register
                .insert(Self::control_id(), Duty::new(f32::from(percent)));
        }

        /// Writes to an output behind this service's back.
        ///
        /// What a process outside HardwareCockpit does: the register now holds a
        /// value nobody here wrote, and the next write notices. It is the one
        /// thing a simulator has to be able to do for the reaction to a
        /// foreign writer to be testable at all (ADR-0065).
        pub fn meddled_with(&mut self, control: &ControlId, percent: f32) {
            self.register.insert(control.clone(), Duty::new(percent));
        }

        /// Sets the reported temperature in order to exercise curves.
        ///
        /// Also stops it wandering: a test that names a temperature means that
        /// temperature, and one that moved underneath it would make every
        /// assertion about a curve a guess.
        pub fn set_temperature(&mut self, celsius: f64) {
            self.temperature = celsius;
            self.drifting = false;
        }

        /// The temperature to report for this read.
        ///
        /// A triangle rather than a sine: no floating point trigonometry for
        /// something whose only job is to move, and the corners make it
        /// obvious in a chart that this is a simulation and not a machine.
        fn wander(&self) -> f64 {
            if !self.drifting {
                return self.temperature;
            }
            let step = f64::from(self.reads % DRIFT_PERIOD) / f64::from(DRIFT_PERIOD);
            let triangle = if step < 0.5 {
                step * 2.0
            } else {
                (1.0 - step) * 2.0
            };
            self.temperature - DRIFT_RANGE + triangle * DRIFT_RANGE * 2.0
        }

        /// Duty value last written to a control.
        pub fn last_written(&self, control: &ControlId) -> Option<Duty> {
            self.written.get(control).copied()
        }

        fn sensor_id() -> SensorId {
            SensorId::known("mock/board/temp/1")
        }

        /// Identifier of the simulated fan's tachometer.
        pub fn tachometer_id() -> SensorId {
            SensorId::known("mock/board/fan/1")
        }

        /// Identifier of the temperature of a device with a rule of its own
        /// ([`MockBackend::device`]).
        pub fn device_id() -> SensorId {
            SensorId::known("mock/board/temp/device")
        }

        /// Works out what the fan is doing at the duty last written.
        ///
        /// Has the simulated board drive its fan at `percent`, as a board
        /// does from power-on: the register holds it and the fan turns.
        ///
        /// Without it the simulated fan stands until something writes, which is
        /// enough for a calibration and not for a proof run, whose first part
        /// watches the board regulate the fan (ADR-0173).
        pub fn board_drives(&mut self, percent: u8) {
            self.set_board_duty(percent);
            self.spin(Duty::new(f32::from(percent)));
        }

        /// Called when a duty is applied rather than when the speed is read,
        /// because that is the order things happen in: a fan reacts to being
        /// driven, not to being looked at.
        fn spin(&mut self, duty: Duty) {
            let percent = duty.percent();
            if self.turning {
                if percent < STOP_PERCENT {
                    self.turning = false;
                }
            } else if percent >= START_PERCENT {
                self.turning = true;
            }

            self.rpm = if self.turning {
                f64::from(300.0 + percent * 15.0)
            } else {
                0.0
            };
        }

        /// Identifier of the simulated fan.
        pub fn control_id() -> ControlId {
            ControlId::known("mock/board/control/1")
        }
    }

    impl SensorSource for MockBackend {
        #[expect(
            clippy::unnecessary_literal_bound,
            reason = "signature comes from the trait; real backends derive the identifier from the device"
        )]
        fn id(&self) -> &str {
            "mock/board"
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            if self.refuse_enumerations > 0 {
                self.refuse_enumerations -= 1;
                return Err(BackendError::Access("the bus is busy".to_owned()));
            }
            Ok(Inventory {
                sensors: vec![
                    SensorDescriptor {
                        wiring: None,
                        id: Self::sensor_id(),
                        kind: SensorKind::Temperature,
                        name: "Mainboard".to_owned(),
                    },
                    SensorDescriptor {
                        wiring: None,
                        id: Self::tachometer_id(),
                        kind: SensorKind::Speed,
                        name: "Fan 1".to_owned(),
                    },
                ]
                .into_iter()
                .chain(self.device.map(|_| SensorDescriptor {
                    wiring: None,
                    id: Self::device_id(),
                    kind: SensorKind::Temperature,
                    name: "Device".to_owned(),
                }))
                .collect(),
                controls: vec![ControlDescriptor {
                    id: Self::control_id(),
                    name: "Case fan".to_owned(),
                    min_duty: Duty::new(20.0),
                    supports_zero: true,
                    // A simulated mainboard header: nought is off, and that
                    // is nobody's decision to make twice.
                    stopping_needs_release: false,
                    automatic_of_its_own: false,
                    no_firmware_automatic: false,
                    calibrate_first: self.unproven,
                    consent_first: false,
                    prove_first: false,
                    consented: false,
                    writable: true,
                    // The one fan there is, and the tachometer it answers on.
                    tachometer: Some(Self::tachometer_id()),
                }],
            })
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            if self.busy {
                return Err(BackendError::Busy(
                    "the bus is held by another program".to_owned(),
                ));
            }
            out.set(Self::sensor_id(), SensorValue::valid(self.wander()));
            self.reads = self.reads.wrapping_add(1);
            let rpm = if self.stalled { 0.0 } else { self.rpm };
            out.set(Self::tachometer_id(), SensorValue::valid(rpm));
            if let Some(celsius) = self.device {
                out.set(Self::device_id(), SensorValue::valid(celsius));
            }
            Ok(())
        }
    }

    impl Backend for MockBackend {
        fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError> {
            if self.busy {
                return Err(BackendError::Busy(
                    "the bus is held by another program".to_owned(),
                ));
            }
            if control != &Self::control_id() {
                return Err(BackendError::Unknown(control.to_string()));
            }
            if self.refuse_writes {
                return Err(BackendError::Access(
                    "the duty register does not take the value (simulated)".to_owned(),
                ));
            }
            // Rule 1, enforced rather than assumed: a write without a saved
            // original is refused. The service calls `prepare` first and
            // persists what it saved; a backend that let this through would
            // make that sequence optional.
            if !self.original.contains_key(control) {
                return Err(BackendError::Unsupported(format!(
                    "{control} - nothing may be written before the original state is saved"
                )));
            }
            // Read before writing, which is the order that matters: a chip
            // compares under the same held lock as the write it is about to
            // make, or the answer would be about a state its own writing has
            // already overtaken (`takeover.rs`, `apply`).
            if let Some(found) = self.register.get(control)
                && self.written.get(control).is_some_and(|ours| ours != found)
            {
                self.displaced.push(control.clone());
            }
            self.written.insert(control.clone(), duty);
            self.register.insert(control.clone(), duty);
            self.spin(duty);
            Ok(())
        }

        fn displaced(&mut self) -> Vec<ControlId> {
            std::mem::take(&mut self.displaced)
        }

        fn restore(&mut self, control: &ControlId) -> Result<(), BackendError> {
            if control != &Self::control_id() {
                return Err(BackendError::Unknown(control.to_string()));
            }
            // A held bus refuses a hand-back as it refuses everything else.
            if self.busy {
                return Err(BackendError::Busy(
                    "the bus is held by another program".to_owned(),
                ));
            }
            if self.refuse_restores > 0 {
                self.refuse_restores -= 1;
                return Err(BackendError::Access(
                    "the bus is held by another process (simulated)".to_owned(),
                ));
            }
            self.written.remove(control);
            self.restore_calls += 1;

            // No saved bytes means nothing was ever written, so there is
            // nothing to put back - and inventing a state here would be a
            // guess about what the board was doing
            // (`docs/02-architecture/security-model.md`, 2.1).
            let Some(original) = self.original.remove(control) else {
                return Ok(());
            };
            let percent = original
                .bytes
                .first()
                .map_or(self.board_percent, |(_, value)| *value);
            // The register holds what was put back, as a real one does after a
            // restore. Not removed: `written` is gone with the takeover, so
            // nothing compares against it any more, and a register that
            // vanished would make a later look say "nothing to see" where the
            // truth is "exactly what was put there" (ADR-0067).
            self.register
                .insert(control.clone(), Duty::new(f32::from(percent)));
            self.spin(Duty::new(f32::from(percent)));
            Ok(())
        }

        fn recapture(&mut self) -> Vec<ControlId> {
            let mut afresh = Vec::new();
            let looked: Vec<ControlId> = self.original.keys().cloned().collect();
            for control in looked {
                let Some(now) = self.register.get(&control).copied() else {
                    continue;
                };
                let saved = self
                    .original
                    .get(&control)
                    .and_then(|state| state.bytes.first().map(|(_, value)| *value));
                if saved == Some(duty_to_byte(now)) {
                    // Untouched.
                    continue;
                }
                if self.written.get(&control) == Some(&now) {
                    // Still this run's: the hand-back did not get through, and
                    // capturing now would save this run's own duty as the
                    // original.
                    continue;
                }
                self.original.insert(
                    control.clone(),
                    OriginalState {
                        kind: STATE_KIND.to_owned(),
                        bytes: vec![(0, duty_to_byte(now))],
                    },
                );
                self.written.remove(&control);
                afresh.push(control);
            }
            afresh
        }

        fn prepare(&mut self, control: &ControlId) -> Result<(), BackendError> {
            if control != &Self::control_id() {
                return Err(BackendError::Unknown(control.to_string()));
            }
            // Only the first call records anything: see [`Backend::prepare`].
            let board = self.board_percent;
            self.original
                .entry(control.clone())
                .or_insert_with(|| OriginalState {
                    kind: STATE_KIND.to_owned(),
                    bytes: vec![(0, board)],
                });
            Ok(())
        }

        fn saved_states(&self) -> Vec<(ControlId, OriginalState)> {
            self.original
                .iter()
                .map(|(control, state)| (control.clone(), state.clone()))
                .collect()
        }

        fn as_found(
            &mut self,
            control: &ControlId,
            state: &OriginalState,
        ) -> Result<bool, BackendError> {
            if control != &Self::control_id() {
                return Err(BackendError::Unknown(control.to_string()));
            }
            // Handed back when nothing of this run's is on it any more and
            // the register holds the saved percentage again.
            let saved = state.bytes.first().map(|(_, value)| f32::from(*value));
            let held = self.register.get(control).map(|duty| duty.percent());
            Ok(!self.written.contains_key(control) && saved.is_some() && saved == held)
        }

        fn adopt(
            &mut self,
            control: &ControlId,
            state: &OriginalState,
        ) -> Result<(), BackendError> {
            if control != &Self::control_id() {
                return Err(BackendError::Unknown(control.to_string()));
            }
            if state.kind != STATE_KIND {
                // A state of an unknown shape is refused, not partly applied:
                // see [`OriginalState::kind`].
                return Err(BackendError::Unsupported(format!(
                    "{control} - saved state of kind {} cannot be read by this backend",
                    state.kind
                )));
            }
            if self.refuse_adopts > 0 {
                self.refuse_adopts -= 1;
                return Err(BackendError::Access(
                    "the saved state is not taken again (simulated)".to_owned(),
                ));
            }
            self.original.insert(control.clone(), state.clone());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mock::MockBackend;
    use super::{Backend, BackendError, OriginalState, Readings, SensorSource};
    use crate::model::{Duty, SensorStatus};

    /// The simulator's identifiers are literals built with `known`, which does
    /// not check them; this does, once, for all of them.
    #[test]
    fn its_identifiers_are_valid() {
        use crate::model::{ControlId, SensorId};

        let inventory = MockBackend::new().enumerate().unwrap();
        for sensor in &inventory.sensors {
            assert!(SensorId::new(sensor.id.as_str()).is_ok(), "{}", sensor.id);
        }
        for control in &inventory.controls {
            assert!(
                ControlId::new(control.id.as_str()).is_ok(),
                "{}",
                control.id
            );
        }
        assert!(!inventory.sensors.is_empty() && !inventory.controls.is_empty());
    }

    #[test]
    fn mock_reports_its_sensors_and_control() {
        let mut backend = MockBackend::new();
        let inventory = backend.enumerate().unwrap();
        // A temperature and the fan's own tachometer: a simulator without the
        // second one cannot exercise a calibration at all.
        assert_eq!(inventory.sensors.len(), 2);
        assert_eq!(inventory.controls.len(), 1);
        assert!(inventory.controls[0].writable);
    }

    #[test]
    fn the_simulated_fan_starts_and_stops_like_a_real_one() {
        // It keeps turning below the duty it needed to start, which is the
        // property that makes start and stop two numbers rather than one.
        let mut backend = MockBackend::new();
        let tachometer = MockBackend::tachometer_id();
        let control = MockBackend::control_id();

        let speed = |backend: &mut MockBackend| {
            let mut readings = Readings::new();
            backend.read(&mut readings).unwrap();
            readings
                .get(&tachometer)
                .and_then(crate::model::SensorValue::as_valid)
                .unwrap()
        };

        backend.prepare(&control).unwrap();
        backend.write(&control, Duty::new(25.0)).unwrap();
        assert!(speed(&mut backend) < 0.5, "25 % does not start it");

        backend.write(&control, Duty::new(40.0)).unwrap();
        assert!(speed(&mut backend) > 0.0, "40 % does");

        backend.write(&control, Duty::new(25.0)).unwrap();
        assert!(
            speed(&mut backend) > 0.0,
            "and it keeps turning back at 25 %"
        );

        backend.write(&control, Duty::new(15.0)).unwrap();
        assert!(
            speed(&mut backend) < 0.5,
            "until it drops below the stop duty"
        );
    }

    #[test]
    fn reading_is_valid() {
        let mut backend = MockBackend::new();
        let mut readings = Readings::new();
        backend.read(&mut readings).unwrap();
        let id = backend.enumerate().unwrap().sensors[0].id.clone();
        assert_eq!(readings.get(&id).unwrap().status, SensorStatus::Valid);
    }

    #[test]
    fn restore_undoes_the_write() {
        let mut backend = MockBackend::new();
        let control = MockBackend::control_id();
        backend.prepare(&control).unwrap();
        backend.write(&control, Duty::new(60.0)).unwrap();
        assert_eq!(backend.last_written(&control), Some(Duty::new(60.0)));

        backend.restore(&control).unwrap();
        assert_eq!(backend.last_written(&control), None);
        assert_eq!(backend.restore_calls, 1);
        assert!(
            backend.saved_states().is_empty(),
            "and the saved state is spent, so nothing claims the fan is still driven"
        );
    }

    #[test]
    fn nothing_is_written_before_the_original_state_is_saved() {
        // The same rule the Super I/O takeover enforces, in the simulator:
        // a write without a saved original is refused, not performed.
        let mut backend = MockBackend::new();
        let control = MockBackend::control_id();

        assert!(matches!(
            backend.write(&control, Duty::new(60.0)),
            Err(BackendError::Unsupported(_))
        ));

        backend.prepare(&control).unwrap();
        backend.write(&control, Duty::new(60.0)).unwrap();
    }

    #[test]
    fn saving_twice_keeps_the_first_answer() {
        // The second call would record the backend's own writing as the
        // original.
        let mut backend = MockBackend::new();
        let control = MockBackend::control_id();

        backend.prepare(&control).unwrap();
        let first = backend.saved_states();
        backend.write(&control, Duty::new(30.0)).unwrap();
        backend.prepare(&control).unwrap();

        assert_eq!(backend.saved_states(), first);
    }

    #[test]
    fn a_state_of_an_unknown_shape_is_refused() {
        // A file written by a build that saved something else must not be
        // applied in part.
        let mut backend = MockBackend::new();
        let control = MockBackend::control_id();

        let foreign = OriginalState {
            kind: "superio-v1".to_owned(),
            bytes: vec![(0x0102, 0x40)],
        };
        assert!(matches!(
            backend.adopt(&control, &foreign),
            Err(BackendError::Unsupported(_))
        ));
    }

    #[test]
    fn an_adopted_state_restores_as_if_this_run_had_saved_it() {
        // What happens after a crash: the state comes from the file, not from
        // the hardware, and the control goes back all the same.
        let mut saved = MockBackend::new();
        let control = MockBackend::control_id();
        saved.prepare(&control).unwrap();
        saved.write(&control, Duty::new(30.0)).unwrap();
        let persisted = saved.saved_states();

        let mut after_restart = MockBackend::new();
        for (id, state) in &persisted {
            after_restart.adopt(id, state).unwrap();
        }
        assert_eq!(after_restart.saved_states(), persisted);

        after_restart.restore(&control).unwrap();
        assert_eq!(
            after_restart.saved_states(),
            [] as [(crate::model::ControlId, OriginalState); 0]
        );
    }

    #[test]
    fn foreign_control_is_rejected() {
        let mut backend = MockBackend::new();
        let foreign = crate::model::ControlId::new("lpc/nct6798d/control/2").unwrap();
        assert!(backend.write(&foreign, Duty::FULL).is_err());
    }
}
