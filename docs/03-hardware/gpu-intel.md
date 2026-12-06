Status: Draft | Updated: 2026-12-05

# gpu-intel

The graphics in the Intel processor, read only (ADR-0024). Implemented in `crates/hwcockpit-hw/src/gpu/` and as a backend in `crates/hwcockpitd/src/gpu.rs`.

## Sources

| Value | Source | Needs |
|---|---|---|
| Load per engine, total load | D3DKMT: `D3DKMTQueryStatistics`, running time per node | nothing; no driver, no elevation |
| Shared and dedicated memory | D3DKMT: segments, `BytesResident`, aperture | nothing |
| Power | RAPL: `MSR_PP1_ENERGY_STATUS` (`0x641`), unit from `MSR_RAPL_POWER_UNIT` (`0x606`) | PawnIO `IntelMSR`, service with the rights for the driver |
| Clock, temperature, voltage | IGCL: `ctlPowerTelemetryGet` in `ControlLib.dll` | Intel's graphics driver; only what the adapter reports |
| The die's minimum and maximum temperature, the regulator's power | The processor's telemetry at 00:0A.0 (ADR-0184) | PawnIO `IntelOOBMSM`; a Core Ultra the module loads on |

- **D3DKMT** is Windows' own interface to the graphics kernel (`d3dkmthk.h`), addressed through the `windows` crate (`Wdk::Graphics::Direct3D`).
  - The adapters come from the device interfaces `GUID_DISPLAY_DEVICE_ARRIVAL`.
  - Software devices such as the Basic Render Driver are skipped (`D3DKMT_ADAPTERTYPE`, bit 2). "Integrated" is bit 5, according to Microsoft Learn.
- **The load** is the difference in an engine's running time (100 ns units) divided by the elapsed time. The first cycle therefore has no value yet.
- **The energy unit** is 1/2ⁿ J with n from bits 12:8 of `0x606`. On Silvermont and Airmont it is 2ⁿ µJ (LHM `IntelCpu.cs`).
  - The counter is 32 bits wide and wraps around; the difference is formed accordingly.
  - Below 10 ms apart, no power is calculated.
- **IGCL** is loaded at run time, only from System32. If the DLL is missing or the adapter reports none of the three values, exactly these sensors are missing.

## IDs

Under `gpu/intel/<n>`, numbered in the order in which Windows lists the adapters.

| ID | Kind | Note |
|---|---|---|
| `load/total` | Load | Maximum across the engines (ADR-0024) |
| `load/<engine>` | Load | `3d`, `copy`, `video-decode`, `video-processing`, `compute`, `gsc` …; duplicates with `-2`; unnamed ones `node-<n>` |
| `data/shared-used`, `data/shared-total` | Data amount (bytes) | shared system memory |
| `data/dedicated-used` | Data amount | only with dedicated memory (`DedicatedSystemMemorySize > 0`) |
| `power/gt` | Power | only with PawnIO |
| `clock/core`, `temp/core`, `volt/core` | Clock, temperature, voltage | only with IGCL, and only what is reported |
| `temp/die-min`, `temp/die-max`, `power/vr-gt` | Temperature, power | from the processor's telemetry on a Core Ultra (ADR-0184), on the one adapter without dedicated memory (`processor_graphics` in `crates/hwcockpitd/src/gpu.rs`); the die's coolest and hottest point and the graphics' regulator's power, all three "from tables" off Meteor Lake, none on it (`03-hardware/cpu.md`, "The processor's telemetry") |

**In the window, since 2026-10-20.** On the page of the graphics in a Core Ultra - the unit whose prefix the service puts the die's sensors under -, a group "Telemetrie des Prozessors" after the unit's other groups: the die's coolest and hottest point and the graphics' regulator's power, read off every frame, with "Ungeprüft" and `telemetry_unproven` behind it after the name of every sensor the layout marks `from-tables` - off Meteor Lake all three, on it none, its regulator having been set beside PP1 in the notebook's load run (`docs/03-hardware/register-dumps/load-core-ultra-7-155h-2026-10-20.txt`) - (`telemetry_rows_of` in `crates/hwcockpit-ui/src/telemetry.rs`, drawn by `telemetry_frame` in `crates/hwcockpit-ui/src/pages/graphics/readings.rs`; test `the_graphics_in_the_processor_have_their_engines_memory_and_telemetry` in `crates/hwcockpit-ui/src/pages/graphics.rs`). The three are kept out of "Weitere Sensoren dieser Einheit": that group is what the driver reports, and these are read past it (`named` in `crates/hwcockpit-ui/src/pages/graphics.rs`). Without a graphics unit to stand under they are rows of the processor's card (`03-hardware/cpu.md`). The strip at the foot still says "Nicht gemeldet: Temperatur und Spannung" beside them: it speaks of what Intel's library reports for the unit (`facts_of` in `crates/hwcockpit-ui/src/pages/graphics/unit.rs`). Seen in the made-up service (`--mock-telemetry=mtl --mock-graphics=integrated`).

## This machine (Core Ultra 7 155H, Intel Arc Graphics, PCI `8086:7D55`)

Measured on 2026-09-22 in console mode without elevated rights:

- **12 engines:** 3D, Video Decode (twice), Copy, Video Processing, Compute, GSC and five without a name (`node-7` to `node-11`).
- **Shared memory:** 1.3 GiB of 8.8 GiB in use. The adapter reports no dedicated memory.
- **Clock (IGCL):** 100 MHz at idle. The library does not report temperature and voltage for this adapter.
- **Power:** missing in this run. Without elevated rights the process may not execute the PawnIO module; in the service it reads it.

Measured on 2026-10-27 with `crates/hwcockpit-hw/examples/probe-perfdata.rs`, not elevated: the graphics kernel's performance data (`D3DKMT_ADAPTER_PERFDATA`) and limits (`D3DKMT_ADAPTER_PERFDATACAPS`) are answered, and every answer is nought - temperature, fan, power, memory clock, the throttling point and the highest temperature -, idle and with the engines busy (3D 7.0 %, video decode 21.7 %, video processing 31.0 % over six seconds with a video playing). The driver fills none of it, so `Limits` in `crates/hwcockpit-hw/src/gpu/d3dkmt.rs` reports neither limit for the adapter.

## Licence

The D3DKMT binding follows LHM `D3DDisplayDevice.cs`, the IGCL binding LHM `Interop/IntelGcl.cs`. Both files therefore carry the MPL-2.0 header. Intel's header `igcl_api.h` is under a licence of its own ("Intel Software License Agreement") and is not used (`docs/08-legal/licences.md`).

- The telemetry structure is as large as LHM marshals it (1056 bytes). LHM passes the C `bool`s as 4-byte `BOOL`.
- Only the fields before the first `bool` block are therefore read; there both layouts agree.

## Open

- **Session 0:** D3DKMT and IGCL in the installed service have not been checked yet; so far only in console mode (ADR-0005, read test).
- **Graphics cards:** cards from Intel (`IntelDiscreteGpu.cs`), NVIDIA and AMD are still missing.
