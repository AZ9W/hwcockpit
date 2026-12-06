Status: Draft | Updated: 2026-11-21

# battery

A notebook's battery, **read** through Windows' own battery class and never written (ADR-0186, F-038). The reader is `crates/hwcockpit-hw/src/battery.rs`; the service's source on top of it is `crates/hwcockpitd/src/battery.rs`; what the window says is `crates/hwcockpit-ui/src/battery.rs` with the words in `crates/hwcockpit-ui/src/words/de.rs`.

**Built on 2026-10-20 and tested against constructed answers; not yet read from the service.** The measurement ADR-0186 rests on was taken on the notebook from an unelevated process in the user's session, with a script outside the tree. Whether the service as LocalSystem in session 0 gets the same answers, and what the notebook says while discharging, is open ("Not proven" below).

## The way in

- **Finding.** `SetupDiGetClassDevsW` with `GUID_DEVCLASS_BATTERY` and `DIGCF_PRESENT | DIGCF_DEVICEINTERFACE`, then `SetupDiEnumDeviceInterfaces` and `SetupDiGetDeviceInterfaceDetailW` for each interface's path (Microsoft, *Enumerating Battery Devices*; `interfaces` in `crates/hwcockpit-hw/src/battery.rs`). A hundred interfaces at most. The mains adapter is in the class but has no battery interface, so a desktop lists none.
- **Opening.** `CreateFileW` with `GENERIC_READ` alone (`ACCESS`, held to the `windows` crate's constant at compile time) and shared reading and writing (`Device::open`).
- **Asking.** `DeviceIoControl` with one of three control codes, chosen by `Query::code` and nowhere else:

| Query | Code | Sent | Answer |
|---|---|---|---|
| `Query::Tag` | `IOCTL_BATTERY_QUERY_TAG`, `0x294040` | a wait of nought | the tag, a `ULONG` |
| `Query::Information` | `IOCTL_BATTERY_QUERY_INFORMATION`, `0x294044` | `BATTERY_QUERY_INFORMATION`: tag, level, `AtRate` nought | by level |
| `Query::Status` | `IOCTL_BATTERY_QUERY_STATUS`, `0x29404C` | `BATTERY_WAIT_STATUS`: tag, everything else nought, so it returns at once | `BATTERY_STATUS` |

All three are device type `0x29` with `FILE_READ_ACCESS`; `IOCTL_BATTERY_SET_INFORMATION` (`0x298048`, `FILE_WRITE_ACCESS`) cannot be sent on such a handle and is in no variant (tests `the_call_set_is_the_three_queries_and_nothing_that_sets`, `the_codes_and_levels_are_microsoft_s`, `nothing_but_the_closed_set_is_ever_sent`).

**The levels** (`Level`): `BatteryInformation` (0), `BatteryTemperature` (2), `BatteryEstimatedTime` (3), `BatteryDeviceName` (4), `BatteryManufactureName` (6). **Never asked:** `BatteryManufactureDate` (5), `BatteryUniqueID` (7), `BatterySerialNumber` (8) - they identify the battery and with it the machine, and nothing needs them (ADR-0186; test `the_three_private_levels_cannot_be_asked`); nor `BatteryGranularityInformation` (1), which nothing needs.

The structures are read as bytes at the offsets of `BATTERY_INFORMATION` and `BATTERY_STATUS`, tied to the `windows` crate's definitions by compile-time assertions (`machine` in `crates/hwcockpit-hw/src/battery.rs`).

## The tag

`Battery::open` takes the tag and reads what is static: `BatteryInformation`, which must answer, the device name and the maker, which may not, and whether the temperature answers at all. `Battery::read`, each pass, takes the tag again (a wait of nought); a new tag - the battery swapped, or "a change in any of the data that would normally be static" (*Battery Information*) - reads what is static again. Then the status, the estimated time, and the temperature only where it answered once. A status refused for a stale tag (`ERROR_NO_SUCH_DEVICE`, or `ERROR_FILE_NOT_FOUND` up to Windows 10 1809) takes the new tag and what is static and is asked once more, as the template does (`Battery.cs`, lines 131-137); twice stale in one pass is an error. A tag of nought is no battery. Tests `a_new_tag_reads_what_is_static_again`, `a_stale_tag_is_taken_again_once`, `no_battery_behind_the_interface_is_said`, `a_temperature_that_answered_once_is_asked_each_pass`. The identifier never carries the tag.

## What counts

A battery counts where its capabilities say `BATTERY_SYSTEM_BATTERY` and not `BATTERY_IS_SHORT_TERM` (`Described::counts`, test `a_short_term_battery_does_not_count`). A short-term battery - Microsoft's example calls it the UPS - is named in the log and in the diagnostic report and left out (`enumerate` in `crates/hwcockpitd/src/battery.rs`, test `a_short_term_battery_is_left_out`). Whether a UPS on USB says it is short-term is not known.

## Units and what is not known

`Status::reading` (tests `the_status_reads_in_the_service_s_units`, `every_unknown_value_is_a_missing_reading`, `a_full_charge_of_nought_gives_no_level`, `the_temperature_is_tenths_of_a_kelvin_within_its_bounds`):

| Reading | From | Unit | Missing where |
|---|---|---|---|
| charge level | `Capacity` over `FullChargedCapacity` | % | either is `BATTERY_UNKNOWN_CAPACITY`, or the full charge is nought |
| energy left | `Capacity` | Wh (from mWh) | unknown, or the battery is relative |
| energy when full | `FullChargedCapacity` | Wh | unknown, or relative |
| rate | `Rate`, signed | W (from mW) | `BATTERY_UNKNOWN_RATE` (`0x80000000`), or relative |
| voltage | `Voltage` | V (from mV) | `BATTERY_UNKNOWN_VOLTAGE` |
| time left | `BatteryEstimatedTime` | s | `BATTERY_UNKNOWN_TIME` - on mains, or not known |
| temperature | `BatteryTemperature`, tenths of a kelvin | °C | not answered, or outside -20 to 80 °C (a battery answering nought would read -273 °C) |

**The rate keeps its sign** under one identifier - positive charging, negative discharging, as Windows gives it - and the window words the direction; a sensor is not renamed by its value, and no current is derived from rate and voltage (test `the_rate_keeps_its_sign`).

**A relative battery** (`BATTERY_CAPACITY_RELATIVE`): capacity and rate are "not in any specific units". It gives the charge level and the full charge as a share of its design, and no watt-hours, no rate (test `a_relative_battery_gives_a_level_and_a_share_and_no_units`; in the service `a_relative_battery_offers_no_watt_hours_and_no_rate`).

**Wear** is the full charge's share of the design capacity, unclamped - the notebook's is 100.04 % - and without a verdict (`Described::full_share`, test `wear_is_the_full_charge_s_share_of_the_design_unclamped`). **A cycle count of nought** is "not reported" (`Described::cycles`). **The chemistry** is named where its four bytes are one of Microsoft's abbreviations (`PbAc`, `LION`, `Li-I`, `NiCd`, `NiMH`, `NiZn`, `RAM`; `Chemistry::from_bytes`); the notebook's `OTI0` is in none and is not shown.

## The sensors

Under `battery/<n>`, `<n>` the interface's place in the class's order (`SENSORS` in `crates/hwcockpitd/src/battery.rs`):

| Identifier | Kind | Name | Offered |
|---|---|---|---|
| `level/charge` | `level` (%) | Charge Level | always |
| `energy/remaining` | `energy` (Wh) | Remaining Energy | not for a relative battery |
| `energy/full` | `energy` (Wh) | Full Charge Energy | not for a relative battery |
| `power/rate` | `power` (W, signed) | Charge Rate | not for a relative battery |
| `volt/terminal` | `voltage` (V) | Voltage | always |
| `duration/remaining` | `duration` (s) | Remaining Time | always; missing on mains |
| `temp/battery` | `temperature` (°C) | Temperature | where the battery answered once |

Test `the_notebook_s_battery_offers_its_sensors_under_its_place`. `energy` and `level` are the two sensor kinds that came with the battery (`SensorKind::Energy`, `SensorKind::Level` in `crates/hwcockpit-engine/src/model.rs`). A new tag that changes which sensors a battery offers asks the sampler for an enumeration (`changed`, test `a_new_tag_that_changes_the_sensors_asks_for_an_enumeration`).

**Pace.** The source runs on a sampler thread of its own and asks the battery every five seconds (`READ_EVERY`), offering its last answers in the passes between so they do not go stale (test `the_battery_is_asked_every_five_seconds_and_its_answers_offered_between`). A battery that stops answering reads missing, never nought (test `a_battery_that_stops_answering_reads_missing`). No alarm of its own and nothing for the emergency rule.

**A desktop** pays nothing: where the class lists no battery interface at the start, the source is not opened at all (`present` in `crates/hwcockpitd/src/battery.rs`, called from `open_devices` in `crates/hwcockpitd/src/startup.rs`); `system.info` has no `batteries`, and the window no page, card or entry.

## What `system.info` says

The list `batteries` (`docs/02-architecture/ipc.md`): prefix, name and maker where given, the chemistry's code, `relative`, the design and full-charge capacity in Wh, the full charge's share, the cycle count where not nought, the state (`charging`, `discharging`, `idle`, `unknown`), `on_mains`, `critical`, and battery saver from `GetSystemPowerStatus` (`describe` in `crates/hwcockpitd/src/battery.rs`). A change sends `system.changed`.

## The diagnostic report

The section "Battery" of `hwcockpitd --diagnose` and of the report the window asks for (`write_battery_with` in `crates/hwcockpitd/src/diagnose.rs`; tests `the_report_names_what_each_query_answered`, `a_desktop_s_report_says_no_battery`): what `GetSystemPowerStatus` says, then per interface the capabilities, the units, the tag, the chemistry's bytes, the design and full charge, the share, the cycle count, name, maker, whether the temperature answered, the raw status, the estimated time, and the readings as the service makes them. A desktop's says "No battery interface - no battery." It ends with the line that the serial number, the unique ID and the manufacture date are never asked. Read outside the elevation gate: a battery answers a handle opened for reading, without rights.

## In the window

Built on 2026-10-21 and seen in the made-up service only (`--mock-battery=notebook`, `discharging`, `relative`, and since 2026-11-21 `critical` and `two`; `crates/hwcockpit-ui/src/mock/inventory.rs`).

- **Only where a battery exists.** The entry "Akku" under "Hardware" after the network, the command palette's page and the overview's part stand only where `system.info` lists a battery (`batteries_of` in `crates/hwcockpit-ui/src/battery.rs`, read by `crates/hwcockpit-ui/src/shell/sidebar.rs`, `crates/hwcockpit-ui/src/shell/command_palette.rs` and `crates/hwcockpit-ui/src/pages/overview/state.rs`). The route `#/hardware/battery` (`crates/hwcockpit-ui/src/shell/route.rs`) opens on a desktop as well and says "Der Dienst meldet keinen Akku." (`battery_none`).
- **The page** (`crates/hwcockpit-ui/src/pages/battery.rs`): one card per battery - the charge level large with a bar on the full charge's scale, the state with "Kritisch" beside it, the rate in words by its sign and the time left while discharging; the rows of `battery_view`, the capacity's reason as a tip and no colour; a relative battery's sentence; the hour of the level and of the rate on two charts; a foot that says the service asks every five seconds (`READ_EVERY` above). The rate and the time left are not rows as well (since 2026-10-22).
- **The overview's part** (ADR-0276, since 2026-11-21; `crates/hwcockpit-ui/src/pages/overview/state/battery.rs`): in the system state band after the warmest reading, beside it where the loop's cards keep their columns and every part its least width and under it in its column otherwise (ADR-0277) - its label "AKKU" leading to the page, the level large with the page's bar under it, the state with "Kritisch" behind it and the time left while discharging; a line each, "Akku 1" and "Akku 2" with their levels and states, where there are several. It replaced the card the overview had under the hour from 2026-10-21 (tests in `crates/hwcockpit-ui/src/testing/sweeps/overview.rs`; `docs/04-design/information-architecture.md`, section 6).
- **The heading of the page's cards** is "Akku", and "Akku 1", "Akku 2" where the service lists several (`battery_views` in `crates/hwcockpit-ui/src/battery.rs`, `battery_numbered`) - not the device name, which on the notebook is a part code and is the row "Bezeichnung"; the sensors page groups the readings under "Akku" with the prefix beside it (`device_name` in `crates/hwcockpit-ui/src/devices.rs`). The maker is a row only where it has no digit in it: the notebook's code of letters and digits is left out, "SMP", "LGC", "Simplo", "SANYO", "Panasonic", "Celxpert" and "ASUSTeK" stay (`maker_shown` in `crates/hwcockpit-ui/src/battery.rs`). The service still reports both as the firmware gave them. Since 2026-10-22; tests `heads_its_card_by_the_word_and_several_cards_by_their_number`, `keeps_a_maker_that_reads_as_a_name_and_leaves_out_a_code` and `says_the_firmware_s_name_as_a_row_and_its_maker_only_where_it_reads_as_one` in `battery.rs`, `several_batteries_are_numbered_and_named_by_their_place` in `crates/hwcockpit-ui/src/pages/battery.rs`.
- **The hour.** The level and the rate are watched by the window and asked for by the bridge as it connects, so the page's charts begin with the hour the service kept (`watched` in `crates/hwcockpit-ui-core/src/bridge.rs`, test `a_battery_s_level_and_rate_are_watched`).

Tests: those of `crates/hwcockpit-ui/src/pages/battery.rs`, `the_page_speaks_english_with_no_german_left` among them, `the_battery_s_entry_stands_only_where_there_is_a_battery` in `crates/hwcockpit-ui/src/shell/sidebar.rs`, `the_battery_s_words_lead_to_its_page_where_there_is_one` in `crates/hwcockpit-ui/src/shell/command_palette.rs`.

## Measured on the notebook (2026-10-20, ADR-0186)

From an unelevated process in the user's session, on mains: one battery interface; tag 1; capabilities `0x80000000` (a system battery, not short-term, not relative, no charge or discharge setting); technology 1, chemistry `OTI0`; design 75 002 mWh, full charge 75 034 mWh; cycle count 0; power state `0x1`, capacity 59 665 mWh, 16 526 mV, rate 0; the temperature refused with `ERROR_INVALID_FUNCTION`; the estimated time `BATTERY_UNKNOWN_TIME`; `GetSystemPowerStatus` online, flag 1, 80 %, battery saver off. A handle opened for reading alone answered as one opened for reading and writing. The test machine is a desktop and has no battery.

## Not proven

- **From the service.** Whether the battery class and `GetSystemPowerStatus` answer the same from the service as LocalSystem in session 0. The report's section is the way to see it: run from the service on the notebook.
- **A discharge.** The rate's sign, the time left and the state "Entlädt", read against `GetSystemPowerStatus`, unplugged for some minutes; and whether the notebook's battery reports only discharging rates, as Microsoft says some do.
- **The cost of a query** in the firmware, and how often Windows itself asks.
- **Two batteries**, and a UPS on USB: not yet seen.
