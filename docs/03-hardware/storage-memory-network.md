Status: Draft | Updated: 2026-12-05

# Drives, memory, network

What HardwareCockpit measures outside of mainboard, processor and graphics. Drives, memory and network are partly implemented.

## Memory (F-035, ADR-0032)

### Usage – implemented

Two documented calls, no driver, no privilege, no vendor library. That is why HardwareCockpit measures memory in read-only mode as well (F-046).

| Call | From | What becomes of it |
|---|---|---|
| `GlobalMemoryStatusEx` | `kernel32` | `ullTotalPhys`, `ullAvailPhys`, `ullTotalPageFile`, `ullAvailPageFile` |
| `GetPerformanceInfo` | `psapi` | `SystemCache` and `PageSize`, both in pages - since ADR-0158 only the standby list's stand-in where the counters fail |
| `PdhAddEnglishCounterW`, `PdhCollectQueryData`, `PdhGetFormattedCounterValue` | `pdh`, loaded from System32 | the standby list: `\Memory\Standby Cache Reserve Bytes` + `Normal Priority` + `Core Bytes` (ADR-0158) |

- **Used is what is not available.** Windows has no counter for "used"; it is the total less what is available.
- **Physical and commit are two different things.** Physical is the memory in the machine. The commit is what Windows has promised in total, memory and page file together; it shows whether a machine is paging.
- **Standby, since 2026-10-16** (ADR-0158): the three performance counters `Standby Cache Reserve/Normal Priority/Core Bytes` of the "Memory" object, through PDH by their English names (`hwcockpit_hw::memory::standby`, `pdh.dll` loaded from System32). Until then the page showed `PERFORMANCE_INFORMATION.SystemCache` as "the system cache" and took it as part of what is used; Microsoft defines it as the standby list plus the system working set, and the standby list is part of what is available. Measured: standby plus the free and zero lists make what is available, to the byte, as the user on the notebook and as LocalSystem on the test machine (`examples/probe-memory.rs`). Where the counters cannot be read, `SystemCache` capped at what is available stands in, and the log says so once. The undocumented `NtQuerySystemInformation` route of ADR-0032 is still not used.

Sensors (`hwcockpitd/src/memory.rs`, order as in the frame):

| ID | Kind | Name |
|---|---|---|
| `memory/0/data/used` | Data | Memory Used |
| `memory/0/data/total` | Data | Memory Total |
| `memory/0/load/used` | Load | Memory Load |
| `memory/0/data/commit-used` | Data | Commit Used |
| `memory/0/data/commit-total` | Data | Commit Total |
| `memory/0/load/commit` | Load | Commit Load |
| `memory/0/data/standby` | Data | Memory Standby - until 2026-10-16 `data/cache`, "System Cache" (ADR-0158) |

There are no controls: there is nothing to set on memory.

### Module temperatures – built, unproven (ADR-0180)

From the sensors on the modules over the SMBus, **read only**: nothing is written on the bus, and nothing to the chipset. Built and tested against constructed registers; **no machine has shown a module temperature yet** (ADR-0180). The test machine can prove the controller, the lock and the scan, and whether its two DDR3 sticks carry a sensor (`examples/probe-spd.rs`, not run yet); the notebook has soldered LPDDR5 and nothing on the bus.

- **Only where the firmware names DDR3, DDR4 or DDR5.** The kinds of the SMBIOS table (ADR-0154) decide before anything touches a bus; LP kinds, or no table, and the bus is not touched (`Generation::of_all` in `crates/hwcockpit-hw/src/memory/spd.rs`; `open_module_temperatures` in `crates/hwcockpitd/src/memory.rs`, test `soldered_memory_leaves_the_bus_alone`).
- **Two controllers, by the processor's vendor:** Intel through the PawnIO module `SmbusI801`, AMD's Zen chipsets through `SmbusPIIX4`, both embedded from release 0.2.11 with their digests (`SMBUS_I801`, `SMBUS_PIIX4` in `crates/hwcockpit-hw/src/modules.rs`; test `the_smbus_modules_match_their_pinned_digests`). A module that does not load - no such controller, or one that fails the module's own checks - is the reason `no_controller`. On AMD the port is asked with -1 and never moved; a port other than the first ends the scan with `other_port` (`survey` in `spd.rs`; test `a_scan_on_amd_asks_the_port_with_minus_one_and_never_moves_it`).
- **The lock `Global\Access_SMBUS.HTP.Method`**, beside the ISA and PCI locks and taken the same way (`SMBUS_MUTEX`, `acquire_smbus`, `acquire_smbus_patiently` in `crates/hwcockpit-hw/src/motherboard/bus_lock.rs`): patiently for the scan, once with the default timeout for each reading. Without it nothing is read - `bus_busy`, `bus_refused` or `no_lock`.
- **Reads only, by construction.** `Read` is "read byte data" or "read word data" to a module's sensor (18h-1Fh) or SPD device (50h-57h), and nothing else can be built; the module is called through `Call` alone - the transfer, Intel's write-disable question, AMD's port question with -1. Every transaction and every module call of a scan and a cycle is pinned against a recorded log (tests `a_scan_and_a_cycle_send_these_reads_and_nothing_else`, `a_ddr5_scan_and_cycle_send_these_reads_and_nothing_else`, `a_scan_on_intel_makes_these_calls_and_no_others`). What the modules themselves write to the controller's registers to carry out a read is in `02-architecture/security-model.md`, T17.
- **Detection by identity** (sources: JEDEC JESD21-C and JESD300-5): on DDR3 and DDR4, the SPD EEPROM at 50h+n answers byte 0, then the JC-42.4 sensor at 18h+n must show its pattern - capability bits 15-8 and configuration bits 15-11 clear, a maker that is neither 0000h nor FFFFh, and on DDR4 a device of 22xxh; configuration bit 8 set is `sensor_disabled`, no sensor `no_sensor`. On DDR5 the hub at 50h+n names itself by MR0:MR1 = 51h 18h; MR11 bit 3 is `two_byte_addressing`, MR5 bit 1 clear `no_sensor`, MR26 bit 0 `sensor_disabled`; noughts in MR0:MR1 with a page other than 0 in MR11 is `registers_hidden` (`detect` in `spd.rs`; tests `a_device_that_does_not_match_the_pattern_is_no_sensor`, `a_sensor_switched_off_is_not_switched_on`, `a_hub_in_two_byte_addressing_or_without_a_sensor_says_so`, `noughts_without_a_page_are_no_hub`, `a_module_without_a_sensor_says_so`).
- **The two formats:** JC-42.4 register 05h, most significant byte first, bits 12-0 two's complement in 1/16 °C (`jc42_celsius`, test `the_jc42_format_is_decoded`); SPD5118 MR49:MR50, least significant byte first, bits 12-2 two's complement in 1/4 °C (`spd5118_celsius`, test `the_spd5118_format_is_decoded`). A hub is asked for its type before every reading, so that registers hidden since the scan give no reading rather than 0 °C.
- **No page is ever switched.** The template switches the page to read each module's maker and part number for its name (`LibreHardwareMonitorLib/Hardware/Memory/MemoryGroup.cs`, line 186); the firmware's table names them already. A DDR5 hub that hides its registers stays `registers_hidden` until the machine has been without power.

Sensors - one source per module that can be read, each on a sampler thread of its own (`ModuleSensor` in `crates/hwcockpitd/src/memory.rs`), all sharing the one loaded module:

| ID | Kind | Name |
|---|---|---|
| `memory/dimm-<n>/temp/module` | Temperature | DIMM #n - `n` the place on the bus, the SPD address less 50h (ADR-0180) |

What the scan found goes to the window in `system.info`, `module_temperatures`: the controller, why the bus was not scanned, and each module that answered with its sensor or its reason as a language-neutral code (`describe` in `crates/hwcockpitd/src/memory.rs`, test `the_window_learns_each_module_and_each_reason`; `ModuleTemperatures` in `crates/hwcockpit-ipc/src/protocol.rs`). The window says the reasons in words (`module_temp_reason` in `crates/hwcockpit-ui/src/words/de.rs`; rows in `crates/hwcockpit-ui/src/pages/memory/temperatures.rs`) and shows the rows on the memory page, in the left column under the list of modules: a module that is read with its sensor's live reading, found by the identifier in the layout, one that is not with "Temperatur nicht lesbar" and its reason, and no block where the service sends nothing (drawn by `crates/hwcockpit-ui/src/pages/memory.rs`; tests in `temperatures.rs` and `it_names_what_the_memory_is_fitted_with_and_the_modules_temperatures` in `memory.rs`). A module temperature is a curve source like any other and never the emergency rule's source (ADR-0020).

**In the diagnostic report, since 2026-10-20** (ADR-0160): a section "Memory modules on the SMBus" with the kinds the firmware named, and where one is DDR3, DDR4 or DDR5 the generations looked for, the controller and whether its module loaded, whether the SMBus lock was taken, Intel's SPD write disable or AMD's port as asked with -1, every call the scan made with its answer - in the form `probe-spd` prints - and each place's verdict, or why the bus was not scanned (`write_memory_bus_with`, `write_bus_controller` and `write_bus_calls` in `crates/hwcockpitd/src/diagnose.rs`; tests `the_smbus_section_shows_the_scan_call_by_call`, `the_smbus_section_says_the_port_and_why_it_stopped`). The calls are recorded by the survey itself, the same calls the scan makes (`Survey::calls`, `ScanRecord` in `crates/hwcockpit-hw/src/memory/spd.rs`; test `a_scan_on_intel_makes_these_calls_and_no_others`). The running service's report shows the scan it made at its start and does not touch the bus again (`Facts::module_scan` in `crates/hwcockpitd/src/ipc.rs`, filled by `open_devices` in `crates/hwcockpitd/src/startup.rs`); `hwcockpitd --diagnose` scans through the service's own path, `scan_bus` in `crates/hwcockpitd/src/memory.rs`. Without DDR3, DDR4 or DDR5, or without the driver, neither touches the bus (test `the_smbus_section_does_not_touch_the_bus_without_ddr_kinds`).

**In the detailed report, since 2026-10-21** (ADR-0187): the section `modules` is `probe-spd` itself - the same scan through the closed set of reads, every call with its answer, then each module that has a sensor read once a second, the SMBus lock taken for each reading (`crates/hwcockpit-hw/src/probe/modules.rs`, driven by `crates/hwcockpitd/src/measure.rs`; `docs/07-operations/support.md`).

### The processor's telemetry under `memory/0` – built, unproven on hardware (ADR-0184)

On an Intel Core Ultra whose out-of-band telemetry is read (`03-hardware/cpu.md`, "The processor's telemetry"), the memory's source offers after its seven, where the processor's description has them (`placed` in `crates/hwcockpitd/src/telemetry.rs`; test `the_telemetry_is_offered_after_the_seven` in `crates/hwcockpitd/src/memory.rs`):

| ID | Kind | Name | From |
|---|---|---|---|
| `memory/0/temp/dram` | Temperature | DRAM | `DRAM_TEMP`, Meteor Lake only (`0x130670B2`, container 19, bits 15:8) |
| `memory/0/throughput/read` | Throughput | Memory Read | `TOTAL_READ_BANDWIDTH`, 16 bytes a count on Meteor Lake, Intel's 32 on Lunar to Nova Lake |
| `memory/0/throughput/write` | Throughput | Memory Write | `TOTAL_WRITE_BANDWIDTH`, likewise |
| `memory/0/throughput/io-read` | Throughput | I/O Read | `IO_TOTAL_READ_BANDWIDTH`, a byte a count; Meteor Lake only |
| `memory/0/throughput/io-write` | Throughput | I/O Write | `IO_TOTAL_WRITE_BANDWIDTH`, likewise |

- **The DRAM temperature** is the only memory temperature soldered memory has: LPDDR has no sensor on the SMBus (above). On the notebook (Core Ultra 7 155H) it read 62 °C beside a package of 75 °C on 2026-10-20, before the service read it (`crates/hwcockpit-hw/examples/probe-oobmsm.rs`; test `the_notebook_s_temperature_words_decode_as_laid_over` in `crates/hwcockpit-hw/src/cpu/telemetry/table.rs`), and 62 to 66 °C over a minute at idle in the detailed report of 2026-10-21 (`docs/03-hardware/register-dumps/detailed-registers-core-ultra-7-155h-2026-10-21.txt`); how the processor arrives at it - the memory's own sensor or an estimate - Intel's description does not say. Lunar, Panther, Wildcat and Nova Lake describe none.
- **The memory's scale on Meteor Lake is 16 bytes a count**, not the 32 Intel's description gives `tbw_32B` (`MTL_NORMAL` in `crates/hwcockpit-hw/src/cpu/telemetry/table.rs`, test `the_memory_bandwidth_counts_16_bytes_on_meteor_lake_alone`). In the notebook's load run (`docs/03-hardware/register-dumps/load-core-ultra-7-155h-2026-10-20.txt`) 32 bytes made the read phase 181 GB/s, more than its LPDDR5-7467 on 128 bits can carry (119 GB/s); at 16 it is 90 GB/s - the probe's own 82 GB/s and the rest of the machine's -, within 1 % of the memory controller's read CAS count at 128 bytes; the write counter in the copy phase behaves the same. Decided on 2026-10-20. Why Intel's 32 is twice that is open.
- **The four throughputs carry "from tables"** on every processor (`trust` in `crates/hwcockpitd/src/telemetry.rs`, test `meteor_lake_s_temperatures_and_energies_alone_are_proven`): Meteor Lake's memory throughput until a second machine confirms the 16 bytes, its I/O throughput (a byte a count, as described) because no run has judged it, the others' because they rest on Intel's description alone.
- Read on the memory source's own thread, through the shared module, with a heartbeat of its own; missing while the telemetry's crystal count stands (`Share::read`). Never the emergency rule's source.

**In the window, since 2026-10-20.** On the memory page, a block "Telemetrie des Prozessors" in the left column, directly under the modules' temperatures: the DRAM's temperature in the unit chosen, and the four throughputs in the binary unit their size wants, per second, as the network page writes an interface's - each live off the frame, with the dash and its sentence where there is none and "Stand" where it is stale, and "Ungeprüft" with `telemetry_unproven` behind it after the name of every sensor the layout marks `from-tables`, the four throughputs (`telemetry_rows_of` and `telemetry_figure` in `crates/hwcockpit-ui/src/telemetry.rs`, drawn by `crates/hwcockpit-ui/src/pages/memory/telemetry.rs`; tests `the_telemetry_s_dram_and_four_throughputs_stand_under_their_source`, `without_the_telemetry_read_there_is_nothing_of_it` and `the_dram_is_the_only_memory_temperature_where_the_firmware_names_no_module` in `crates/hwcockpit-ui/src/pages/memory.rs`). A block of its own named after its source and not a row of "Temperatur der Module": that block's head names the SMBus as where its readings come from, and its rows are modules by their place on the bus, where the DRAM's temperature is the processor's reading of the memory as a whole. On soldered memory, which has no modules' block, it stands in that place and is the only memory temperature the page shows. Nothing of it where the telemetry is not read. Seen in the made-up service (`--mock-telemetry=mtl`).

## Drives (F-034, ADR-0033)

No kernel driver, no vendor library: everything comes through `DeviceIoControl` on a handle to `\\.\PhysicalDriveN`. This way HardwareCockpit measures the drives in read-only mode as well (F-046).

**Nothing is ever written.** No `IOCTL_STORAGE_SET_TEMPERATURE_THRESHOLD`, no `IOCTL_STORAGE_SET_PROPERTY`, no firmware calls.

### The two paths

| Path | Call | What it provides | State |
|---|---|---|---|
| All | `IOCTL_STORAGE_QUERY_PROPERTY` with `StorageDeviceProperty` | model, serial number, firmware revision, bus, removable medium | implemented |
| All | `IOCTL_STORAGE_QUERY_PROPERTY` with `StorageDeviceTemperatureProperty` | temperature per sensor, warning and critical threshold | implemented |
| NVMe | `IOCTL_STORAGE_QUERY_PROPERTY` with `StorageDeviceProtocolSpecificProperty`, `NVMeDataTypeLogPage`, page 02h | the health page: temperature, life used, spare, amount written and read, power-on hours, power cycles, media errors | implemented |
| SATA | `SMART_RCV_DRIVE_DATA` | the numbered SMART attributes; temperature (194, else 190), power-on hours (9), power cycles (12); by the maker's profile where it is ported, names for the rest, life and amounts (ADR-0162) | implemented (`crates/hwcockpit-hw/src/storage/ata.rs`) |
| All | `IOCTL_DISK_PERFORMANCE` on a handle opened for queries alone | Windows' counters since the drive appeared: bytes read and written, idle time, the time of the answer - answered by the partition manager, not the drive | implemented (`storage::counters`, `Device::performance`; ADR-0216) |

The passthrough for vendor-specific NVMe commands (`IOCTL_STORAGE_PROTOCOL_COMMAND`) stays out: Microsoft intends it only for those, and for Identify and log pages the query above is the intended path.

### Rights

Measured on the test machine (WD PC SN560, NVMe):

| Without elevated rights | With the service's rights |
|---|---|
| Enumerate drives, model, serial number, bus | plus the size (`IOCTL_DISK_GET_LENGTH_INFO`) |
| Temperature (31 °C, from the storage stack) | plus the whole health page |

The reason: a protocol query requires a handle with read and write access, the device descriptor and temperature do not. A run without these rights reports `needs_service` instead of the table – and shows the temperature anyway.

The counters of `IOCTL_DISK_PERFORMANCE` need no rights either: measured on the notebook on 2026-10-27, not elevated, on a handle opened with access 0, for the NVMe drive and a USB stick (test `a_drive_that_does_not_spin_counts_without_rights` in `crates/hwcockpit-hw/src/storage.rs`). Both answered with the 88 bytes of `DISK_PERFORMANCE`, `StorageManagerName` reading `Partmgr` - the partition manager answers, not the drive. Over one second the NVMe drive read 143 360 bytes and wrote 20 480, its idle time growing by 10 047 347 against 10 085 763 of the answers' own clock, both in 100 ns - 0.4 % busy; the USB stick counted nought bytes and an idle time that grows. The NVMe drive's answer and that second are the tests' (`the_notebooks_answer` in `crates/hwcockpit-hw/src/storage.rs`, `a_second_later` in `crates/hwcockpitd/src/storage.rs`; test `what_a_drive_did_is_its_busy_share_and_its_bytes_a_second`).

### What the service makes of it

Up to nineteen sensors per drive (`hwcockpitd/src/storage.rs`, `SENSORS`), no controls:

| ID | Kind | Name |
|---|---|---|
| `storage/<n>/temp/composite` | Temperature | Drive n Temperature |
| `storage/<n>/load/life` | Load | Drive n Life Left |
| `storage/<n>/load/spare` | Load | Drive n Spare Left |
| `storage/<n>/data/written` | Data | Drive n Data Written |
| `storage/<n>/data/read` | Data | Drive n Data Read |
| `storage/<n>/duration/power-on` | Duration | Drive n Power On Time |
| `storage/<n>/count/power-cycles` | Count | Drive n Power Cycles |
| `storage/<n>/count/errors` | Count | Drive n Errors |
| `storage/<n>/temp/sensor-1` … `sensor-8` | Temperature | Drive n Temperature Sensor 1 … 8 |
| `storage/<n>/load/activity` | Load | Drive n Activity |
| `storage/<n>/throughput/read` | Throughput | Drive n Read Rate |
| `storage/<n>/throughput/write` | Throughput | Drive n Write Rate |

A sensor only comes into being if the drive actually reports the value. Reading happens at two rates: the temperature every cycle, the health values once a minute. The sensors beside the composite, which an NVMe drive may keep up to eight of, each stand under the number the drive gives it - a drive with sensors one and three has no second (`numbered` in `crates/hwcockpit-hw/src/storage.rs`, tests `the_sensors_beside_the_composite_keep_their_numbers` and `the_numbered_sensors_stand_at_their_numbers`): every cycle where the storage stack's query answers, which answers for all of them at once, else from the health page once a minute. The warning and critical thresholds stay figures of the drive in `storage.list`, not sensors: they do not change. The drive's full table is not a sensor; it comes through `storage.list` (`02-architecture/ipc.md`).

The temperature is a curve source like any other; it never counts for the emergency rule (ADR-0020).

**What the drive is doing (ADR-0216).** The last three are offered wherever Windows counts the drive, and read every cycle as the difference of two of its counters (`rates` and `Tracked::tick` in `crates/hwcockpitd/src/storage.rs`): the activity is 100 % less the idle time's share of the time between the two answers, cut to 0 to 100 %; the rates are bytes over the counters' own clock, `QueryTime`. The first cycle has no value, nor has one where a counter went backwards (tests `what_a_drive_did_is_its_busy_share_and_its_bytes_a_second`, `the_activity_stays_between_nought_and_a_hundred`, `a_counter_that_went_backwards_or_no_time_is_no_reading`, `a_drive_that_counts_offers_what_it_does_from_the_second_reading`). A hard disk is counted only while Windows says it runs; asleep, its three have no value (`a_sleeping_hard_disk_is_not_counted`). They are no curve source: the curve editor offers temperatures alone (ADR-0022).

### What sits on a drive (ADR-0042, ADR-0149)

- **The partition table is read once**, when the drive is found (`partitions_of` in `crates/hwcockpit-hw/src/storage.rs`), with `IOCTL_DISK_GET_DRIVE_LAYOUT_EX`: since 2026-10-23 with the table's style (MBR, GPT or none) and each partition's kind by its type byte or type GUID - data, EFI system, Microsoft reserved, recovery, dynamic, extended, other (`layout_of`, `kind_of_mbr`, `kind_of_gpt` in `crates/hwcockpit-hw/src/storage/device.rs`; tests `a_gpt_layout_names_the_kind_of_each_partition`, `an_mbr_layout_names_the_kind_by_its_type_byte`). The entries' own GUIDs and names and the disk's signature are not read: they identify this disk and nothing needs them. Style, kinds and letters reach the window as `partition_style` and `partitions` of `storage.list` (`docs/02-architecture/ipc.md`).
- **The letters and how full they are are read again once a minute**, with the health: every letter is asked where it begins (`IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`) and how large and how full its file system is (`GetDiskFreeSpaceExW`), and paired with the partition that begins there (`mounted`, `Drive::remount`; test `remounting_puts_the_letters_of_now_on_the_partitions`). A partition whose letter was taken away loses it.
- **No sensor comes of it.** It reaches the window through `storage.list` as `volumes` and is a figure on the drive's card; nothing in a frame, no history, nothing a curve can follow.
- **A sleeping hard disk keeps its letters as last read** (ADR-0166): where its letters live is still asked of the volume manager, on a handle opened for nothing, but not how full they are, and the drive is not remounted (`mounted` with `sparing` in `crates/hwcockpit-hw/src/storage.rs`; the `sparing` list in `read`, `crates/hwcockpitd/src/storage.rs`). Not measured whether either question wakes a disk; `cargo run -p hwcockpit-hw --example watch-drive-sleep -- <n> letters` is the measurement.

### Which drive `storage/0` is (ADR-0033)

Windows hands out its disk numbers afresh on every enumeration: if a disk is pulled, the ones behind it move up – and a curve that followed `storage/1` would afterwards follow a different disk.

That is why the service pins the slots to the disks:

- **Recognition is by fingerprint**, not by number: the first 16 hex characters of the SHA-256 of the serial number (`Drive::fingerprint`). The serial number itself appears only on the screen of one's own machine, not in a file, log or report (`02-architecture/data-model.md`).
- **It is written into `state\places.json`**, list `drives` (ADR-0228; `docs/02-architecture/data-model.md`, section 8):

  ```json
  "drives": [ { "slot": 0, "fingerprint": "a1b2c3d4e5f60718" } ]
  ```

  The service writes it itself – and only when it has changed. On a machine where nothing is rebuilt, that is once. Not a change of the configuration: no revision and no backup, so a USB drive that comes and goes no longer fills the list of backups (`write_down_places` in `crates/hwcockpitd/src/control/places.rs`, test `a_new_drive_makes_no_revision_and_no_backup`). Until 2026-11-12 it was the configuration's section `drives`; the start moves such a section into the file once.
- **The start writes after the drives are opened**, because opening them is where the slots are handed out; written before, the still empty list would replace what the previous run kept (`serve` in `crates/hwcockpitd/src/main.rs`; tests `a_start_keeps_the_places_a_previous_run_wrote_down` and `the_start_writes_the_places_after_the_hardware_is_started`). Until 2026-11-09 it wrote before, and the sections `drives` and `networks` were emptied at every start and filled again only after a later enumeration.
- **The loop compares once as it begins**: a drive the sampler's first enumeration found after the start had written is taken as already seen, and no later change would write it (`run` in `crates/hwcockpitd/src/control.rs`; test `a_drive_that_came_before_the_loop_began_is_written_down`).
- **A new disk gets its own Windows number** if that slot is free; otherwise the next free one. That way `storage/0` on the ordinary machine is `PhysicalDrive0`.
- **The slot of an absent disk stays its own.** A newly plugged-in one does not inherit it; the readings of the absent one are visibly missing (ADR-0026).
- **A disk without a serial number** – some USB bridges report none – is not recognised and gets a slot on every run. There is no other way: there is nothing to recognise it by.
- **Checked on loading:** two disks on one slot, one disk on two slots or a fingerprint in the wrong form are refused by `check_places` (`hwcockpit-config/src/validate.rs`); the file is then said in the log and taken as empty (`crates/hwcockpitd/src/places.rs`).

### Drives that come and go

Until 2026-10-21 the drives were looked at only when their source was enumerated – at the start, after a wake and at a rescan. On 2026-10-21 a USB stick pulled out on the Ryzen machine stayed on the drives page and the overview, and one plugged in after the start never appeared (test `a_drive_pulled_out_leaves_the_layout_and_the_list` in `crates/hwcockpitd/src/storage.rs` holds the first case now). A rescan would have found them, and it hands every fan back first (`sensors.rescan`, ADR-0027).

- **Noticed without opening a drive.** Every five seconds the drive source asks Windows' Plug and Play manager for the disk interfaces present, the class `GUID_DEVINTERFACE_DISK`, and compares their paths with those of its last look (`storage::present` in `crates/hwcockpit-hw/src/storage.rs`, asked through `crates/hwcockpit-hw/src/pnp.rs`; `changed` and `LOOK_EVERY` in `crates/hwcockpitd/src/storage.rs`). No drive is opened or asked anything for it - beside it, only a drive whose medium can be taken out is asked about its medium, below (test `noticing_a_change_opens_no_drive`), and the same disks in any order are no change (test `the_same_disks_ask_for_no_look`). The template looks at its drives again when an interface of the same class arrives or goes (DiskInfoToolkit, `Monitoring/WindowsStorageDeviceChangeMonitor.cs`); a service has no window for those messages, so HardwareCockpit asks, as it does for the USB devices (`crates/hwcockpitd/src/usb.rs`).
- **A change asks for the source's enumeration alone** (`SensorSource::changed` in `crates/hwcockpit-engine/src/backend.rs`), which hands nothing back. A drive that went leaves the layout and `storage.list`; one that came is offered from the next pass, a drive that answers nothing listed without sensors; a drive that stayed keeps its slot and its identifiers (tests `a_drive_pulled_out_leaves_the_layout_and_the_list` and `a_drive_plugged_in_after_the_start_is_offered_from_the_next_look` in `crates/hwcockpitd/src/storage.rs`). The layout is published again with a higher number, as after every enumeration (`set_layout` in `crates/hwcockpitd/src/control.rs`).
- **The new drive's slot is written down** in the loop's next pass, as the start writes it (`write_down_places` in `crates/hwcockpitd/src/control.rs`; test `a_drive_that_came_while_the_service_ran_is_written_down` in `crates/hwcockpitd/src/main.rs`).
- **A sleeping hard disk is not opened for such a look** (ADR-0166). A look opens every drive for reading, which can already spin a sleeping disk up, DiskInfoToolkit says (`Utilities/StoragePowerStateHelper.cs`, as `crates/hwcockpit-hw/src/storage/device.rs` cites it). A hard disk known from the last look, still the one at its number and not running by Windows' word, is therefore handed back as it was, asked on a handle opened for queries alone – with its table, its last readings and its sensors (`storage::list_sparing`; tests `a_sleeping_hard_disk_is_spared_the_look_and_nothing_else_is` in `crates/hwcockpit-hw/src/storage.rs` and `a_sleeping_hard_disk_is_not_read_by_a_look_and_keeps_what_it_had` in `crates/hwcockpitd/src/storage.rs`). The first look at the start opens every drive as before.
- **A card put in or taken out** (since 2026-10-23). A card put into a reader leaves the disk's interface as it was, so the set of disks does not show it. At the same five-second beat, where the set of disks is unchanged, the drive source therefore asks every drive whose descriptor says `removable`, and whose last look said whether a medium is in it, the look's own question again: `IOCTL_STORAGE_CHECK_VERIFY2` on a handle opened for queries alone (`storage::medium_now` in `crates/hwcockpit-hw/src/storage.rs`, which the look asks as well, so that the two answers are the same question). An answer other than the one the look kept asks for a look, which reads the drive afresh with its partitions and letters (`changed` in `crates/hwcockpitd/src/storage.rs`; tests `a_card_put_in_asks_for_a_look`, `a_card_taken_out_asks_for_a_look` and `a_reader_that_stays_empty_asks_for_no_look`). The template watches such drives the same way, in a loop of its own, every second by default (DiskInfoToolkit, `Storage.cs`, `MediaWatchLoop()` and `CheckForRemovableMediaStateChangesCore()`). An answer that says neither is no news, now or at the look (test `an_answer_that_says_neither_is_no_news`): a reader that answered in turns would otherwise be looked at every five seconds, and every drive with it. A drive that is not removable is never asked (test `a_fixed_drive_is_never_asked_about_its_medium`), and a drive that counts as a hard disk only where Windows says it runs (ADR-0166) - the notebook's reader names no seek penalty and so counts as one, and Windows names its power state as on (seen on 2026-10-22).
- **In the window** the sensors follow at once, with the layout. The drive cards on the drives page and the overview come from `storage.list`, which the window asks for once a minute and, since 2026-10-21, once more out of turn whenever the layout's number changes; a layout sent again with the number the window holds asks nothing (`drives` in `crates/hwcockpit-ui/src/inventory.rs`, the trigger in `Polled`, `crates/hwcockpit-ui/src/polled.rs`; tests `a_new_layout_asks_once_and_the_same_number_does_not` in `polled.rs` and `a_layout_with_the_number_held_asks_nothing_more` in `inventory.rs`). The network interfaces (`interfaces`, same file) are asked for on the same mark (test `a_new_layout_number_asks_for_the_interfaces_once_more`).
- **Not measured** on the Ryzen machine yet: the stick pulled and plugged in with the service running.

### A SATA drive's attributes by its maker (ADR-0162)

An attribute's number is standard and its meaning is the maker's. Only 9, 12, 194 and 190 mean one thing on every drive, and only those are read the same way everywhere (`ata.rs`, header). Since 2026-10-17 a drive's **profile** is resolved from its model and the numbers it keeps, in DiskInfoToolkit's order (`crates/hwcockpit-hw/src/storage/profile.rs`, `resolve`, ported under MPL-2.0).

- **Samsung** has its meanings ported: names for its rows, its life (the current value of 177, or of 233) and its amounts written and read (241 and 242, in units of 512 bytes; `readings`).
- **The thirteen makers tried before Samsung** are ported for detection only. A drive resolved to one of them keeps its numbers. Eleven until 2026-10-17, when SanDisk and Seagate, which the template tries second and fourth, were added (test `sandisk_and_seagate_are_tried_in_the_template_s_places` in `profile.rs`); ADR-0162 still counts eleven.
- **Every figure from a profile carries its source**: `Health::derived`, and on the wire `DriveInfo.profile` (`docs/02-architecture/ipc.md`).
- **Checked against** the test machine's Samsung SSD 830, whose fourteen rows its drive page showed on 2026-10-17 (test `the_test_machine_s_samsung_reads_by_its_profile` in `ata.rs`): life 92 %, 40 551 293 619 × 512 B written.

### Hard disks (ADR-0166, which supersedes ADR-0055)

- **Which drive is a hard disk:** one Windows says has a seek penalty, and one about which it says nothing (`Drive::spins`, `Drive::hard_disk` in `crates/hwcockpit-hw/src/storage.rs`; `Device::spins` in `storage/device.rs`). Measured on the notebook on 2026-10-17 with `cargo run -p hwcockpit-hw --example probe-drives`: its NVMe SSD says it does not spin; its USB card reader says nothing and counts as a hard disk, which Windows then says is running.
- **Not woken:** before a hard disk is read - in full once a minute, its temperature every cycle - Windows is asked whether it is running, on a handle opened for queries alone (`storage::awake`, `Device::powered_on`; `Tracked::running` in `crates/hwcockpitd/src/storage.rs`). Asleep, it keeps its last table and readings and says since when (`DriveInfo.asleep_since`); where Windows cannot say, it is not read at all (`why` = `asleep_protected`). A hard disk asleep when the service starts offers no sensors until the drives are looked at again.
- **Named:** a hard disk's rows by the generic table, whatever maker it is taken for; an SSD by its maker's table where ported, else by the generic SSD table where no maker is detected, else by its numbers (`profile::naming` and `profile::name`; test `rows_are_named_by_whether_the_drive_spins`).
- **Judged:** serious where an attribute is below the threshold the drive set - read from the sector of its own that `READ_THRESHOLDS` answers with and matched by number (`with_thresholds` in `storage/ata.rs`, test `the_thresholds_come_from_their_own_sector`; until 2026-10-24 the attribute sector's reserved byte was read instead, and every threshold was nought) -, watch where reallocated, pending or uncorrectable sectors are counted (05h, C5h, C6h), healthy otherwise; nothing where the drive keeps none of those (`storage/judge.rs`, ported under MPL-2.0; `DriveInfo.judged`).
- **Not measured:** none of this has met a real hard disk yet. When one is connected to the test machine: whether Windows reports its seek penalty and the power state of a sleeping disk, and whether the per-cycle temperature query, the counters (ADR-0216), the letters or the health read wake it. The example `crates/hwcockpit-hw/examples/watch-drive-sleep.rs` watches the power state and asks one of the three each round, with the service stopped.

### Open points

- A real hard disk on the test machine, for what ADR-0166 could not measure (above).
- The meanings of other makers' attributes, one at a time, each against a drive or a dump (ADR-0162).
- Drives behind RAID controllers and in USB enclosures: what a bridge passes through depends on the chip; most pass nothing through.

## Network (F-036, ADR-0035)

One documented call, no driver, no privilege, no vendor library – and therefore also in read-only mode (F-046). **Nothing is ever written:** there is nothing to set on a network interface, and a fan control program would have no business there anyway.

### The call

`GetIfTable2` (`iphlpapi`) returns all interfaces at once as `MIB_IF_ROW2`; `FreeMibTable` releases the table again. What is read from it:

| Field | What becomes of it |
|---|---|
| `Alias` | the name the network settings show: "Ethernet", "WLAN" |
| `Description` | what the adapter calls itself |
| `Type` | the medium: 6 Ethernet, 71 Wi-Fi, 237/243/244 mobile broadband |
| `MediaConnectState` | whether something is connected right now |
| `ReceiveLinkSpeed`, `TransmitLinkSpeed` | bits per second, per direction |
| `InOctets`, `OutOctets` | bytes since the interface started |
| `InterfaceGuid` | what the interface is recognised by (below) |

**No addresses.** Neither IP nor MAC is read: they identify the machine and its network, and nobody needs them for a throughput (`02-architecture/data-model.md`).

### Which interfaces appear (ADR-0035)

Only real hardware: `InterfaceAndOperStatusFlags` must carry `HardwareInterface` and must be neither `FilterInterface` nor `EndPointInterface`, and `Type` neither loopback (24) nor tunnel (131). What remains is Ethernet, Wi-Fi and mobile broadband.

**The disconnected ones too.** An interface without a connection stays in the list and reports no values – no zero value, not one row fewer (ADR-0026). The reason is the enumeration itself: a pulled cable must not trigger a new layout, otherwise curves and history lose their columns every time somebody moves the plug.

On the test machine that makes three: two Realtek USB Ethernet adapters (both disconnected) and the Intel Wi-Fi card.

### What the service makes of it

Six sensors per interface (`hwcockpitd/src/network.rs`), no controls:

| ID | Kind | Name |
|---|---|---|
| `network/<n>/throughput/in` | Throughput | ‹Name› Throughput In |
| `network/<n>/throughput/out` | Throughput | ‹Name› Throughput Out |
| `network/<n>/data/in` | Data | ‹Name› Data In |
| `network/<n>/data/out` | Data | ‹Name› Data Out |
| `network/<n>/load/in` | Load | ‹Name› Load In |
| `network/<n>/load/out` | Load | ‹Name› Load Out |
| `network/<n>/signal` | Signal | ‹Name› Signal - a wireless interface only, in dBm (ADR-0157; `SENSORS` in `crates/hwcockpitd/src/network.rs`) |

Every interface offers all six, connected or not – otherwise a plugged-in cable would change the layout.

- **The throughput is a derivation**, not a reading: the difference between two readings divided by the time in between, once per cycle. The first cycle of an interface has nothing to subtract from and therefore reports no throughput.
- **Counters running backwards report nothing.** An adapter switched off and on again counts from the beginning; the subtraction would give thousands of gigabytes per second. Instead, the reference point is taken anew and this one cycle reports nothing. Likewise with a gap of more than 60 seconds – that is a machine that was away, and not an average anybody would have asked for.
- **The load is the throughput as a share of the link speed**, each direction against its own: receive against `ReceiveLinkSpeed`, send against `TransmitLinkSpeed`. With Ethernet that is a fixed number. **With Wi-Fi it wanders with the radio quality** – the percentage measures against the speed of that moment. Without a reported speed there is no percentage, no zero.
- **The amount is the counters themselves**, since the interface has been running – not since this morning and not since HardwareCockpit started.

The throughput is a curve source like any other; it never counts for the emergency rule (ADR-0020). Name, adapter, medium, connection state and link speed are not sensors; they come through `network.list` (`02-architecture/ipc.md`).

In the user interface this appears in two places: a card on the overview and a page of its own under "Hardware", one card with history per interface (ADR-0036).

### Which interface `network/0` is (ADR-0035)

The same machinery as for the drives, for the same reason: Microsoft explicitly says of `InterfaceIndex` that it changes when an adapter is switched off and on again.

- **Recognition is by fingerprint**: the first 16 hex characters of the SHA-256 of the `InterfaceGuid`. The GUID itself does not leave the hardware layer.
- **It is written into `state\places.json`**, list `networks`, in the form of the list `drives` (ADR-0228). The shared part is held by `hwcockpitd/src/slots.rs`.
- **The slot counts from zero**, in the order in which Windows enumerates the interfaces – not by `InterfaceIndex`. On the test machine Windows assigns the numbers 8, 9 and 12; `network/8` would be a slot named after exactly the number Microsoft says one should not keep. With the drives it is the other way round: there the Windows number is the first choice, so that `storage/0` on the ordinary machine is `PhysicalDrive0`.
- Everything else – the slot of an absent interface stays its own, checking on loading, when the start and the loop write the slots – is described for the drives above and applies here word for word.

### The search for networks in range (ADR-0278, ADR-0279)

The window searches, never the service (F-039), through the binding in `crates/hwcockpit-platform/src/wireless.rs`: `WlanScan`, then `WlanGetNetworkBssList`. Measured on 2026-11-22 on the notebook (ASUS Vivobook S 16, Intel Wi-Fi 6E AX211, not connected) with `crates/hwcockpit-hw/examples/probe-scan.rs`, which calls the same binding, run as the signed-in user and not elevated - the context the window runs in:

- **The location services decide.** With them on, both calls answer. With them off, and with them on but desktop apps shut out, both are refused at once with `ERROR_ACCESS_DENIED` - no partial list, no wait; `WlanOpenHandle` and `WlanEnumInterfaces` answer throughout.
- **Windows asks once per program.** On a program's first refusal Windows shows a prompt of its own, naming the program by its `FileDescription` - the window's says "HardwareCockpit" (`PRODUCT` in `crates/hwcockpit-ui/build.rs`); the call that brought it up is still refused, and a program once answered is not asked again. So a refusal can be all a user ever sees, and the window draws its own way to the setting.
- **The consent is not read from the registry.** `ConsentStore\location\NonPackaged` held `Allow` while the calls were refused; the window calls and takes `ERROR_ACCESS_DENIED` as the answer.
- **The frequency is in the list.** Each network's centre frequency comes back in kilohertz (`ulChCenterFrequency`), and band and channel reckon back from it exactly - 2462 MHz as channel 11 of 2.4 GHz, 5180 and 5580 MHz as channels 36 and 116 of 5 GHz (`channel_of`; test `a_frequency_names_its_band_and_its_channel` in `wireless.rs`). The band on the network card rests on that.

**Not measured:** a machine with two wireless cards.

### Open points

- **Errors and discards** (`InErrors`, `OutErrors`, `InDiscards`, `OutDiscards`) are not read (ADR-0035 rejected). A cable that loses packets therefore goes unnoticed.
- **Virtual adapters** – Hyper-V, WSL, VPN – do not appear. Anyone looking for a VPN throughput will not find it here.
