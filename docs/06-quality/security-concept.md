Status: Draft | Updated: 2026-11-19

# Security concept

Principles and checkpoints. The mechanisms, the rights model and the threat model are in `02-architecture/security-model.md`.

## Two dimensions
1. **Hardware safety (Safety):** No overheating through wrong control, no "fan off" without intent.
2. **IT security (Security):** A process close to the kernel must not become a point of entry.

## Safety
- The safe state is the hardware automatic (BIOS, EC or driver regulate on their own).
- Watchdog in the service: if the control loop stays silent for > n cycles, `restore()` on all controls.
- Service stop, crash (panic handler, restart by the service control manager), sleep: `restore()`. The original state is saved and persisted before the first write.
- Enforce lower limits per hardware (NVIDIA/AMD 30 %); under "Minimum %" the user cannot go below the hardware minimum.
- Temperature emergency rule: if a CPU/GPU sensor exceeds a hard limit, all controlled fans go to 100 % – regardless of curves; fans without a profile stay with their firmware (ADR-0028). It is based on hardware sensors only; changeable only with the Manage right.

## Security
- Service as LocalSystem with a reduced privilege list; UI and CLI unprivileged (ADR-0005).
- IPC only locally over a named pipe with its own DACL; three rights levels Read, Operate, Manage (ADR-0006).
- The consent for third-party software (F-044, F-025) protects against unintended interference, but it is not a security boundary against malicious code in the same user account.
- No network ports. The service has no network access whatsoever. **Planned:** the update check in the UI, not before 1.0 (ADR-0227; `07-operations/updates.md`).
- A package for others is built from a clean tree with a list of its contents, `SHA256SUMS` and `SECURITY.md` as the private way to report a vulnerability; signed and its signatures checked where a certificate is named, unsigned otherwise (ADR-0227; ADR-0274; `07-operations/release-process.md`, section 2).
- Only signed PawnIO modules from official releases; check the hash when loading.
- No legacy port I/O driver that Windows Defender flags, no drivers of the project's own.
- Who changed what is in the audit (`audit\` in the data folder), which only SYSTEM and administrators may read; the log for all users does not contain it (ADR-0084).

## Threat model
See `02-architecture/security-model.md`, section "Threat model".
