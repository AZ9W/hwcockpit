Status: Draft | Updated: 2026-11-28

# Scope

## In scope (version 1)

- Windows 11 and Windows 10 from 22H2, x64 (NF-045)
- Fan control in full: several curve types, custom sensors, calibration of each fan and control parameters per output
- Mainboard fans via Super I/O chips (Nuvoton, ITE, Fintek) and Embedded Controller
- GPU sensors: NVIDIA (NVAPI), AMD (ADL, ADR-0118); GPU fans: NVIDIA - the fans of an AMD card are read and not set in version 1 (F-032, F-057)
- CPU temperatures and load: Intel, AMD
- Monitoring of further hardware: drives (S.M.A.R.T., NVMe), memory, network, a notebook's battery (ADR-0186)
- The wireless networks in range, searched in the window when the user asks for it (ADR-0278); the machine's own connection is read by the service as every other reading is (ADR-0157)
- USB devices beyond the Aquaero (ADR-0182): coolers, fan controllers and power supplies read; the fans and pumps of the Arctic controller, the MSI coolers and the Kraken X42 to X72 driven, each after its proof run
- Background service with a separate UI
- Profiles, import/export of the configuration
- Local API (IPC) for third-party software

## Later (not version 1)

- Driving the other USB devices, the GRID+ V3, and USB devices the template does not know (ADR-0182)
- Serial devices and IPMI (ADR-0182)
- Plugin system (sandbox, WASM)
- Setting the fans of an AMD graphics card, after a proof run on a real card (F-057)
- An overview the user arranges (F-054)
- RGB coupling to fan curves
- Notebook EC control
- Remote monitoring / web UI

## Explicitly out of scope

- Linux, macOS (decision: ADR-0002)
- Overclocking, voltage changes on CPU/GPU
- Cloud, accounts, telemetry
- Outputs brought by third-party programs: a program on the local API delivers readings and never an output of its own (F-025)
