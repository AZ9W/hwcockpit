Status: Draft | Updated: 2026-11-14

# Development environment

## Prerequisites
- Windows 10/11 x64
- Rust stable (MSVC toolchain): `rustup default stable-x86_64-pc-windows-msvc`
- Also set rustup's default host to x64: `rustup set default-host x86_64-pc-windows-msvc`. If it is set to `i686-pc-windows-msvc`, `rustup update stable` updates the 32-bit toolchain and leaves the active x64 toolchain untouched – a mistake that goes unnoticed for a long time. A targeted update is always possible with `rustup update stable-x86_64-pc-windows-msvc`.
- The binding compiler version is set by `rust-toolchain.toml`; rustup installs it automatically on the first `cargo` call (`rust-guidelines.md`).
- Visual Studio Build Tools with "Desktop development with C++" (for the MSVC linker and SDK headers)
- PawnIO (official installer from pawnio.eu)
- Optional: NVIDIA driver (NVAPI is loaded at run time), AMD driver (ADLX)
- Optional: Node.js, only for the two scripts that generate tables (`scripts/generate-board-table.mjs`, `scripts/generate-jep106.mjs`).
- Optional: NSIS 3.08 or newer, only for the setup package (`scripts/build-installer.ps1`; `build.md`, "NSIS, a build tool").

## Repository
- Remote: GitHub, `AZ9W/hwcockpit`, public before the first version (ADR-0011, ADR-0296).
- `cargo build --workspace`
- `cargo test --workspace` (hardware tests only run with the feature `hw-tests` and admin rights)

## Notes
- Service development: `hwcockpitd --console` starts the service as a console process with admin rights.
- As a real service (ADR-0029): `cargo run -p hwcockpitd -- --install` from a console with admin rights. It copies the programs to `%ProgramFiles%\HardwareCockpit\` - itself as `hwcockpit-service.exe` (ADR-0130) -, registers the service `HardwareCockpit` and starts it. After every build, `--install` again; remove with `hwcockpitd --uninstall`. The console process and the service cannot run at the same time: both want the same pipe and the same hardware, and whichever starts second finds the lock of ADR-0248 held and ends at once with code 13, having touched nothing (`refuse_a_second_run` in `crates/hwcockpitd/src/main.rs`) - stop the service first. As long as a console run from `target\debug` is running, `hwcockpitd.exe` cannot be rebuilt either.
- Proposal (`02-architecture/components.md`): `hwcockpitd --console --mock` starts the service without hardware with simulated sensors on a pipe of its own – for UI development and tests without admin rights.
- Developing the window: `cargo run -p hwcockpit-ui` against the running service, or `cargo run -p hwcockpit-ui --features mock -- --mock` against a made-up service and machine, with the states chosen by `--mock-<parameter>=<word>` (`crates/hwcockpit-ui/src/mock.rs`; the list is in AGENTS.md, section "Commands"). A run with `--mock` keeps its preferences and its log in `%TEMP%\HardwareCockpit-mock\` and leaves those of an installed HardwareCockpit alone (`own_folder` in `mock.rs`).
- **Tests:** `.\scripts\test.ps1` runs `cargo test --workspace` and, with the feature `mock`, every test of the window (`cargo test -p hwcockpit-ui --features mock`), which `cargo test --workspace` alone does not switch on - a second command is a command that gets forgotten. How the window is tested: `06-quality/ui-tests.md`.
- Closing the window does not end the UI: the window is destroyed, the process stays with the tray icon. It is ended through the tray menu – or, while developing, with `taskkill /IM hwcockpit-ui.exe /F`.
- Never let a second process write to the same Super I/O chip while HardwareCockpit drives it (ADR-0005: the service is the only hardware writer).
