Status: Draft | Updated: 2026-12-05

# gpu-amd

AMD graphics cards through ADL, `atiadlxx.dll`, **read only** (ADR-0118), and through the graphics kernel's statistics for the engines, the load and the memory resident, as for an NVIDIA card (ADR-0161). The hardware layer is `crates/hwcockpit-hw/src/gpu/amd.rs` with `crates/hwcockpit-hw/src/gpu/amd/adl.rs` (the calls, one method each) and `crates/hwcockpit-hw/src/gpu/amd/library.rs` (the library bound); the service's backend on top of them is `crates/hwcockpitd/src/amd.rs`.

**Not checked on any card.** It has not run on a real AMD card (ADR-0118). Everything below is ported from LibreHardwareMonitor 0.9.6 and tested against a made-up library that answers as the porting source expects a card to (`Fake` in `amd.rs`, `FakeAdl` in `crates/hwcockpitd/src/testing.rs`). No line of it has met a real driver.

## The library

- **Loaded from System32 only, once, never freed** - as the porting source binds it with `DllImport` from System32 (`load` and `exports` in `library.rs`). No `atiadlxx.dll` is a machine without an AMD driver and no error: `Amd::open` answers `Ok(None)`, the service logs one line at `debug` and opens nothing (`opened_with` in `crates/hwcockpitd/src/amd.rs`; test `no_amd_library_registers_nothing_and_says_one_line` in `startup.rs`). A library that is there and refuses is one warning (test `a_library_that_refuses_is_a_warning`).
- **Every export is looked up before it is called** - the porting source's `ADL_Method_Exists`. One that is missing is never called; the call answers that it is missing, and only what depended on it is left out (`missing` in `adl.rs`; tests `an_address_nobody_handed_out_is_not_read` in `library.rs`, `a_missing_export_takes_its_readings_and_nothing_else` in `crates/hwcockpitd/src/amd.rs`).
- **One context** of `ADL2_Main_Control_Create`, with the memory callback the porting source hands it (`Marshal.AllocHGlobal`, here `LocalAlloc`), destroyed when the backend is dropped (`open`, `allocate`, `Drop for Library`).
- **No setting function is bound.** `ADL2_Overdrive5_FanSpeed_Set` and `ADL2_Overdrive5_FanSpeedToDefault_Set` are not looked up at all (`Exports` in `library.rs`): ADR-0118 decided reading first.
- **One caller at a time.** Every call passes one gate of the process for this library, the same kind NVAPI's calls pass (`GATE` in `library.rs`, `Gate` in `crates/hwcockpit-hw/src/gpu/gate.rs`, test `the_gate_lets_one_thread_in_at_a_time`). The hardware report waits for it at most two seconds (`within`, `PATIENCE` in `amd.rs`).
- **The layouts** are the porting source's, and their sizes are asserted, because there is no card to find a field out of place: 1572 bytes for an adapter's description, 3088 for the performance log, 328 for the memory's description, and the rest, with the offsets that matter - when the crate is built, so that a wrong one does not build (the `const _` assertions after the structures in `crates/hwcockpit-hw/src/gpu/amd/library.rs`).

## Which adapter is a card

ADL lists an adapter once per output a card drives. As the porting source chooses (`choose` in `amd.rs`; tests `a_card_is_read_once_per_bus_and_device`, `an_entry_with_a_log_is_taken_first`, `a_library_without_an_amd_adapter_is_nothing_to_read`):

- an entry counts where it has an identifier and its vendor is AMD's, `0x1002` - read out of the identifier, as the field ADL fills is wrong on Windows (`vendor_of` in `adl.rs`; test `the_vendor_is_read_out_of_the_identifier`);
- one bus and device is one card;
- an entry whose performance log lists sensors is taken at once; otherwise, of the entries of one card, the one that answers most is taken, the first where two answer as much.

Whether ADL calls an adapter active is printed in the report and not used: the porting source does not use it either.

## What is read, by generation

The porting source asks in this order, and a later source that answers replaces an earlier one's value (`read`, `Answer::merge` in `amd.rs`). The Overdrive level is what `ADL2_Overdrive_Caps` says; otherwise 6 where Overdrive6 has capabilities, 5 where Overdrive5 reports activity (`overdrive_of`).

| Source | When | What |
|---|---|---|
| `ADL2_Adapter_DedicatedVRAMUsage_Get` | always | the card's memory in use, MB |
| `ADL2_Adapter_MemoryInfoX4_Get` | once, at opening | the card's memory, bytes |
| Overdrive5: `Temperature_Get`, `FanSpeed_Get`, `CurrentActivity_Get` | Overdrive supported | the edge in millidegrees; the fan in rpm and percent; the engine and memory clock in 10 kHz, the core voltage in mV, each only above nought; the activity, at most 100 (test `an_overdrive5_card_is_read_in_its_units`) |
| Overdrive5: `FanSpeedInfo_Get` | once, at opening | the fan's range, for the cooler's lower bound |
| Overdrive6: `CurrentPower_Get` | level 6 and above | total, PPT, socket and chip power, in 1/256 W |
| OverdriveN: `Temperature_Get` | level 7 and above | the edge in millidegrees, memory, the two voltage regulators, liquid, PLX and hot spot in degrees - each only within ±256 °C, as "some cards report 54000 degrees" for a sensor that is not there (`odn_celsius`; test `overdrive_n_replaces_the_edge_and_is_believed_within_its_range`) |
| `ADL2_New_QueryPMLogData_Get` (the Overdrive8 log) and the performance log | level 8 and above, or Overdrive not supported | clocks, temperatures (the GFX temperature where the edge is not listed), the fan, voltages in mV, activities and powers, by sensor number (`read_logs`; test `a_navi_card_reads_its_logs`) |

- **The performance log** is started for a card of the Vega family (`FAMILY_AI`, 141) and later: a device is created, the sensors it supports are listed, and the driver writes their values into memory once a second (`open_card`). It is stopped and its device destroyed when the backend is dropped (`close`). The memory is read only at an address the library handed out and has not stopped (`log_read` in `library.rs`), and only once Windows says, right before each read and under the library's gate, that every byte of the log there is committed and readable - otherwise the read is no answer, as a failed call is (decided on 2026-11-14; `readable` in `library.rs`, tests `only_memory_committed_and_readable_is_read` and `a_log_whose_memory_was_given_back_is_no_answer`, against memory of the test's own). **Not measured:** whether a driver ever gives the log's memory back while the log runs, and what the look costs per read, has not been seen on a card.
- **A log is believed** only where it has been written, at a sample rate under a day, and within two days of now; otherwise the Overdrive8 log answers where it can (`fresh`; test `a_stale_log_is_not_believed`).
- **The card's power** from Navi 3x on (`FAMILY_NV3`, 145) is the board's; before it, the chip's where the card lists it and the board's where not (test `navi_3x_takes_the_board_s_power`).

## What the service makes of it

One backend for all cards, `AmdBackend` in `crates/hwcockpitd/src/amd.rs`, opened at start as one of the graphics classes (`Class` and `opened_with` in `crates/hwcockpitd/src/amd.rs`, `CLASSES` in `crates/hwcockpitd/src/graphics.rs`, ADR-0178) and read on a sampler thread of its own (`backends_with` in `crates/hwcockpitd/src/startup.rs`; test `amd_cards_are_only_read`). What a source has when the backend opens - a value, or a log that lists the sensor and has not written it yet - is what it offers for the life of the process (`offered_of`).

| What | Identifier | Citation |
|---|---|---|
| Temperatures | `gpu/amd/<slot>/temp/edge`, `.../temp/hotspot`, `.../temp/memory`, `.../temp/vr-vddc`, `.../temp/vr-mvdd`, `.../temp/soc`, `.../temp/liquid`, `.../temp/plx` | `QUANTITIES`; test `the_temperatures_and_the_fan_are_read_and_the_cooler_is_offered_shut` |
| The fan's speed, and the duty it runs at | `.../fan/0` (rpm), `.../pwm/0` (percent) | the same |
| Clocks, voltages, ADL's activity | `.../clock/core`, `.../clock/soc`, `.../clock/memory`; `.../volt/core`, `.../volt/memory`, `.../volt/soc`; `.../load/core`, `.../load/memory` | `QUANTITIES` |
| Powers | `.../power/total`, `.../power/ppt`, `.../power/soc`, `.../power/core` | `QUANTITIES` |
| The card's memory, and in use | `.../data/dedicated-total`, `.../data/dedicated-used` (the kernel's where the card was matched, ADL's where not) | `offered_of`, `value_of` |
| From the graphics kernel, where the card was matched to its adapter | `.../load/total`, `.../load/<engine>`, `.../data/shared-used`, `.../data/shared-total` | `kernel_adapters`, `matched`; tests `a_card_is_matched_to_the_adapter_its_path_names`, `an_adapter_two_cards_name_is_neither_s` |
| One cooler, `writable: false` | `gpu/amd/<slot>/cooler/0` | `cooler_of` |

- **The cooler** is offered where the fan answers in either unit or its range does. Its `min_duty` is the range's lowest percentage where that is one - between nought and the highest, which is at most 100 - and nought otherwise; `supports_zero` only where it is nought; its tachometer is `.../fan/0` (test `the_temperatures_and_the_fan_are_read_and_the_cooler_is_offered_shut`).
- **`<slot>` is a place**, recognised by a digest of the card's device instance path as ADL names it. Unlike NVAPI, ADL names one for every card, so places are kept across restarts with more than one card as well (`mark`; test `a_card_keeps_its_place_by_its_path`; the configuration's `gpu_amd`, `crates/hwcockpit-config/src/lib.rs`).
- **Matched to Windows' adapter** where the two instance paths contain one another, as the porting source matches them - but only where exactly one adapter fits and no second card's path names it too (`matched`).
- **A card that stops answering** leaves its sensors unavailable and is logged once; all of them silent is the backend failing (`read`; test `a_card_that_stops_answering_is_unavailable`). There is no enumerating again: the porting source does not either.
- **`system.info`** lists each card with vendor `amd`, library `atiadlxx.dll`, its prefix, the edge as its headline temperature, its fan speed, power (total, else PPT), clock, voltage and memory (`describe`; tests `the_card_is_described_as_amd`, `the_amd_cards_are_described` in `startup.rs`).
- **The hardware report** prints every adapter ADL lists and, per card, what every call answered, as the template's `GetReport` does (`AmdGpu.cs`), and the graphics kernel's AMD adapters. It starts no performance log (`write_graphics_amd` in `crates/hwcockpitd/src/diagnose.rs`; `probe`, `probe_with` in `amd.rs`; test `the_report_names_every_call`).

## Left out of the port

- **Setting the fan** (`AmdGpu.cs`, lines 273-311, and the hand-back in `Close`): ADR-0118.
- **The frames per second** (`ADL2_Adapter_FrameMetrics_*`): starting the frame metrics is a change to the driver's state for a reading that has no place in HardwareCockpit's sensor kinds.
- **A value kept from one reading to the next** where a source does not answer (the porting source's `reset: false` across updates): a value is only ever this reading's, and a source that does not answer leaves the sensor unavailable.

## What is still missing

- **Planned:** a run on a real card, in the service and in the hardware report, and its report kept beside the register dumps.
- No longer missing: the trait ADR-0070 deferred to this moment got its own ADR (ADR-0178) and is built - `GraphicsClass` and `Found` in `crates/hwcockpitd/src/graphics.rs`, implemented by Intel, NVIDIA and AMD and walked through `CLASSES` in that order (tests `the_classes_are_intel_then_nvidia_then_amd`, `each_class_keeps_its_own_list`).
- **Not decided:** writing a fan through Overdrive5 (ADR-0118, "read-only to begin with").
