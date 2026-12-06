Status: Valid | Updated: 2026-12-04

# Porting checklist (chip or board from LHM)

1. Identify the source: file(s) in LHM, note the commit hash.
2. Check the register facts against the chip's datasheet or a register dump; where they differ from LHM, say which way the code goes and why.
3. Create the Rust file with MPL-2.0 header and source reference (file, commit).
4. Implement reading only; record a register dump and file it as a fixture.
5. Write a detection test against the fixture.
6. Implement the write path – mandatory with:
   - saving the original state before the first write
   - a `restore()` implementation that restores auto mode
   - a test that `restore()` re-establishes the original after every write path
7. Check on real hardware: set the fan, watch the speed, `restore()`, watch the speed.
8. Update the entry in `01-requirements/hardware-matrix.md`. For a mainboard chip the row of `user-guide/compatibility.md` is generated - see "Levels" below; every other row of that list is kept by hand.

## Levels

A mainboard chip's level is its register family's row of `LEVELS` in `crates/hwcockpit-hw/src/motherboard/superio.rs` (ADR-0290). A family is raised by changing its row together with its evidence, never the one without the other:

- **To `ReadVerified`:** the row names a recording of registers in `docs/03-hardware/register-dumps/`, a test of the crate reads that file through `include_str!`, and the row's comment says what the readings were held against - a second source, not the crate's own readings alone.
- **To `WriteVerified`, and writing to `Proven`:** the row also names the record of a proof run, a file whose name begins `write-proof-`.

The test `every_level_names_the_recordings_it_rests_on` fails where a row claims more than it names. After the row, run `.\scripts\generate-compatibility.ps1`, which writes the family's row of the compatibility list; `.\scripts\test.ps1` fails where the list lags behind.
