# 03 – Hardware

Everything that concerns access to concrete hardware: drivers, chips, APIs, research.

- `sources.md` – the template, the driver and the documents, with licence and purpose
- `pawnio.md` – connection to the kernel driver
- `super-io.md` – Super I/O chips: detection, registers, bank switching, fan modes
- `board-tables.md` – SMBIOS detection and board-specific assignments
- `gpu-nvidia.md`, `gpu-amd.md` – vendor APIs, limits, workarounds
- `cpu.md` – MSR (Intel), SMN/SMU (AMD)
- `intel-documents.md` – Intel's datasheets, register documents and specification updates per generation, and which of them a dump has confirmed
- `storage-memory-network.md` – S.M.A.R.T., NVMe, SPD, Windows APIs
- `usb-devices.md` – coolers, fan controllers and power supplies on USB HID: product identifiers, reports, what is sent (ADR-0182)
- `battery.md` – a notebook's battery through Windows' battery class: the queries, the tag, units and unknown values, what is never asked (ADR-0186)
- `asus-embedded-controller.md` – the ASUS desktop boards' embedded controller: the listed boards, the families' maps, the handshake, the switch (ADR-0181)
- `asus-notebook-fans.md` – an ASUS notebook's fans through the firmware's status query: the IDs, the listed model, the switch for the others, the source's pace (ADR-0185)
- `porting-checklist.md` – procedure for taking over a chip/board from LHM
- `first-write-enable.md` – plan for the hardware proof that enables the first register family for writing (ADR-0014); delivered on 2026-10-06
- `first-control.md` – plan for the proof that the service drives a fan along an assigned curve and gives it back again
- `nvidia-highest-temperature.md` – read-only check of what an NVIDIA card reports as its highest temperature, the number ADR-0109's heat warning took as the card's limit until ADR-0121
- `register-dumps/` – fixtures for tests (anonymised dumps of the project's own and other people's hardware)
