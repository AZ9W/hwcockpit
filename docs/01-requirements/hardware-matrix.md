Status: Draft | Updated: 2026-12-04

# Hardware matrix

State of support. Updated with every release.

Legend: ✅ supported · 🔶 read, not control · 🧪 in progress · ❌ not planned · – still open

## Super I/O

**State of detection (2026-09-20).** The path to the chip is in place and has been tried on real hardware: PawnIO binding, embedded `LpcIO` module, system-wide bus lock, configuration mode, reading chip ID and base address. Implemented are the entry sequences for **Winbond/Nuvoton/Fintek** and **ITE**; SMSC needs a third one and is still missing. The ID tables cover 66 chips and come from the detection `switch` of LHM. Of these, the Nuvoton NCT family and the ITE family could be read; since 2026-10-18 the Winbond W836xx, the Fintek F71xxx and the NCT6683/6686/6687 behind their EC window are read as well, and since 2026-10-19 the newer Nuvoton chips from the NCT6796D on (see the table of families below). Every family has its own ID table, and every probe looks only into its own – a value from a chip that ignored HardwareCockpit's sequence can by chance look like a valid ID of the other family.

## External controllers

Read since 2026-10-20 as a source of the service, under `hid/<model>/<n>` (ADR-0182; `crates/hwcockpitd/src/usb.rs`, the families in `crates/hwcockpit-hw/src/controller.rs`). Written since 2026-10-20: the Arctic controller, the MSI coolers and the Kraken X42 to X72 (ADR-0182; `crates/hwcockpitd/src/usb/outputs.rs`), each device's outputs regulated only once its own proof run has passed on the machine and marked "Chip ungeprüft" until then; every other family is read only. Every family but the Aquaero is ported from LibreHardwareMonitor and **checked on no device**, the writes included; per family the identifiers, the reports, what is sent and how it is handed back: `docs/03-hardware/usb-devices.md`.

| Device | Detection | Sensors | Set fans | Level |
|---|---|---|---|---|
| Aqua Computer Aquaero | ✅ | 🔶 read by the service since 2026-10-20 | – | from tables; `self-checked` on a machine where a channel draws current (P = U · I) |
| Aqua Computer Octo, Quadro | ✅ | 🔶 | – | from tables; `self-checked` the same way |
| Aqua Computer D5 Next, Farbwerk, Farbwerk 360, High Flow Next, Aquastream Ultimate, Aquastream XT, MPS | ✅ | 🔶 | – | from tables |
| NZXT Kraken X42/X52/X62/X72, X3, Z3, 2023, 2023 Elite, Elite v2 | ✅ | 🔶 liquid, pump, fans; the duty from the X3 on | X42 to X72: 🧪 after its proof run on the machine (`crates/hwcockpitd/src/usb/outputs.rs`, test `the_outputs_wait_for_their_device_s_proof`), and only at firmware 6.2.0 - another version, or none said, is read only (ADR-0288; test `a_kraken_x_of_another_firmware_is_read_and_never_written`); the others – | from tables |
| NZXT GRID+ V3 | ✅ | ❌ named, not read (initialising messages of unknown effect) | – | – |
| Arctic fan controller | ✅ | 🔶 10 speeds and duties | 🧪 after its proof run on the machine (`crates/hwcockpitd/src/usb/outputs.rs`, test `the_outputs_wait_for_their_device_s_proof`) | from tables |
| MSI CoreLiquid S280, S360, S360 MEG, X360, X240, D360, D240 | ✅ | 🔶 inlet, liquid, probes, fans and pump | 🧪 after its proof run on the machine (`crates/hwcockpitd/src/usb/outputs.rs`, test `the_outputs_wait_for_their_device_s_proof`) | from tables |
| Razer PWM PC fan controller | ✅ | 🔶 8 speeds | – | from tables |
| AeroCool P7-H1 | ✅ | 🔶 5 speeds per hub | – | from tables |
| Corsair HX550i to HX1500i, RM550i to RM1000i | ✅ | 🔶 temperatures, fan, input, rails; unproven without the template's initialising command | – | from tables |
| Corsair AX1600i | ✅ | ❌ named, not read (not read by the template either) | – | – |
| MSI MEG Ai1300P | ✅ | 🔶 temperature, fan, rails, output power | – | from tables |

The Aquaero reports itself as **three** HID devices under the same product ID. Only the interface with the vendor-defined usage page (`0xFF00`) delivers data; the other two are keyboard and System Control.

**What is proven is that it reads correctly:** In each of the four fan channels of the recorded report, *P = U · I* holds to two decimal places. An error in an offset or a divisor would destroy this identity. The device's own arithmetic thereby checks the read (ADR-0015).

**Two things are not proven** (ADR-0015, Addendum):

- **The assignment of channel to connector.** That channel 1 in the report corresponds to the socket labelled 1 on the device is something no arithmetic says – only a look at the device display says that.
- **The temperature path.** No probe is attached to this Aquaero; all eight inputs report "not connected". The conversion is unused and therefore unproven.

Until then the device stays at "from tables" under ADR-0014 and is not taken into the control path. A run with a probe attached and a look at the device display raise it to "read-verified".

**Settled:** The two bytes in each fan block are the **drive level** in hundredths of a percent. The device controls three-pin fans via the voltage, and that is in the same block:

| Channel | Field | as percent | Voltage | U / 12 V |
|---|---|---|---|---|
| 1 | 7500 | 75.00 % | 9.03 V | 75.25 % |
| 2 | 7500 | 75.00 % | 9.04 V | 75.33 % |
| 3 | 7500 | 75.00 % | 9.00 V | 75.00 % |
| 4 | 7500 | 75.00 % | 8.94 V | 74.50 % |

Within half a percent on every channel, exact on channel 3. The alternative "maximum speed 7500" would bear no relation to the voltage and would have to be identical by chance on four different fans (966, 973, 724, 688 RPM).

**What this does not prove:** the shape of the relationship away from this one point – everything was recorded at one and the same drive level.

**Machines checked.**

| Machine | Result |
|---|---|
| Notebook (ASUS Vivobook) | No chip that can be matched; `0x2E` answers `0x5120`. To be expected – on notebooks the Embedded Controller runs the fans. Its fans are read through the firmware instead (ADR-0185, below). |
| Desktop (ASUS H87M-PRO) | Nuvoton **NCT6791D** (`0xC803`, base address `0x0290`, banked). Detected, register block read completely. Checked against a register dump recorded on the same machine: the same 100 rows, **not a single structural difference**; the 60 differing bytes out of 1600 are readings that changed between the runs. |
| Desktop (ASUS P8Z77-I DELUXE) | Nuvoton **NCT6779D** (`0xC560`, revision `0x62`, base address `0x0290`, banked). Detected and read, but locked at first: the chip was not in the implemented group. Checked against a report recorded on the same machine – 14 voltages, 6 temperature inputs, 2 spinning fans and 5 outputs agree. The only difference from the group: **five instead of six** channels. Enabled since 2026-09-25. |

**Sensor evaluation for the group NCT6779D/6791D/6792D/6792DA/6793D/6795D implemented** – voltages, temperatures, speeds and control outputs – and checked against a report recorded on the same machine, whose values come from the same registers:

| Quantity | Comparison |
|---|---|
| Voltages | 14 of 15 bit-exact; the one deviation is one bit and lies within the recorded report's own min/max range |
| Temperatures | all five named inputs exact |
| Control outputs | all six bit-exact, including control mode |
| Speeds | all six match |

The temperature assignment deliberately deviates from LHM; the reasoning is in `docs/03-hardware/super-io.md`.

**The read path of M0 is thereby proven.** Both dumps are fixtures in `docs/03-hardware/register-dumps/`, and tests pin down the comparison: the same row addresses, no register that answers in one dump and not in the other, and the chip-internal mirroring of the voltage block (`0x20` to `0x480`) is consistent within each dump on its own – a read with the wrong bank would tear the latter apart, and that shows in the dump itself.

**Settled:** All six speed registers (`0x04C0`–`0x04CB`) are zero in both dumps, because on this machine the fans hang on a separate **Aquacomputer controller** and the mainboard headers are unused. The zeros are therefore read correctly, not a read error.

**Consequence for test planning:** This desktop is no use as a test machine for the write path – nothing hangs on the mainboard outputs that would move measurably. Enabling write access (M1) needs a machine with fans on the mainboard header and a tacho signal.


**Verification levels per register family** (ADR-0014, ADR-0173, ADR-0290). The unit is the family, not the individual model: chips that share the same register map and are grouped the same way by LibreHardwareMonitor inherit the level of a verified member.

The levels stand in one table in the code, `LEVELS` in `crates/hwcockpit-hw/src/motherboard/superio.rs`: per family how far it is verified, what writing to it rests on, and the recordings both rest on, by file name. `ChipModel::verification` and `ChipModel::writing` read the row of a chip's family (`ChipModel::register_family`); a chip of no family is read from the tables at most and never written. A level cannot be given without its evidence: every recording a row names exists in `docs/03-hardware/register-dumps/`, a row from `read-verified` up names a recording of registers that a test of the crate reads through `include_str!`, and a row that is `write-verified` or written `proven` names the record of a proof run, a file whose name begins `write-proof-` (tests `every_level_names_the_recordings_it_rests_on` and `a_level_raised_without_its_evidence_is_refused` in `superio.rs`). `read-verified` is given to no family yet. The ITE family is the nearest: its recording is read by a test, and its readings have no second source. The mainboard chips' table of `docs/user-guide/compatibility.md` is generated from the same rows (`compatibility_table` in `superio.rs`, `scripts/generate-compatibility.ps1`; `scripts/test.ps1` compares). The table below is kept by hand and says what is missing for the next step.

**What the self-check proves** (`SelfChecked`, ADR-0043 as corrected by ADR-0048): the family and the access, not the individual model. Which chip it is, is said by the detection, which reads the ID in the configuration space; the self-check asks registers with exactly one right answer. On the Nuvoton banked chips that is the vendor word `0x5CA3` across two banks, the family byte `0xC1` and the bank register reading back the bank it was read through (`identity_note` and `bank_note` in `crates/hwcockpit-hw/src/motherboard/nct.rs`, test `a_bank_select_that_does_not_take_contradicts`); on ITE the vendor register `0x58` with `0x90` or `0x7F` and bit 7 of `0x00` clear (`identity_note` in `crates/hwcockpit-hw/src/motherboard/ite.rs`). A register that does not answer contradicts nothing: the check then claims nothing (test `an_unanswered_configuration_register_claims_nothing` in `ite.rs`). The check runs at every enumeration for every chip, whatever its level: an agreeing check lifts a chip from the tables and leaves a chip a dump proved at its level, and a contradicting one makes any chip `contradicted`, which is never written - also a chip of the proven Nuvoton group, whose dump proves the family and not the chip on the board (`settle_trust` in `crates/hwcockpitd/src/hardware.rs`; tests `a_chip_of_a_proven_family_that_contradicts_its_map_is_not_written`, `a_proven_chip_keeps_its_level_while_it_agrees_and_regains_it`).

| Family | Level | Writing | What is missing for the next step |
|---|---|---|---|
| Nuvoton banked (NCT6779D, 6791D, 6792D, 6792D-A, 6793D, 6795D) | write-verified | proven: taken over, driven and handed back on the NCT6779D on 2026-10-06 (`docs/03-hardware/register-dumps/write-proof-nct6779d-asus-p8z77-i-deluxe-2026-10-06.txt`) | the service driving a fan along a curve, end to end (`docs/03-hardware/first-control.md`) |
| Nuvoton banked, the newer chips (NCT6796D, 6796D-R, 6797D, 6798D, 6799D, 6701D; `CHIPS` in `crates/hwcockpit-hw/src/motherboard/nct/newer.rs`) | from tables | unproven since 2026-10-19, not as the group above: their output maps are not its (`ChipModel::writing` and its tests in `superio.rs`) | a register dump of a real machine; a proof run lifts the mark |
| NCT6683/6686/6687 behind the EC window | from tables | unproven, after consent at the first takeover; the NCT6687D-R never (`board::is_nct6687d_r` in `crates/hwcockpit-hw/src/motherboard/board.rs`), nor a chip that answers as an NCT6687D on a board whose firmware names no maker or no product (`refuse_by_board` in `superio.rs`) | a register dump of a real machine, and the NCT6687D-R's own map |
| ITE (17 chips, `LAYOUTS` in `crates/hwcockpit-hw/src/motherboard/ite.rs`) | from tables; the registers of an IT8688E recorded on a Gigabyte B550I AORUS PRO AX on 2026-10-21 are read by a test since 2026-11-28 (`the_it8688e_reads_what_its_recorded_registers_hold` in `ite.rs`), with HardwareCockpit's own readings and no second source beside them | unproven (ADR-0173) | a second source for the IT8688E's readings, and a register dump of another ITE chip; a proof run lifts the mark |
| Winbond W836xx (`crates/hwcockpit-hw/src/motherboard/winbond.rs`) | from tables | unproven | a register dump |
| Fintek F71xxx (`crates/hwcockpit-hw/src/motherboard/fintek.rs`) | from tables | unproven, except F71858 and F71811, which are read only (`WRITTEN` in `fintek.rs`) | a register dump |

Every family's sensors carry the board table's names (`crates/hwcockpit-hw/src/motherboard/board.rs`, ADR-0159). A chip written but unproven waits for a calibration before it is regulated, carries the mark "Chip ungeprüft", and loses it after a proof run (ADR-0173).

Which of its outputs wait, and for what, while no proof run has passed on the chip on this board (`unchecked` and `uncheckable` in `crates/hwcockpit-engine/src/plan.rs`):

- **A fan output with a speed sensor** - the chip's own or one somebody paired - waits for its calibration, which checks that the fan follows the output (ADR-0173; status `unchecked`).
- **A pump, and an output with no speed sensor at all**, wait for somebody to agree to their takeover (ADR-0252; status `uncheckable`): their calibration cannot check them - a pump is never calibrated, and without a speed signal there is nothing to follow. The board keeps them meanwhile, a curve or a fixed duty on them and all. The consent is given per output with the right "Verwalten", in the window's question or with `hwcockpit consent <chip> <output>`, and kept for that output on that board (`Proven::consent_output` in `crates/hwcockpitd/src/proven.rs`); an output added later is asked about again. A proof run that passes on one of the chip's fan outputs lifts the wait for all of them. Behind an EC window the consent to the chip's first takeover counts for them, and nothing more is asked (tests `a_pump_or_an_output_without_a_speed_sensor_waits_for_a_consent`, `an_output_behind_an_ec_window_waits_for_consent_before_anything` and `a_proven_chip_asks_nothing_of_a_pump_or_an_output_without_a_sensor` in `plan.rs`; `a_consent_to_an_output_takes_the_right_to_manage` in `crates/hwcockpitd/src/ipc.rs`).

| Chip | Detection | Sensors | Set fans | Source |
|---|---|---|---|---|
| Nuvoton NCT6779D | ✅ | ✅ | ✅ | LHM |
| Nuvoton NCT6791D | ✅ | ✅ | ✅ (family proven) | LHM |
| Nuvoton NCT6796D, 6796D-R, 6797D, 6798D, 6799D, 6701D | ✅ | 🧪 | 🧪 | LHM (`crates/hwcockpit-hw/src/motherboard/nct/newer.rs`); the NCT5585D and the NCT6796D-S, told apart by their board, are read and written as the chip they answer as |
| Nuvoton NCT6687D | ✅ | 🧪 | 🧪 (with consent) | LHM |
| ITE IT8688E, IT8792E and the other ITE chips with a map | ✅ | 🧪 | 🧪 | LHM |
| Winbond W836xx | ✅ | 🧪 | 🧪 | LHM |
| Fintek F718xx | ✅ | 🧪 | 🧪 | LHM |

## Embedded controller (ASUS desktop boards)

Read only, on the 49 ASUS models the template lists, and only while `general.embedded_controller` is on - off by default, switched with the right "Verwalten" (ADR-0181). On every other board the EC's ports are never touched. The boards and what each has: `docs/03-hardware/asus-embedded-controller.md`.

| Boards | Detection | Sensors | Set fans | Source |
|---|---|---|---|---|
| 47 rows, 49 models of eleven families, Z170 to Z890 and X470 to X870 (`ROWS` in `crates/hwcockpit-hw/src/motherboard/asus_ec.rs`) | by the firmware's maker and product, exactly | 🧪 temperatures, extra headers' speeds, flow, CPU current and voltage; **checked on no board**; tested against a constructed EC | ❌ the EC's headers are measured, never driven | LHM |
| Another maker's notebooks, read through another protocol in the template | - | ❌ not ported (ADR-0181) | ❌ | - |

## Notebook fans through the firmware (ASUS)

Read only, through the status query of the firmware's ATK interface, which Windows publishes in WMI - no driver, no module, no port (ADR-0185). A model whose firmware tables were read is read without a switch; another ASUS model only while `general.asus_firmware_fans` is on - off by default, switched with the right "Verwalten"; any other machine never. The models, the IDs and what each branch does: `docs/03-hardware/asus-notebook-fans.md`.

| Models | Detection | Read fans | Set fans | Source |
|---|---|---|---|---|
| Notebook S5606MA (ASUS Vivobook S 16), firmware tables read on S5606MA.318 (`MODELS` in `crates/hwcockpit-hw/src/acpi/asus.rs`) | by the firmware's maker and product, exactly | 🔶 CPU fan and second fan, in steps of 100 rpm (`crates/hwcockpitd/src/notebook_fans.rs`); the status query asked on the notebook by the probe on 2026-10-21, 540 calls, all answered (`docs/03-hardware/register-dumps/asus-fan-s5606ma-2026-10-21.txt`); **the service's source not yet run on the notebook** | ❌ never - no setter is named in the code (test `no_other_method_is_named_in_the_code` in `acpi/asus.rs`) | the notebook's ACPI tables |
| Every other ASUS model with the interface | by the firmware's maker; the interface opened, no method called | 🧪 behind the switch: CPU, second and middle fan where reported, marked "from tables"; **checked on no such model** | ❌ never | - |

## GPU

| Vendor | API | Temperature | Read fans | Set fans | Restrictions |
|---|---|---|---|---|---|
| NVIDIA | NVAPI; load and memory from Windows' graphics kernel (ADR-0161) | ✅ per thermal target and hot spot | ✅ speed and cooler level; 🧪 where the tachometer measures none, each fan's speed through `ClientFanCoolersGetStatus`, marked "from tables" until its model is proven, read on the GTX 1650 on 2026-10-21 (`docs/03-hardware/register-dumps/nvapi-coolers-gtx1650-2026-10-21.txt`) (`cooler_fans_of` in `crates/hwcockpitd/src/nvidia.rs`) | 🧪 ADR-0041, ADR-0188: through `ClientFanCoolersSetControl` wherever the newer interface answers, else `SetCoolerLevels` (`interface_of` in `crates/hwcockpitd/src/nvidia.rs`); every cooler `writable: false` until a proof by the measured speed has passed on its card's model, the proof run the one writer before it (ADR-0177; `crates/hwcockpitd/src/nvidia/coolers.rs`); proof passed on the GTX 1650 on 2026-10-21, 2032 to 3607 rpm at 80 % and back to 2127 (`docs/03-hardware/register-dumps/proof-gtx1650-2026-10-21.txt`) | no power reading; a cooler no proof run can prove - written through `SetCoolerLevels`, or with no speed of its own reported - is never written and says so as `unmeasured` since 2026-11-28 (`marked` in `crates/hwcockpitd/src/ipc/handlers/sensors.rs`, test `a_cooler_no_proof_run_can_prove_says_so`); whether that is the rule on the RTX series is not known, none has been read; min. 30 % (GT 1030), 41 % (GTX 1650, the status's minimum), 0 RPM only with approval |
| AMD | ADL, `atiadlxx.dll` (ADR-0118); load and memory from Windows' graphics kernel (ADR-0161) | 🧪 edge, hot spot, memory and the others ADL reports, per Overdrive generation | 🧪 speed and duty | – read only; the cooler offered `writable: false` (`crates/hwcockpitd/src/amd.rs`) | **checked on no card**; tested against a made-up library (`docs/03-hardware/gpu-amd.md`) |
| Intel, in the processor | D3DKMT, IGCL, RAPL (ADR-0024); the processor's telemetry (ADR-0184) | ✅ where IGCL reports it; 🧪 the die's minimum and maximum from the processor's telemetry on Core Ultra (Meteor Lake measured on the notebook's dump, Lunar, Panther and Wildcat Lake from Intel's description; `crates/hwcockpitd/src/telemetry.rs`) | – (no fan) | – | `crates/hwcockpit-hw/src/gpu/intel.rs`; the regulator's power from the telemetry from tables |
| Intel Arc cards | IGCL | – | – | – | open |

## CPU

| Family | Access | Temperature | Load/clock/power |
|---|---|---|---|
| Intel Core (with package thermal management) | MSR, RAPL | ✅ package and per core, TjMax and TCC offset (ADR-0151) | ✅ load, clock and voltage per core; package and graphics power (`crates/hwcockpitd/src/cpu.rs`, `crates/hwcockpit-hw/src/rapl.rs`) |
| Intel Core Ultra (Meteor Lake to Nova Lake) | the telemetry at 00:0A.0 through `IntelOOBMSM`, read only, no switch (ADR-0184) | 🧪 PCH, system agent, IPU, display, VPU and media: Meteor Lake laid over the notebook's dump, Lunar, Panther and Wildcat Lake from Intel's description; none on Nova Lake (`crates/hwcockpit-hw/src/cpu/telemetry/table.rs`); built, not checked on hardware | 🧪 the package's power by the telemetry and the cores' regulator's, from tables on every processor (`docs/03-hardware/cpu.md`) |
| AMD Zen (families 17h to 1Ah) | SMN, MSR; SMU commands behind a switch | 🧪 Tctl and the chiplets, from tables (ADR-0045, ADR-0046); 🧪 the SoC's temperature from the SMU's table on Zen 2 and Zen 3, while `general.smu_table` is on | 🧪 load, clock, requested voltage (VID) and power per core, and the regulator's core and SoC voltage (SVI2) on Zen to Zen 3 models the template names, from tables (ADR-0183; `docs/03-hardware/cpu.md`); package power unchecked. 🧪 TDC, EDC and the fabric, uncore and memory clocks from the SMU's power table, off by default and only on the four table versions the template knows, checked against the firmware's memory speed (ADR-0183; `crates/hwcockpit-hw/src/cpu/smu.rs`) - read on no AMD machine |

## Other

| Area | Access | State |
|---|---|---|
| Drives (SATA/NVMe) | S.M.A.R.T., NVMe health log; Windows' disk counters | ✅ temperature and health (ADR-0033, `crates/hwcockpitd/src/storage.rs`); meanings of the maker profiles for Samsung (ADR-0162); activity and read and write rates since 2026-10-27, counters read on the notebook without rights (ADR-0216; `docs/03-hardware/storage-memory-network.md`), not yet met a sleeping hard disk |
| Memory | Windows API; SMBIOS for the modules; SMBus for their temperatures | ✅ usage (ADR-0032, `crates/hwcockpitd/src/memory.rs`) and the list of modules (ADR-0154); 🧪 module temperatures over the SMBus, read only (ADR-0180, `crates/hwcockpit-hw/src/memory/spd.rs`): built and tested against constructed registers, **unproven until a machine shows one**; 🧪 the DRAM temperature from the processor's telemetry on Meteor Lake and later where Intel's description has one (Meteor Lake alone so far), and the memory's and I/O's throughput, from tables (ADR-0184, `docs/03-hardware/storage-memory-network.md`) |
| Network | Windows API | ✅ throughput and Wi-Fi signal (ADR-0035, ADR-0157, `crates/hwcockpitd/src/network.rs`) |
| File sensors | a text file per sensor | dropped on 2026-11-12 (F-023, ADR-0224): a reading from outside comes from a program over the pipe (ADR-0214) |
| Battery (notebook) | Windows' battery class (IOCTLs on a handle that can only read); `GetSystemPowerStatus` for battery saver | 🧪 since 2026-10-20 (ADR-0186, F-038; `crates/hwcockpitd/src/battery.rs`, `crates/hwcockpit-hw/src/battery.rs`): charge level, energy, rate, voltage, time left and temperature where reported as sensors, capacity against design, cycles and chemistry in `system.info`; built and tested against constructed answers, **not yet read from the service on the notebook**, a discharge not measured (`docs/03-hardware/battery.md`). A desktop has none and shows none |
| USB controllers (AIO, hubs), power supplies | HID | 🔶 read since 2026-10-20 (ADR-0182, `crates/hwcockpitd/src/usb.rs`): see "External controllers" above; a device known and not read is named (`system.info`, `usb`). Written, after a proof run per device: the Arctic controller, the MSI coolers, the Kraken X42 to X72 (`crates/hwcockpitd/src/usb/outputs.rs`) |
