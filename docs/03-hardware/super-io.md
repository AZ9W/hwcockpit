Status: Draft | Updated: 2026-12-05

# Super I/O

The Super I/O chip sits on the LPC bus and drives the fans on desktop mainboards. It is the project's most important hardware source.

## Access path

The chip is addressed through an **index/data port pair**: a write selects a register, the following read returns its content. This state belongs to the whole system, not to one process – that is why every access runs under the system-wide lock `Global\Access_ISABUS.HTP.Method` (`crates/hwcockpit-hw/src/motherboard/bus_lock.rs`). An access without it will sooner or later read a register another process selected, without noticing.

There are two possible slots: `0x2E/0x2F` and `0x4E/0x4F`. Both are checked.

### Configuration space

For the chip ID, configuration mode has to be entered:

| Step | Access |
|---|---|
| Entry | `0x87` twice to the index port |
| ID | read register `0x20` (ID) and `0x21` (revision) |
| Select logical device | `0x0B` into register `0x07` (hardware monitor) |
| Base address | read register `0x60` as a 16-bit value |
| Exit | `0xAA` to the index port |

ITE uses a **different entry sequence**: `0x87`, `0x01`, `0x55` and then `0x55` (slot `0x2E`) or `0xAA` (slot `0x4E`). The exit is different too – `0x02` into register `0x02` – and is skipped on the second slot, because exactly that puts an IT8792E into a state in which it reports a wrong ID. LHM does it the same way.

**It is entered on detection, not on every read**. After detection the PawnIO module still has to learn which ports it may unlock (`ioctl_find_bars`, in configuration mode). The module remembers slot and ports until a slot is chosen anew; HardwareCockpit therefore sets it up once per slot and only again after a new detection (wake-up, rescan). Until 2026-10-03 this happened in every read cycle – on ITE too, where repeated entering is exactly what disturbs an IT8792E. LHM also enters the mode only on detection. Evidence: `crates/hwcockpit-hw/src/motherboard/superio.rs`, `arm_ports`. **Not yet checked on real hardware.**

### Every chip with a map (ADR-0228)

The service binds **every** chip detection found with a register map and a base address, in detection's order (slot `0x2E` first), not only the first (`LpcBackend::open`, `readable` and `prefixes` in `crates/hwcockpitd/src/hardware.rs`). Until 2026-11-12 the first such chip was bound and a second one appeared in the report only.

- **One module instance per chip.** The module keeps the ports it unlocks for the slot selected last, so one instance serving both slots would select and unlock afresh at every change of chip - configuration mode every cycle. The first chip keeps the instance detection ran in; every further chip is given an instance of its own, which selects its slot once. LHM does the same: each `LpcPort` makes its own `PawnIo.LpcIo` and selects its slot in the constructor (`LpcPort.cs`, lines 11-18).
- **Identifiers:** the first chip of a model keeps `lpc/<model>`, so the chip a single-chip build bound keeps every identifier it had; a further chip of the same model is numbered, `lpc/<model>-1` (`lpc/nct6798d-1/fan/0`). The slots are walked in a fixed order, so the number names the same chip at every start. `system.info` names each chip by the same prefix (`prefixes_of`, used by `facts_about` in `crates/hwcockpitd/src/startup.rs`).
- **Each chip under its own family's rules.** Reading follows ADR-0087 as for a single chip - the same entry, logical device and registers, through the same code. Writing follows the gates of `LpcBackend::may_write` and `hwcockpit-hw`, ADR-0173's mark and proof run (a proof is kept per prefix, so a proof on the first chip lifts nothing on the second), and the consent behind an EC window. Each backend saves the original state of its own outputs, under its own identifiers, before its first write (rule 1).
- A further chip that cannot be bound is said in the log and costs that chip alone; the ones before it are bound as before.
- Tests: `every_chip_with_a_map_is_bound_and_a_second_of_one_model_is_numbered`, `two_chips_are_two_backends_each_with_its_own_outputs_and_saved_states`, `each_chip_is_written_under_the_rules_of_its_own_family` in `crates/hwcockpitd/src/hardware.rs`, against the simulated chip of that file. **No register dump of a board with two chips exists** (`docs/03-hardware/register-dumps/`), and none was measured: whether two module instances serve two slots side by side as they do for LHM is not checked on a machine.

The ID tables come from LHM's **detection `switch`**, not from its `Chip` enum. The two differ: `Chip.W83627HF` is `0x5200`, a value no chip ever reports - the chip answers `0x5217`, `0x523A` or `0x5241`. What counts is what the registers actually return. Some entries carry a **mask** `0xFFF0`, because LHM recognises them through `switch (revision & 0xF0)`, and a chip can be reachable through several revisions (the NCT6686D through `0x40` and `0x41`).

The **logical device** is not a constant: Nuvoton and Winbond use `0x0B`, Fintek `0x04`, the F71858 `0x02`. Read with the wrong one, register `0x60` returns the base address of something else entirely. It is therefore listed per chip in the table.

That makes two of the three sequences implemented. **SMSC is still missing.** A chip of this family does not even enter configuration mode, and what its registers then return means nothing. Detection reports such answers separately (`Detected::unrecognised`) instead of presenting them as a chip.

If a slot answers without being identifiable, its **configuration space** (`0x00`–`0xFF`) is recorded too – once per probe, because the same registers return something different depending on the entry sequence used. Purpose: a chip that answered the sequence and merely carries an ID unknown to HardwareCockpit can be identified from these bytes without anybody having to go back to the machine. Reading is done through index writes and data reads; no logical device is selected in the process, because that would need a write to the **data** port. Rule 2 is thus preserved.

Each family has its **own ID table**, and each probe looks only into its own. That is not a formality: a chip that ignored the probe's sequence leaves arbitrary values in its registers, and one of them may happen to look like a valid ID of the other family.

### Base address 0

A base address of `0` does not mean "implausible", but: the logical device exists but is switched off. LHM switches it on via bit 0 in register `0x30`. **HardwareCockpit deliberately does not** – the firmware may have switched the block off on purpose, which is the normal case on notebooks, because there the embedded controller drives the fans. Switching it on will be a separate, announced step as soon as sensors are read.

## Hardware monitor register block

Sensors, speeds, voltages and the fan registers are not in the configuration space, but in a block of their own at the base address that was read out. There are **three different schemes** for this – two for Nuvoton, one for ITE. Read with the wrong one, the chip returns plausible-looking nonsense, i.e. the failure case that goes unnoticed. Which scheme applies is decided by the probe that found the chip, not by a later look at the ID.

### Banked (NCT6775 family)

For NCT6796D, NCT6798D, NCT6799D and relatives. The 16-bit address splits into bank and register:

1. write `0x4E` (bank register) to `base+5`
2. write the bank number to `base+6`
3. write the register number to `base+5`
4. read the value from `base+6`

This is LHM's sequence byte for byte. HardwareCockpit writes the bank anew before every read rather than remembering the one last set, because the bank register is state of the whole system and a remembered bank cannot be trusted.

### ITE-Indexed (IT86xx, IT87xx)

The rule on Gigabyte and ASRock boards. A plain index/data pair without banks in the address: register number to `base+5`, value from `base+6`. Afterwards the register number is **read back**. If it does not match, the value did not come from the requested register; the dump then writes `??` instead of presenting it as a reading. The IT8688E does not return the number by design and is exempt from the check.

**Banks are not switched.** ITE keeps the active bank in bits 5–6 of register `0x06`. Switching it is a read-modify-write on a register that stays set – a change of state that under rule 1 requires a saved original state and `restore()`. That has no place in a diagnostic run. Instead, the active bank is read and noted in the report, so that nobody mistakes the dump for bank 0. Only the IT8689E is affected anyway; all other ITE chips have exactly one bank.

### EC space (NCT6683D, NCT6686D, NCT6687D)

Common on MSI boards. A page/index/data window with a handshake: the page register at `base+4` must report `0xFF` before the window may be claimed, and is set back to `0xFF` afterwards.

**Known gap:** the NCT6687D-R has no ID of its own in LHM either (placeholder `0xFFFF`, it is recognised by the board name). HardwareCockpit would therefore read it with the banked scheme, which is wrong for it. A dump from an MSI AM5 or LGA1851 board is to be read with caution until then.

### Winbond W836xx

Banked exactly as the Nuvoton chips are, which descend from them: the same bank register `0x4E` and the same two ports, so `AccessScheme::Banked` reads them (LHM `W836XX.cs`, `ReadByte`). The map is in `crates/hwcockpit-hw/src/motherboard/winbond.rs`, since 2026-10-18; its head names where it parts from the template. The vendor register (`0x5CA3`) is the self-check. After a banked read the template does not set the bank back to 0, and neither does HardwareCockpit. Written since 2026-10-18 on its published map, unproven, every chip of the table, the W83687THF at the THF's registers (`output_map` in that file, ADR-0173).

### Fintek F71xxx (flat)

A plain address and data pair, one flat space of 256 registers, no bank and no read-back to check against (`AccessScheme::Flat`; LHM `F718XX.cs`, `ReadByte`). The map is in `crates/hwcockpit-hw/src/motherboard/fintek.rs`, since 2026-10-18. HardwareCockpit writes nothing while probing these chips. Written since 2026-10-18 on their published map, unproven, the same pair carrying the write (`write_byte` in `crates/hwcockpit-hw/src/motherboard/hwm.rs`, test `flat_write_is_the_register_then_the_value`): every chip of the table but the F71858, which has no manual duty, and the F71811, whose output registers are not settled (`WRITTEN` in `fintek.rs`). An output is taken over in manual PWM mode whatever mode it was in, and the hand-back puts its two bits of `0x96` back, the duty byte first (`output_map` in `fintek.rs`, test `an_output_in_speed_mode_comes_back_in_speed_mode` in `takeover.rs`).

### What the EC chips' template writes

The template starts the NCT6683/6686/6687's monitoring and assigns five of its channels to supply voltages when it builds its object (`Nct677X.cs`, `0x180`, `0x1BB`-`0x1BF`); its fixed voltage map rests on that write. HardwareCockpit writes nothing to read (ADR-0087) and reads each channel's assignment instead (`crates/hwcockpit-hw/src/motherboard/nuvoton_ec.rs`).

### How the EC chips are written

Since 2026-10-18 on their published map, unproven, once somebody agreed to the first takeover on the machine (ADR-0173). A change of an output is one request to `0xA01`: `0x80` opens it, the output's bit of `0xA00` and its duty at `0xA28 + n` go in, `0x40` closes it, each followed by 50 ms (`output_map` in `nuvoton_ec.rs`, `Envelope` and `in_one_request` in `crates/hwcockpit-hw/src/motherboard/takeover.rs`; test `an_output_is_taken_over_inside_one_request`). Every output whose duty changes in a pass goes into the **same** request, the bits of `0xA00` written once with all of them, so the bus lock is held for one request whatever the number of fans (ADR-0199; `apply_all` there, `write_many` of `LpcBackend` in `crates/hwcockpitd/src/hardware.rs`; tests `two_outputs_are_taken_over_in_one_request`, `a_failed_write_fails_every_output_of_the_request_and_closes_it`). A write that fails closes the request and fails every output of it; the next pass tries them again. Hand-backs of several outputs share a request the same way (`restore_all`; test `two_outputs_are_handed_back_in_one_request`). Several outputs in one request is not measured on a board with such a chip. Nothing is read back inside the request; after it every byte written is read back and the output's reported duty at `0x160 + n` checked. The same duty again writes nothing (test `the_same_duty_again_writes_nothing`), so a cycle does not wait 100 ms an output. The hand-back is one request too, the duty and the output's own bit (test `handing_back_puts_the_duty_and_the_bit_back_in_one_request`). The EC window's write waits for the window like a read and never forces it (`write_ec_space` in `crates/hwcockpit-hw/src/motherboard/hwm.rs`). The NCT6687D-R, told apart by its board, is not written (`is_nct6687d_r` in `crates/hwcockpit-hw/src/motherboard/board.rs`, `may_write` in `crates/hwcockpitd/src/hardware.rs`) - and since 2026-10-25 refused by the hardware layer's own gate as well, for every caller: detection marks it `Writing::Never` from the firmware's board names (`refuse_by_board` and `may_write` in `crates/hwcockpit-hw/src/motherboard/superio.rs`, test `the_gate_refuses_the_nct6687d_r_by_its_board`; ADR-0207). Since 2026-11-28 a chip that answers as an NCT6687D is not written either where the firmware names no maker or no product, or its tables could not be read: without the two names nothing says which of the two maps the chip has (the same function and test).

## What reading does to the hardware

An indexed read necessarily writes the address first – there is no pure read variant. These writes go to address latches, not to configuration or control registers. No fan setting, no control mode, no calibration value is touched, and there is nothing to restore (AGENTS.md, rule 1).

### Control outputs

**Target and actual value are not in the same register.** Writes go to `0x109`, `0x209`, …, reads come from other registers – for the first five outputs `0x01`, `0x03`, `0x11`, `0x13`, `0x15` (`PWM_WRITE_REGISTERS` and `PWM_READ_REGISTERS` in `crates/hwcockpit-hw/src/motherboard/nct.rs`). Whoever reads the write value reports a setting as a measurement; on a board where the two drift apart, nobody notices.

The **mode** is in bits 4–6 of `0x102`, `0x202`, …: manual, Thermal Cruise, Speed Cruise, Smart Fan III, Smart Fan IV. Mode 0 together with full deflection means "not being driven" – reporting that as a deliberate 100 % would suggest that somebody chose it.

This distinction is the precondition for the write path: taking over an output that is under board automatic control means displacing the firmware – and giving it back means restoring **exactly this mode**, not merely a percentage.

On the test machine: four outputs under Smart Fan IV, two not driven.

**The write path stands** in `crates/hwcockpit-hw/src/motherboard/takeover.rs`: mode and duty registers are saved as raw bytes, and checking is done against the register the output reports its duty in. The DC/PWM bit is saved, but never written.

**One way for every family** (ADR-0173). Since 2026-10-18 what differs between the families is an `OutputMap` (`crates/hwcockpit-hw/src/motherboard/takeover.rs`): the registers to save, the bits that take an output out of the board's hands, where the duty goes and where it is reported, and the bits of a register other outputs share. The Nuvoton map behaves as the code did before (every test of it unchanged). The ITE map (`output_map` in `crates/hwcockpit-hw/src/motherboard/ite.rs`) sets the output's bit of the shared main control register `0x13`, clears bit 7 of its mode register and keeps the rest, then writes the duty; the hand-back puts back the duty, the mode register, and of `0x13` only the output's own bit, so that another output still taken over keeps its own (test `handing_back_one_output_leaves_another_s_bit_alone`). The Winbond map (`output_map` in `crates/hwcockpit-hw/src/motherboard/winbond.rs`) clears the output's two mode bits and keeps the rest of the register, which `0x04` shares between the first two outputs; on the W83667HG(-B) it then clears the output's bits of `0x7C` and `0x62`, as the template does. The hand-back puts back of those registers only the output's own bits (test `handing_back_one_output_leaves_another_s_field_alone`). The W83627HF's outputs have no mode: the duty alone is written and given back.

**What a write rests on** is a fact of its own beside the verification level: `Writing` in `crates/hwcockpit-hw/src/motherboard/superio.rs` (`ChipModel::writing`) - `Proven` for the Nuvoton family, proven on a machine on 2026-10-06, `Unproven` for the newer Nuvoton chips (NCT6796D to NCT6701D, "The newer chips" below), ITE, Winbond and Fintek, `Never` for every family without a write path yet. `may_write` there opens the gate for a chip whose family has an output map and a release, and never for a chip whose own registers contradict its map (ADR-0173; test `the_write_gate`). An output of a chip that is written but unproven waits for its calibration on the machine before it is regulated, and the board keeps it meanwhile (`Complaint::Unchecked` in `crates/hwcockpit-engine/src/plan.rs`, test `an_unproven_output_with_a_sensor_waits_for_its_calibration`); a calibration whose speed does not follow the duty ends with `does_not_follow` and stores nothing (`Abort::DoesNotFollow` in `crates/hwcockpit-engine/src/calibration.rs`, test `a_fan_that_does_not_follow_ends_the_run`).

**A proof run lifts both on a machine** (ADR-0173): watched, driven, handed back with every byte home, watched return - `proof.start` in `docs/02-architecture/ipc.md`. A run that passes proves the chip on that board on that machine (`crates/hwcockpitd/src/proven.rs`): its outputs lose the mark and are regulated without waiting for a calibration (`proven_here` in `crates/hwcockpitd/src/hardware.rs`; test `a_proof_run_moves_the_fan_hands_it_back_and_proves_the_chip` in `crates/hwcockpitd/src/main.rs`). Its record goes to the project by whoever ran it; the service sends nothing.

**The order differs in the two directions**, and that was learned on hardware on 2026-10-06:

| | Order | Reason |
|---|---|---|
| **Take over** (`takeover::apply`) | **mode** first, then duty | As long as the board's automatic control is in charge, the duty register belongs to it. A duty written beforehand is replaced by its own within milliseconds – the NCT6779D answered a written 255 with its own 90. Switching to manual freezes the fan where it is running anyway, because under Smart Fan IV the duty register holds the value being driven. |
| **Give back** (`takeover::restore`) | **duty** first, then mode | ADR-0014. Giving back the mode first would mean letting the automatic control regulate for a moment from a duty that is still HardwareCockpit's. |

LHM writes the mode first when taking over: `Nct677X.cs:1134-1137` (`// set manual mode`, then `// set output value`). The log of the run that showed it is at `docs/03-hardware/register-dumps/write-proof-nct6779d-asus-p8z77-i-deluxe-2026-10-06.txt`.

The write path is wired up and locked in the service: `LpcIo` offers exactly three calls for it – `save_output` (only reads), `drive_output` (takes over, only behind the lock `may_write`, which asks the chip's write release and refuses a contradicted chip) and `restore_output` (gives back, never locked) – and no way to write an arbitrary register. That the handback is not locked does not mean that it writes everywhere: if the mode register is still as it was saved, and the board's control is selected in it, it writes nothing at all – the output was never taken over, and its duty belongs to the board. Otherwise it writes only the registers that differ from the saved byte (reasoning and citations at `takeover::restore`). On "Ausführlich" ("Verbose") every register written is logged with old and new byte (`register written`). As the speed sensor for output *n* the backend suggests input *n*: the chip's own speed control pairs the two. A whole calibration runs through in the test against a simulated NCT6791D with fans – takeover, ramp, start-up and stall, result in the configuration, handback to the byte. So far this has been driven only against a simulated chip – for `WriteVerified` a machine with fans on the mainboard headers is missing; on the test machine they are empty (`docs/02-architecture/security-model.md`, section 2.1).

### ITE sensor map

Implemented for 17 chips of the ITE family (`crates/hwcockpit-hw/src/motherboard/ite.rs`). Unlike with Nuvoton, here **every register used held where it could be checked** – the registers are LHM's (`IT87XX.cs`). On the counts per chip, however, this map parts from LHM in places (see below).

| Quantity | Origin |
|---|---|
| Voltage | fixed millivolt value per count step, depending on the chip 12, 11, 10.9 or 16 mV from `0x20`–`0x28` and `0x2F`; `0x2C`–`0x2E` can be further voltages (see below) |
| Temperature | plain signed bytes from `0x29`, up to six, no source selection |
| Speed | 16-bit counter over two registers, `1350000 / (count · 2)`; the sixth in `0x4C`/`0x4D`, on the IT8625E and IT8665E in `0x93`/`0x94` |
| Number of fan headers | IT8631E, IT8638E 2; IT8655E, IT8771E, IT8772E, IT8792E, IT87952E 3; IT8613E, IT8620E, IT8728F 5; IT8625E, IT8628E, IT8665E, IT8686E, IT8688E, IT8689E, IT8696E 6 |
| Control output | mode in the top bit of `0x15`, `0x16`, `0x17`, `0x7F`, `0xA7`, `0xAF` (IT8665E/IT8625E: `0x1E`, `0x1F`, `0x92` for outputs 4–6); duty in `0x63`, `0x6B`, …; enable bits of outputs 1–3 in `0x13` |
| Number of control outputs | a number of its own per chip, not that of the fan headers: IT8728F, IT8771E, IT8772E, IT8792E, IT87952E, IT8655E 3; IT8613E 4; IT8620E, IT8686E, IT8688E 5; IT8625E, IT8628E, IT8665E, IT8689E, IT8696E 6; IT8631E, IT8638E 2 |

Three peculiarities that differ from Nuvoton:

**The temperature inputs are hard-wired.** No source register, no redirection – a header is what it is. Exactly the ambiguity that caused the interpretation error with Nuvoton does not exist here.

**Under board control the duty cannot be read.** If the top bit of the mode register is set, the chip simply does not give out the percentage. The code then reports nothing rather than a number that means nothing.

**Speed counters can be switched off.** Bits in `0x0C` say which counters are running at all; one that is switched off reads noise. Such channels report no value rather than an invented speed. Bits 4 and 5 apply to fans 4 and 5, bit 2 to the sixth – except on the IT8665E, whose sixth counter hangs on bit 3 of `0x0B` (LHM `IT87XX.cs:257-261`).

**`0x2C`–`0x2E` are temperature or voltage, not both.** The configuration register `0x77` says which each of the three registers is: temperature 4–6 or voltage 10–12 (`SHARED_INPUT_SELECT` in `crates/hwcockpit-hw/src/motherboard/ite.rs`). `0x2F` is never a temperature, but voltage 9 (AVCC3) on the chips that have it. LHM does not ask `0x77` and reads a register twice in two places. The numbers here avoid that; a test checks it for every chip:

| Chip | LHM | Here |
|---|---|---|
| IT8628E | 10 voltages | 9 – the chip has no AVCC3 |
| IT8665E | 9 voltages | 9 – previously 10 |
| IT8688E | 11 voltages, the eleventh at `0x2C`, which LHM reads as a temperature at the same time | 10 |
| IT8686E | 7 temperatures, the seventh at `0x2F`, which LHM reads as a voltage at the same time | 6 – previously 5 |

**`0x77` is asked where its meaning is known.** On the IT8620E, IT8628E and IT8689E the register decides: two bits each belong to `0x2C`, `0x2D` and `0x2E`; 2 or 3 means temperature 4–6, 1 means voltage 10–12, 0 means nothing. The table counts only the fixed inputs for these three chips (3 temperatures, 9 or 10 voltages). If `0x77` does not answer, none of the three shared inputs is reported – not knowing what a register is is no reason to present it as something. The IT8620E thus gets up to six temperatures instead of LHM's three, because the chip says so itself.

On all other chips, temperatures 4–6 continue to be read as temperatures without looking at `0x77`, as in LHM: nothing gives the register a meaning on them (decision of 2026-09-21).

The same rule applies to the fan counts as to the outputs - where a second count is smaller, the smaller claim:

| Chip | LHM | Here |
|---|---|---|
| IT8620E | 5 | 5 |
| IT8771E, IT8772E | 5 (default value) | 3 – the smaller claim |
| IT8686E, IT8688E | 6 | 6 – previously wrongly 5 |

Bits 4–6 of `0x13` enable fans 1–3; LHM does not check them. `ite.rs` follows LHM here and always reads the three – as before. What a switched-off counter 1–3 returns is open; the first dump will show it, and then the decision will be made.

**Control outputs: what a takeover would have to save.** Taking over touches the mode register, the duty register and, for outputs 1–3, the enable bit in `0x13` (LHM `SaveDefaultFanPwmControl`). There is no separate actual-value register as with Nuvoton; in manual mode one reads the duty back where it was written. The hardware report (`hwcockpitd --diagnose`) shows these raw bytes per output, for Nuvoton as for ITE – that is the evidence the map is waiting for. For ITE it is also followed there by the whole register map: the setting registers `0x77`, `0x13` and the enable bits, then every reading with its register, its content and the interpretation – from the same functions that also read (`ite::register_map`).

Where the outputs needed a decision:

| Chip | LHM | Here |
|---|---|---|
| IT8620E | 5 outputs | 5 – no register read that is not settled as an output |
| IT8771E | no duty register of its own, duty in the lower bits of the mode register | the duty register; the lower bits are the temperature assignment – LHM's reading reported a channel number as duty |
| IT8665E, IT8625E | outputs 4–6 in `0x1E`, `0x1F`, `0x92` | LHM |

Until this correction, `ite.rs` read as many outputs as the chip has fan headers – so on the IT8728F, IT8771E and IT8772E five instead of three, and on the IT8613E five instead of four. The surplus ones read addresses that are no control output on these chips.

**State: unconfirmed.** The map is ported from the tables. Under ADR-0014 the family stays at `FromTables`: its chips are read and marked as read from tables, and written as an unproven family (ADR-0173). One chip has been seen on hardware: the registers of an IT8688E, recorded on a Gigabyte B550I AORUS PRO AX on 2026-10-21 (`docs/03-hardware/register-dumps/it8688e-b550i-aorus-pro-ax-2026-10-21.txt`), which the test `the_it8688e_reads_what_its_recorded_registers_hold` in `crates/hwcockpit-hw/src/motherboard/ite.rs` reads since 2026-11-28. The file holds the registers and what HardwareCockpit made of them on that machine, not a second source to hold them against: it pins the map to a real chip and does not prove it. The rest of the decoding is tested against artificially set registers – that proves the conversion, not the addresses.

## Register dumps

A complete dump is the test basis for everything else: with it, sensor interpretation and control can be developed against real data without the hardware having to be present. It is produced with `hwcockpitd --diagnose` (`docs/07-operations/support.md`) and filed in `docs/03-hardware/register-dumps/`.

The output format keeps one layout for every dump. That way two dumps of the same machine can be compared line by line – the cheapest way to establish whether HardwareCockpit is reading the chip correctly.

Which rows are dumped is, for the banked variant, a list from LHM and not a property of the hardware. It is therefore a form of expression in the copyright sense, which is why `crates/hwcockpit-hw/src/motherboard/hwm.rs` is under MPL-2.0 (`docs/08-legal/licences.md`).

## Sensor interpretation

Implemented for the group **NCT6791D, NCT6792D, NCT6792DA, NCT6793D, NCT6795D** (`crates/hwcockpit-hw/src/motherboard/nct.rs`), and since 2026-10-19 for the newer chips from the NCT6796D on, chip by chip (below). Other chips of the family have different register maps and are rejected rather than guessed – a map that almost fits returns values that look right and are not.

| Quantity | Origin |
|---|---|
| Voltage | `0.008 V` per count step from `0x480`–`0x48F`, `0.016 V` on the chip's own supply inputs 2, 3, 7 and 8 |
| Temperature | half-degree steps in a signed byte, the half degree in a register of its own |
| Speed | 13-bit pulse counter, `1350000 / count`; a counter at its limit means "no pulses" |
| Control output | actual value from `0x01`, `0x03`, `0x11`, …, mode from bits 4–6 of `0x102`, `0x202`, … |

**Voltages are what the chip measures.** On its own supply inputs (`AVSB`, `3VCC`, `3VSB`, `VBAT`) the chip divides by two inside, and they are read at 16 mV a count (since 2026-10-17, `voltage_factor` in `crates/hwcockpit-hw/src/motherboard/nct.rs`, test `voltages_carry_the_chip_s_names`). Until then they read half, and that half was taken for the board's divider. Each input carries the chip's name for it (`CPUVC`, `VIN0`–`VIN9`, …). What a board puts on an input - a rail and the divider in front of it, or nothing - is the board table's, below.

### The newer chips (NCT6796D to NCT6701D)

The NCT6796D, 6796D-R, 6797D, 6798D, 6799D and 6701D are read with the group's access and registers - the voltage block, the named inputs `0x490`–`0x495`, the two configurable channels, the counters from `0x4B0`, the outputs from `0x102`/`0x109` - and a row per chip says how many of each (`CHIPS` in `crates/hwcockpit-hw/src/motherboard/nct/newer.rs`; `has_map` in `nct.rs` beside `supports`, which stays the proven group's). Every row holds only what is settled for the chip; a register that can be read more than one way is not read (test `every_newer_chip_reads_what_is_settled` in `crates/hwcockpit-hw/src/motherboard/nct/newer.rs`):

| Chip | Voltage inputs | Fans | Outputs | Monitoring channels |
|---|---|---|---|---|
| NCT6796D | 0–14 | 6 | 5 | 6 |
| NCT6796D-R | 0–8, 12–14 | 7 | 5 | 7 |
| NCT6797D | 0–14 | 7 | 7 | 6 |
| NCT6798D, NCT6799D | 0–8, 12–14 | 7 | 7 | 7 |
| NCT6701D | 0–8, 12–14 | 7 | 5 | fan 1's and fan 5's |

- **Voltage inputs 9 to 11** of four of them are not read: the template reads them at 8 mV a count, and the chip may halve them inside, as it does the supply inputs (test `the_nct6796d_r_leaves_out_the_voltages_of_unsettled_scale`).
- **The sixth and seventh outputs** of the NCT6796D, 6796D-R and 6701D report their duty in a register that is not settled - the template reads `0x017` and `0x029`, the chip may report at `0xA09` and `0xB09` instead - and are not offered; on the others they report at `0xA09` and `0xB09` (test `the_nct6797d_has_seven_outputs_and_no_source_seven`).
- **The seventh fan** counts at `0x4CC` and is held against its speed at `0x4CE` in the self check (tests `the_seventh_fan_counts_at_0x4cc`, `the_seventh_fan_is_held_against_its_speed_register`).
- **The seventh monitoring channel**, `0x4A0`, in whole degrees (test `the_nct6798d_reads_its_seventh_channel_in_whole_degrees`); the NCT6701D in whole degrees throughout, with the template's markers for no reading (test `the_nct6701d_reads_whole_degrees_at_two_channels`).
- **Sources** by a mask per chip; ids 10 to 15 mean different things on different chips and are not named (`source_name` in `newer.rs`). The self check asks the selection registers against the mask, so a valid source without a name does not fail it (test `the_self_check_asks_what_the_group_is_asked`).

The NCT5585D and the NCT6796D-S answer as an NCT6796D-R and an NCT6799D, and only their board tells them apart; they are read and written with that map, whose registers are the same for both chips, and the board table names their inputs by the template's placeholders (test `a_chip_told_apart_by_its_board_takes_that_board_s_names` in `board.rs`).

They are written but unproven, not as the proven group: their output maps are not the group's (`ChipModel::writing` in `superio.rs`; test `the_newer_nuvoton_chips_are_written_unproven`). A saved state has the group's shape and kind (`nct_map` in `takeover.rs`; tests in `newer_outputs` there, `handing_every_output_back_puts_every_byte_back` among them).

### The board table (ADR-0159)

What each input of the chip is on a board comes from the template's board table: per chip, maker and model the names of voltages, temperatures, fans and fan outputs, the dividers in front of voltage inputs and the inputs it leaves unconnected. The template keeps it as code (`SuperIOHardware.cs`, `GetBoardSpecificConfiguration`), and `scripts/generate-board-table.mjs` runs that code for every chip, maker and model it names and writes the result as data, `crates/hwcockpit-hw/src/motherboard/boards.rs` (commit `2236d44b`, 181 rows for 65 chip identifiers; IPMI is left out, and so is the GPIO switching of three fans on some ASRock boards, a write in order to read that ADR-0087 rules out). The board is recognised by the firmware's baseboard strings, as the template recognises it (`Identification.cs`).

Applied by `Wiring` in `crates/hwcockpit-hw/src/motherboard/board.rs`, in the service by `bindings_of` in `crates/hwcockpitd/src/hardware.rs`:

- **The row:** the model's, else the maker's, else the chip's own, which stands for any board the table does not know. The test machine's board is not in the table; its chip's row names the fixed inputs (Vcore, AVCC, +3.3V, +3V Standby, CMOS Battery, CPU Termination) and leaves the others unconnected (test `the_test_machine_s_board_takes_the_chip_s_row`).
- **Voltages:** the template's formula, `value + (value - Vf) * Ri / Rf`, on the template's pin voltage. On a Nuvoton chip the template reads the supply inputs at half and doubles them with 34/34; this crate already reads them whole, so the factor is taken out first and such a row changes nothing (test `a_board_s_divider_brings_the_rail_back` for a real divider). A row without a divider leaves the reading as it is.
- **Temperatures:** the template's index is a position in its list of sources per Nuvoton chip (`Nct677X.cs`, `_temperaturesSource`, generated as `NUVOTON_SOURCES`), so a name goes to the input labelled with that source; on the other families the index is the chip's own. What a fan channel regulates on is no input of the board and keeps its name.
- **Numbers are not names:** where the template only numbers an input ("Voltage #2", "Temperature #1", "Fan #3"), the chip's own name stays.
- **What reaches the window:** the board's name as the sensor's suggested name, and `wiring` beside it - the chip's name for the input, whether the table leaves it unconnected, whether a divider of the table's applies (`docs/02-architecture/ipc.md`). The diagnostic report names the row and what it makes of every input (`write_board_table` in `crates/hwcockpitd/src/diagnose.rs`).
- **Not checked on a board.** No row has been held against a board of its own; the window says so at every value whose divider comes from the table.

**Measurement channels are not hard-wired.** The chip has a set of channels, and the board decides which input each channel measures. On the test machine the CPU is measured by the channel `AUXTIN0`, not by the channel named after the CPU. Every measurement therefore carries its channel with it.

**Two kinds of temperatures, kept apart**, because they are known with different certainty:

1. **Named inputs** (`SYSTIN`, `CPUTIN`, `AUXTIN0`–`AUXTIN3`) each have a register of their own `0x490`–`0x495`, which the chip labels itself. No interpretation needed. In addition, two configurable channels (`0x027` with source `0x621`, `0x150` with source `0x622`), which name their source themselves and are half a degree more precise; they refine the matching input.
2. **Control temperature per fan** from `0x073`–`0x07D` and `0x4A0`. In addition the selection register (`0x100`, `0x200`, …) reports which source this fan follows.

**Here HardwareCockpit deviates from LHM.** LHM reads the selection register as "this value belongs to that source". The same registers can be read the other way: the selection names a source worth monitoring, not what the monitoring register holds. The data of the test machine decides it: there four fans follow the same source, while their monitoring registers read 46.5 / 35.5 / 46.5 / 46.5 °C. Under LHM's interpretation all of these would be the same sensor. The value is therefore reported as what it demonstrably is – the control temperature of a fan – and the source stands next to it rather than as a label.

Source IDs are masked with `0x1F`; LHM uses the whole byte, which lets a stray bit turn one source into another.

**Side effect of the correction:** on the test machine one input, read the template's way, comes from register `0x000`, a voltage register, and reads `4 °C`. The chip's own register says 106 °C (an unused input).

**Checked against the readings recorded on the same machine:** 14 of 15 voltages bit for bit (the one deviation is one bit and lies within the recorded min/max range). All five named temperature inputs that the recorded readings also name match exactly. HardwareCockpit's two paths (labelled register and configurable channel) deliver the same values independently of each other.

The hardware report also contains the **register map** (`nct::register_map`): first the battery monitoring and where the two configurable channels point, then every voltage, every temperature and every speed counter with the registers the value comes from – for a refined input the labelled register and the channel next to it, for a control temperature value, half degree and selection register. Built from the same tables and helper functions as the readings.

A report that has been sent back can be evaluated without hardware:

```
cargo run -p hwcockpit-hw --example read-dump -- <report.txt>
```

## Sources

| What | Where |
|---|---|
| Detection, port pairs, base address | LHM `Hardware/Motherboard/Lpc/LpcIO.cs`, `LpcPort.cs`, `Chip.cs` |
| Register access Nuvoton, dump list | LHM `Hardware/Motherboard/Lpc/Nct677X.cs` |
| Detection and register access ITE | LHM `Hardware/Motherboard/Lpc/IT87XX.cs`, `LpcIO.cs` (`DetectIT87`) |
| Port unlocking in the driver module | PawnIO.Modules `LpcIO.p`, `is_port_allowed` |

The exact commits are in the header lines of the Rust files.
