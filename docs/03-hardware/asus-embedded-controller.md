Status: Draft | Updated: 2026-11-08

# The ASUS embedded controller

The sensors of the embedded controller (EC) on many ASUS desktop boards - the chipset's, the VRM's and the processor package's temperatures, the T-sensor header, water in and out of a loop, the water flow, the speeds of headers the Super I/O chip does not see, the processor's current and core voltage - **read only, on a listed board, and only while the setting `general.embedded_controller` is on** (ADR-0181). The table, the families and the protocol are `crates/hwcockpit-hw/src/motherboard/asus_ec.rs`; the service's source on top of them is `crates/hwcockpitd/src/embedded.rs`.

**Checked on no board.** The ASUS P8Z77-I DELUXE and the ASUS H87M-PRO of the test machines are older than the oldest family (test `a_board_is_found_by_its_name_and_its_maker` in `asus_ec.rs`), and the notebook's EC is not an ASUS desktop EC. Every row and every address below is ported from LibreHardwareMonitor 0.9.6 (`LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/EC/EmbeddedController.cs`) and tested against a constructed EC - nothing else. A board revision whose EC differs from its row gives plausible wrong numbers, not an error. The first user who switches it on is the first record, through the diagnostic report (below).

## Which boards

- **By the firmware's names, exactly.** A board is listed where the firmware's baseboard maker is ASUS and its product, compared as a whole without regard to case, is one of the 49 models below (`listed` in `asus_ec.rs`, through `maker_of` and `model_of` in `crates/hwcockpit-hw/src/motherboard/board.rs`; tests `every_board_is_found_by_its_name_and_its_registers_are_sorted`, `every_model_is_one_the_identification_knows`). The template matches the model alone; the maker is HardwareCockpit's addition, so that another maker's board of the same name gets no ASUS map.
- **Every other board** - and every board without the firmware's names - has no source at all: the EC's ports `0x62` and `0x66` are never touched, and `system.info` says `unlisted` (`open` in `crates/hwcockpitd/src/embedded.rs`; test `an_unlisted_board_has_no_source`). The EC has no identifier to ask, and there is no probe for one.
- **47 rows for 49 models** (test `the_table_has_the_template_s_asus_rows`), the template's ASUS rows in its order; its 25 rows for another maker's notebooks, read through another protocol, are not ported (ADR-0181).
- **The PRIME X470-PRO's VRM** is named twice in the template; here it is one sensor (test `the_prime_x470_pro_has_one_vrm`).

| Firmware's product | Model key | Family | Sensors |
|---|---|---|---|
| ROG STRIX B850-E GAMING WIFI | `ROG_STRIX_B850_E_GAMING_WIFI` | AMD 800 | CPU package, VRM, T-sensor |
| ROG CROSSHAIR X870E DARK HERO | `ROG_CROSSHAIR_X870E_DARK_HERO` | AMD 800 | T-sensor |
| ROG CROSSHAIR X870E HERO BTF | `ROG_CROSSHAIR_X870E_HERO_BTF` | AMD 800 | CPU, CPU package, board, VRM, T-sensor, CPU optional fan |
| ROG CROSSHAIR X870E HERO | `ROG_CROSSHAIR_X870E_HERO` | AMD 800 | CPU, CPU package, board, VRM, T-sensor, CPU optional fan |
| TUF GAMING X870-PLUS WIFI | `TUF_GAMING_X870_PLUS_WIFI` | AMD 800 | VRM, CPU optional fan |
| ROG STRIX X870E-E GAMING WIFI | `ROG_STRIX_X870E_E_GAMING_WIFI` | AMD 800 | CPU, CPU package, board, VRM, CPU optional fan |
| PRIME X470-PRO | `PRIME_X470_PRO` | AMD 400 | chipset, CPU, board, VRM, CPU optional fan, CPU current, CPU core voltage |
| PRIME X570-PRO | `PRIME_X570_PRO` | AMD 500 | chipset, CPU, board, VRM, T-sensor, chipset fan |
| ProArt X570-CREATOR WIFI | `PROART_X570_CREATOR_WIFI` | AMD 500 | chipset, CPU, board, VRM, T-sensor, CPU optional fan, CPU current, CPU core voltage |
| Pro WS X570-ACE | `PRO_WS_X570_ACE` | AMD 500 | chipset, CPU, board, VRM, chipset fan, CPU current, CPU core voltage |
| ROG CROSSHAIR VIII HERO, ROG CROSSHAIR VIII HERO (WI-FI), ROG CROSSHAIR VIII FORMULA | `ROG_CROSSHAIR_VIII_HERO`, `ROG_CROSSHAIR_VIII_HERO_WIFI`, `ROG_CROSSHAIR_VIII_FORMULA` | AMD 500 | chipset, CPU, board, T-sensor, VRM, water in, water out, CPU optional fan, chipset fan, flow, CPU current, CPU core voltage |
| ROG CROSSHAIR X670E EXTREME | `ROG_CROSSHAIR_X670E_EXTREME` | AMD 600 | water in, water out, CPU optional fan |
| ROG CROSSHAIR X670E HERO | `ROG_CROSSHAIR_X670E_HERO` | AMD 600 | water in, water out, CPU optional fan |
| ROG CROSSHAIR X670E GENE | `ROG_CROSSHAIR_X670E_GENE` | AMD 600 | water in, water out, CPU optional fan |
| ROG STRIX X670E-E GAMING WIFI | `ROG_STRIX_X670E_E_GAMING_WIFI` | AMD 600 | water in, water out, CPU optional fan |
| ROG STRIX X670E-F GAMING WIFI | `ROG_STRIX_X670E_F_GAMING_WIFI` | AMD 600 | water in, water out, CPU optional fan |
| ROG CROSSHAIR VIII DARK HERO | `ROG_CROSSHAIR_VIII_DARK_HERO` | AMD 500 | chipset, CPU, board, T-sensor, VRM, water in, water out, CPU optional fan, flow, CPU current, CPU core voltage |
| ROG CROSSHAIR VIII IMPACT | `ROG_CROSSHAIR_VIII_IMPACT` | AMD 500 | chipset, CPU, board, T-sensor, VRM, chipset fan, CPU current, CPU core voltage |
| ROG STRIX B550-E GAMING | `ROG_STRIX_B550_E_GAMING` | AMD 500 | chipset, CPU, board, T-sensor, VRM, CPU optional fan |
| ROG STRIX B550-I GAMING | `ROG_STRIX_B550_I_GAMING` | AMD 500 | chipset, CPU, board, T-sensor, VRM, VRM heat sink fan, CPU current, CPU core voltage |
| ROG STRIX X570-E GAMING | `ROG_STRIX_X570_E_GAMING` | AMD 500 | chipset, CPU, board, T-sensor, VRM, chipset fan, CPU current, CPU core voltage |
| ROG STRIX X570-E GAMING WIFI II | `ROG_STRIX_X570_E_GAMING_WIFI_II` | AMD 500 | chipset, CPU, board, T-sensor, VRM |
| ROG STRIX X570-F GAMING | `ROG_STRIX_X570_F_GAMING` | AMD 500 | chipset, CPU, board, T-sensor, chipset fan |
| ROG STRIX X570-I GAMING | `ROG_STRIX_X570_I_GAMING` | AMD 500 | T-sensor, VRM heat sink fan, chipset fan, CPU current, CPU core voltage, chipset, VRM |
| ROG STRIX Z370-G GAMING | `ROG_STRIX_Z370_G_GAMING` | Intel Z370 | chipset, T-sensor, CPU optional fan, water pump |
| ROG STRIX Z390-E GAMING | `ROG_STRIX_Z390_E_GAMING` | Intel 300 | VRM, chipset, T-sensor, CPU optional fan |
| ROG STRIX Z390-F GAMING | `ROG_STRIX_Z390_F_GAMING` | Intel 300 | VRM, chipset, T-sensor, CPU optional fan |
| ROG STRIX Z390-I GAMING | `ROG_STRIX_Z390_I_GAMING` | Intel 300 | VRM, chipset, T-sensor |
| ROG MAXIMUS XI FORMULA | `ROG_MAXIMUS_XI_FORMULA` | Intel 300 | VRM, chipset, water in, water out, T-sensor, CPU optional fan |
| ROG MAXIMUS XII FORMULA | `ROG_MAXIMUS_XII_Z490_FORMULA` | Intel 400 | T-sensor, VRM, water in, water out, flow |
| ROG STRIX Z690-A GAMING WIFI D4 | `ROG_STRIX_Z690_A_GAMING_WIFI_D4` | Intel 600 | T-sensor, VRM |
| ROG STRIX Z690-G GAMING WIFI | `ROG_STRIX_Z690_G_GAMING_WIFI` | Intel 600 | T-sensor, VRM |
| ROG MAXIMUS Z690 HERO | `ROG_MAXIMUS_Z690_HERO` | Intel 600 | T-sensor, water in, water out, flow |
| ROG MAXIMUS Z690 FORMULA | `ROG_MAXIMUS_Z690_FORMULA` | Intel 600 | T-sensor, VRM, water in, water out, water block in, flow |
| ROG MAXIMUS Z690 EXTREME GLACIAL | `ROG_MAXIMUS_Z690_EXTREME_GLACIAL` | Intel 600 | VRM, water in, water out, water block in, flow |
| ROG MAXIMUS Z790 HERO | `ROG_MAXIMUS_Z790_HERO` | Intel 700 | VRM, T-sensor, water in, water out, flow (count), CPU optional fan |
| ROG MAXIMUS Z790 DARK HERO | `ROG_MAXIMUS_Z790_DARK_HERO` | Intel 700 | VRM, CPU optional fan, T-sensor, water in, water out, flow (count) |
| Z170-A | `Z170_A` | Intel 100 | T-sensor, chipset, water pump, CPU current, CPU core voltage |
| Z170 PRO GAMING | `Z170_PRO_GAMING` | Intel 100 | chipset, VRM, T-sensor |
| PRIME Z690-A | `PRIME_Z690_A` | Intel 600 | T-sensor, VRM |
| ROG STRIX Z790-I GAMING WIFI | `ROG_STRIX_Z790_I_GAMING_WIFI` | Intel 700 | T-sensor, T-sensor 2 |
| ROG STRIX Z790-E GAMING WIFI | `ROG_STRIX_Z790_E_GAMING_WIFI` | Intel 700 | water in |
| ROG STRIX Z790-E GAMING WIFI II | `ROG_STRIX_Z790_E_GAMING_WIFI_II` | Intel 700 | T-sensor, VRM, CPU optional fan |
| ROG STRIX Z890-E GAMING WIFI | `ROG_STRIX_Z890_E_GAMING_WIFI` | Intel 800 | T-sensor, VRM |
| ROG MAXIMUS Z790 FORMULA | `ROG_MAXIMUS_Z790_FORMULA` | Intel 700 | water in, water out |
| ROG MAXIMUS XII HERO (WI-FI) | `ROG_MAXIMUS_XII_HERO_WIFI` | Intel 400 | T-sensor, chipset, VRM, water in, water out, CPU current, CPU optional fan, flow |
| ROG STRIX X870-I GAMING WIFI | `ROG_STRIX_X870_I_GAMING_WIFI` | AMD 800 | CPU, CPU package, board, VRM |

## The families

Each family is a map of what sits at which EC address in that generation (`source` in `asus_ec.rs`). An address is the bank in the high byte and the register in the low byte: `0x0100` is register `0x00` of bank 1.

| Family | Temperatures | Speeds, voltage, current, flow |
|---|---|---|
| AMD 400 | chipset 3A, CPU 3B, board 3C, T-sensor 3D, VRM 3E, water in 010D, water out 010B | CPU core voltage A2, CPU optional fan BC, VRM heat sink fan B2, flow B4, CPU current F4 |
| AMD 500 | chipset 3A, CPU 3B, board 3C, T-sensor 3D, VRM 3E, water in 0100, water out 0101 | CPU core voltage A2, CPU optional fan B0, VRM heat sink fan B2, chipset fan B4, flow BC, CPU current F4 |
| AMD 600 | water in 0100, water out 0101 | CPU optional fan B0 |
| AMD 800 | CPU 30, CPU package 31, board 32, VRM 33, T-sensor 36 (or 35 on the B850-E) | CPU optional fan B0 |
| Intel 100 | chipset 3A, T-sensor 3D, VRM 3E | water pump BC, CPU current F4, CPU core voltage A2 |
| Intel 300 | chipset 3A, T-sensor 3D, VRM 3E, water in 0100, water out 0101 | CPU optional fan B0 |
| Intel Z370 | chipset 3A, T-sensor 3D | CPU optional fan BC, water pump BE |
| Intel 400 | chipset 3A, T-sensor 3D, VRM 3E, water in 0100, water out 0101 | CPU optional fan B0, flow BE, CPU current F4 |
| Intel 600 | T-sensor 3D, VRM 3E, water in 0100, water out 0101, water block in 0102 | flow BE |
| Intel 700 | VRM 33, T-sensor 0109, T-sensor 2 0105, water in 0100, water out 0101 | CPU optional fan B0, flow as the count BC |
| Intel 800 | VRM 33, T-sensor 010C | - |

The Intel 800 family's addresses are the template's (line 550) and have not been seen on a board.

## What a reading is

`Source::value` and `Board::values` in `asus_ec.rs`; test `each_kind_is_converted_as_the_template_converts_it`.

- **A temperature** is one byte, two's complement, in °C. The T-sensor and water inputs read -40 where nothing is connected; that is a missing reading, not -40 °C (test `a_blank_value_is_missing` in `crates/hwcockpitd/src/embedded.rs`).
- **A speed** is two bytes, most significant first, in rpm; **the voltage** two bytes in millivolts; **the current** one byte without a sign, in amperes.
- **The flow** is a count of pulses. Where the template's factor and its unit agree - a count divided by 42 is litres per minute, times 60 the litres per hour its kind stands for - it is offered as `flow` in l/h. On the Intel 700 family the template divides by 42 alone under the same unit, which would be litres per minute; there it is offered as the raw count (`count/water-flow`) until a record shows which holds (ADR-0181; test `the_flow_is_litres_per_hour_or_the_count`).

## The identifiers

`ec/asus/<kind>/<what>`, by what is measured and never by an index, so that a row that gains a sensor renumbers nothing (ADR-0181; `sensor_id` in `crates/hwcockpitd/src/embedded.rs`; test `the_sensors_are_named_by_what_they_measure`):

- `temp/`: `chipset`, `cpu`, `cpu-package`, `motherboard`, `t-sensor`, `t-sensor-2`, `vrm`, `water-in`, `water-out`, `water-block-in`
- `fan/`: `cpu-optional`, `vrm-heat-sink`, `chipset`, `water-pump`
- `volt/cpu-core`, `current/cpu`, `flow/water`, and on the Intel 700 family `count/water-flow` instead of the flow

None of them is the emergency rule's source: that is the processor's own (ADR-0020), and the EC's processor temperature stands beside it.

## How the EC is reached

Through the PawnIO module `LpcACPIEC` of release 0.2.11, which allows the ports `0x62` and `0x66` and nothing else (`LpcACPIEC.p`, `is_port_allowed`; `LPC_ACPI_EC` in `crates/hwcockpit-hw/src/modules.rs`, digest pinned, test `the_embedded_controller_module_matches_its_pinned_digest`), and the interface of the ACPI specification, chapter 12: `0x66` is the command register when written and the status register when read, `0x62` the data register; status bit 0 (`OBF`) says a byte waits for the host, bit 1 (`IBF`) that the EC has not taken the last byte written.

- **A byte is read** with `RD_EC` (`0x80`): once `IBF` is clear the command, once it is clear again the address, and the byte from the data port once `OBF` is set (`Channel::read`).
- **The bank** is register `0xFF`; the sensors sit in banks 0 and 1. A cycle reads `0xFF` first, writes another bank with `WR_EC` (`0x81`, address `0xFF`) only where a register lies in it, and writes the bank it found back at the end - only where it changed it (`cycle`; tests `a_cycle_reads_every_sensor_and_puts_the_bank_back`, `nothing_but_reads_and_the_bank_is_ever_sent`, `a_board_in_bank_0_writes_nothing`). Under ADR-0087 the bank register is a select register, and writing it and putting it back counts as reading. A bank found other than 0 is a sign that the firmware was using the EC; the service says so once in its log.
- **Nothing else is sent.** The ports are reached through a private trait that takes a `Command`, which has `RD_EC` and `WR_EC` only, and `WR_EC` goes out from one function, always to `0xFF`. The constructed EC of the tests fails a test on any other command, on a `WR_EC` to another address, on a byte written while `IBF` is set and on a read of the data port without `OBF`.
- **The lock.** `Global\Access_EC`, the name the module asks every caller to hold (`EC_MUTEX` in `crates/hwcockpit-hw/src/motherboard/bus_lock.rs`; test `the_ec_lock_is_the_one_the_module_asks_for`), for every cycle, created with ADR-0101's access list and never gone around: a cycle without it sends nothing and counts towards nothing (test `a_held_lock_sends_nothing`). The firmware does not take it, and its own lock - an AML mutex or the ACPI global lock - is out of reach (ADR-0181).

### Where this departs from the template

- **The handshake is never skipped.** The template reads the data port without `OBF` after twenty failed waits. Here a wait - sixteen asks at once, then twenty a millisecond's pause apart - that runs out ends the cycle, and its readings are missing, never the last ones (ADR-0117).
- **No other transaction's byte is taken.** A transaction starts only with `OBF` clear; a byte waiting there belongs to another transaction and is left alone (test `somebody_else_s_byte_is_not_taken`).
- **Nothing is retried within a cycle;** one failed byte is one missing cycle.
- **It stops.** Five failed cycles in a row stop the reading for the run - `state: "stopped"`, `reason: "no_answer"` -, and a bank that cannot be put back after three attempts stops it at once, `bank_not_restored` (tests `an_ec_that_does_not_answer_is_left_alone`, `a_failure_in_bank_1_still_puts_the_bank_back`, `a_bank_that_cannot_be_put_back_stops_the_reading`). Switching it off and on again opens the EC afresh.

## The switch

- **`general.embedded_controller`,** off by default and absent from the file while off; changing it takes the right "Verwalten" (ADR-0142; `ONLY_MANAGE_MAY` in `crates/hwcockpitd/src/ipc/handlers/config.rs`; tests `only_an_elevated_client_may_switch_the_embedded_controller`, `without_manage_the_embedded_controller_is_kept` in `crates/hwcockpitd/src/ipc.rs`). The command line has `hwcockpit embedded-controller [on|off]` (`crates/hwcockpit/src/embedded.rs`).
- **Takes effect without a restart.** The source looks at the configuration in force before every pass; switched on, it loads the module and offers the sensors from the next pass, switched off it drops the module and offers none, so a curve on one of them falls to its output's failure behaviour (ADR-0025; `EmbeddedSource` in `crates/hwcockpitd/src/embedded.rs`; tests `the_switch_decides_whether_the_ec_is_touched`, `the_switch_follows_the_configuration`).
- **What the window is told:** `system.info` carries `embedded_controller` with `listed`, the model, the prefix and the state - `unlisted`, `off`, `reading`, `no_driver`, `stopped` with its reason - and a change sends `system.changed` (`docs/02-architecture/ipc.md`). The window's words for each are `ec_state` in `crates/hwcockpit-ui/src/words/de.rs`, and what reading costs is `EC_RISK` there.
- **The switch in the window** is a card "Embedded Controller" on the settings page, under the approved accounts and only where `listed` is true: the tick box, what reading brings, what it costs - printed beside the box whether it is on or off - and what the service does now, in the colour of a setting that does not decide where it is on and stopped or without a driver. Locked without the service, before the configuration has been read and without "Verwalten", with the reason at the card's foot; a change is stored through the window's copy of the configuration and said in a receipt (`crates/hwcockpit-ui/src/pages/settings/firmware.rs`, shown from `crates/hwcockpit-ui/src/pages/settings.rs`; tests `the_embedded_controller_stands_under_the_approved_accounts_on_a_listed_board`, `the_embedded_controller_says_what_it_costs_off_and_on` and `the_embedded_controller_is_written_on_and_off_and_said` in `crates/hwcockpit-ui/src/pages/settings/cases.rs`).
- **The sensors page's line** (`ec_off_note`) stands under the table, after the lines of the USB devices that are not read, on a listed board while the state is `off` - under every kind and every search, because it stands for readings of kinds the window cannot know before they are read (`ec_off` in `crates/hwcockpit-ui/src/pages/sensors.rs`; tests `the_ec_switched_off_is_said_once_under_the_table_on_a_listed_board` and the four after it in `crates/hwcockpit-ui/src/pages/sensors/cases.rs`). Both seen in the made-up service only (`--mock-ec=asus`).

## The diagnostic report

On a listed board with the switch on, the report carries the EC's registers of banks 0 and 1 - every one but the bank register, read as a cycle reads them and with the bank put back (`write_embedded_controller` in `crates/hwcockpitd/src/diagnose.rs`, `Ec::dump` in `asus_ec.rs`; test `a_dump_reads_both_banks_and_puts_the_bank_back`). Elsewhere it says whether the board is listed and that the ports were not touched.
