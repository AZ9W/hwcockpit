Status: Valid | Updated: 2026-11-12

# Glossary

The column "In the window" names the German word the window uses for the term (`crates/hwcockpit-ui/src/words/de.rs`); the English catalogue (`crates/hwcockpit-ui/src/words/en.rs`) uses the English term on the left. A dash means the window does not show the term. One concept, one word: whoever writes a new text takes the word from this table, and whoever needs a new word adds it here.

## What the window speaks of

| Term | In the window | Meaning |
|---|---|---|
| **Output** | Ausgang | What HardwareCockpit regulates: a PWM or DC output of a chip that drives a fan or pump. A curve is assigned to an output, an output is read-only or writable, an output is handed back to the BIOS. In the code and the protocol: *control*. Not "Regelausgang", "Lüfteranschluss" or "Aktor" |
| **Header** | Anschluss | The socket on the mainboard a fan or pump is plugged into – what hangs on it, an empty header. A chip can have more headers than outputs (`docs/03-hardware/super-io.md`), so a header is never what HardwareCockpit drives |
| **Fan** | Lüfter | The device itself and what it does: it spins, stands still, starts, is loud, runs at 100 % |
| **Pump** | Pumpe | A device on an output with the role "pump": never calibrated, never at a standstill (ADR-0019) |
| **Role** | Rolle | What hangs on an output as far as the control is concerned: CPU cooler, case, radiator, pump |
| **Sensor** | Sensor | Readable value: temperature, speed, voltage, load, clock |
| **Speed sensor** | Drehzahlsensor | The sensor that measures a fan's revolutions (tach signal) |
| **Curve** | Kurve | Function that computes a target value (% or RPM) from one or more sensors |
| **Combination** | Kombination | The curve kind that combines the duties of other curves. Not "Mix": that is a custom sensor type |
| **Custom sensor** | eigener Sensor | Derived sensor (average over time, mix, offset, file). "Mix" is one of its types |
| **Duty** | Leistung | The share of full power an output is driven at, in % |
| **Profile** | Profil | A set of assignments of curves to outputs; one is active at a time |
| **Preset** | Voreinstellung | A ready set of curves the setup offers: Leise, Ausgewogen, Leistung (Quiet, Balanced, Performance) |
| **Calibrate / calibration** | kalibrieren / Kalibrierung | The action the user starts on an output: it learns the start and stop point and the response curve of the fan on it. A calibrated output is "kalibriert", one without is "nicht kalibriert". Not "vermessen" |
| **Measurement** | Messung, messen | What happens inside a calibration: the run down to a standstill and back up. The buttons inside it start and cancel the measurement |
| **Response curve** | Kennlinie | Which speed belongs to which duty, as the calibration measured it |
| **Start / stop** | Start / Stopp | The duty from which a fan starts from a standstill, and below which a running fan stops |
| **Hysteresis** | Hysterese | Minimum difference before a change takes effect |
| **Rise / fall** | Anstieg / Abfall | The ramps of an output: how fast its duty may rise or fall |
| **Failure behaviour** | Fehlerverhalten | What an output does while the sensor of its curve delivers no reading |
| **Emergency rule** | Notfallregel | Brings every regulated output to 100 % when the processor reaches its limit (ADR-0020). Its states in the window: "bereit" (ready – it watches and would take hold), "aktiv" (active – it holds now). Not "scharf" |
| **Safeguard** | Schutzfunktion, Schutz | The watchdog ("Wächter") and the standby message from Windows that come with every output taken over; together with the emergency rule they are what protects the hardware. Not "Sicherung" |
| **Backup / saved version** | Sicherung, gespeicherter Stand | A saved copy of the configuration the service keeps, and that can be restored. "Sicherung" means only this |
| **BIOS** | BIOS | The mainboard's own control, to which outputs are handed back ("ans BIOS übergeben"). One word for it, not "Firmware", "Board" or "Hardware" (ADR-0037). An output of another device is handed back to that device ("Gerät", `keeper_of` in `crates/hwcockpit-ui/src/words/de.rs`) |
| **Hand-back** | Rückgabe ans BIOS | Every output goes back to the BIOS when the service stops or crashes. Ready once the safeguards run ("Die Rückgabe ans BIOS ist bereit") |
| **Log** | Protokoll | The page with what the service noted, and its log file ("Protokolldatei"), log level ("Protokollstufe") |
| **Protocol version** | Protokollversion | The version of the IPC protocol between window and service. Never "Protokoll" alone, which is the log |
| **Event** | Ereignis | A notice of the service in the list of events (page "Ereignisse") |
| **Control cycle** | Regelzyklus | One pass of the service's control loop |
| **Daemon / service** | Dienst | The background process `hwcockpitd` that runs the control |
| **Window** | Fenster | The UI `hwcockpit-ui` |
| **Rights levels** | Lesen, Bedienen, Verwalten | Read, Operate, Manage – the three levels of the IPC rights model (ADR-0006) |

## Technical terms

| Term | In the window | Meaning |
|---|---|---|
| **Control** | Ausgang | The code's and the protocol's word for an output: writable actuator, usually a PWM output for a fan |
| **Super I/O** | Mainboard-Chip | Chip on the mainboard's LPC/eSPI bus with hardware monitoring (Nuvoton NCT67xx, ITE IT87xx, Fintek) |
| **LPC / eSPI** | – | Bus between chipset and Super I/O |
| **EC** | – | Embedded Controller, responsible for the fans on some boards/notebooks |
| **PawnIO** | PawnIO | Signed Windows kernel driver that runs signed modules for low-level access; replaces the legacy port I/O driver that Windows Defender flags |
| **SMBIOS / DMI** | – | System tables with manufacturer, board model etc.; basis of board detection |
| **MSR** | MSR | Model-Specific Register of the CPU (among other things temperatures on Intel) |
| **SMN / SMU** | – | AMD System Management Network / Unit; access to Ryzen sensors |
| **NVAPI** | – | NVIDIA driver API on Windows, contains (partly undocumented) fan functions |
| **NVML** | – | NVIDIA Management Library; primarily for monitoring |
| **ADLX** | – | AMD Device Library eXtra; sensors and fan control for Radeon |
| **LHM** | – | LibreHardwareMonitor – .NET library and template for the hardware layer |
| **IPC** | – | Communication between service and UI/CLI |
| **Backend** | – | Source of sensors and controls behind a common interface: hardware, external sensors, simulation, later plugins (ADR-0009) |
| **Session 0** | – | The session in which Windows services run without a desktop; separate from the user session. Some vendor APIs work only to a limited extent there (ADR-0005) |
| **Lease** | – | Time-limited override of a control that is bound to an IPC session (preview in the curve editor, calibration); ends on disconnection or timeout |
| **egui** | – | Rust library for user interfaces in which the window `hwcockpit-ui` is drawn, through wgpu (ADR-0218) |
| **AccessKit** | – | Rust library through which the window tells the screen reader what it shows (`crates/hwcockpit-ui/src/shell/access.rs`) |
