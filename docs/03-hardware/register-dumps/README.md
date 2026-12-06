# Register dumps

Recordings of real machines: fixtures for tests, and the evidence the levels in `docs/01-requirements/hardware-matrix.md` name. The level of a mainboard chip's family names its recordings by file name (`LEVELS` in `crates/hwcockpit-hw/src/motherboard/superio.rs`, ADR-0290): a file named there is not renamed or removed without its row.

## What goes in

Text files, as the tools wrote them. No serial numbers, MAC addresses, UUIDs, host names, user names or paths of a profile: a file is looked through for them before it is committed, whatever the tool that wrote it already left out (`AGENTS.md`, section "Language").

A machine is named by its board or its part in the file name, never by whose it is.

## File names

`<kind>-<what>-<date>.txt`, lower case, the date as `YYYY-MM-DD`. Where the kind is a chip, `<what>` is the board.

| Begins with | Holds | Written by |
|---|---|---|
| a chip's name (`nct6779d-`, `it8688e-`) | the hardware report of a machine: detection, the chip's register block, the readings made of it and the register map | `hwcockpitd --diagnose` |
| `write-proof-`, `proof-` | the record of a write proof or a proof run: what was saved, written, read back and measured | the hardware test of the first write (`docs/03-hardware/first-write-enable.md`), **Prove writing** |
| `smbios-` | the firmware's tables, without the system's UUID and with serial numbers replaced | `crates/hwcockpit-hw/examples/capture-smbios.rs` |
| `cpu-`, `rapl-`, `smu-`, `effective-clock-`, `load-`, `mchbar-`, `spd-` | one section of the detailed report: a processor's registers, its energy counters, the SMU's table, the memory controller, the modules' bus | `hwcockpitd --diagnose --measure` and the probes |
| `detailed-` | a whole detailed report | `hwcockpitd --diagnose --measure` |
| `nvapi-`, `perfdata-` | what a graphics card's driver answered | the NVAPI probes |
| `aquaero-`, `asus-fan-` | a device's reports, a notebook firmware's answers | the probe of that device |

## The register block

Every chip's block has one layout, whichever chip and whichever tool (`RegisterDump::to_text` in `crates/hwcockpit-hw/src/motherboard/hwm.rs`):

```
        00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F

 0000   19 10 00 00 DF FF 08 20 FF 98 48 40 80 03 B6 FF
 0010   FE FF FF 77 C0 D0 C0 C0 03 02 FF FF FF FF 19 19
```

A row is one space, the address of its first byte as four hexadecimal digits, and sixteen bytes; a byte that did not answer is `??`. A banked chip's address carries the bank in its upper byte. The tests that read a file take the rows by this shape and ignore every other line, so a report can be kept whole.

## Which files a test reads

A file here is evidence either way; only a file a test reads guards against a regression. On 2026-12-04 tests read the reports of the NCT6791D, the NCT6779D and the IT8688E, the Aquaero's report, the SMBIOS tables, the NVAPI cooler answers of the GT 1030 and the GTX 1650, the GTX 1650's limits, and parts of the Core Ultra 7 155H's detailed report (search the crates for `register-dumps/`). The processors' registers, the energy counters, the SMU's table, the modules' bus and the notebook's fan answers are read by no test yet. Nor is the write proof of the NCT6779D: a test holds that the file is there, because the family's level names it (`every_level_names_the_recordings_it_rests_on` in `superio.rs`), and none reads what it says.

## A report sent in

`CONTRIBUTING.md` says what is asked for and what happens with it; `docs/07-operations/support.md` how a report is turned into a fixture.
