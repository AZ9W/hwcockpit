Status: Draft | Updated: 2026-12-06

# HardwareCockpit user guide

HardwareCockpit controls the fans of a Windows PC and shows its temperatures, speeds, voltages and load. It is in early development, and its packages are pre-releases, the first 0.1.0-alpha.1; this guide describes what the current code does.

HardwareCockpit has two parts. The **service** runs in the background for the whole machine, from the moment Windows starts: it reads the hardware and controls the fans, and it is the only part that writes to hardware. The **window**, with its icon in the notification area, and the **command line** only show what the service does and pass on your changes. Closing the window never leaves a fan uncontrolled.

![The window's overview](images/overview.png)

| Page | Read it for |
|---|---|
| [Installing and removing](installing.md) | What the installer does, updating, the PawnIO driver, the first start, uninstalling and what stays |
| [Fan control](fan-control.md) | How control works: outputs, curves, profiles, calibration, the emergency rule, what happens when something fails |
| [Rights and approval](rights-and-approval.md) | Who may change what, approving accounts, programs that deliver sensors of their own, what HardwareCockpit asks before it acts |
| [The window and the notification area](window-and-tray.md) | Pages, keyboard, language and units, the tray menu, notifications |
| [Files and folders](files.md) | Where the configuration, its backups, the logs and the window's settings are |
| [The command line](cli.md) | Every command of `hwcockpit-cli`, and the service's own options |
| [Compatibility](compatibility.md) | Which chips, cards and devices HardwareCockpit reads and controls, how far each has been checked, and what to do when yours is missing |
| [Troubleshooting](troubleshooting.md) | A service that does not answer, a missing driver, fans not controlled, reports for a bug |

The window speaks German and English; this guide names its controls in English. Its pictures show a made-up machine, drawn by `scripts/guide-screenshots.ps1` from the window's development mode; run it again when the window changes.

<!-- Evidence: `crates/hwcockpit-ui/src/pictures/guide.rs` (`PICTURES`, `pictures_of_the_user_guide`; `the_pictures_are_the_guide_s` holds that every picture in `images/` is listed there) -->


<!-- How this guide is written: every statement about behaviour carries its evidence in an HTML comment beneath it - a path and a symbol, ideally a test (ADR-0054) - which `scripts/check-docs.ps1` checks for existence. What is not built yet begins with **Planned:**. -->
