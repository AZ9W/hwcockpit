Status: Draft | Updated: 2026-12-05

# What an NVIDIA card reports as its highest temperature

A check to be carried out once at the test machine, on its NVIDIA card (GeForce GT 1030, `docs/03-hardware/gpu-nvidia.md`). It reads. **This document executes nothing**, and nothing in it is run without the approval `AGENTS.md` asks for.

## The question

Is the number NVAPI reports as a sensor's highest temperature a limit of the card, or only the upper end of what its sensor can report?

**Decided on 2026-10-10, ahead of this run** (ADR-0121): the service no longer takes the number as a limit. Until then the heat warning of ADR-0109 took it as "the card's own maximum" less 10 K, so a card that answers 127 was held to 117 °C and the warning said that the device reports that temperature - 32 K above the fallback ADR-0109 chose for a card that reports nothing.

The run is still worth carrying out. It keeps the card's answer as a file made by the present build, and an answer other than 127 would be news for the option that is still open (ADR-0121).

Where the number comes from, and where it stops:

| Step | Citation |
|---|---|
| `NvAPI_GPU_GetThermalSettings` (id `0xE3640A56`, target `All` = 15, structure version 2) fills one `Sensor` per thermal sensor; the field is `default_max_temp` | `crates/hwcockpit-hw/src/gpu/nvapi.rs`, `thermals_of` and `Sensor` |
| It is read as a signed number and handed on as `Thermal::highest` | same file, `signed` |
| It is printed as `range=<low>..<high>` in the hardware report and in the log at start | same file, `say_thermal`; `crates/hwcockpitd/src/diagnose.rs`, `write_graphics`; `crates/hwcockpitd/src/nvidia.rs`, `report_nvapi` |
| **The service's backend leaves it there:** of a sensor it keeps the target and the identifier | `crates/hwcockpitd/src/nvidia.rs`, `sensors_of` |
| The check of a configuration is handed no limit from NVAPI for a graphics card; since 2026-10-28 it is handed the highest temperature the card's driver states through Windows, where it states one (ADR-0215) | `crates/hwcockpitd/src/ipc/handlers/config.rs`, `heat`; tests `the_limits_are_the_ones_the_devices_reported`, `a_card_whose_driver_states_a_limit_hands_it_in_for_its_core` |
| So, where the driver states none, the critical temperature of a card's core is the fixed 85 °C; below 50 % duty there the check warns with `curve_too_low_hot` and `limit = "assumed"` - since 2026-11-21 only where no rule of the card's own watches the core (ADR-0253): a curve on the temperature that rule watches is left to it | `crates/hwcockpit-config/src/validate/heat.rs`, `Kind::assumed`, `check_heat`, `Heat`; tests `a_card_that_reports_127_is_held_to_the_assumed_temperature` and `the_heat_leaves_to_each_device_s_rule_the_sensor_it_watches` in `config.rs` |
| The rule for a reported maximum is still in the check - any number above nought up to `MAX_CELSIUS` (200) is believed, less `GRAPHICS_MARGIN` (10 K), with `limit = "device"` - for a source that reports a real one: since 2026-10-28 the limit the driver states through Windows (ADR-0215) | `heat.rs`, `plausible`, `Kind::critical_of`; `crates/hwcockpit-config/src/validate.rs`, `MAX_CELSIUS`; tests `a_graphics_card_is_held_ten_kelvin_below_its_own_highest`, `a_plausible_number_is_believed_whatever_it_was_meant_as` |

**What is already on record.** `docs/03-hardware/gpu-nvidia.md` quotes a console run of 2026-09-25 on this card (driver 560.94): `sensor[0] target=1 … range=-40..127`. The test `a_bound_below_nought_is_read_as_one` in `nvapi.rs` rests on the same answer. That is a pasted line, not a kept file, made by the build of that day. **The expected outcome of this check is therefore 127 again.** What it adds is the report as a file, made by the present build.

## What the steps do, and what they do not

The whole check is one run of `hwcockpitd --diagnose` from a command prompt **without** administrator rights. No service is started, stopped or needed, and a service that is running is not spoken to.

- **It starts nothing that stays.** `main` in `crates/hwcockpitd/src/main.rs` returns from the `diagnosing` branch before `serve`: no control loop, no watchdog, no pipe, no data directory. It writes one text file.
- **NVAPI is only asked.** The file `nvapi.rs` holds seven entry points - `Initialize`, `EnumPhysicalGPUs`, `GPU_GetFullName`, `GPU_GetThermalSettings`, `GPU_GetCoolerSettings`, `GPU_GetTachReading`, `GetInterfaceVersionString` - and no setting function. The cooler's level and policy are read, never set.
- **Without elevation the mainboard chip and the processor are not touched.** `build` in `crates/hwcockpitd/src/diagnose.rs` skips `write_survey` and `write_processor` and writes "STOPPED: no administrator rights" instead. That line is expected here. PawnIO's library is loaded and asked for its version, nothing more (`driver_status` in `crates/hwcockpit-hw/src/lib.rs`).
- **The graphics section is written all the same.** `write_graphics` stands outside the elevation gate. Not established: whether NVAPI answers a process without elevation - the run of 2026-09-25 was elevated. The report says which it was (line `Elevated:`), and step 4 covers a refusal.
- **Two other sections are read as in every report:** USB devices (HID enumeration; an attached device HardwareCockpit reads is read once where it only pushes or hands over its reports, and not asked where it has to be asked - since 2026-10-20, `write_usb_device`) and drives (identity, temperature and health through storage IOCTLs, `write_controllers` and `write_drives`). A drive that sleeps may spin up.

Left out on purpose:

- **Starting the service or `hwcockpitd --console`.** The start would log the same sensor line as LocalSystem (`report_nvapi` in `nvidia.rs`, level info), but a start takes over every output the stored configuration assigns a curve to. Whether the test machine's configuration does cannot be known from the repository. A machine without a configuration regulates nothing (`Found::Fresh` in `main.rs`); that is not assumed here.
- **`hwcockpit status` and `hwcockpit sensors`.** Both need the running service and neither prints the number: `system.info` carries no limits, and `sensors` shows the current reading only (`crates/hwcockpit/src/main.rs`, `status` and `sensors`).

## Steps

1. **Development machine:** build the service binary and note the commit.

   ```
   git rev-parse --short HEAD
   cargo build --release -p hwcockpitd
   ```

   The C runtime is linked in (`.cargo/config.toml`), so `target\release\hwcockpitd.exe` runs on a machine without build tools. Copy that one file to the test machine.

2. **Test machine:** open a command prompt **not** as administrator and run the file by its full path.

   ```
   <folder>\hwcockpitd.exe --diagnose
   ```

   Expected on the console: `Report written to: <path>` and `Please send this file back.` The file is `hwcockpit-report-<token>.txt` beside the executable, or in the working directory if that folder cannot be written (`report_path` in `diagnose.rs`).

3. **Read the section `Graphics (NVAPI)`** of that file. Its form (`write_graphics` in `diagnose.rs`, `say_thermal` and `say_fan` in `nvapi.rs`):

   ```
   Graphics (NVAPI)
   ----------------
   Interface:    <version string>
   Cards:        1

    [0] NVIDIA GeForce GT 1030
         sensor[0] target=1 controller=<n> current=<now> degC range=<low>..<high>
         cooler[0] level=<n> % range=<n>..<n> % (default <n>..<n>) policy=<n> control=<n> active=<n>
         tachometer: <rpm, or why there is none>
   ```

   **`<high>` is the number in question**: `default_max_temp` of that sensor. `target=1` is the core (`target_name` in `nvidia.rs`), the sensor the service names `gpu/nvidia/0/temp/core`. A card with more sensors has more `sensor[n]` lines; all of them count.

4. **Only if the section says `NVAPI did not answer: …`, or the line where a sensor should stand contains `thermal settings refused (status <n>)`, and the header says `Elevated:     NO`:** repeat step 2 from an administrator prompt. That run additionally detects the Super I/O chip, reads its register block and reads the processor through PawnIO. Detection enters and leaves configuration mode and a register read writes its address first; no fan register, mode or chip configuration is written (module head of `diagnose.rs`; ADR-0087).

5. **Note the driver version.** The report does not carry it. A query of Windows, read only:

   ```
   powershell -NoProfile -Command "Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion"
   ```

6. **Bring back:** the whole report file, and a text file with the commit from step 1, the date, the output of step 5 and whether step 4 was needed.

## Reading the result

Whatever the card answers here, the service treats its curves alike since ADR-0121: NVAPI's number is not handed on, and the core is held to the assumed 85 °C with at least 50 %, the warning saying `limit = "assumed"` (`a_card_that_reports_127_is_held_to_the_assumed_temperature` in `crates/hwcockpitd/src/ipc/handlers/config.rs`) - unless the card's driver states a limit through Windows, which is another question (ADR-0215; `docs/03-hardware/gpu-nvidia.md`, "The limits the driver states through Windows"). The answer changes what is written down, not what the service does.

| `range=<low>..<high>` | What it means | What follows |
|---|---|---|
| `<high>` = 127 (expected) | The field is the range the sensor reports in, not a limit of the card. `<low>` = -40 beside it is no limit either. | Nothing to change. This is the case ADR-0121 decided; the file confirms its premise with the present build. |
| `<high>` between 1 and 126 | The card states a number of its own, with this driver. | Nothing changes by itself: the service does not read the field as a limit whatever it holds. Record it, and reconcile the record of 2026-09-25 in `gpu-nvidia.md` and the comment of `a_bound_below_nought_is_read_as_one` with it - the same card answered 127 then, so the driver version from step 5 decides which holds. Whether such a number may serve as a limit after all is a decision of its own: a new ADR, since ADR-0121 is accepted and is not edited. |
| `<high>` of nought or less, or no sensor line, or `No NVIDIA driver on this machine` | The card reports nothing. | Nothing to change. |
| anything else | Not foreseen. | Record it as it stands; no interpretation without a second source. |

One card with one driver answers for that card. LibreHardwareMonitor's code has no card-specific handling of this field, which is no evidence that all cards answer alike.

### What ADR-0121 changed, and what is left

- **`default_max_temp` is no longer a limit.** The backend keeps a sensor's target and identifier and nothing else (`sensors_of` in `crates/hwcockpitd/src/nvidia.rs`), so `heat` in `crates/hwcockpitd/src/ipc/handlers/config.rs` has no limit for a card to hand in and `check_heat` falls back to `Kind::assumed` (85 °C, `limit = "assumed"`), which is ADR-0109's own answer for a card that reports none. Before, the warning carried `limit = "device"` and the sentence "the critical temperature the device reports" for a temperature the device did not report.
- **The rule in `heat.rs` and `GRAPHICS_MARGIN` stay** for a source that reports a real maximum. No backend hands one in today.
- **ADR-0109's table row for the graphics card no longer describes NVIDIA cards.** ADR-0109 is accepted and names `default_max_temp`; it is not edited, and ADR-0121 says so.
- **A real limit per card needs another source (ADR-0121). Planned:** nothing of this is built. To consult, not to copy a number from memory:
  - NVML, `nvmlDeviceGetTemperatureThreshold`, documented as retrieving "the temperature threshold for the GPU with the specified threshold type" (https://docs.nvidia.com/deploy/nvml-api/latest/api/group__nvmlDeviceQueries.html). Not established: which threshold types this card supports, and whether `nvml.dll` answers in session 0. ADR-0041 weighed NVML against NVAPI for the coolers.
  - The maximum temperature NVIDIA publishes in the specification of each card model. A table per model in HardwareCockpit would be a decision of its own.

## Sources

- **LibreHardwareMonitor 0.9.6**, the porting source named in the header of `nvapi.rs`:
  - `LibreHardwareMonitorLib/Interop/NvApi.cs`, lines 412-430: `NvSensor` with `DefaultMinTemp`, `DefaultMaxTemp`, `CurrentTemp` as `uint`, and `NvThermalSettings`.
  - `LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs`, lines 1369-1385: `GetThermalSettings` with version 2 and target `All`; lines 611-616: the sensor's value is `CurrentTemp` and nothing else; lines 1062-1068: the only use of `DefaultMaxTemp`, which `GetReport` prints. It is never used as a limit there.
- **NVIDIA's NVAPI reference**, `NV_GPU_THERMAL_SETTINGS_V1` and `_V2` (https://archive.docs.nvidia.com/gameworks/content/gameworkslibrary/coresdk/nvapi/structNV__GPU__THERMAL__SETTINGS__V2.html). Read on 2026-10-10: version 1 declares the three temperatures `NvU32`, version 2 `NvS32`; neither page describes `defaultMaxTemp`, and neither names a critical, slowdown or shutdown threshold. The signed lower bound `signed` handles in `nvapi.rs` agrees with version 2. Not read: the comments in the SDK's `nvapi.h` (github.com/NVIDIA/nvapi), which may say more.

## What gets written down afterwards

1. The section `Graphics (NVAPI)` with the header lines `Tool:`, `Build:` and `Elevated:`, the commit and the driver version, as a dated file beside the register dumps in `docs/03-hardware/register-dumps/`.
2. The card's entry in `docs/03-hardware/gpu-nvidia.md`, with that file as its citation.
3. The finding in this document; if the answer is not 127, the new ADR the table above names.

## References

- ADR-0109 (the warning and its thresholds), ADR-0121 (NVAPI's range is not a limit), ADR-0041 (NVAPI, read path first), ADR-0054 (documentation is not evidence), ADR-0087 (what counts as reading)
- `docs/07-operations/support.md` - the hardware report
