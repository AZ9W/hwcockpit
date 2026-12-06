// SPDX-License-Identifier: MPL-2.0
//
// The register maps this operates on are the families' (`nct.rs`, `ite.rs`),
// ported from LibreHardwareMonitor. This file adds no map of its own; it
// decides what to save, in what order to put it back and how to check. That
// decision is HardwareCockpit's (ADR-0014), and the file carries the licence of the
// maps it uses.
//
//! Taking a fan output over, and giving it back.
//!
//! The one place in this project that changes what a chip does. Everything
//! else reads.
//!
//! # What is saved, and why it is bytes
//!
//! A fan output is not a percentage. It has a mode - manual, thermal cruise,
//! Smart Fan IV, or not driven at all - and on the test machine, four of six
//! outputs run under the board's own regulation. Taking one over displaces
//! the firmware. Giving it back means putting that state back, not writing a
//! percentage and hoping.
//!
//! So the registers are saved as **raw bytes** and written back as raw bytes
//! (ADR-0014). A mode value this crate does not recognise still restores
//! correctly, because it is never interpreted. Decoding is for display.
//!
//! # The order, and why it is that way
//!
//! Putting a control back writes the **duty first and the mode second**. When
//! the mode register goes back the chip resumes deciding, and it should find
//! the duty already where it was rather than pass through whatever this crate
//! last set.
//!
//! Taking over goes the other way round: **mode first, then duty**, and that
//! was learnt on hardware (2026-10-06). It used to be duty first, so that a
//! fan would never spend a cycle in manual at whatever the duty register
//! happened to hold. On this family that cannot happen - under the board's
//! own regulation the duty register holds what the chip is driving right now,
//! so switching to manual freezes the fan where it already is - and the old
//! order could not work at all: while the regulation is in charge it owns
//! that register and overwrites a duty within milliseconds. See [`apply`].
//!
//! # What is never written
//!
//! The bit that selects DC or PWM output. It is saved so that a change by
//! something else becomes visible, but changing how an output drives a fan is
//! not part of setting its speed, and getting it wrong can stop a fan
//! entirely.
//!
//! # One way for every family
//!
//! What differs between the families is said by an `OutputMap`: which
//! registers to save, which bits take an output out of the board's hands,
//! where the duty goes and where it is reported, and which bits of a register
//! that other outputs share belong to this one. Saving the raw bytes, the
//! order, the checks and the hand-back are the same for all (ADR-0173: the
//! families' addresses from the template, the hand-back HardwareCockpit's own).

use crate::HwError;
use crate::motherboard::hwm::{RegisterAccess, RegisterWrite};
use crate::motherboard::{fintek, ite, nct, nuvoton_ec, winbond};

/// The shape of a Nuvoton chip's [`SavedState`] as the service persists it.
///
/// Stored beside the bytes (`OriginalState::kind` in the engine) so that a
/// build which saves something else refuses a file from this one instead of
/// applying part of it. Changes whenever `nct::state_registers` does.
pub const STATE_KIND: &str = "superio-nct-v1";

/// The same for an ITE chip: what `ite::output_map` saves.
pub const ITE_STATE_KIND: &str = "superio-ite-v1";

/// The same for a Winbond chip: what `winbond::output_map` saves.
pub const WINBOND_STATE_KIND: &str = "superio-winbond-v1";

/// The same for a Fintek chip: what `fintek::output_map` saves.
pub const FINTEK_STATE_KIND: &str = "superio-fintek-v1";

/// The same for a chip behind an EC window: what `nuvoton_ec::output_map`
/// saves.
pub const EC_STATE_KIND: &str = "superio-nct-ec-v1";

/// The shape a chip's saved states are persisted in; `None` for a chip no
/// map covers.
pub fn state_kind(chip_id: u16) -> Option<&'static str> {
    map(chip_id, 0).map(|map| map.kind)
}

/// How one output of one family is taken over and given back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputMap {
    /// The shape its saved state is persisted in.
    pub(crate) kind: &'static str,
    /// Every register a takeover may touch, saved in this order.
    pub(crate) saved: Vec<u16>,
    /// The register that says who regulates the output.
    pub(crate) mode: u16,
    /// Its bits that do, and what they hold while the output is driven by
    /// hand.
    ///
    /// No bits at all on an output that has no mode - the Winbond W83627HF's,
    /// driven by their duty alone: the duty register stands in for the mode,
    /// nothing is set, and nothing says the board regulates.
    pub(crate) mode_bits: Bits,
    /// The bits of the mode register the hand-back puts back: all of it where
    /// the register is this output's own, its field where other outputs share
    /// the register (the Winbond chips' `0x04`).
    pub(crate) mode_own: u8,
    /// Bits of registers other outputs share, set before the mode to take
    /// this one over - and the only bits of them the hand-back puts back.
    pub(crate) before: Vec<Bits>,
    /// The same, set after the mode.
    pub(crate) after: Vec<Bits>,
    /// A request the chip wants around every change of the output, where it
    /// wants one: the chips behind an EC window (ADR-0173).
    pub(crate) envelope: Option<Envelope>,
    /// Where the duty is written.
    pub(crate) duty: Field,
    /// Where the output reports the duty it drives.
    pub(crate) reported: Field,
}

/// Some bits of a register: which, and the value they are set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bits {
    pub(crate) register: u16,
    pub(crate) mask: u8,
    pub(crate) value: u8,
}

/// A change of an output the chip wants announced and closed: `open` to a
/// register, the change, `close` to it, each followed by `settle`.
///
/// Inside it nothing is read back: what a register holds before the chip has
/// taken the change on says nothing. Read back is after `close`, every byte
/// that was written, and the duty the output reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Envelope {
    pub(crate) register: u16,
    pub(crate) open: u8,
    pub(crate) close: u8,
    pub(crate) settle: std::time::Duration,
}

impl Envelope {
    fn send(self, registers: &dyn RegisterWrite, value: u8) -> Result<(), TakeoverError> {
        written(registers, self.register, value)?;
        std::thread::sleep(self.settle);
        Ok(())
    }
}

/// Writes a byte without reading it back - inside an [`Envelope`] only.
fn written(registers: &dyn RegisterWrite, address: u16, value: u8) -> Result<(), TakeoverError> {
    registers
        .set_byte(address, value)
        .map_err(|error| TakeoverError::unwritable(address, &error))
}

/// Reads a byte back and says whether it holds what was written.
fn confirmed(registers: &dyn RegisterAccess, address: u16, value: u8) -> Result<(), TakeoverError> {
    let found = registers
        .byte(address)
        .ok_or(TakeoverError::Unreadable { register: address })?;
    if found == value {
        Ok(())
    } else {
        Err(TakeoverError::NotAccepted {
            register: address,
            written: value,
            found,
        })
    }
}

/// Where a duty of 255 counts is kept: its register, its bits, and how far
/// it is shifted down to fit them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) register: u16,
    pub(crate) mask: u8,
    pub(crate) shift: u8,
}

impl Field {
    /// The whole byte, a duty of 255 counts as it is.
    pub(crate) const fn byte(register: u16) -> Self {
        Self {
            register,
            mask: 0xFF,
            shift: 0,
        }
    }

    /// A register's byte with this duty put into the field.
    fn with(self, byte: u8, duty: u8) -> u8 {
        (byte & !self.mask) | ((duty >> self.shift) & self.mask)
    }

    /// The duty the field holds, in counts of 255.
    fn of(self, byte: u8) -> u8 {
        (byte & self.mask) << self.shift
    }
}

impl Bits {
    /// No bits of a register: what an output without a mode has.
    pub(crate) const fn none(register: u16) -> Self {
        Self {
            register,
            mask: 0,
            value: 0,
        }
    }
}

impl OutputMap {
    /// Every set of bits a takeover sets, in the order it sets them.
    fn taking(&self) -> impl Iterator<Item = &Bits> {
        self.before
            .iter()
            .chain(std::iter::once(&self.mode_bits))
            .chain(&self.after)
    }

    /// Whether two reads of the output agree on what is its own: its bits of
    /// the mode register, and its duty register.
    ///
    /// Its bits and not the whole byte, because a mode register may be shared.
    /// The Winbond chips' `0x04` holds the fields of their first two outputs,
    /// and the template takes each output over and gives it back by its own
    /// bits alone (`W836XX.cs`, lines 88-89, 207 and 271-273); the Fintek
    /// chips' `0x96` and the EC chips' `0xA00` are the same. A sibling this run
    /// took over or handed back since changes the byte without anybody else
    /// having written. Compared whole, it was taken for a foreign writer, and
    /// the output handed back for it. Where the register is the output's own,
    /// `mode_own` is all of it and the comparison is what it was.
    fn same_output(&self, one: Written, other: Written) -> bool {
        one.mode & self.mode_own == other.mode & self.mode_own && one.duty == other.duty
    }

    /// Whether a saved state says the board regulated the output: some bit a
    /// takeover sets did not hold what the takeover sets it to.
    fn automatic(&self, saved: &SavedState) -> bool {
        self.taking().any(|bits| {
            saved
                .byte_of(bits.register)
                .is_some_and(|byte| byte & bits.mask != bits.value & bits.mask)
        })
    }

    /// Whether every bit a takeover sets still holds what was saved - the mode
    /// register's own bits whole, the shared registers' bits by their masks.
    fn as_saved(&self, registers: &dyn RegisterAccess, saved: &SavedState) -> bool {
        let same = |register: u16, mask: u8| {
            saved.byte_of(register).is_some_and(|byte| {
                registers
                    .byte(register)
                    .is_some_and(|present| present & mask == byte & mask)
            })
        };
        same(self.mode, self.mode_own)
            && self
                .before
                .iter()
                .chain(&self.after)
                .all(|bits| same(bits.register, bits.mask))
    }
}

/// Whether a chip wants every change of an output inside an `Envelope` -
/// the chips behind an EC window (ADR-0173): the one kind whose
/// outputs are worth writing together (ADR-0199, [`apply_all`]).
pub fn in_requests(chip_id: u16) -> bool {
    map(chip_id, 0).is_some_and(|map| map.envelope.is_some())
}

/// The map of one output of one chip, from its family.
pub(crate) fn map(chip_id: u16, index: usize) -> Option<OutputMap> {
    if nct::has_map(chip_id) {
        return nct_map(chip_id, index);
    }
    if winbond::supports(chip_id) {
        return winbond::output_map(chip_id, index);
    }
    if fintek::supports(chip_id) {
        return fintek::output_map(chip_id, index);
    }
    if nuvoton_ec::supports(chip_id) {
        return nuvoton_ec::output_map(chip_id, index);
    }
    ite::output_map(chip_id, index)
}

/// The Nuvoton banked chips' map: the mode field of each output's own mode
/// register, the duty written to one register and reported in another. What
/// this file did before there was more than one family.
///
/// The newer chips (NCT6796D to NCT6701D) share it, at the outputs whose
/// registers are settled (`nct::output_registers_of`). Their saved states
/// have the group's shape - mode, duty, and the DC/PWM register on the first
/// output, at the same addresses for the first six - so they are kept under
/// the group's [`STATE_KIND`]; a seventh output adds its own two registers,
/// `0xB02` and `0xB09`, in the same shape.
fn nct_map(chip_id: u16, index: usize) -> Option<OutputMap> {
    let (mode, duty, reported) = nct::output_registers_of(chip_id, index)?;
    Some(OutputMap {
        kind: STATE_KIND,
        saved: nct::state_registers_of(chip_id, index)?,
        mode,
        mode_bits: Bits {
            register: mode,
            mask: nct::MODE_FIELD,
            value: 0,
        },
        mode_own: 0xFF,
        before: Vec::new(),
        after: Vec::new(),
        envelope: None,
        duty: Field::byte(duty),
        reported: Field::byte(reported),
    })
}

/// The original state of one fan output, as raw bytes.
///
/// Plainly shaped on purpose: the service persists this across a restart
/// within the same boot (`security-model.md`, 2.1), and a structure that
/// needs this crate to interpret it would be useless in a file. What it holds
/// is readable by anyone ([`SavedState::index`], [`SavedState::registers`]).
///
/// **But it is made only by [`save`] or [`SavedState::from_persisted`]**, which
/// is why the fields are private. It is the
/// proof [`apply`] asks for that the original state exists (AGENTS.md, rule 1),
/// and a proof anybody can write down as `SavedState { index, registers: vec![]
/// }` proves nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedState {
    /// The chip, by the identifier its family's map is chosen by.
    chip: u16,
    /// Which output this belongs to.
    index: usize,
    /// Register addresses and the bytes they held, in the order they were read.
    registers: Vec<(u16, u8)>,
}

impl SavedState {
    /// A state read back from where the service persisted it.
    ///
    /// Accepted only if it holds exactly the registers [`save`] reads for that
    /// output, in that order. Anything else was saved by a different build or
    /// damaged on the way, and putting back some of the bytes of an unknown
    /// set is worse than putting back none: the output would end up in a
    /// state nobody chose.
    ///
    /// # Errors
    ///
    /// [`TakeoverError::NoSuchOutput`] when the chip's map has no output
    /// `index`, and [`TakeoverError::Foreign`] when `registers` are not
    /// exactly the ones [`save`] reads for it, in that order.
    pub fn from_persisted(
        chip: u16,
        index: usize,
        registers: Vec<(u16, u8)>,
    ) -> Result<Self, TakeoverError> {
        let expected = map(chip, index)
            .ok_or(TakeoverError::NoSuchOutput { index })?
            .saved;
        let addresses: Vec<u16> = registers.iter().map(|(address, _)| *address).collect();
        if addresses != expected {
            return Err(TakeoverError::Foreign { index });
        }
        Ok(Self {
            chip,
            index,
            registers,
        })
    }

    /// The shape this state is persisted in.
    pub fn kind(&self) -> Option<&'static str> {
        state_kind(self.chip)
    }

    /// The chip this was saved on, by the identifier its family's map is
    /// chosen by - what the chip it is put back on has to match.
    pub fn chip(&self) -> u16 {
        self.chip
    }

    /// Which output this belongs to.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Register addresses and the bytes they held, in the order they were
    /// read - what the service writes into its state file.
    pub fn registers(&self) -> &[(u16, u8)] {
        &self.registers
    }

    /// Whether this holds exactly the registers [`save`] reads for `index`.
    ///
    /// Always true of a state made by [`save`] or [`SavedState::from_persisted`]
    /// for that output; asked again before the first byte is written all the
    /// same, because the answer has to be yes before anything is changed, not
    /// found out halfway through.
    fn covers(&self, index: usize) -> bool {
        self.index == index
            && map(self.chip, index).is_some_and(|map| {
                self.registers
                    .iter()
                    .map(|(address, _)| *address)
                    .eq(map.saved.iter().copied())
            })
    }

    /// The byte one of the saved registers held.
    fn byte_of(&self, address: u16) -> Option<u8> {
        self.registers
            .iter()
            .find(|(register, _)| *register == address)
            .map(|(_, value)| *value)
    }
}

/// Why taking over or giving back failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TakeoverError {
    /// The output number is not one this chip has.
    #[error("output {index} does not exist on this chip")]
    NoSuchOutput {
        /// The number that was asked for.
        index: usize,
    },
    /// Nothing was saved, so nothing may be written.
    ///
    /// Rule 1 in its bluntest form: the original state is captured before the
    /// first write, and a write without one is refused rather than performed.
    #[error("output {index} was never saved - refusing to write")]
    NotSaved {
        /// The output in question.
        index: usize,
    },
    /// A register did not hold what it was just given.
    #[error("register 0x{register:04X} holds 0x{found:02X} after writing 0x{written:02X}")]
    NotAccepted {
        /// The register that disagreed.
        register: u16,
        /// What was written.
        written: u8,
        /// What it holds now.
        found: u8,
    },
    /// The output is not driving the duty it was told to.
    #[error("output {index} was set to {wanted} but reports {found}")]
    NotDriving {
        /// The output in question.
        index: usize,
        /// The duty that was written, in raw counts.
        wanted: u8,
        /// The duty it reports, in raw counts.
        found: u8,
    },
    /// Reading a register failed.
    #[error("register 0x{register:04X} could not be read")]
    Unreadable {
        /// The register that would not answer.
        register: u16,
    },
    /// Writing a register failed: the write itself, before anything could
    /// be read back.
    ///
    /// It was [`TakeoverError::Unreadable`] until 2026-11-15, said as a
    /// register that "could not be read", and what the write failed with
    /// was dropped (decided on 2026-11-15). The
    /// cause is kept as its text: [`HwError`] is neither `Clone` nor `Eq`,
    /// and this error is both - [`apply_all`] and [`restore_all`] hand one
    /// failure of a request to every output in it, and the tests compare.
    /// What a caller acts on is the register and that it is an error, as
    /// before; the text is for the log.
    #[error("register 0x{register:04X} could not be written: {cause}")]
    Unwritable {
        /// The register that would not take its byte.
        register: u16,
        /// What the write failed with, as it reads in the log.
        cause: String,
    },
    /// A persisted state does not hold the registers this build saves.
    #[error("the saved state of output {index} is not one this build saves - refusing to use it")]
    Foreign {
        /// The output in question.
        index: usize,
    },
}

impl TakeoverError {
    /// A write to `register` that failed with `error`.
    fn unwritable(register: u16, error: &HwError) -> Self {
        Self::Unwritable {
            register,
            cause: error.to_string(),
        }
    }
}

/// Something that wants to see every register a takeover or a hand-back
/// writes: the address, the byte it held before - when it could be read - and
/// the byte written.
pub type Watch<'w> = &'w dyn Fn(u16, Option<u8>, u8);

/// Registers seen through a [`Watch`].
///
/// The byte a register held is read only while somebody watches: it costs a
/// bus access per write, and nobody but a person chasing a fault wants it.
pub struct Watched<'r, 'w> {
    registers: &'r dyn RegisterWrite,
    watch: Option<Watch<'w>>,
}

impl std::fmt::Debug for Watched<'_, '_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Watched")
            .field("watched", &self.watch.is_some())
            .finish_non_exhaustive()
    }
}

impl<'r, 'w> Watched<'r, 'w> {
    /// The registers, and who watches them, if anybody.
    pub fn new(registers: &'r dyn RegisterWrite, watch: Option<Watch<'w>>) -> Self {
        Self { registers, watch }
    }
}

impl RegisterAccess for Watched<'_, '_> {
    fn byte(&self, address: u16) -> Option<u8> {
        self.registers.byte(address)
    }
}

impl RegisterWrite for Watched<'_, '_> {
    fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
        let before = self.watch.and_then(|_| self.registers.byte(address));
        self.registers.set_byte(address, value)?;
        if let Some(watch) = self.watch {
            watch(address, before, value);
        }
        Ok(())
    }
}

/// How far a reported duty may sit from the one that was written.
///
/// Not zero: the chip's own reading of what it is driving can lag a write by a
/// cycle, and some boards round. Wide enough to allow that, narrow enough that
/// an output which ignored the write entirely still fails.
const DRIVING_TOLERANCE: u8 = 8;

/// Saves the original state of one output.
///
/// Every register this module will ever write for that output, read before any
/// of them is touched.
///
/// # Errors
///
/// [`TakeoverError::NoSuchOutput`] when the chip's map has no output `index`,
/// and [`TakeoverError::Unreadable`] for the first of its registers that could
/// not be read.
pub fn save(
    registers: &dyn RegisterAccess,
    chip: u16,
    index: usize,
) -> Result<SavedState, TakeoverError> {
    let addresses = map(chip, index)
        .ok_or(TakeoverError::NoSuchOutput { index })?
        .saved;

    let mut saved = Vec::with_capacity(addresses.len());
    for address in addresses {
        let value = registers
            .byte(address)
            .ok_or(TakeoverError::Unreadable { register: address })?;
        saved.push((address, value));
    }

    Ok(SavedState {
        chip,
        index,
        registers: saved,
    })
}

/// The two bytes that say what an output is doing: its mode and its duty.
///
/// What this run last wrote, so that the next write can tell whether the
/// output still holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// The mode register, with the manual bits set.
    pub mode: u8,
    /// The duty register, in counts of 255.
    pub duty: u8,
}

/// What one [`apply`] did, and what it found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    /// What the output holds now - what to compare against next time.
    pub ours: Written,
    /// What it held before, when that was **not** what this run last wrote.
    ///
    /// Somebody else writes to this chip: a process outside HardwareCockpit. Both
    /// then set the same output every cycle and the fan swings between two
    /// opinions. `None` on the first write of a takeover,
    /// where there is nothing of this run's to differ from.
    pub displaced: Option<Written>,
}

/// Drives an output at a duty, taking it out of whatever was regulating it.
///
/// `saved` is required rather than optional: it is the proof that the original
/// state exists, and without it this refuses - before the first byte is
/// written. It used to check only the output number first and find out about
/// the registers after writing the duty.
///
/// **An error does not always mean nothing changed.** The mode is written
/// before the duty, and the check that the output drives it comes last; a
/// [`TakeoverError::NotAccepted`] for the duty register or a
/// [`TakeoverError::NotDriving`] arrives with the mode, and perhaps the duty,
/// already on the chip. A caller comparing the next write against what it last
/// wrote has nothing reliable to compare against after one.
///
/// That half-written state is worse in this order than it was in the old one,
/// and worth knowing: an output left in manual without its duty holds the
/// value the board last set, which is where the fan already was. It does not
/// run away - it stops being regulated. The hand-back is what fixes it, and
/// every caller has one.
///
/// # Errors
///
/// Before anything is written: [`TakeoverError::NoSuchOutput`] when the chip's
/// map has no output `index`, [`TakeoverError::NotSaved`] when `saved` does
/// not cover it. After: [`TakeoverError::Unreadable`] for a register that
/// would not answer, [`TakeoverError::Unwritable`] for one that would not
/// take a byte, [`TakeoverError::NotAccepted`] for one that does not hold
/// what was written to it, and
/// [`TakeoverError::NotDriving`] when the output does not report the duty
/// within a tolerance.
pub fn apply(
    registers: &dyn RegisterWrite,
    saved: &SavedState,
    index: usize,
    duty: u8,
    ours: Option<Written>,
) -> Result<Applied, TakeoverError> {
    let prepared = prepare(
        registers,
        &Wanted {
            saved,
            index,
            duty,
            ours,
        },
    )?;
    if let Some(envelope) = prepared.map.envelope {
        return in_one_request(registers, envelope, vec![prepared])
            .pop()
            .unwrap_or(Err(TakeoverError::NoSuchOutput { index }));
    }
    let Prepared { map, displaced, .. } = prepared;
    let duty_register = map.duty.register;

    // Mode before duty, and this order was learnt the hard way (2026-10-06).
    //
    // It used to be the other way round, to keep the fan from spending a cycle
    // in manual at whatever the duty register happened to hold. On this family
    // that worry is unfounded - under Smart Fan IV the duty register holds what
    // the chip is driving right now, so switching to manual first freezes the
    // fan exactly where it already is - and the cost of the old order was
    // fatal: the chip's own regulation owns that register while it is in
    // charge, so a duty written before the mode is overwritten within
    // milliseconds. On the NCT6779D it came back as
    // `NotAccepted { register: 0x0209, written: 255, found: 90 }`: the 255
    // written here replaced by the board's own 90, before the read-back could
    // even look.
    //
    // LHM writes the mode first, and the project's own doc comment on
    // `LpcIo::drive_output` said so while this code did the opposite: it sets
    // the mode register and then the command (`Nct677X.cs:1134-1137`, "set
    // manual mode" / "set output value").
    //
    // Where an output shares a register with others to be taken over - the
    // ITE chips' main control - its bit goes first, as LHM sets it
    // (`IT87XX.cs:319-320`), and only its bit. The
    // Winbond W83667HG's Smart Fan IV bits go after the mode, as the template
    // clears them (`W836XX.cs:205-219`).
    for &bits in map.taking() {
        set_bits(registers, bits)?;
    }

    let present = registers
        .byte(duty_register)
        .ok_or(TakeoverError::Unreadable {
            register: duty_register,
        })?;
    write_and_confirm(registers, duty_register, map.duty.with(present, duty))?;
    driving(registers, &map, (index, duty), displaced)
}

/// The check after a write: the output reports driving the duty, and what it
/// holds now is what the next write compares with.
fn driving(
    registers: &dyn RegisterAccess,
    map: &OutputMap,
    (index, duty): (usize, u8),
    displaced: Option<Written>,
) -> Result<Applied, TakeoverError> {
    let (mode_register, duty_register) = (map.mode, map.duty.register);
    // And the check that matters: not that the setting register holds what was
    // put there - it does, it was just read back - but that the output actually
    // reports driving it (ADR-0014). For the first five outputs those are
    // different registers. **For the sixth they are the same one**, 0xA09 -
    // and the seventh's 0xB09, which this family does not have; LHM has the
    // same pair for its later chips (`Nct677X.cs:148`, `FAN_PWM_OUT_REG`, and
    // `:151`, `FAN_PWM_COMMAND_REG`). There this check confirms
    // only this code's own write; nothing on the chip says more.
    let found = registers
        .byte(map.reported.register)
        .map(|byte| map.reported.of(byte))
        .ok_or(TakeoverError::Unreadable {
            register: map.reported.register,
        })?;
    // The field holds fewer bits than a duty of 255 counts where it is
    // shifted; what it can hold is what is compared.
    let wanted = map.reported.of(map.reported.with(0, duty));
    if found.abs_diff(wanted) > DRIVING_TOLERANCE {
        return Err(TakeoverError::NotDriving {
            index,
            wanted,
            found,
        });
    }

    let ours = Written {
        mode: registers
            .byte(mode_register)
            .ok_or(TakeoverError::Unreadable {
                register: mode_register,
            })?,
        duty: registers
            .byte(duty_register)
            .ok_or(TakeoverError::Unreadable {
                register: duty_register,
            })?,
    };
    Ok(Applied { ours, displaced })
}

/// One output for [`apply_all`]: what [`apply`] takes for it.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    /// Its original state, the proof that it can be given back.
    pub saved: &'a SavedState,
    /// Which output of the chip.
    pub index: usize,
    /// The duty, in counts of 255.
    pub duty: u8,
    /// What this run last wrote to it, or `None` on the first write.
    pub ours: Option<Written>,
}

/// An output read and ready to be written: its map, what it held, and
/// whether that was somebody else's.
struct Prepared {
    map: OutputMap,
    index: usize,
    duty: u8,
    before: Written,
    ours: Option<Written>,
    displaced: Option<Written>,
}

/// What [`apply`] reads before it writes anything.
fn prepare(registers: &dyn RegisterAccess, wanted: &Wanted<'_>) -> Result<Prepared, TakeoverError> {
    let Wanted {
        saved,
        index,
        duty,
        ours,
    } = *wanted;
    let map = map(saved.chip, index).ok_or(TakeoverError::NoSuchOutput { index })?;
    let (mode_register, duty_register) = (map.mode, map.duty.register);
    if !saved.covers(index) {
        return Err(TakeoverError::NotSaved { index });
    }

    // Read before writing, and inside the lock this write already holds.
    // `security-model.md` has promised since it was written
    // that another process writing to the same chip is noticed, and the only
    // moment that can be seen is this one: the write below overwrites whatever
    // is there, so afterwards the registers hold this run's values either way.
    //
    // Asking outside the lock would ask about a state that has since moved on.
    let before = Written {
        mode: registers
            .byte(mode_register)
            .ok_or(TakeoverError::Unreadable {
                register: mode_register,
            })?,
        duty: registers
            .byte(duty_register)
            .ok_or(TakeoverError::Unreadable {
                register: duty_register,
            })?,
    };
    // Nothing to compare against on the first write of a takeover, which is
    // not a foreign write but the absence of one from this run. What is
    // compared is the output's own (`same_output`); what is reported is the
    // whole of what was found.
    let displaced = ours
        .filter(|ours| !map.same_output(before, *ours))
        .map(|_| before);
    Ok(Prepared {
        map,
        index,
        duty,
        before,
        ours,
        displaced,
    })
}

/// [`apply`] for several outputs of one chip, each with its own answer in
/// the order asked (ADR-0199).
///
/// On a chip that wants every change inside an `Envelope` - the chips
/// behind an EC window - every output that changes goes into **one**
/// request, so the bus lock is held for one request's two waits whatever
/// the number of fans. Every other output is applied as [`apply`] applies
/// it, one after the other.
///
/// LHM opens a request per output (`Nct677X.cs:739-758`); several in one is
/// this project's own, and not measured on a board with such a chip. What
/// makes it safe to try is what the request is: the chip takes on nothing
/// between `open` and `close`, and the outputs' bits of the mode register
/// `0xA00` are written once, together, with every bit that is asked for.
pub fn apply_all(
    registers: &dyn RegisterWrite,
    wanted: &[Wanted<'_>],
) -> Vec<Result<Applied, TakeoverError>> {
    let mut answers: Vec<Option<Result<Applied, TakeoverError>>> = vec![None; wanted.len()];
    let mut request = Vec::new();
    let mut envelope = None;
    for (at, one) in wanted.iter().enumerate() {
        match prepare(registers, one) {
            Ok(prepared) => match prepared.map.envelope {
                Some(this) if envelope.is_none_or(|first| first == this) => {
                    envelope = Some(this);
                    request.push((at, prepared));
                }
                _ => answer_at(
                    &mut answers,
                    at,
                    apply(registers, one.saved, one.index, one.duty, one.ours),
                ),
            },
            Err(problem) => answer_at(&mut answers, at, Err(problem)),
        }
    }
    if let Some(envelope) = envelope {
        let (places, prepared): (Vec<usize>, Vec<Prepared>) = request.into_iter().unzip();
        for (at, answer) in places
            .into_iter()
            .zip(in_one_request(registers, envelope, prepared))
        {
            answer_at(&mut answers, at, answer);
        }
    }
    answers
        .into_iter()
        .zip(wanted)
        .map(|(answer, one)| {
            answer.unwrap_or(Err(TakeoverError::NoSuchOutput { index: one.index }))
        })
        .collect()
}

/// The bytes one request writes, in the order first asked, each register
/// once with its last value.
///
/// Outputs of these chips share their mode register, a bit each: two
/// outputs taken over in one request write it once, with both bits - two
/// writes of it, each worked out from what the chip held before, would
/// leave only the second output's bit (ADR-0199).
#[derive(Debug, Clone, Default)]
struct Request {
    writes: Vec<(u16, u8)>,
}

impl Request {
    /// What a register will hold once the request is written: what is
    /// planned for it, or what it holds now.
    fn present(&self, registers: &dyn RegisterAccess, register: u16) -> Option<u8> {
        self.value(register).or_else(|| registers.byte(register))
    }

    /// What is planned for a register, if anything.
    fn value(&self, register: u16) -> Option<u8> {
        self.writes
            .iter()
            .find(|(planned, _)| *planned == register)
            .map(|&(_, value)| value)
    }

    /// Plans a value for a register, in place of what was planned before.
    fn set(&mut self, register: u16, value: u8) {
        if let Some(planned) = self
            .writes
            .iter_mut()
            .find(|(planned, _)| *planned == register)
        {
            planned.1 = value;
        } else {
            self.writes.push((register, value));
        }
    }

    /// Plans the bits of a register, on top of what is planned for it, and
    /// says whether the chip does not hold them yet.
    fn set_bits(
        &mut self,
        registers: &dyn RegisterAccess,
        register: u16,
        mask: u8,
        value: u8,
    ) -> Result<bool, TakeoverError> {
        let present = self
            .present(registers, register)
            .ok_or(TakeoverError::Unreadable { register })?;
        let wanted = (present & !mask) | (value & mask);
        if wanted != present {
            self.set(register, wanted);
        }
        Ok(registers.byte(register) != Some(wanted))
    }

    /// Opens the request, writes it, and closes it. The writes stop at the
    /// first that failed - a duty without the bits that take the output over
    /// is no takeover -, and the request is closed whatever went wrong: a
    /// request left open is a chip that waits, for every output.
    fn send(&self, registers: &dyn RegisterWrite, envelope: Envelope) -> Result<(), TakeoverError> {
        envelope.send(registers, envelope.open)?;
        let wrote = self
            .writes
            .iter()
            .try_for_each(|&(register, value)| written(registers, register, value));
        envelope.send(registers, envelope.close)?;
        wrote
    }

    /// The same for a hand-back: every write tried, the first problem kept -
    /// a register that refuses must not stop the others from going back.
    fn send_every(
        &self,
        registers: &dyn RegisterWrite,
        envelope: Envelope,
    ) -> Result<(), TakeoverError> {
        envelope.send(registers, envelope.open)?;
        let mut first_problem = None;
        for &(register, value) in &self.writes {
            if let Err(problem) = written(registers, register, value) {
                first_problem.get_or_insert(problem);
            }
        }
        envelope.send(registers, envelope.close)?;
        first_problem.map_or(Ok(()), Err)
    }

    /// Reads back every one of `registers` an output asked for, against
    /// what the request wrote to it.
    fn confirm(&self, chip: &dyn RegisterAccess, touched: &[u16]) -> Result<(), TakeoverError> {
        for &register in touched {
            if let Some(value) = self.value(register) {
                confirmed(chip, register, value)?;
            }
        }
        Ok(())
    }
}

/// Outputs taken over inside one [`Envelope`] (ADR-0173; ADR-0199):
/// the bits that take each over and its duty, in one request - LHM
/// `Nct677X.cs:739-758`, which sets the output's bit of `0xA00` and the duty
/// between `0x80` and `0x40` to `0xA01`, waiting 50 ms after each.
///
/// Nothing is written for an output that holds this run's duty and bits
/// already, and no request at all where none changes: two requests of 50 ms
/// a cycle for every output would be a cycle spent waiting. A write that
/// fails fails every output of the request; each is tried again on the next
/// pass.
fn in_one_request(
    registers: &dyn RegisterWrite,
    envelope: Envelope,
    outputs: Vec<Prepared>,
) -> Vec<Result<Applied, TakeoverError>> {
    let mut request = Request::default();
    let mut planned = Vec::with_capacity(outputs.len());
    for output in outputs {
        // Planned on a copy and kept only whole: an output that cannot be
        // read leaves nothing of itself in the request of the others.
        let mut trial = request.clone();
        let touched = touched_by(registers, &mut trial, &output);
        if touched.is_ok() {
            request = trial;
        }
        planned.push((output, touched));
    }
    let sent = if planned
        .iter()
        .any(|(_, touched)| matches!(touched, Ok(Some(_))))
    {
        request.send(registers, envelope)
    } else {
        Ok(())
    };
    planned
        .into_iter()
        .map(|(output, touched)| match touched? {
            None => Ok(Applied {
                ours: output.before,
                displaced: None,
            }),
            Some(touched) => {
                sent.clone()?;
                request.confirm(registers, &touched)?;
                driving(
                    registers,
                    &output.map,
                    (output.index, output.duty),
                    output.displaced,
                )
            }
        })
        .collect()
}

/// Plans what one output of a request needs written, and returns the
/// registers it needs changed - `None` where it holds this run's duty and
/// bits already.
fn touched_by(
    registers: &dyn RegisterAccess,
    request: &mut Request,
    output: &Prepared,
) -> Result<Option<Vec<u16>>, TakeoverError> {
    let mut touched = Vec::new();
    for bits in output.map.taking() {
        if request.set_bits(registers, bits.register, bits.mask, bits.value)? {
            touched.push(bits.register);
        }
    }
    let wanted_duty = output.map.duty.with(output.before.duty, output.duty);
    // Its own bits and duty, as `prepare` compares them: a sibling's bit of
    // `0xA00` that moved since is no reason to open a request for this one.
    if touched.is_empty()
        && output
            .ours
            .is_some_and(|ours| output.map.same_output(output.before, ours))
        && output.before.duty == wanted_duty
    {
        return Ok(None);
    }
    request.set(output.map.duty.register, wanted_duty);
    touched.push(output.map.duty.register);
    Ok(Some(touched))
}

/// Sets some bits of a register to their value, leaving the others as they
/// are, and checks the register kept them. Writes nothing where they hold it
/// already.
fn set_bits(registers: &dyn RegisterWrite, bits: Bits) -> Result<(), TakeoverError> {
    let present = registers
        .byte(bits.register)
        .ok_or(TakeoverError::Unreadable {
            register: bits.register,
        })?;
    let wanted = (present & !bits.mask) | (bits.value & bits.mask);
    if wanted == present {
        return Ok(());
    }
    write_and_confirm(registers, bits.register, wanted)
}

/// What a look at an output found, when it was looked at again (ADR-0067).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Afterwards {
    /// The registers still hold the saved original. Nothing has touched them.
    Untouched,
    /// They hold what this run last wrote.
    ///
    /// The hand-back before the machine slept did not get through, and nothing
    /// has reset the chip since. **The saved state must be kept**: reading the
    /// registers now would record this service's own duty as what the board
    /// wanted, which is the one mistake rule 1 exists to prevent.
    StillOurs,
    /// Neither, so somebody has set them since - and the ordinary somebody is
    /// the firmware, which runs through POST on the way out of hibernation and
    /// sets the hardware monitor afresh (ADR-0067).
    ///
    /// The saved bytes then describe a state the chip no longer has. What it
    /// holds now is what the firmware wants, which is what "the original
    /// state" means, so this carries it ready to be kept in place of the old.
    Reset(SavedState),
}

/// Looks at an output again and says whether the saved state still describes
/// it.
///
/// For the moment a machine wakes. `security-model.md` used to say the
/// saved state is reused after waking and not read again, and that was written
/// for standby, where the chip keeps its power. Out of hibernation the
/// firmware has been through POST and set the registers anew, so the saved
/// bytes describe a machine state that no longer exists - and handing them
/// back at the stop would set a state nobody chose (ADR-0067).
///
/// Three answers and not two, because the interesting case is the third one.
/// Comparing only against the saved bytes would call a failed hand-back a
/// firmware reset and capture this service's own duty as the original.
///
/// What it cannot do is tell a foreign writer from the firmware: both leave
/// registers that are neither. ADR-0067 says so in as many words and accepts
/// it; there is no register that records who wrote last.
///
/// # Errors
///
/// [`TakeoverError::NoSuchOutput`] when the chip's map has no such output,
/// [`TakeoverError::Unreadable`] for a register that could not be read again,
/// and [`TakeoverError::NotSaved`] when the fresh read lacks the mode or duty
/// register.
pub fn look_again(
    registers: &dyn RegisterAccess,
    saved: &SavedState,
    ours: Option<Written>,
) -> Result<Afterwards, TakeoverError> {
    let fresh = save(registers, saved.chip, saved.index)?;
    if fresh.registers == saved.registers {
        return Ok(Afterwards::Untouched);
    }

    let map =
        map(saved.chip, saved.index).ok_or(TakeoverError::NoSuchOutput { index: saved.index })?;
    let now = Written {
        mode: fresh
            .byte_of(map.mode)
            .ok_or(TakeoverError::NotSaved { index: saved.index })?,
        duty: fresh
            .byte_of(map.duty.register)
            .ok_or(TakeoverError::NotSaved { index: saved.index })?,
    };
    // Its own bits and duty (`same_output`). Compared whole, a sibling that
    // shares the mode register and whose hand-back failed as well made this
    // output's own failed hand-back look like a reset - and its manual mode
    // and this run's duty would have been kept as the original, the one
    // mistake rule 1 exists to prevent.
    if ours.is_some_and(|ours| map.same_output(now, ours)) {
        return Ok(Afterwards::StillOurs);
    }

    Ok(Afterwards::Reset(fresh))
}

/// Puts an output back exactly as it was found.
///
/// Writes every saved register except the one selecting DC or PWM output, duty
/// before mode, and reads each back. Returns the first disagreement, having
/// attempted all of them: a register that refuses must not stop the others
/// from going back.
///
/// **Only what is not back already**. A register that holds its saved
/// byte is left alone. And an output whose mode register is as it was found,
/// with the board's own regulation selected, is left alone entirely: it was
/// never taken over, or it has been handed back, and its duty register is
/// what the board is driving right now - in a scheme of its own it moves,
/// and the saved byte is only where it stood at the moment of saving. Writing
/// it then would be a write to a register this service has no business in,
/// on a chip whose family may never have been released for writing - the
/// hand-back is not behind the gate, so this is the one place that keeps it
/// from writing where nothing was taken.
///
/// LibreHardwareMonitor does the same: it saves on the first write and
/// restores only where it saved (`_restoreDefaultFanControlRequired`,
/// `Nct677X.cs:705`, `:764`, `:1477`, `:1529`).
///
/// # Errors
///
/// [`TakeoverError::NoSuchOutput`] when the chip's map has no such output;
/// otherwise the first problem among all registers attempted -
/// [`TakeoverError::Unreadable`] for one that would not answer,
/// [`TakeoverError::Unwritable`] for one that would not take its byte,
/// [`TakeoverError::NotAccepted`] for one that does not hold it afterwards.
pub fn restore(registers: &dyn RegisterWrite, saved: &SavedState) -> Result<(), TakeoverError> {
    let map =
        map(saved.chip, saved.index).ok_or(TakeoverError::NoSuchOutput { index: saved.index })?;

    if map.automatic(saved) && map.as_saved(registers, saved) {
        return Ok(());
    }

    if map.envelope.is_some() {
        return restore_all(registers, &[saved])
            .pop()
            .unwrap_or(Err(TakeoverError::NoSuchOutput { index: saved.index }));
    }

    let mut first_problem = None;

    // Duty first, so the chip finds it already right when the mode goes back;
    // then the mode's own bits; then this output's bits of registers it
    // shares, and only those - the other outputs' bits are theirs (ADR-0173).
    let mut order = vec![(map.duty.register, 0xFF), (map.mode, map.mode_own)];
    order.dedup_by_key(|(address, _)| *address);
    order.extend(
        map.before
            .iter()
            .chain(&map.after)
            .map(|bits| (bits.register, bits.mask)),
    );
    for (address, mask) in order {
        let Some(value) = saved.byte_of(address) else {
            continue;
        };
        let Some(present) = registers.byte(address) else {
            first_problem.get_or_insert(TakeoverError::Unreadable { register: address });
            continue;
        };
        let wanted = (present & !mask) | (value & mask);
        if wanted == present {
            continue;
        }
        if let Err(problem) = write_and_confirm(registers, address, wanted)
            && first_problem.is_none()
        {
            first_problem = Some(problem);
        }
    }

    first_problem.map_or(Ok(()), Err)
}

/// Puts an answer in its place among those of several outputs.
///
/// `at` comes from enumerating what was asked, so the place is there; one
/// that were not would stay empty, and every empty place is answered as an
/// output that does not exist.
fn answer_at<T>(answers: &mut [Option<T>], at: usize, answer: T) {
    if let Some(slot) = answers.get_mut(at) {
        *slot = Some(answer);
    }
}

/// [`restore`] for several outputs of one chip, each with its own answer in
/// the order asked (ADR-0199).
///
/// On a chip that wants every change inside an `Envelope`, every output not
/// back already goes into **one** request: its duty, the mode's own bits and
/// its bits of shared registers, in that order, then each read back. LHM
/// restores the mode bit before its request and the duty inside it, one
/// request per output (`Nct677X.cs:1511-1526`); here both go inside the one
/// request, so the chip never takes on the mode without the duty that
/// belongs to it, and several outputs share it. Every other output is put
/// back as [`restore`] puts it back.
pub fn restore_all(
    registers: &dyn RegisterWrite,
    saved: &[&SavedState],
) -> Vec<Result<(), TakeoverError>> {
    let mut answers: Vec<Option<Result<(), TakeoverError>>> = vec![None; saved.len()];
    let mut request = Request::default();
    let mut sending = Vec::new();
    let mut envelope = None;
    for (at, &one) in saved.iter().enumerate() {
        let Some(map) = map(one.chip, one.index) else {
            answer_at(
                &mut answers,
                at,
                Err(TakeoverError::NoSuchOutput { index: one.index }),
            );
            continue;
        };
        if map.automatic(one) && map.as_saved(registers, one) {
            answer_at(&mut answers, at, Ok(()));
            continue;
        }
        match map.envelope {
            Some(this) if envelope.is_none_or(|first| first == this) => {
                envelope = Some(this);
                // On a copy, as `in_one_request` plans: kept only whole.
                let mut trial = request.clone();
                match put_back(registers, &mut trial, &map, one) {
                    Ok(touched) if touched.is_empty() => answer_at(&mut answers, at, Ok(())),
                    Ok(touched) => {
                        request = trial;
                        sending.push((at, touched));
                    }
                    Err(problem) => answer_at(&mut answers, at, Err(problem)),
                }
            }
            _ => answer_at(&mut answers, at, restore(registers, one)),
        }
    }
    if let (Some(envelope), false) = (envelope, sending.is_empty()) {
        let sent = request.send_every(registers, envelope);
        for (at, touched) in sending {
            // Every output read back, whatever the request said: one register
            // that refused is no reason not to look at the others.
            let confirmed = request.confirm(registers, &touched);
            answer_at(&mut answers, at, sent.clone().and(confirmed));
        }
    }
    answers
        .into_iter()
        .zip(saved)
        .map(|(answer, one)| {
            answer.unwrap_or(Err(TakeoverError::NoSuchOutput { index: one.index }))
        })
        .collect()
}

/// Plans what one output's hand-back writes, and returns the registers it
/// needs changed.
fn put_back(
    registers: &dyn RegisterAccess,
    request: &mut Request,
    map: &OutputMap,
    saved: &SavedState,
) -> Result<Vec<u16>, TakeoverError> {
    let mut order = vec![(map.duty.register, 0xFF), (map.mode, map.mode_own)];
    order.dedup_by_key(|(address, _)| *address);
    order.extend(
        map.before
            .iter()
            .chain(&map.after)
            .map(|bits| (bits.register, bits.mask)),
    );
    let mut touched = Vec::new();
    for (address, mask) in order {
        let Some(value) = saved.byte_of(address) else {
            continue;
        };
        if request.set_bits(registers, address, mask, value)? {
            touched.push(address);
        }
    }
    Ok(touched)
}

/// Whether an output holds again what was saved, as far as a hand-back puts it
/// back - the third step of a proof run (ADR-0173). Reads only.
///
/// The mode register's own bits and the output's bits of every shared
/// register are compared with the saved bytes. The duty only where the output
/// was driven by hand when it was saved: under the board's regulation the
/// duty register is the board's again, and it moves with the temperature, so
/// a saved byte a minute old says nothing about whether the hand-back worked.
///
/// # Errors
///
/// [`TakeoverError::NoSuchOutput`] for an output the chip does not have,
/// [`TakeoverError::Unreadable`] for a register that would not answer.
pub fn as_found(registers: &dyn RegisterAccess, saved: &SavedState) -> Result<bool, TakeoverError> {
    let map =
        map(saved.chip, saved.index).ok_or(TakeoverError::NoSuchOutput { index: saved.index })?;
    for &(address, _) in &saved.registers {
        registers
            .byte(address)
            .ok_or(TakeoverError::Unreadable { register: address })?;
    }
    if !map.as_saved(registers, saved) {
        return Ok(false);
    }
    if map.automatic(saved) {
        return Ok(true);
    }
    Ok(saved.byte_of(map.duty.register) == registers.byte(map.duty.register))
}

/// Writes a byte and checks the register kept it.
fn write_and_confirm(
    registers: &dyn RegisterWrite,
    address: u16,
    value: u8,
) -> Result<(), TakeoverError> {
    registers
        .set_byte(address, value)
        .map_err(|error| TakeoverError::unwritable(address, &error))?;

    let found = registers
        .byte(address)
        .ok_or(TakeoverError::Unreadable { register: address })?;
    if found == value {
        Ok(())
    } else {
        Err(TakeoverError::NotAccepted {
            register: address,
            written: value,
            found,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    use crate::motherboard::nct::MODE_FIELD;

    /// The chip these tests simulate: an NCT6791D, a banked Nuvoton.
    const NCT: u16 = 0xC803;

    /// A chip that behaves the way the register map says it does.
    ///
    /// The point of simulating rather than stubbing: the reported duty follows
    /// the setting only while the output is in manual mode, exactly as a real
    /// one does. A stub that echoed every write would let a restore that puts
    /// nothing back still look successful.
    struct Chip {
        registers: RefCell<HashMap<u16, u8>>,
        /// Every write through `RegisterWrite`, in order.
        writes: RefCell<Vec<(u16, u8)>>,
        /// What the board's own regulation wants, while it is in charge.
        ///
        /// A real chip keeps computing this and writing it into the duty
        /// register; the simulation does the same in [`Chip::settle`]. Without
        /// it the fixture accepted a duty under automatic control, which the
        /// hardware does not.
        wanted: std::cell::Cell<u8>,
    }

    impl Chip {
        /// A chip with output zero under the board's own regulation at 62 %.
        fn under_board_control() -> Self {
            let mut registers = HashMap::new();
            // Mode field 4 in bits 4 to 6: Smart Fan IV.
            registers.insert(0x102, 0x40);
            registers.insert(0x109, 0x9E);
            registers.insert(0x0001, 0x9E);
            registers.insert(0x0004, 0x00);
            Self {
                registers: RefCell::new(registers),
                writes: RefCell::new(Vec::new()),
                wanted: std::cell::Cell::new(0x9E),
            }
        }

        /// The writes made through `RegisterWrite` so far.
        fn writes(&self) -> Vec<(u16, u8)> {
            self.writes.borrow().clone()
        }

        fn value(&self, address: u16) -> u8 {
            self.registers.borrow().get(&address).copied().unwrap_or(0)
        }

        /// Somebody else writes to this chip, behind this service's back.
        ///
        /// Not through `RegisterWrite`, because that is the way *this* service
        /// writes and everything on it is recorded. Another process holds the
        /// same bus mutex and sets the same register, and all this run ever
        /// sees of it is a byte that is no longer the one it left.
        fn set(&self, address: u16, value: u8) {
            // A write from outside to the duty register is the board - or
            // another process - saying what it now wants there, so the regulation
            // in `settle` must not undo it. The service's own writes, which come through
            // `RegisterWrite`, are the ones the regulation may overrule while
            // it is in charge. That difference is the whole point of having
            // two ways in here.
            if address == 0x109 {
                self.wanted.set(value);
            }
            self.registers.borrow_mut().insert(address, value);
            self.settle();
        }

        /// Recomputes what the output reports driving - and, while the board
        /// is in charge, takes the duty register back.
        ///
        /// **The second half is the part that was missing**, and it cost a
        /// failed run on real hardware (2026-10-06). Under Smart Fan IV the
        /// chip's own regulation owns the duty register: a value written
        /// there while it is in charge is replaced within milliseconds by
        /// whatever the curve wants. The NCT6779D answered a 255 written
        /// before the mode with its own 90.
        ///
        /// Without this, the simulation accepted a duty in either mode, so
        /// writing the duty first passed here and failed there - which is the
        /// definition of a fixture that lies. It now keeps what the board
        /// wants in [`Chip::wanted`] and puts it back on every settle.
        fn settle(&self) {
            let mode = self.value(0x102);
            let manual = mode & MODE_FIELD == 0;
            if manual {
                // In manual the output drives what it was set to.
                let duty = self.value(0x109);
                self.registers.borrow_mut().insert(0x0001, duty);
            } else {
                // Under the board's own regulation, the regulation decides -
                // and it decides the setting register too.
                let wanted = self.wanted.get();
                let mut registers = self.registers.borrow_mut();
                registers.insert(0x109, wanted);
                registers.insert(0x0001, wanted);
            }
        }
    }

    impl RegisterAccess for Chip {
        fn byte(&self, address: u16) -> Option<u8> {
            self.registers.borrow().get(&address).copied()
        }
    }

    impl RegisterWrite for Chip {
        fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
            self.writes.borrow_mut().push((address, value));
            self.registers.borrow_mut().insert(address, value);
            self.settle();
            Ok(())
        }
    }

    /// An output that was saved and never taken over is not written back,
    /// although the board has moved its duty since.
    ///
    /// Under the board's regulation the duty register is what the board drives
    /// at that moment. The saved byte is a minute old, and putting it back
    /// would be a write into a scheme that is not HardwareCockpit's - on a family that may
    /// never have been released for writing.
    #[test]
    fn an_output_never_taken_is_not_written_back() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");
        let (_, duty_register, _) = nct::output_registers(0).expect("registers");
        chip.set(duty_register, 0x50);

        restore(&chip, &saved).expect("nothing to do");
        assert_eq!(chip.writes(), Vec::new());
    }

    /// What is back already is not written again; what is not, is.
    #[test]
    fn only_the_registers_that_differ_are_written() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");
        let (mode_register, duty_register, _) = nct::output_registers(0).expect("registers");
        apply(&chip, &saved, 0, 0x80, None).expect("apply");
        // The duty went back by itself, the mode did not.
        chip.set(duty_register, 0x9E);
        let before = chip.writes().len();

        restore(&chip, &saved).expect("restore");
        let after = chip.writes();
        let restored: Vec<(u16, u8)> = after.get(before..).unwrap_or_default().to_vec();
        assert_eq!(
            restored,
            vec![(mode_register, 0x40)],
            "the mode, and only the mode"
        );
        assert_eq!(chip.value(duty_register), 0x9E);
    }

    /// A persisted state comes back only as exactly what `save` produces;
    /// anything else is refused whole.
    #[test]
    fn a_persisted_state_is_taken_back_only_as_saved() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");

        let back = SavedState::from_persisted(NCT, 0, saved.registers.clone()).expect("accepted");
        assert_eq!(back, saved);

        let mut short = saved.registers.clone();
        short.pop();
        assert_eq!(
            SavedState::from_persisted(NCT, 0, short),
            Err(TakeoverError::Foreign { index: 0 })
        );
        assert_eq!(
            SavedState::from_persisted(NCT, 1, saved.registers.clone()),
            Err(TakeoverError::Foreign { index: 1 })
        );
        assert_eq!(
            SavedState::from_persisted(NCT, 9, Vec::new()),
            Err(TakeoverError::NoSuchOutput { index: 9 })
        );
    }

    /// The three answers of ADR-0067, and the one that matters is the middle.
    ///
    /// Out of hibernation the firmware has been through POST and set the chip
    /// afresh. The saved bytes then describe a state the hardware no longer
    /// has, and handing them back at the stop would set a state nobody chose.
    #[test]
    fn a_wake_asks_the_chip_what_it_holds_now() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");

        // Modern standby, or a wake where nothing touched the chip: the
        // registers are as they were handed back before the sleep.
        assert_eq!(
            look_again(&chip, &saved, None).expect("look"),
            Afterwards::Untouched
        );

        // The hand-back before the sleep did not get through, and nothing has
        // reset the chip since. Capturing now would record this run's own duty as
        // what the board wanted, which is the mistake rule 1 exists to
        // prevent - so this must not be a reset.
        let written = apply(&chip, &saved, 0, 0x80, None).expect("apply");
        assert_eq!(
            look_again(&chip, &saved, Some(written.ours)).expect("look"),
            Afterwards::StillOurs,
            "a failed hand-back is not a firmware reset"
        );

        // And the case this exists for: the firmware has set both registers
        // on its way through POST. Neither the saved bytes nor this run's.
        let (mode_register, duty_register, _) = nct::output_registers(0).expect("registers");
        chip.set(mode_register, 0x30);
        chip.set(duty_register, 0x77);
        let Afterwards::Reset(fresh) = look_again(&chip, &saved, Some(written.ours)).expect("look")
        else {
            panic!("the firmware's own values are neither this run's nor the saved ones");
        };
        assert_eq!(
            fresh.byte_of(duty_register),
            Some(0x77),
            "and what comes back is what the chip holds now, ready to be kept"
        );
        assert_ne!(fresh.registers, saved.registers);
    }

    /// What ADR-0067 says it does not solve, written down as a test.
    ///
    /// Another process writing during the sleep leaves registers that are
    /// neither this run's nor the saved ones - exactly what a POST leaves. There is
    /// no register that records who wrote last, so the two are one case here,
    /// and the decision accepts that rather than pretending otherwise.
    #[test]
    fn a_foreign_writer_during_the_sleep_looks_like_the_firmware() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");
        let written = apply(&chip, &saved, 0, 0x80, None).expect("apply");

        let (_, duty_register, _) = nct::output_registers(0).expect("registers");
        chip.set(duty_register, 0x40);

        assert!(
            matches!(
                look_again(&chip, &saved, Some(written.ours)).expect("look"),
                Afterwards::Reset(_)
            ),
            "indistinguishable, and said so in ADR-0067 rather than guessed at"
        );
    }

    /// Another process writing to the same output is noticed.
    ///
    /// `security-model.md` has promised this since it was written, and
    /// nothing did it. What it costs is one read of two registers before the
    /// write - inside the lock the write already holds, because outside it the
    /// answer would be about a state that has since moved on.
    #[test]
    fn a_write_by_another_program_is_seen_on_the_next_cycle() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");

        // The first write of a takeover has nothing of this run's to differ from.
        let first = apply(&chip, &saved, 0, 0x80, None).expect("apply");
        assert_eq!(first.displaced, None, "nothing was written by this run yet");
        assert_eq!(first.ours.duty, 0x80);

        // A cycle where nobody interfered.
        let second = apply(&chip, &saved, 0, 0x90, Some(first.ours)).expect("apply");
        assert_eq!(second.displaced, None, "this run was the last to write");

        // Somebody else sets the duty between two cycles - a process outside
        // HardwareCockpit. The output no longer holds what this run left there.
        let (_, duty_register, _) = nct::output_registers(0).expect("registers");
        chip.set(duty_register, 0x40);

        let third = apply(&chip, &saved, 0, 0xA0, Some(second.ours)).expect("apply");
        let found = third.displaced.expect("the foreign value");
        assert_eq!(found.duty, 0x40, "the value the other program left");
        assert_eq!(found.mode, second.ours.mode, "it only changed the duty");

        // And the cycle after that is quiet again: this run's write is what it holds.
        let fourth = apply(&chip, &saved, 0, 0xB0, Some(third.ours)).expect("apply");
        assert_eq!(fourth.displaced, None, "one occasion, not one per cycle");
    }

    /// While the board regulates, it owns the duty register.
    ///
    /// The fixture did not do this until 2026-10-06, and that is why writing
    /// the duty first passed here for weeks and then failed on the first real
    /// chip with `NotAccepted { register: 0x0209, written: 255, found: 90 }` -
    /// the 255 written here replaced by the board's own 90 before the read-back
    /// could look.
    ///
    /// A fixture that accepts what the hardware refuses is worse than none: it
    /// turns a wrong order into a green run. This case is here so that it
    /// cannot quietly go back to being lenient.
    #[test]
    fn a_duty_written_while_the_board_regulates_does_not_stick() {
        let chip = Chip::under_board_control();

        chip.set_byte(0x109, 0xFF)
            .expect("the write itself goes out");

        assert_eq!(
            chip.byte(0x109),
            Some(0x9E),
            "the regulation puts its own value back, as the real chip does"
        );
    }

    /// And therefore: the mode goes first when an output is taken over.
    ///
    /// Said as a claim about the order rather than only as a byte sequence
    /// among others, because this is the one line of `apply` that a real
    /// machine has already proven wrong once. LHM writes it this way round
    /// (`Nct677X.cs:1134-1137`).
    #[test]
    fn taking_over_sets_the_mode_before_the_duty() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");

        apply(&chip, &saved, 0, 0xFF, None).expect("apply");

        let order: Vec<u16> = chip
            .writes()
            .into_iter()
            .map(|(address, _)| address)
            .collect();
        assert_eq!(order, vec![0x102, 0x109], "the mode, and then the duty");
    }

    /// A watched takeover tells the watcher every write with the byte before
    /// it - and the chip ends up exactly as an unwatched one would.
    #[test]
    fn a_watch_sees_every_write_with_the_byte_before_it() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");
        let seen = RefCell::new(Vec::new());
        let watch = |address: u16, before: Option<u8>, after: u8| {
            seen.borrow_mut().push((address, before, after));
        };

        apply(&Watched::new(&chip, Some(&watch)), &saved, 0, 0xC0, None).expect("apply");
        restore(&Watched::new(&chip, Some(&watch)), &saved).expect("restore");

        assert_eq!(
            seen.into_inner(),
            vec![
                // Taking over: the mode first, then the duty. That order is
                // what the hardware run of 2026-10-06 taught - under the
                // board's own regulation a duty written first is overwritten
                // before it can be read back (`apply`).
                (0x102, Some(0x40), 0x00),
                (0x109, Some(0x9E), 0xC0),
                // Giving back: the duty first, then the mode, which is what
                // ADR-0014 decided and is unchanged. Handing the mode back
                // first would let the board regulate for a moment from a duty
                // that is still this service's.
                (0x109, Some(0xC0), 0x9E),
                (0x102, Some(0x00), 0x40),
            ]
        );
        assert_eq!((chip.value(0x102), chip.value(0x109)), (0x40, 0x9E));
    }

    #[test]
    fn nothing_may_be_written_before_the_original_state_is_saved() {
        // Rule 1 in its bluntest form. The type system alone does not enforce
        // it, so the function does.
        let chip = Chip::under_board_control();
        let wrong = SavedState {
            chip: NCT,
            index: 1,
            registers: Vec::new(),
        };
        assert_eq!(
            apply(&chip, &wrong, 0, 0xFF, None),
            Err(TakeoverError::NotSaved { index: 0 })
        );
    }

    /// The right output, but not the registers `save` reads for it.
    /// Refused before a single byte is written - it used to write the duty
    /// first and notice the missing mode byte afterwards.
    #[test]
    fn a_saved_state_without_its_registers_writes_nothing() {
        let chip = Chip::under_board_control();
        let before = (chip.value(0x102), chip.value(0x109));
        for registers in [
            Vec::new(),
            vec![(0x109, 0x9E)],
            vec![(0x109, 0x9E), (0x102, 0x40)],
        ] {
            let partial = SavedState {
                chip: NCT,
                index: 0,
                registers,
            };
            assert_eq!(
                apply(&chip, &partial, 0, 0xFF, None),
                Err(TakeoverError::NotSaved { index: 0 })
            );
            assert_eq!((chip.value(0x102), chip.value(0x109)), before);
        }
    }

    #[test]
    fn taking_over_puts_the_output_in_manual_at_the_duty_asked_for() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");

        apply(&chip, &saved, 0, 0xC0, None).expect("apply");

        assert_eq!(chip.value(0x102) & MODE_FIELD, 0, "mode is manual");
        assert_eq!(chip.value(0x109), 0xC0, "setting register");
        assert_eq!(chip.value(0x0001), 0xC0, "and it reports driving it");
    }

    #[test]
    fn giving_it_back_restores_every_saved_byte_exactly() {
        // The test rule 1 demands. Not "the fan spins again" but "the chip
        // holds precisely what it held before anything was written".
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");
        let before: Vec<(u16, u8)> = saved.registers.clone();

        apply(&chip, &saved, 0, 0x30, None).expect("apply");
        assert_ne!(
            chip.value(0x102),
            before[0].1,
            "the test is worthless unless something actually changed"
        );

        restore(&chip, &saved).expect("restore");

        for (address, value) in &before {
            assert_eq!(
                chip.value(*address),
                *value,
                "register 0x{address:04X} did not come back"
            );
        }
    }

    /// The proof run's third step (ADR-0173): taken over, the output is
    /// not as found; handed back, it is - although the board has moved its
    /// duty since, which is the board's to move.
    #[test]
    fn a_handed_back_output_is_as_found() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");
        assert_eq!(as_found(&chip, &saved), Ok(true), "nothing done yet");

        apply(&chip, &saved, 0, 0xFF, None).expect("apply");
        assert_eq!(as_found(&chip, &saved), Ok(false), "taken over");

        restore(&chip, &saved).expect("restore");
        chip.set(0x109, 0x70);
        assert_eq!(as_found(&chip, &saved), Ok(true), "the board's duty moved");
    }

    /// An output that was driven by hand when it was saved holds its duty
    /// too: nobody else moves it.
    #[test]
    fn a_manual_output_is_as_found_only_with_its_duty() {
        let chip = Chip::under_board_control();
        chip.set(0x102, 0x00);
        chip.set(0x109, 0x60);
        let saved = save(&chip, NCT, 0).expect("save");
        apply(&chip, &saved, 0, 0xFF, None).expect("apply");
        assert_eq!(as_found(&chip, &saved), Ok(false));
        restore(&chip, &saved).expect("restore");
        assert_eq!(as_found(&chip, &saved), Ok(true));
    }

    #[test]
    fn an_unknown_mode_survives_being_put_back() {
        // The reason for saving bytes rather than meaning. A mode value this
        // crate cannot name still has to return intact, because the machine it
        // came from depends on it.
        let chip = Chip::under_board_control();
        chip.set_byte(0x102, 0x70).expect("an unnamed mode");
        let saved = save(&chip, NCT, 0).expect("save");

        apply(&chip, &saved, 0, 0x80, None).expect("apply");
        restore(&chip, &saved).expect("restore");

        assert_eq!(chip.value(0x102), 0x70, "the unnamed mode came back");
    }

    #[test]
    fn the_duty_goes_back_before_the_mode() {
        // Order matters: when the mode register goes back the chip resumes
        // deciding, and it must find the duty already where it was.
        struct Recorder<'a> {
            inner: Chip,
            order: &'a RefCell<Vec<u16>>,
        }

        impl RegisterAccess for Recorder<'_> {
            fn byte(&self, address: u16) -> Option<u8> {
                self.inner.byte(address)
            }
        }

        impl RegisterWrite for Recorder<'_> {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                self.order.borrow_mut().push(address);
                self.inner.set_byte(address, value)
            }
        }

        let order = RefCell::new(Vec::new());
        let chip = Recorder {
            inner: Chip::under_board_control(),
            order: &order,
        };
        let saved = save(&chip, NCT, 0).expect("save");
        apply(&chip, &saved, 0, 0x40, None).expect("apply");
        order.borrow_mut().clear();
        restore(&chip, &saved).expect("restore");

        let written = order.borrow();
        assert_eq!(written.as_slice(), [0x109, 0x102], "{written:?}");
    }

    #[test]
    fn an_output_that_ignores_the_write_is_reported() {
        // The check that matters, and the one ADR-0014 is specific about: not
        // that the setting register holds what was put there, but that the
        // output reports driving it.
        struct Deaf(Chip);

        impl RegisterAccess for Deaf {
            fn byte(&self, address: u16) -> Option<u8> {
                if address == 0x0001 {
                    // Whatever is written, this output keeps doing its own
                    // thing - a stuck channel, or the wrong register map.
                    return Some(0x20);
                }
                self.0.byte(address)
            }
        }

        impl RegisterWrite for Deaf {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                self.0.set_byte(address, value)
            }
        }

        let chip = Deaf(Chip::under_board_control());
        let saved = save(&chip, NCT, 0).expect("save");
        let result = apply(&chip, &saved, 0, 0xC0, None);
        assert!(
            matches!(result, Err(TakeoverError::NotDriving { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn an_output_this_chip_does_not_have_is_refused() {
        let chip = Chip::under_board_control();
        assert_eq!(
            save(&chip, NCT, 99),
            Err(TakeoverError::NoSuchOutput { index: 99 })
        );
    }

    #[test]
    fn a_register_that_will_not_be_read_stops_the_save() {
        // Saving half the original state is worse than saving none: it looks
        // like a state that can be restored and is not.
        struct Silent;

        impl RegisterAccess for Silent {
            fn byte(&self, _address: u16) -> Option<u8> {
                None
            }
        }

        let result = save(&Silent, NCT, 0);
        assert!(
            matches!(result, Err(TakeoverError::Unreadable { .. })),
            "{result:?}"
        );
    }

    /// A chip that answers every read and refuses every write, as a driver
    /// that will not write refuses.
    struct Refusing<'c>(&'c Chip);

    impl RegisterAccess for Refusing<'_> {
        fn byte(&self, address: u16) -> Option<u8> {
            self.0.byte(address)
        }
    }

    impl RegisterWrite for Refusing<'_> {
        fn set_byte(&self, _address: u16, _value: u8) -> Result<(), HwError> {
            Err(HwError::Denied("refused".to_owned()))
        }
    }

    /// A write that fails is said as a write, with what it failed with -
    /// taking over and handing back alike. It was said as a register that
    /// "could not be read", the cause dropped (decided on 2026-11-15).
    #[test]
    fn a_write_that_fails_is_unwritable_with_its_cause() {
        let chip = Chip::under_board_control();
        let saved = save(&chip, NCT, 0).expect("save");
        let refused = |register: u16| TakeoverError::Unwritable {
            register,
            cause: "refused".to_owned(),
        };

        let taking = apply(&Refusing(&chip), &saved, 0, 0xC0, None);
        assert_eq!(taking, Err(refused(0x102)), "the mode goes first");
        assert_eq!(
            taking.map_err(|error| error.to_string()),
            Err("register 0x0102 could not be written: refused".to_owned())
        );

        apply(&chip, &saved, 0, 0xC0, None).expect("apply");
        assert_eq!(
            restore(&Refusing(&chip), &saved),
            Err(refused(0x109)),
            "the duty goes back first, and the first problem is kept"
        );
    }

    /// And the other way round: a register that takes its byte and then
    /// cannot be read is still one that could not be read.
    #[test]
    fn a_read_that_fails_after_a_write_is_still_unreadable() {
        struct Mute(Chip);

        impl RegisterAccess for Mute {
            fn byte(&self, address: u16) -> Option<u8> {
                // The register the output reports its duty in.
                (address != 0x0001).then(|| self.0.byte(address)).flatten()
            }
        }

        impl RegisterWrite for Mute {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                self.0.set_byte(address, value)
            }
        }

        let chip = Mute(Chip::under_board_control());
        let saved = save(&chip, NCT, 0).expect("save");
        assert_eq!(
            apply(&chip, &saved, 0, 0xC0, None),
            Err(TakeoverError::Unreadable { register: 0x0001 })
        );
    }

    /// The ITE chips (ADR-0173): an IT8688E, whose outputs keep their
    /// mode in `0x15`, `0x16`, `0x17`, their duty in `0x63`, `0x6B`, `0x73`, and
    /// share the main control register `0x13`.
    mod ite_outputs {
        use super::*;

        const IT8688E: u16 = 0x8688;
        const MAIN: u16 = 0x13;
        const MODES: [u16; 3] = [0x15, 0x16, 0x17];
        const DUTIES: [u16; 3] = [0x63, 0x6B, 0x73];

        /// A chip that behaves the way the family's map says: while bit 7 of
        /// an output's mode register is set the board regulates it, and its
        /// duty register is the board's - a write there does not stick.
        struct Ite {
            registers: RefCell<HashMap<u16, u8>>,
            writes: RefCell<Vec<(u16, u8)>>,
            board: [u8; 3],
        }

        impl Ite {
            /// Three outputs under the board, at its own duties, their main
            /// control bits clear; the mode registers' other bits a
            /// temperature map that has to survive.
            fn under_board_control() -> Self {
                let mut registers = HashMap::new();
                for (index, (&mode, &duty)) in MODES.iter().zip(&DUTIES).enumerate() {
                    registers.insert(mode, 0x80 | u8::try_from(index).unwrap_or(0));
                    registers.insert(duty, 0x40);
                }
                registers.insert(MAIN, 0x00);
                Self {
                    registers: RefCell::new(registers),
                    writes: RefCell::new(Vec::new()),
                    board: [0x40; 3],
                }
            }

            fn value(&self, address: u16) -> u8 {
                self.registers.borrow().get(&address).copied().unwrap_or(0)
            }

            fn settle(&self) {
                for (index, (&mode, &duty)) in MODES.iter().zip(&DUTIES).enumerate() {
                    if self.value(mode) & 0x80 != 0 {
                        self.registers.borrow_mut().insert(duty, self.board[index]);
                    }
                }
            }
        }

        impl RegisterAccess for Ite {
            fn byte(&self, address: u16) -> Option<u8> {
                self.registers.borrow().get(&address).copied()
            }
        }

        impl RegisterWrite for Ite {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                self.writes.borrow_mut().push((address, value));
                self.registers.borrow_mut().insert(address, value);
                self.settle();
                Ok(())
            }
        }

        /// Taking over sets this output's main control bit, clears bit 7 of
        /// its mode register and keeps the rest of it, then writes the duty -
        /// in that order, as the template does (`IT87XX.cs`, `SetControl`).
        #[test]
        fn an_output_is_taken_over_in_the_template_s_order() {
            let chip = Ite::under_board_control();
            let saved = save(&chip, IT8688E, 1).expect("save");
            assert_eq!(saved.kind(), Some(ITE_STATE_KIND));

            let applied = apply(&chip, &saved, 1, 0xC0, None).expect("apply");
            assert_eq!(
                *chip.writes.borrow(),
                vec![(MAIN, 0b010), (MODES[1], 0x01), (DUTIES[1], 0xC0)]
            );
            assert_eq!(
                applied.ours,
                Written {
                    mode: 0x01,
                    duty: 0xC0
                }
            );
        }

        /// Every saved byte goes back, the board's regulation with it.
        #[test]
        fn handing_back_puts_every_byte_back() {
            let chip = Ite::under_board_control();
            let saved = save(&chip, IT8688E, 0).expect("save");
            apply(&chip, &saved, 0, 0xFF, None).expect("apply");

            restore(&chip, &saved).expect("restore");
            for &(address, value) in saved.registers() {
                assert_eq!(chip.value(address), value, "0x{address:02X}");
            }
            assert_eq!(
                chip.value(MODES[0]) & 0x80,
                0x80,
                "the board regulates again"
            );
        }

        /// The main control register is shared: handing one output back puts
        /// back its bit and leaves the bit of another output that is still
        /// taken over.
        #[test]
        fn handing_back_one_output_leaves_another_s_bit_alone() {
            let chip = Ite::under_board_control();
            let first = save(&chip, IT8688E, 0).expect("save");
            let second = save(&chip, IT8688E, 1).expect("save");
            apply(&chip, &first, 0, 0x80, None).expect("apply");
            apply(&chip, &second, 1, 0x80, None).expect("apply");
            assert_eq!(chip.value(MAIN), 0b011);

            restore(&chip, &first).expect("restore");
            assert_eq!(chip.value(MAIN), 0b010, "output 1 keeps its bit");
            assert_eq!(chip.value(MODES[1]) & 0x80, 0, "and stays driven");
            assert_eq!(chip.value(MODES[0]) & 0x80, 0x80);
        }

        /// An ITE state comes back only as the ITE map saves it.
        #[test]
        fn a_persisted_ite_state_is_held_to_the_ite_map() {
            let chip = Ite::under_board_control();
            let saved = save(&chip, IT8688E, 2).expect("save");
            let back = SavedState::from_persisted(IT8688E, 2, saved.registers().to_vec())
                .expect("accepted");
            assert_eq!(back, saved);
            assert_eq!(
                SavedState::from_persisted(IT8688E, 2, vec![(0x102, 0x40), (0x109, 0x9E)]),
                Err(TakeoverError::Foreign { index: 2 })
            );
            assert_eq!(state_kind(IT8688E), Some(ITE_STATE_KIND));
            assert_eq!(state_kind(0xC803), Some(STATE_KIND));
        }

        /// A duty kept in seven bits at half the scale, as on the ITE chips
        /// without duty registers (`IT87XX.cs`, `value >> 1`).
        #[test]
        fn a_duty_in_seven_bits_is_halved_and_doubled() {
            let field = Field {
                register: 0x15,
                mask: 0x7F,
                shift: 1,
            };
            assert_eq!(field.with(0x80, 0xFF), 0xFF);
            assert_eq!(field.with(0x80, 0x80), 0xC0);
            assert_eq!(field.of(0x40), 0x80);
        }
    }

    /// The Winbond maps (ADR-0173): restored on constructed registers,
    /// since no such board was at hand.
    mod winbond_outputs {
        use super::*;

        const W83667HG: u16 = 0xA510;
        const W83627HF: u16 = 0x5217;
        const W83627THF: u16 = 0x8280;
        const W83687THF: u16 = 0x8541;

        const MODE: u16 = 0x04;
        const AUX_MODE: u16 = 0x12;
        const SMART_FAN_4: u16 = 0x7C;
        const TERTIARY: u16 = 0x62;
        const DUTIES: [u16; 3] = [0x01, 0x03, 0x11];

        /// A chip that behaves the way the family's map says: while an
        /// output's mode field is not manual, or its Smart Fan IV bit is set,
        /// the board regulates it and its duty register is the board's.
        struct Winbond {
            registers: RefCell<HashMap<u16, u8>>,
            writes: RefCell<Vec<(u16, u8)>>,
            /// Mode register and shift of each output; none on the W83627HF.
            fields: Vec<Option<(u16, u8)>>,
            /// Each output's Smart Fan IV bit, on the W83667HG.
            smart_fan_4: Vec<Option<u8>>,
            duties: Vec<u16>,
        }

        impl Winbond {
            /// A W83667HG with its three outputs under the board: Smart
            /// Fan III, Thermal Cruise and Speed Cruise in their fields, the
            /// DC/PWM bits and every Smart Fan IV bit set, and bits of
            /// `0x7C` and `0x62` that belong to nobody's takeover.
            fn hg() -> Self {
                let registers = HashMap::from([
                    (MODE, 0b0001_1101),
                    (AUX_MODE, 0b0000_0101),
                    (SMART_FAN_4, 0b0111_0001),
                    (TERTIARY, 0b0011_0001),
                    (DUTIES[0], 0x40),
                    (DUTIES[1], 0x50),
                    (DUTIES[2], 0x60),
                ]);
                Self {
                    registers: RefCell::new(registers),
                    writes: RefCell::new(Vec::new()),
                    fields: vec![Some((MODE, 2)), Some((MODE, 4)), Some((AUX_MODE, 1))],
                    smart_fan_4: vec![Some(4), Some(5), Some(6)],
                    duties: DUTIES.to_vec(),
                }
            }

            /// A W83627HF: two duties and nothing that regulates them.
            fn hf() -> Self {
                Self {
                    registers: RefCell::new(HashMap::from([(0x5A, 0x80), (0x5B, 0x90)])),
                    writes: RefCell::new(Vec::new()),
                    fields: vec![None, None],
                    smart_fan_4: vec![None, None],
                    duties: vec![0x5A, 0x5B],
                }
            }

            /// A W83627THF with its first output in manual, the reserved low
            /// bits of its duty holding something of their own.
            fn thf() -> Self {
                Self {
                    registers: RefCell::new(HashMap::from([
                        (MODE, 0x00),
                        (AUX_MODE, 0x00),
                        (DUTIES[0], 0x4A),
                    ])),
                    writes: RefCell::new(Vec::new()),
                    fields: vec![Some((MODE, 2)), Some((MODE, 4)), Some((AUX_MODE, 1))],
                    smart_fan_4: vec![None; 3],
                    duties: DUTIES.to_vec(),
                }
            }

            fn value(&self, address: u16) -> u8 {
                self.registers.borrow().get(&address).copied().unwrap_or(0)
            }

            /// The board takes the duty of every output it regulates.
            fn settle(&self) {
                for (index, &duty) in self.duties.iter().enumerate() {
                    let field = self.fields[index]
                        .is_some_and(|(register, shift)| (self.value(register) >> shift) & 3 != 0);
                    let smart_fan_4 = self.smart_fan_4[index]
                        .is_some_and(|bit| self.value(SMART_FAN_4) & (1 << bit) != 0);
                    if field || smart_fan_4 {
                        self.registers.borrow_mut().insert(duty, 0x33);
                    }
                }
            }
        }

        impl RegisterAccess for Winbond {
            fn byte(&self, address: u16) -> Option<u8> {
                self.registers.borrow().get(&address).copied()
            }
        }

        impl RegisterWrite for Winbond {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                self.writes.borrow_mut().push((address, value));
                self.registers.borrow_mut().insert(address, value);
                self.settle();
                Ok(())
            }
        }

        /// Taking over clears the output's mode field and keeps the rest of
        /// the shared register, then its Smart Fan IV bit and its bit of
        /// `0x62`, then writes the duty - as the template does.
        #[test]
        fn an_output_is_taken_over_as_the_template_takes_it() {
            let chip = Winbond::hg();
            let saved = save(&chip, W83667HG, 0).expect("save");
            assert_eq!(saved.kind(), Some(WINBOND_STATE_KIND));

            apply(&chip, &saved, 0, 0xC0, None).expect("apply");
            assert_eq!(
                *chip.writes.borrow(),
                vec![
                    (MODE, 0b0001_0001),
                    (SMART_FAN_4, 0b0110_0001),
                    (TERTIARY, 0b0010_0001),
                    (DUTIES[0], 0xC0),
                ]
            );
        }

        /// `0x04` holds two outputs' fields: handing one back puts back its
        /// field and leaves the other's, still taken over, alone - and the
        /// same in `0x7C`.
        #[test]
        fn handing_back_one_output_leaves_another_s_field_alone() {
            let chip = Winbond::hg();
            let first = save(&chip, W83667HG, 0).expect("save");
            let second = save(&chip, W83667HG, 1).expect("save");
            apply(&chip, &first, 0, 0x80, None).expect("apply");
            apply(&chip, &second, 1, 0x90, None).expect("apply");
            assert_eq!(chip.value(MODE), 0b0000_0001);

            restore(&chip, &first).expect("restore");
            assert_eq!(chip.value(MODE), 0b0000_1101, "output 1 stays manual");
            assert_eq!(chip.value(SMART_FAN_4), 0b0101_0001);
            assert_eq!(chip.value(TERTIARY), 0b0011_0001);
            assert_eq!(chip.value(DUTIES[1]), 0x90, "and keeps its duty");
        }

        /// The second output taken over changes `0x04`, which the
        /// first shares - and that is this run's own write, not somebody
        /// else's. The first is written on as before.
        #[test]
        fn a_sibling_taken_over_is_not_somebody_else_writing() {
            let chip = Winbond::hg();
            let first = save(&chip, W83667HG, 0).expect("save");
            let second = save(&chip, W83667HG, 1).expect("save");
            let ours = apply(&chip, &first, 0, 0x80, None).expect("apply").ours;
            apply(&chip, &second, 1, 0x90, None).expect("apply");

            let again = apply(&chip, &first, 0, 0x80, Some(ours)).expect("again");
            assert_eq!(again.displaced, None);
        }

        /// The same for a sibling handed back: its field goes back, the
        /// output still driven has been written by nobody else.
        #[test]
        fn a_sibling_handed_back_is_not_somebody_else_writing() {
            let chip = Winbond::hg();
            let first = save(&chip, W83667HG, 0).expect("save");
            let second = save(&chip, W83667HG, 1).expect("save");
            apply(&chip, &first, 0, 0x80, None).expect("apply");
            let ours = apply(&chip, &second, 1, 0x90, None).expect("apply").ours;
            restore(&chip, &first).expect("restore");

            let again = apply(&chip, &second, 1, 0x90, Some(ours)).expect("again");
            assert_eq!(again.displaced, None);
        }

        /// What is still noticed: another program setting the output's own
        /// field back to the board's regulation - and what it found is
        /// reported whole.
        #[test]
        fn a_foreign_write_to_the_own_field_is_still_noticed() {
            let chip = Winbond::hg();
            let first = save(&chip, W83667HG, 0).expect("save");
            let ours = apply(&chip, &first, 0, 0x80, None).expect("apply").ours;
            let foreign = chip.value(MODE) | 0b0000_0100;
            chip.registers.borrow_mut().insert(MODE, foreign);

            let again = apply(&chip, &first, 0, 0x80, Some(ours)).expect("again");
            let found = again.displaced.expect("noticed");
            assert_eq!(found.mode, foreign);
        }

        /// After waking: both hand-backs failed, so `0x04` holds both
        /// fields in manual. The first output's own bits are what this run
        /// wrote - it is still this run's, and its saved original is kept.
        #[test]
        fn a_failed_hand_back_beside_a_sibling_is_still_ours_on_waking() {
            let chip = Winbond::hg();
            let first = save(&chip, W83667HG, 0).expect("save");
            let second = save(&chip, W83667HG, 1).expect("save");
            let ours = apply(&chip, &first, 0, 0x80, None).expect("apply").ours;
            apply(&chip, &second, 1, 0x90, None).expect("apply");

            assert_eq!(
                look_again(&chip, &first, Some(ours)).expect("look"),
                Afterwards::StillOurs
            );
        }

        /// Every output taken over and given back: every byte as it was.
        #[test]
        fn handing_every_output_back_puts_every_byte_back() {
            let chip = Winbond::hg();
            let before = chip.registers.borrow().clone();
            let saved: Vec<SavedState> = (0..3)
                .map(|index| save(&chip, W83667HG, index).expect("save"))
                .collect();
            for (index, state) in saved.iter().enumerate() {
                apply(&chip, state, index, 0xFF, None).expect("apply");
            }
            for state in &saved {
                restore(&chip, state).expect("restore");
            }
            // The duties are the board's again, which is what it drives.
            let mut after = chip.registers.borrow().clone();
            for duty in DUTIES {
                after.insert(duty, before[&duty]);
            }
            assert_eq!(after, before);
            assert_eq!(chip.value(DUTIES[0]), 0x33, "the board drives again");
        }

        /// An output saved and never taken over is not written back.
        #[test]
        fn an_output_never_taken_is_not_written_back() {
            let chip = Winbond::hg();
            let saved = save(&chip, W83667HG, 2).expect("save");
            chip.registers.borrow_mut().insert(DUTIES[2], 0x70);
            restore(&chip, &saved).expect("restore");
            assert!(chip.writes.borrow().is_empty());
        }

        /// The W83627HF's outputs have no mode: the duty alone is written,
        /// and the duty alone goes back.
        #[test]
        fn an_output_without_a_mode_is_its_duty() {
            let chip = Winbond::hf();
            let saved = save(&chip, W83627HF, 1).expect("save");
            assert_eq!(saved.registers(), &[(0x5B, 0x90)]);

            apply(&chip, &saved, 1, 0xC0, None).expect("apply");
            assert_eq!(*chip.writes.borrow(), vec![(0x5B, 0xC0)]);

            restore(&chip, &saved).expect("restore");
            assert_eq!(chip.value(0x5B), 0x90);
            assert_eq!(chip.value(0x5A), 0x80, "the other output untouched");
        }

        /// A W83627THF's duty keeps its reserved low bits when it is
        /// written, and they come back with the byte.
        #[test]
        fn the_thf_keeps_its_reserved_bits() {
            let chip = Winbond::thf();
            let saved = save(&chip, W83627THF, 0).expect("save");
            apply(&chip, &saved, 0, 0xC3, None).expect("apply");
            assert_eq!(chip.value(DUTIES[0]), 0xCA);

            restore(&chip, &saved).expect("restore");
            assert_eq!(chip.value(DUTIES[0]), 0x4A);
        }

        /// The W83687THF is written with the THF's registers, the duty a
        /// whole byte.
        #[test]
        fn the_687thf_writes_its_whole_duty() {
            assert_eq!(state_kind(W83687THF), Some(WINBOND_STATE_KIND));
            let chip = Winbond::thf();
            let saved = save(&chip, W83687THF, 0).expect("save");
            apply(&chip, &saved, 0, 0xC3, None).expect("apply");
            assert_eq!(chip.value(DUTIES[0]), 0xC3);

            restore(&chip, &saved).expect("restore");
            assert_eq!(chip.value(DUTIES[0]), 0x4A);
        }

        /// A Winbond state comes back only as the Winbond map saves it.
        #[test]
        fn a_persisted_winbond_state_keeps_its_shape() {
            let chip = Winbond::hg();
            let saved = save(&chip, W83667HG, 1).expect("save");
            let back = SavedState::from_persisted(W83667HG, 1, saved.registers().to_vec())
                .expect("accepted");
            assert_eq!(back, saved);
            assert_eq!(
                SavedState::from_persisted(W83667HG, 1, vec![(MODE, 0), (DUTIES[1], 0)]),
                Err(TakeoverError::Foreign { index: 1 })
            );
        }
    }

    /// The Fintek map (ADR-0173), on constructed registers.
    mod fintek_outputs {
        use super::*;

        const F71882: u16 = 0x0541;
        const F71858: u16 = 0x0507;
        const F71811: u16 = 0x1118;

        const ENABLE: u16 = 0x96;
        const DUTIES: [u16; 4] = [0xA3, 0xB3, 0xC3, 0xD3];
        const TARGETS: [u16; 4] = [0xA2, 0xB2, 0xC2, 0xD2];

        /// A chip that behaves the way the family's map says: an output whose
        /// manual bit is clear is the board's, and so is its duty register;
        /// in speed mode that register is the low byte of a speed target.
        struct Fintek {
            registers: RefCell<HashMap<u16, u8>>,
            writes: RefCell<Vec<(u16, u8)>>,
        }

        impl Fintek {
            /// Four outputs: automatic PWM, automatic speed, manual speed and
            /// manual PWM - `0b11_10_00_01` in `0x96`.
            fn f71882() -> Self {
                let mut registers = HashMap::from([(ENABLE, 0b1110_0001)]);
                for (index, (&duty, &target)) in DUTIES.iter().zip(&TARGETS).enumerate() {
                    registers.insert(duty, 0x40 + u8::try_from(index).unwrap_or(0));
                    registers.insert(target, 0x05);
                }
                Self {
                    registers: RefCell::new(registers),
                    writes: RefCell::new(Vec::new()),
                }
            }

            fn value(&self, address: u16) -> u8 {
                self.registers.borrow().get(&address).copied().unwrap_or(0)
            }

            fn settle(&self) {
                let enable = self.value(ENABLE);
                for (index, &duty) in DUTIES.iter().enumerate() {
                    if enable & (0b10 << (2 * index)) == 0 {
                        self.registers.borrow_mut().insert(duty, 0x33);
                    }
                }
            }
        }

        impl RegisterAccess for Fintek {
            fn byte(&self, address: u16) -> Option<u8> {
                self.registers.borrow().get(&address).copied()
            }
        }

        impl RegisterWrite for Fintek {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                self.writes.borrow_mut().push((address, value));
                self.registers.borrow_mut().insert(address, value);
                self.settle();
                Ok(())
            }
        }

        /// Taking over sets the output's two bits - manual, PWM - and keeps
        /// the others', then writes the duty.
        #[test]
        fn an_output_is_taken_over_in_manual_pwm_mode() {
            let chip = Fintek::f71882();
            let saved = save(&chip, F71882, 1).expect("save");
            assert_eq!(saved.kind(), Some(FINTEK_STATE_KIND));

            apply(&chip, &saved, 1, 0xC0, None).expect("apply");
            assert_eq!(
                *chip.writes.borrow(),
                vec![(ENABLE, 0b1110_1101), (DUTIES[1], 0xC0)]
            );
        }

        /// An output in speed mode comes back in speed mode, its target's low
        /// byte as it was - and the other outputs' bits of `0x96` stay.
        #[test]
        fn an_output_in_speed_mode_comes_back_in_speed_mode() {
            let chip = Fintek::f71882();
            let first = save(&chip, F71882, 2).expect("save");
            let second = save(&chip, F71882, 0).expect("save");
            apply(&chip, &first, 2, 0x90, None).expect("apply");
            apply(&chip, &second, 0, 0xA0, None).expect("apply");
            assert_eq!(chip.value(ENABLE), 0b1111_0011);

            restore(&chip, &first).expect("restore");
            assert_eq!(chip.value(ENABLE), 0b1110_0011, "output 0 stays manual");
            assert_eq!(chip.value(DUTIES[2]), 0x42, "the target's low byte");
            assert_eq!(chip.value(DUTIES[0]), 0xA0);
            assert_eq!(chip.value(TARGETS[2]), 0x05, "its high byte untouched");
        }

        /// On `0x96`, a sibling taken over moves bits the first output
        /// shares the register with, and nobody else has written.
        #[test]
        fn a_sibling_taken_over_is_not_somebody_else_writing() {
            let chip = Fintek::f71882();
            let first = save(&chip, F71882, 0).expect("save");
            let second = save(&chip, F71882, 1).expect("save");
            let ours = apply(&chip, &first, 0, 0xA0, None).expect("apply").ours;
            apply(&chip, &second, 1, 0xB0, None).expect("apply");
            assert_ne!(chip.value(ENABLE), ours.mode, "the shared byte moved");

            let again = apply(&chip, &first, 0, 0xA0, Some(ours)).expect("again");
            assert_eq!(again.displaced, None);
        }

        /// Every output taken over and given back: every byte as it was,
        /// the duties of the outputs the board regulates being the board's.
        #[test]
        fn handing_every_output_back_puts_every_byte_back() {
            let chip = Fintek::f71882();
            let before = chip.registers.borrow().clone();
            let saved: Vec<SavedState> = (0..4)
                .map(|index| save(&chip, F71882, index).expect("save"))
                .collect();
            for (index, state) in saved.iter().enumerate() {
                apply(&chip, state, index, 0xFF, None).expect("apply");
            }
            for state in saved.iter().rev() {
                restore(&chip, state).expect("restore");
            }
            let mut after = chip.registers.borrow().clone();
            for duty in &DUTIES[..2] {
                after.insert(*duty, before[duty]);
            }
            assert_eq!(after, before);
        }

        /// An output saved and never taken over is not written back.
        #[test]
        fn an_output_never_taken_is_not_written_back() {
            let chip = Fintek::f71882();
            let saved = save(&chip, F71882, 0).expect("save");
            restore(&chip, &saved).expect("restore");
            assert!(chip.writes.borrow().is_empty());
        }

        /// The F71858 has no manual PWM mode, and the F71811 is described by
        /// the template alone: neither is written.
        #[test]
        fn the_f71858_and_the_f71811_have_no_map() {
            assert_eq!(state_kind(F71858), None);
            assert_eq!(state_kind(F71811), None);
            assert_eq!(state_kind(F71882), Some(FINTEK_STATE_KIND));
        }
    }

    /// The newer Nuvoton chips (ADR-0173), on constructed registers:
    /// an NCT6798D, with seven outputs, and the chips that offer five.
    mod newer_outputs {
        use super::*;

        const NCT6796D: u16 = 0xD423;
        const NCT6797D: u16 = 0xD451;
        const NCT6798D: u16 = 0xD42B;
        const NCT6701D: u16 = 0xD806;

        const MODES: [u16; 7] = [0x102, 0x202, 0x302, 0x802, 0x902, 0xA02, 0xB02];
        const DUTIES: [u16; 7] = [0x109, 0x209, 0x309, 0x809, 0x909, 0xA09, 0xB09];
        const REPORTS: [u16; 7] = [0x001, 0x003, 0x011, 0x013, 0x015, 0xA09, 0xB09];
        const DC: u16 = 0x004;

        /// A chip that behaves the way the map says: while an output's mode
        /// field is not manual the board regulates it, owns its duty register
        /// and reports its own duty; in manual it reports the duty written.
        /// The sixth and seventh report where they are written.
        struct Newer {
            registers: RefCell<HashMap<u16, u8>>,
            writes: RefCell<Vec<(u16, u8)>>,
            board: [u8; 7],
        }

        impl Newer {
            /// Seven outputs under the board's Smart Fan IV, each at a duty of
            /// its own, the mode registers' low bits a tolerance that has to
            /// survive, the DC/PWM register with a bit of its own set.
            fn under_board_control() -> Self {
                let board = [0x40, 0x48, 0x50, 0x58, 0x60, 0x68, 0x70];
                let mut registers = HashMap::from([(DC, 0b0000_0010)]);
                for (index, &mode) in MODES.iter().enumerate() {
                    registers.insert(mode, 0x43);
                    registers.insert(DUTIES[index], board[index]);
                    registers.insert(REPORTS[index], board[index]);
                }
                Self {
                    registers: RefCell::new(registers),
                    writes: RefCell::new(Vec::new()),
                    board,
                }
            }

            fn value(&self, address: u16) -> u8 {
                self.registers.borrow().get(&address).copied().unwrap_or(0)
            }

            fn settle(&self) {
                for (index, &mode) in MODES.iter().enumerate() {
                    let manual = self.value(mode) & MODE_FIELD == 0;
                    let duty = if manual {
                        self.value(DUTIES[index])
                    } else {
                        self.board[index]
                    };
                    let mut registers = self.registers.borrow_mut();
                    registers.insert(DUTIES[index], duty);
                    registers.insert(REPORTS[index], duty);
                }
            }
        }

        impl RegisterAccess for Newer {
            fn byte(&self, address: u16) -> Option<u8> {
                self.registers.borrow().get(&address).copied()
            }
        }

        impl RegisterWrite for Newer {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                self.writes.borrow_mut().push((address, value));
                self.registers.borrow_mut().insert(address, value);
                self.settle();
                Ok(())
            }
        }

        /// The seventh output is taken over as the group's are: the mode
        /// field cleared and the rest of the register kept, then the duty.
        #[test]
        fn the_seventh_output_is_taken_over_as_the_group_s_are() {
            let chip = Newer::under_board_control();
            let saved = save(&chip, NCT6798D, 6).expect("save");
            assert_eq!(saved.kind(), Some(STATE_KIND));
            assert_eq!(saved.registers(), &[(0xB02, 0x43), (0xB09, 0x70)]);

            let applied = apply(&chip, &saved, 6, 0xC0, None).expect("apply");
            assert_eq!(*chip.writes.borrow(), vec![(0xB02, 0x03), (0xB09, 0xC0)]);
            assert_eq!(chip.value(0xB09), 0xC0, "it reports driving it");
            assert_eq!(
                applied.ours,
                Written {
                    mode: 0x03,
                    duty: 0xC0
                }
            );
        }

        /// Every output taken over and given back: every saved byte home,
        /// the board regulating again, the DC/PWM register never written.
        #[test]
        fn handing_every_output_back_puts_every_byte_back() {
            let chip = Newer::under_board_control();
            let before = chip.registers.borrow().clone();
            let saved: Vec<SavedState> = (0..7)
                .map(|index| save(&chip, NCT6798D, index).expect("save"))
                .collect();
            for (index, state) in saved.iter().enumerate() {
                apply(&chip, state, index, 0xFF, None).expect("apply");
                assert_eq!(chip.value(REPORTS[index]), 0xFF, "output {index} driven");
            }
            for state in saved.iter().rev() {
                restore(&chip, state).expect("restore");
            }
            for state in &saved {
                for &(address, value) in state.registers() {
                    assert_eq!(chip.value(address), value, "0x{address:04X}");
                }
                assert_eq!(as_found(&chip, state), Ok(true));
            }
            assert_eq!(*chip.registers.borrow(), before);
            assert!(
                chip.writes
                    .borrow()
                    .iter()
                    .all(|(address, _)| *address != DC),
                "the DC/PWM register is saved and never written"
            );
        }

        /// The duty goes back before the mode, on the seventh as on the first.
        #[test]
        fn the_duty_goes_back_before_the_mode() {
            let chip = Newer::under_board_control();
            let saved = save(&chip, NCT6798D, 6).expect("save");
            apply(&chip, &saved, 6, 0x90, None).expect("apply");
            chip.writes.borrow_mut().clear();

            restore(&chip, &saved).expect("restore");
            assert_eq!(*chip.writes.borrow(), vec![(0xB09, 0x70), (0xB02, 0x43)]);
        }

        /// An output saved and never taken over is not written back.
        #[test]
        fn an_output_never_taken_is_not_written_back() {
            let chip = Newer::under_board_control();
            let saved = save(&chip, NCT6798D, 3).expect("save");
            restore(&chip, &saved).expect("restore");
            assert!(chip.writes.borrow().is_empty());
        }

        /// The outputs whose registers are not settled are not offered:
        /// nothing is saved, so nothing can be written.
        #[test]
        fn an_output_whose_registers_are_not_settled_is_refused() {
            let chip = Newer::under_board_control();
            for (id, first_refused) in [(NCT6796D, 5), (NCT6701D, 5), (NCT6797D, 7)] {
                assert_eq!(
                    save(&chip, id, first_refused),
                    Err(TakeoverError::NoSuchOutput {
                        index: first_refused
                    }),
                    "0x{id:04X}"
                );
                assert!(save(&chip, id, first_refused - 1).is_ok(), "0x{id:04X}");
            }
            assert_eq!(state_kind(NCT6796D), Some(STATE_KIND));
        }

        /// A newer chip's state has the group's shape: the first output's
        /// saved registers are an NCT6791D's, and a persisted state comes
        /// back only as saved.
        #[test]
        fn a_newer_chip_s_state_has_the_group_s_shape() {
            let chip = Newer::under_board_control();
            let newer = save(&chip, NCT6798D, 0).expect("save");
            let group = save(&chip, NCT, 0).expect("save");
            assert_eq!(newer.registers(), group.registers());
            assert_eq!(newer.kind(), group.kind());

            let seventh = save(&chip, NCT6798D, 6).expect("save");
            let back = SavedState::from_persisted(NCT6798D, 6, seventh.registers().to_vec())
                .expect("accepted");
            assert_eq!(back, seventh);
            assert_eq!(
                SavedState::from_persisted(NCT6798D, 6, newer.registers().to_vec()),
                Err(TakeoverError::Foreign { index: 6 })
            );
        }
    }

    /// The chips behind an EC window (ADR-0173), on constructed
    /// registers.
    mod ec_outputs {
        use super::*;

        const NCT6687D: u16 = 0xD592;
        const MANUAL: u16 = 0xA00;
        const REQUEST: u16 = 0xA01;
        const WRITE: [u16; 2] = [0xA28, 0xA29];
        const REPORTED: [u16; 2] = [0x160, 0x161];

        /// An EC that takes a change on only when its request closes: until
        /// then the outputs report what they did. An output whose bit of
        /// `0xA00` is clear is the board's, at the board's duty.
        struct Ec {
            registers: RefCell<HashMap<u16, u8>>,
            writes: RefCell<Vec<(u16, u8)>>,
            /// A register whose writes are refused, as a busy window refuses.
            refusing: Option<u16>,
        }

        impl Ec {
            /// Two outputs under the board at 0x50 and 0x60; another bit of
            /// `0xA00` set that belongs to an output not taken here.
            fn under_board_control() -> Self {
                Self {
                    registers: RefCell::new(HashMap::from([
                        (MANUAL, 0b1000_0000),
                        (REQUEST, 0x00),
                        (WRITE[0], 0x30),
                        (WRITE[1], 0x30),
                        (REPORTED[0], 0x50),
                        (REPORTED[1], 0x60),
                    ])),
                    writes: RefCell::new(Vec::new()),
                    refusing: None,
                }
            }

            fn value(&self, address: u16) -> u8 {
                self.registers.borrow().get(&address).copied().unwrap_or(0)
            }

            /// What closing the request does: each output by hand reports
            /// its written duty, each other the board's.
            fn take_on(&self) {
                let manual = self.value(MANUAL);
                for index in 0..2 {
                    let reported = if manual & (1 << index) != 0 {
                        self.value(WRITE[index])
                    } else {
                        [0x50, 0x60][index]
                    };
                    self.registers
                        .borrow_mut()
                        .insert(REPORTED[index], reported);
                }
            }
        }

        impl RegisterAccess for Ec {
            fn byte(&self, address: u16) -> Option<u8> {
                self.registers.borrow().get(&address).copied()
            }
        }

        impl RegisterWrite for Ec {
            fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
                if self.refusing == Some(address) {
                    return Err(HwError::Denied("refused".to_owned()));
                }
                self.writes.borrow_mut().push((address, value));
                self.registers.borrow_mut().insert(address, value);
                if address == REQUEST && value == 0x40 {
                    self.take_on();
                }
                Ok(())
            }
        }

        /// A write inside the request that fails still closes it - a
        /// request left open is a chip that takes nothing on any more.
        #[test]
        fn a_failed_write_inside_the_request_still_closes_it() {
            let chip = Ec {
                refusing: Some(MANUAL),
                ..Ec::under_board_control()
            };
            let saved = save(&chip, NCT6687D, 1).expect("save");

            assert_eq!(
                apply(&chip, &saved, 1, 0xC0, None),
                Err(TakeoverError::Unwritable {
                    register: MANUAL,
                    cause: "refused".to_owned()
                }),
                "said as the write it was"
            );
            assert_eq!(
                *chip.writes.borrow(),
                vec![(REQUEST, 0x80), (REQUEST, 0x40)],
                "opened, nothing past the refusal, closed"
            );
        }

        /// Taking over is one request: open, the output's bit, the duty,
        /// close - and the output reports the duty once it is closed.
        #[test]
        fn an_output_is_taken_over_inside_one_request() {
            let chip = Ec::under_board_control();
            let saved = save(&chip, NCT6687D, 1).expect("save");
            assert_eq!(saved.kind(), Some(EC_STATE_KIND));

            apply(&chip, &saved, 1, 0xC0, None).expect("apply");
            assert_eq!(
                *chip.writes.borrow(),
                vec![
                    (REQUEST, 0x80),
                    (MANUAL, 0b1000_0010),
                    (WRITE[1], 0xC0),
                    (REQUEST, 0x40),
                ]
            );
            assert_eq!(chip.value(REPORTED[1]), 0xC0);
        }

        /// The same duty again writes nothing: a request of 100 ms every
        /// cycle would be a cycle spent waiting.
        #[test]
        fn the_same_duty_again_writes_nothing() {
            let chip = Ec::under_board_control();
            let saved = save(&chip, NCT6687D, 0).expect("save");
            let first = apply(&chip, &saved, 0, 0xA0, None).expect("apply");
            chip.writes.borrow_mut().clear();

            let again = apply(&chip, &saved, 0, 0xA0, Some(first.ours)).expect("again");
            assert!(chip.writes.borrow().is_empty());
            assert_eq!(again.displaced, None);

            apply(&chip, &saved, 0, 0xB0, Some(first.ours)).expect("another");
            assert_eq!(chip.writes.borrow().len(), 3, "open, duty, close");
        }

        /// On `0xA00`, the other output, taken over in a request of its
        /// own, sets its bit of the register both share. The first one's next
        /// write is neither a foreign write nor a request.
        #[test]
        fn a_sibling_taken_over_alone_is_not_somebody_else_writing() {
            let chip = Ec::under_board_control();
            let first = save(&chip, NCT6687D, 0).expect("save");
            let second = save(&chip, NCT6687D, 1).expect("save");
            let ours = apply(&chip, &first, 0, 0xA0, None).expect("apply").ours;
            apply(&chip, &second, 1, 0xB0, None).expect("apply");
            assert_ne!(chip.value(MANUAL), ours.mode, "the shared byte moved");
            chip.writes.borrow_mut().clear();

            let again = apply(&chip, &first, 0, 0xA0, Some(ours)).expect("again");
            assert_eq!(again.displaced, None);
            assert!(chip.writes.borrow().is_empty(), "no request at all");
        }

        /// Given back in one request: the duty and the output's own bit,
        /// another output's bit left as it is.
        #[test]
        fn handing_back_puts_the_duty_and_the_bit_back_in_one_request() {
            let chip = Ec::under_board_control();
            let first = save(&chip, NCT6687D, 0).expect("save");
            let second = save(&chip, NCT6687D, 1).expect("save");
            apply(&chip, &first, 0, 0xA0, None).expect("apply");
            apply(&chip, &second, 1, 0xB0, None).expect("apply");
            assert_eq!(chip.value(MANUAL), 0b1000_0011);
            chip.writes.borrow_mut().clear();

            restore(&chip, &first).expect("restore");
            assert_eq!(
                *chip.writes.borrow(),
                vec![
                    (REQUEST, 0x80),
                    (WRITE[0], 0x30),
                    (MANUAL, 0b1000_0010),
                    (REQUEST, 0x40),
                ]
            );
            assert_eq!(chip.value(REPORTED[0]), 0x50, "the board's again");
            assert_eq!(chip.value(REPORTED[1]), 0xB0, "output 1 still driven");
            assert_eq!(as_found(&chip, &first), Ok(true));
        }

        /// ADR-0199: two outputs taken over in one request - opened and
        /// closed once, the mode register written once with both bits.
        #[test]
        fn two_outputs_are_taken_over_in_one_request() {
            let chip = Ec::under_board_control();
            let first = save(&chip, NCT6687D, 0).expect("save");
            let second = save(&chip, NCT6687D, 1).expect("save");

            let answers = apply_all(
                &chip,
                &[
                    Wanted {
                        saved: &first,
                        index: 0,
                        duty: 0xA0,
                        ours: None,
                    },
                    Wanted {
                        saved: &second,
                        index: 1,
                        duty: 0xB0,
                        ours: None,
                    },
                ],
            );

            assert!(answers.iter().all(Result::is_ok), "{answers:?}");
            assert_eq!(
                *chip.writes.borrow(),
                vec![
                    (REQUEST, 0x80),
                    (MANUAL, 0b1000_0011),
                    (WRITE[0], 0xA0),
                    (WRITE[1], 0xB0),
                    (REQUEST, 0x40),
                ]
            );
            assert_eq!(chip.value(REPORTED[0]), 0xA0);
            assert_eq!(chip.value(REPORTED[1]), 0xB0);
        }

        /// The same again writes nothing, and one changed duty is one
        /// request with that duty alone.
        #[test]
        fn only_what_changed_goes_into_the_request() {
            let chip = Ec::under_board_control();
            let first = save(&chip, NCT6687D, 0).expect("save");
            let second = save(&chip, NCT6687D, 1).expect("save");
            let wanted = |duties: [u8; 2], ours: [Option<Written>; 2]| {
                [
                    Wanted {
                        saved: &first,
                        index: 0,
                        duty: duties[0],
                        ours: ours[0],
                    },
                    Wanted {
                        saved: &second,
                        index: 1,
                        duty: duties[1],
                        ours: ours[1],
                    },
                ]
            };
            let taken = apply_all(&chip, &wanted([0xA0, 0xB0], [None, None]));
            let ours = [
                taken[0].clone().expect("first").ours,
                taken[1].clone().expect("second").ours,
            ];
            chip.writes.borrow_mut().clear();

            let again = apply_all(&chip, &wanted([0xA0, 0xB0], ours.map(Some)));
            assert!(again.iter().all(Result::is_ok), "{again:?}");
            assert!(chip.writes.borrow().is_empty(), "no request at all");

            let moved = apply_all(&chip, &wanted([0xA0, 0xC0], ours.map(Some)));
            assert!(moved.iter().all(Result::is_ok), "{moved:?}");
            assert_eq!(
                *chip.writes.borrow(),
                vec![(REQUEST, 0x80), (WRITE[1], 0xC0), (REQUEST, 0x40)]
            );
        }

        /// A write that fails closes the request all the same, and fails
        /// every output of it: each is tried again on the next pass.
        #[test]
        fn a_failed_write_fails_every_output_of_the_request_and_closes_it() {
            let chip = Ec {
                refusing: Some(WRITE[1]),
                ..Ec::under_board_control()
            };
            let first = save(&chip, NCT6687D, 0).expect("save");
            let second = save(&chip, NCT6687D, 1).expect("save");

            let answers = apply_all(
                &chip,
                &[
                    Wanted {
                        saved: &first,
                        index: 0,
                        duty: 0xA0,
                        ours: None,
                    },
                    Wanted {
                        saved: &second,
                        index: 1,
                        duty: 0xB0,
                        ours: None,
                    },
                ],
            );

            assert!(answers.iter().all(Result::is_err), "{answers:?}");
            assert_eq!(
                chip.writes.borrow().last(),
                Some(&(REQUEST, 0x40)),
                "closed"
            );
        }

        /// Two outputs given back in one request, each bit of the shared
        /// mode register put back, the other output's bit left alone.
        #[test]
        fn two_outputs_are_handed_back_in_one_request() {
            let chip = Ec::under_board_control();
            let first = save(&chip, NCT6687D, 0).expect("save");
            let second = save(&chip, NCT6687D, 1).expect("save");
            apply(&chip, &first, 0, 0xA0, None).expect("apply");
            apply(&chip, &second, 1, 0xB0, None).expect("apply");
            chip.writes.borrow_mut().clear();

            let answers = restore_all(&chip, &[&first, &second]);

            assert!(answers.iter().all(Result::is_ok), "{answers:?}");
            assert_eq!(
                *chip.writes.borrow(),
                vec![
                    (REQUEST, 0x80),
                    (WRITE[0], 0x30),
                    (MANUAL, 0b1000_0000),
                    (WRITE[1], 0x30),
                    (REQUEST, 0x40),
                ]
            );
            assert_eq!(chip.value(REPORTED[0]), 0x50, "the board's again");
            assert_eq!(chip.value(REPORTED[1]), 0x60, "the board's again");
        }

        /// An output saved and never taken over is not written back.
        #[test]
        fn an_output_never_taken_is_not_written_back() {
            let chip = Ec::under_board_control();
            let saved = save(&chip, NCT6687D, 0).expect("save");
            restore(&chip, &saved).expect("restore");
            assert!(chip.writes.borrow().is_empty());
        }
    }
}
