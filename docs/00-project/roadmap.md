Status: Draft | Updated: 2026-09-19

# Roadmap

Order by risk: first what could make the project fail.

## M0 – Feasibility (hardware access)
- PawnIO binding from Rust, load a module, read registers
- A Super I/O chip on a test board: set one fan via PWM and hand it back to automatic mode
- Result: go/no-go for the whole approach

## M1 – Core
- SMBIOS detection, board tables for the test board
- Sensor/control model, control engine with all curve types
- Service with IPC, CLI for testing; determine the reduced privilege list of the service (ADR-0005)
- Configuration (loading, saving, versioning)
- Read test of NVML, NVAPI and ADLX from the service in Session 0 – read only (risk from ADR-0005)

## M2 – User interface
- The window in egui (ADR-0218)
- UI skeleton, live data, curve editor
- Tray, autostart, sleep/resume

## M3 – Breadth
- More chips and boards, NVIDIA, AMD, CPU temperatures
- Drives, RAM, network (monitoring)
- Installer, update mechanism, first public version
- Decide on the licence beforehand (ADR-0010); after successful tests move to GitHub (ADR-0011)

## M4 – Ecosystem
- USB controllers, plugins, API documentation
