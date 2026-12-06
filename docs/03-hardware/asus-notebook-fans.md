Status: Draft | Updated: 2026-12-05

# An ASUS notebook's fans, through the firmware

The speeds of an ASUS notebook's fans - **read only, through the status query `DSTS` of the firmware's ATK interface**, which Windows' own ACPI-WMI mapper publishes in `ROOT\WMI` (ADR-0185). No driver of HardwareCockpit's own, no PawnIO module, no port, no bus lock. A model whose firmware tables were read is read without a switch; another ASUS model only while the setting `general.asus_firmware_fans` is on; any other machine never. The fan mode the firmware reports goes into the reports alone.

The closed call set, the decoding and the table of models are `crates/hwcockpit-hw/src/acpi/asus.rs`; the WMI client with its single `ExecMethod` is `crates/hwcockpit-hw/src/acpi/asus/wmi.rs`; the service's source on top of them is `crates/hwcockpitd/src/notebook_fans.rs`.

**Checked on one machine, by the probe.** On the notebook (S5606MA, firmware S5606MA.318) `crates/hwcockpit-hw/examples/probe-asus-fan.rs` asked the status query once a second for three minutes on 2026-10-21: 540 calls, all answered, none timed out, about 6 ms each, 151 ms at most; the second fan is fitted (`docs/03-hardware/register-dumps/asus-fan-s5606ma-2026-10-21.txt`). **The service's source has not run on the notebook yet**; it is tested against a constructed firmware (the tests of `notebook_fans.rs`). No other ASUS model has been checked.

## The interface

- **The device** `ACPI\PNP0C14\ATK`, its WMI instance `ACPI\PNP0C14\ATK_0` (`DEVICE` and `is_atk_instance` in `acpi/asus.rs`; test `the_atk_instance_is_the_device_and_an_index`).
- **The class** `AsusAtkWmi_WMNB` in `ROOT\WMI` (`CLASS`, `NAMESPACE`). Its instances are given to an elevated process only; the service runs as LocalSystem. Opening it (`Atk::open` in `wmi.rs`) describes the class and lists its instances' names - no method of it is called.
- **The method** `DSTS` (`METHOD`), a device ID in (`Device_ID`), a 32-bit status out (`device_status`). It is the only method name the crate can send; the setter and the initialiser are named nowhere in its code or its examples (test `no_other_method_is_named_in_the_code`), and `ExecMethod` is called in one place (test `exec_method_is_called_in_one_place`).
- **Semi-synchronous, with a timeout:** each call waits at most the caller's timeout for its answer; one that has not answered is kept, and until it has, nothing is sent behind it (`AtkError::Busy`, `Atk::status` in `wmi.rs`). The firmware evaluates one call at a time.

## The IDs

A device ID is a variant of `Device` in `acpi/asus.rs`, never a number from the configuration, the protocol or the window (test `every_call_is_the_status_query_of_one_of_four_ids`):

| ID | `Device` | Identifier | On the notebook's firmware (S5606MA.318) | Asked |
|---|---|---|---|---|
| `0x00110013` | `CpuFan` | `acpi/asus/fan/cpu` | reads two bytes of the EC's memory window, returns the speed in hundreds of rpm | listed row; switch path |
| `0x00110014` | `SecondFan` | `acpi/asus/fan/gpu` | the same for the second fan, which is fitted | listed row; switch path |
| `0x00110031` | `MidFan` | `acpi/asus/fan/mid` | no branch of its own: handed to the system management mode | switch path only, never on a listed row |
| `0x00110019` | `FanMode` | - (no sensor) | reads the mode's low four bits under fixed flags `0x0A070000` | listed row, for the reports |

- **A listed model is asked its row** (`MODELS`; `asked` in `acpi/asus.rs`): on the notebook the CPU fan, the second fan and the mode, whatever the switch says (test `no_listed_model_asks_the_middle_fan`).
- **Another ASUS model, with the switch on, is asked `UNLISTED_FANS`**: the CPU fan, the second fan and the middle fan - the closed set of ADR-0185, which the switch path takes as well. No mode: a mode ID is a row's (test `an_unlisted_model_is_asked_only_behind_the_switch`). The middle fan's ID goes to the system management mode on the one firmware read, which is why no listed row names it; on a model nobody has read it is asked at the owner's choice, as the other two are.
- **The second fan** is named after its ID "gpu" in the identifier and "Fan 2" by the service (`Device::name`), never after a graphics card the notebook does not have; the window writes "Lüfter 2" (`notebook_fan_name` in `crates/hwcockpit-ui/src/words/de.rs`, applied in `crates/hwcockpit-ui/src/wiring.rs`).

## The answers

- **A fan** (`fan` in `acpi/asus.rs`): the speed in hundreds of rpm in the low 16 bits, bit 16 set where the firmware reports the fan, bit 19 a flag whose meaning is not known (never set in the probe's run). Shown as `hundreds · 100` rpm, in steps of 100. `0xFFFFFFFE` is "unsupported"; bit 16 clear is "absent"; a bit no branch read sets is "unexpected"; more than 200 hundreds is out of bounds - each of the four a missing reading (tests `a_fan_s_speed_is_its_hundreds_with_bit_16`, `unsupported_nought_and_all_ones_are_no_reading`, `a_speed_above_bounds_is_missing`).
- **The mode** (`mode`): the low four bits and the flags above them, kept raw and given no name (ADR-0185).

## Which machines

`gate` in `acpi/asus.rs`, by the firmware's baseboard maker and product (SMBIOS type 2) and its version (type 0, `firmware_version` in `crates/hwcockpit-hw/src/memory/firmware.rs`); the product is matched whole, without regard to case (test `the_notebook_is_listed_and_others_are_not`):

- **Listed** - the notebook, `S5606MA`. Read from the start. Whether the firmware running is the version its tables were read on is a record, not a condition (`same_firmware`).
- **Unlisted** - another ASUS machine. The source is built and opens the interface at its first enumeration, to know whether there is anything to switch on; nothing is asked until the switch is on (test `an_unlisted_model_is_asked_only_while_switched_on` in `notebook_fans.rs`). An ASUS desktop board has no such interface and says `no_interface` (test `without_the_interface_nothing_is_offered`).
- **Other** - another maker's machine, or one whose firmware names no maker: no source at all, WMI is not touched, `system.info` says `unlisted`.

## The service's source

`NotebookFanSource` in `crates/hwcockpitd/src/notebook_fans.rs`:

- **A thread of its own for COM.** The WMI client cannot move between threads, and a source is moved onto its sampler's thread; so the client lives on a thread of the source's own (`Thread`), started at the first enumeration, and the sampler's pass hands it the fans to ask and waits for the answers. That thread ends, and undoes COM where it initialised it, when the source is dropped.
- **At most once a second** (`ASK_EVERY`): in a pass less than a second after the last ask, the last answers are offered again; at the default cycle of 1 s that is every pass (test `the_fans_are_asked_once_a_second_at_most`). The ADR's bound is once a second per ID and never faster than the pass; two calls of about 6 ms each cost some 12 ms a second.
- **Each call waits at most two seconds** (`TIMEOUT`), the probe's timeout and more than ten times its slowest call.
- **At start each fan is asked once**, and only those with bit 16 are offered (test `an_absent_fan_is_not_offered_and_an_odd_answer_is_missing`). Asks at start that failed are made again in the next pass.
- **After three passes in a row in which no fan answered** (`FAILED_PASSES_BEFORE_STOP`) the source stops asking - until the service restarts, or on a model not listed until its switch is turned off and on again - and says `stopped` with `no_answer` or `failed` (tests `repeated_timeouts_stop_the_asking`, `repeated_refusals_stop_with_failed`). A failed pass is a missing reading, never the last value; an answer the decoding does not take is a missing reading and no failure.
- **Sensors only.** The fans are of the kind speed (rpm), curve and alarm sources; the source implements `SensorSource`, offers no output, and is never the emergency rule's source (test `the_notebook_is_read_without_a_switch`). A fan at 0 rpm is normal on an idle notebook and raises nothing: F-047's "fan stopped" needs a paired output.
- **"From tables" on a model not listed**: while such a model's fans are read, `system.info` declares `acpi/asus/` at that trust (`Status::sources`; `Facts::sources` in `crates/hwcockpitd/src/ipc.rs`). A listed model's declare nothing.

## What is said

`system.info`'s `notebook_fans` (`NotebookFans` in `crates/hwcockpit-ipc/src/protocol.rs`; `docs/02-architecture/ipc.md`): the maker, the model, `listed`, the firmware, `same_firmware` on a listed model, `state` - `unlisted`, `off`, `reading`, `stopped`, `no_interface` - with its `reason`, and the identifiers offered. A change makes the service say `system.changed`.

## The switch

`general.asus_firmware_fans` (`General` in `crates/hwcockpit-config/src/lib.rs`): off by default and then absent from the file (test `the_asus_firmware_fans_are_off_and_unwritten_by_default` in `crates/hwcockpitd/src/ipc.rs`), changed only with the right "Verwalten" and kept on an import without it (`ONLY_MANAGE_MAY` in `crates/hwcockpitd/src/ipc/handlers/config.rs`; tests `only_an_elevated_client_may_switch_the_asus_firmware_fans`, `without_manage_the_asus_firmware_fans_are_kept`), in force without a restart: the source looks at the configuration before every pass. On a listed model and on every other machine it changes nothing. The command line has `hwcockpit asus-fans [on|off]` (`crates/hwcockpit/src/asus_fans.rs`).

## In the window

- **The settings page's card "Lüfter des Notebooks"**, on a model not listed whose interface is there - `notebook_fans.listed` false and its state `off`, `reading` or `stopped` (`notebook_fans` in `crates/hwcockpit-ui/src/pages/settings.rs`): the switch, what reading brings and its risk, printed whether the switch is on or off, and what the service does now (`af_state`), in the colour of a setting that does not decide right now where it stopped (`crates/hwcockpit-ui/src/pages/settings/firmware.rs`). Locked without "Verwalten", without the service and before the configuration has been read; stored through `general.asus_firmware_fans` with the receipt `af_changed`. Tests: `the_notebook_s_fans_stand_under_the_accounts_and_after_the_embedded_controller`, `the_notebook_s_fans_say_what_they_cost_off_on_and_stopped` and `the_notebook_s_fans_are_written_on_and_off_and_said` in `crates/hwcockpit-ui/src/pages/settings/cases.rs`.
- **The sensors page's line** where that switch is off, under the table after the embedded controller's, under every kind and search (`fans_off` in `crates/hwcockpit-ui/src/pages/sensors.rs`, `af_off_note`). Tests: `the_fans_switched_off_are_said_once_on_a_model_not_listed` and the three after it in `crates/hwcockpit-ui/src/pages/sensors/cases.rs`.
- **The overview**: the fans stand with the board's values in the system state, a tile each with the name and the speed, and in its list of choices - fans without an output, so no duty and no card in the loop's part (`notebook_fan` in `crates/hwcockpit-ui/src/pages/overview/board.rs`). On the notebook, without a Super I/O chip, they are the grid's only values, and the band's head names the board the firmware reports. Tests: `are_a_notebook_s_fans_alone_on_a_machine_without_a_board_chip` and `pair_a_notebook_s_fan_with_no_output_it_stands_at_nought_it_is_never_empty` in `board.rs`, `stand_as_fans_with_their_speed_on_the_notebook_which_has_no_board_chip` in `crates/hwcockpit-ui/src/pages/overview/pressed.rs`.

The words are in the catalogues (`af_switch`, `af_what`, `af_risk`, `af_state`, `af_off_note`, `af_changed`, `notebook_fan_name` in `crates/hwcockpit-ui/src/words/de.rs`); the made-up notebook is `--mock-notebook=asus` and `--mock-notebook=asus-unlisted` (`crates/hwcockpit-ui/src/mock/notebook.rs`).

## The reports

The diagnostic report's section "Notebook fans through the firmware" (`write_notebook_fans` in `crates/hwcockpitd/src/diagnose.rs`; tests in its module `notebook_fan_tests`): the maker, the product and the firmware; listed or not; on another maker's machine nothing more. On a model not listed with the switch off one line says that nothing was asked, and the interface is not opened. Otherwise the instance and, for each ID of `asked`, its raw answer, what it decodes to and how long the call took - the fan mode's raw word among them on a listed model. In the running service the source's record comes first: its state, the instance, the answers at start, how many calls answered and how many did not, the slowest, and the last pass's durations; a source that stopped is not asked behind. Without administrator rights nothing is asked.

## Not known

- What the firmware's field `MBDC`, into which every status query stores the ID asked, is for.
- What bit 19 of a speed answer means.
- Whether the CPU fan's 3600 rpm throughout the probe's run was the fan at its top speed or a value that does not follow; a run from a cold, idle notebook would tell.
- How often the EC refreshes the bytes the speed is read from.
- What any ID's status query does on any other firmware.
- What the mode value 3 is.
