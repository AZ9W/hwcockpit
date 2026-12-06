Status: Draft | Updated: 2026-12-05

# Compatibility

What HardwareCockpit reads and controls on which hardware, and how far each of it has been checked. HardwareCockpit is in early development: most of what it knows comes from published register maps and has been seen on few machines. This page says which.

It is kept by hand and brought up to date with every version, but for the first table under "Mainboard", which is generated from the code. The working table behind it, with the evidence for each row, is `docs/01-requirements/hardware-matrix.md`.

## The two marks

Reading and controlling are marked separately, here and in the window.

| Reading | Means | In the window |
|---|---|---|
| **Checked** | Read on at least one real device of the family and held against a recording | no mark |
| **From tables** | Taken from a published map and seen on no device. A reading can be wrong or belong to another input | **Unverified**; **Self-verified** once the chip has confirmed its own identity |
| **Named only** | HardwareCockpit names the device and reads nothing from it | listed without readings |

| Controlling | Means | In the window |
|---|---|---|
| **Checked** | Taken over, driven and handed back on at least one real device of the family | no mark |
| **Experimental** | Possible on your machine after a calibration or after **Prove writing**; the project has seen it on no device | **Chip unchecked** or **Device unchecked** |
| **Read only** | HardwareCockpit never writes to it | no output offered, or one marked **Not provable** |

<!-- Evidence: `crates/hwcockpit-hw/src/motherboard/superio.rs` Verification, Writing; `crates/hwcockpit-ui/src/words/en.rs` trust_mark, writing_mark; `crates/hwcockpitd/src/ipc/handlers/sensors.rs` marked, tests a_cooler_no_proof_run_can_prove_says_so, the_outputs_of_a_card_that_cannot_be_told_apart_say_so -->

An experimental output is not regulated straight away. A fan output with a speed signal is calibrated first, which shows whether the fan follows; a pump, an output without a speed signal and every output of some chips wait for your consent. See [Fan control](fan-control.md#proving-writing).

<!-- Evidence: `crates/hwcockpit-engine/src/plan.rs` tests a_pump_or_an_output_without_a_speed_sensor_waits_for_a_consent, an_output_behind_an_ec_window_waits_for_consent_before_anything; `crates/hwcockpitd/src/hardware.rs` calibrate_first, consent_first -->

## Mainboard

HardwareCockpit names the chip it found on the **Info** page and in the hardware report. Which chip a board carries is the board maker's choice and can differ between two revisions of one board.

<!-- Generated: the table up to the next comment, by scripts/generate-compatibility.ps1 (ADR-0290). Not edited by hand. -->

| Chip | Reading | Controlling | Checked on |
|---|---|---|---|
| Nuvoton NCT6779D, NCT6791D, NCT6792D, NCT6792D-A, NCT6793D, NCT6795D | Checked | Checked | an NCT6779D on an ASUS Z77 board, read; an NCT6791D on an ASUS H87 board, read; an NCT6779D on an ASUS Z77 board, written |
| Nuvoton NCT6796D, NCT6796D-R, NCT6798D, NCT6797D, NCT6799D, NCT6701D | From tables | Experimental | no board |
| Nuvoton NCT6683D, NCT6686D, NCT6687D | From tables | Experimental | no board |
| ITE IT8613E, IT8620E, IT8625E, IT8628E, IT8631E, IT8638E, IT8655E, IT8665E, IT8686E, IT8688E, IT8689E, IT87952E, IT8696E, IT8728F, IT8792E, IT8771E, IT8772E | From tables | Experimental | the registers of an IT8688E on a Gigabyte B550 board, with no second source for its readings; nothing written |
| Winbond W83627HF, W83627THF, W83687THF, W83627EHF, W83627DHG, W83667HG, W83627DHG-P, W83667HG-B | From tables | Experimental | no board |
| Fintek F71882, F71862, F71889F, F71869, F71808E, F71889ED, F71889AD, F71869A/F71811, F71878AD | From tables | Experimental | no board |

<!-- End of the generated table. -->

<!-- Evidence: `crates/hwcockpit-hw/src/motherboard/superio.rs` LEVELS, compatibility_table, ChipModel::register_family, tests every_level_names_the_recordings_it_rests_on, the_list_s_words_follow_the_two_values, the_list_names_every_family_s_chips_and_what_they_were_checked_on; `scripts/generate-compatibility.ps1`; `crates/hwcockpit-hw/src/motherboard/nct.rs` test the_nct6779d_reads_what_the_reference_dump_read; `crates/hwcockpit-hw/src/motherboard/ite.rs` test the_it8688e_reads_what_its_recorded_registers_hold; `docs/03-hardware/register-dumps/write-proof-nct6779d-asus-p8z77-i-deluxe-2026-10-06.txt` -->

Chips outside these families:

| Chip | Reading | Controlling | Checked on |
|---|---|---|---|
| Nuvoton NCT6687D-R (MSI boards of the B840, B850, B860, X870 and Z890 series) | From tables, by the map of the NCT6687D, which is not its own | Read only | no board |
| Fintek F71858, F71811 | From tables | Read only | no board |
| Older ITE chips (IT8705F to IT8726F, IT8790E), Nuvoton NCT6771F, NCT6776F, NCT610xD | Named only | Read only | - |
| Any other chip | Named only, if it answers at all | Read only | - |

<!-- Evidence: `crates/hwcockpit-hw/src/motherboard/superio.rs` refuse_by_board, tests the_write_gate_asks_the_table_not_the_chip, the_gate_refuses_the_nct6687d_r_by_its_board; `crates/hwcockpit-hw/src/motherboard/nct.rs` KNOWN; `crates/hwcockpit-hw/src/motherboard/nct/newer.rs` CHIPS; `crates/hwcockpit-hw/src/motherboard/nuvoton_ec.rs` module doc; `crates/hwcockpit-hw/src/motherboard/ite.rs` LAYOUTS; `crates/hwcockpit-hw/src/motherboard/winbond.rs` LAYOUTS; `crates/hwcockpit-hw/src/motherboard/fintek.rs` LAYOUTS, WRITTEN -->

Known limits:

- **The NCT6683D, NCT6686D and NCT6687D** are controlled only after your consent to the chip.
- **Two chips answering as one.** The NCT6796D-S and the NCT5585D of some ASRock boards answer as an NCT6799D and an NCT6796D-R, and are read and written as those. Checked on no board.
- **A chip that answers as an NCT6687D on a board that names no maker or no product** is read only: without the two names nothing says whether it is the NCT6687D-R.
- **A notebook** has no such chip; its firmware runs the fans. HardwareCockpit reads the fan speeds of ASUS notebooks through the firmware and controls none.
- **The embedded controller of ASUS desktop boards** is a further source of readings on the 49 models listed, behind a switch that is off by default, and checked on no board. It is never written.

<!-- Evidence: `crates/hwcockpit-hw/src/motherboard/nct/newer.rs` module doc; `crates/hwcockpit-hw/src/motherboard/superio.rs` refuse_by_board; `crates/hwcockpit-hw/src/acpi/asus.rs` MODELS, test no_other_method_is_named_in_the_code; `crates/hwcockpit-hw/src/motherboard/asus_ec.rs` ROWS -->

## Graphics cards

| Cards | Reading | Controlling | Checked on |
|---|---|---|---|
| NVIDIA GeForce | Checked: temperatures, hot spot, fan speed, clocks, voltage; load and memory from Windows. No power reading | Experimental: a cooler is written only after **Prove writing** has passed on your card's model on your machine. Never below the card's own minimum | a GTX 1650 (read, written, proof passed); a GT 1030 (read) |
| AMD Radeon | From tables | Read only | no card |
| Intel graphics in the processor | Checked: load, memory, power, and what the driver reports beside them | Read only (no fan) | a Core Ultra 7 155H |
| Intel Arc cards | Not read | Read only | - |

<!-- Evidence: `crates/hwcockpitd/src/nvidia.rs` provable_of, interface_of; `crates/hwcockpitd/src/nvidia/coolers.rs` module doc; `docs/03-hardware/register-dumps/proof-gtx1650-2026-10-21.txt`; `crates/hwcockpit-hw/src/gpu/amd.rs` module doc; `crates/hwcockpitd/src/amd.rs` module doc; `crates/hwcockpit-hw/src/gpu/intel.rs` module doc -->

Known limits:

- **A cooler marked "Not provable".** A proof run needs a speed the card reports for that cooler. A card written through the older interface, or one that reports no speed per cooler, has none: HardwareCockpit reads the cooler and the card keeps regulating it. Whether this is the rule on the GeForce RTX series is not known - no such card has been read yet.
- **Two identical NVIDIA cards** that cannot be told apart are read and not regulated ("Not assignable").
- **Standing still** below the card's minimum is the card's own automatic, which HardwareCockpit hands the cooler back to.

<!-- Evidence: `crates/hwcockpitd/src/ipc/handlers/sensors.rs` marked, test a_cooler_no_proof_run_can_prove_says_so; `crates/hwcockpitd/src/nvidia.rs` provable_of; `crates/hwcockpitd/src/nvidia/coolers.rs` module doc -->

## Processors

Read only, always.

| Processors | Reading | Checked on |
|---|---|---|
| Intel Core from the second generation on | Package and core temperatures, the limit and its offset, clock, voltage, power; every newer model is read the same way | a Core i7-3770K and a Core Ultra 7 155H; no 12th to 15th generation desktop part |
| Intel Core Ultra, the further temperatures and power of the processor's telemetry | From tables but for the Core Ultra 7 155H; not on Arrow Lake | a Core Ultra 7 155H |
| AMD Ryzen (families 17h to 1Ah) | Tctl, clock, power; the chiplets' temperatures and the regulator's voltages on the models listed | a Ryzen 5 3600; no Zen 3, Zen 4 or Zen 5 part |
| Other AMD processors | Not read; the emergency rule has no source on them | - |

<!-- Evidence: `crates/hwcockpit-hw/src/cpu/intel.rs` module doc; `crates/hwcockpit-hw/src/cpu/telemetry/table.rs` NAMED tables; `crates/hwcockpit-hw/src/cpu/amd.rs` module doc; `crates/hwcockpit-hw/src/cpu/amd/ccd.rs` module doc; `docs/03-hardware/register-dumps/cpu-i7-3770k-2026-10-20.txt`; `docs/03-hardware/register-dumps/cpu-core-ultra-7-155h-2026-10-20.txt`; `docs/03-hardware/register-dumps/cpu-ryzen-5-3600-2026-10-21.txt` -->

Known limits:

- **AMD's temperature limit** is stated per part and reported by no register. HardwareCockpit knows it for the parts in its table - among them the common desktop parts of the Ryzen 3000, 5000, 7000, 8000 and 9000 series - and assumes 95 °C for every other. Where the window describes the emergency rule it says which of the two holds on your machine.
- **The core voltage on Ryzen 7000 and later** is decoded the way it is on earlier parts and has been seen on none of them.

<!-- Evidence: `crates/hwcockpit-hw/src/cpu/amd/limits.rs` PARTS, test every_part_is_found_by_its_brand_string; `crates/hwcockpitd/src/emergency.rs` Basis; `crates/hwcockpit-ui/src/words/en.rs` rule_basis; `crates/hwcockpit-hw/src/cpu/amd/visit.rs` requested_volts -->

## Drives, memory, battery, network

Read only, always.

| What | Reading | Checked on |
|---|---|---|
| NVMe drives | Temperature, the health page | the page's decoding against a constructed page |
| SATA drives | Temperature, S.M.A.R.T.; the attributes' meanings for Samsung drives | a Samsung SSD 830 |
| Drives behind a USB bridge or a RAID controller, memory cards | Mostly nothing: listed as silent | - |
| Memory usage and the list of modules | Checked | three machines |
| Module temperatures (DDR4 and DDR5 modules with a sensor) | From tables; no module with a sensor has been read yet | - |
| Battery of a notebook | Charge, rate, voltage, capacity against design | one notebook |
| Network throughput, the Wi-Fi signal | From Windows | - |

<!-- Evidence: `crates/hwcockpit-hw/src/storage.rs` module doc; `crates/hwcockpit-hw/src/storage/ata.rs` module doc; `crates/hwcockpit-hw/src/storage/nvme.rs` module doc; `crates/hwcockpit-hw/src/storage/profile.rs` module doc; `crates/hwcockpit-hw/src/memory/spd.rs` module doc; `crates/hwcockpit-hw/src/memory/firmware.rs` tests; `crates/hwcockpit-hw/src/battery.rs` module doc; `crates/hwcockpit-hw/src/network.rs` module doc -->

## USB coolers, fan controllers and power supplies

| Devices | Reading | Controlling | Checked on |
|---|---|---|---|
| Aqua Computer aquaero | Checked | Read only | one device |
| Aqua Computer Octo, Quadro, D5 Next, Farbwerk, High Flow Next, Aquastream, MPS | From tables | Read only | no device |
| NZXT Kraken X42, X52, X62, X72 | From tables | Experimental, with firmware 6.2.0 only and after **Prove writing** on your device | no device |
| NZXT Kraken X3, Z3, 2023, 2023 Elite, Elite v2 | From tables | Read only | no device |
| Arctic fan controller | From tables | Experimental, after **Prove writing** | no device |
| MSI CoreLiquid S280, S360, S360 MEG, X360, X240, D360, D240 | From tables | Experimental, after **Prove writing** | no device |
| Razer PWM fan controller, AeroCool P7-H1, Corsair HXi and RMi power supplies, MSI MEG Ai1300P | From tables | Read only | no device |
| NZXT GRID+ V3, Corsair AX1600i | Named only | Read only | - |
| Any other USB device | Not known | - | - |

<!-- Evidence: `crates/hwcockpit-hw/src/controller.rs` MODELS; `crates/hwcockpit-hw/src/controller/aquacomputer.rs` tests; `crates/hwcockpit-hw/src/controller/writing.rs` module doc; `crates/hwcockpitd/src/usb/outputs.rs` test the_outputs_wait_for_their_device_s_proof; `docs/03-hardware/usb-devices.md` -->

Known limits: a device is known by its USB identifiers alone. Two devices of one model are numbered in the order found, and a second one plugged in later can change the number of the first.

A Kraken X42, X52, X62 or X72 is controlled only where it reports firmware 6.2.0, the one version the command is known to work on. With any other version, or where the cooler names none, HardwareCockpit reads it and marks its pump and fans "Andere Firmware"; the cooler regulates them itself.

<!-- Evidence: `crates/hwcockpit-hw/src/controller.rs` MODELS and the numbering of devices; `crates/hwcockpitd/src/usb/outputs.rs` test a_kraken_x_of_another_firmware_is_read_and_never_written; `crates/hwcockpit-ui/src/words/de.rs` writing_mark; `docs/03-hardware/usb-devices.md` -->

## My hardware is not here, or is marked "From tables"

A report from your machine is what moves a row. It only reads, names neither the computer nor a serial number, and is saved where you choose - see [Reports](troubleshooting.md#reports) for how to create one and the project's `CONTRIBUTING.md` for what happens with it.

<!-- Evidence: `crates/hwcockpitd/src/diagnose.rs` Pseudonyms, test a_report_names_neither_the_machine_nor_a_serial_number; `CONTRIBUTING.md` -->
