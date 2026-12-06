Status: Draft | Updated: 2026-12-06

# Contributing

HardwareCockpit writes to hardware, and most of what it knows about hardware comes from published register maps that few machines have confirmed. The contribution that moves it furthest is therefore not code: it is a report from a machine the project has never seen.

Issues are opened at <https://github.com/AZ9W/hwcockpit/issues>.

A security problem is never reported in an issue: see `SECURITY.md`.

## Under which terms

HardwareCockpit is licensed under the Mozilla Public License 2.0 (`LICENSE`). A contribution - code, a document, a report, a register dump - is accepted under that licence and no other (ADR-0287). Nobody signs an agreement, and the project keeps no list of authors: the history names who contributed what.

## A report from your machine

What to create and how is in the `README.md`, under "Helping with your hardware", and in `docs/user-guide/troubleshooting.md`. In short: **Create report…** on the settings page, or `hwcockpit-service.exe --diagnose` in an administrator terminal. The report only reads, drives no fan, names neither the computer nor a serial number, and is saved where you choose. Read it before you pass it on: it is to name no person, no computer and no serial number.

A report or a register dump you attach is contributed under the project's licence and may be kept in the repository as a test fixture; attaching it is that statement.

Open an issue with the form **Hardware report** and attach the file. The form asks for:

- the board, its BIOS version, the processor and the graphics card;
- what the BIOS shows at the same time - fan speeds, temperatures, voltages - and which fan is plugged into which header;
- what you expected to see and what HardwareCockpit showed.

The second point is what makes a report a proof. A register block alone says what the chip holds; a second source says what it means. Where the two differ, the difference points at the line of the map that is wrong.

## A proof run from your machine

Where HardwareCockpit marks a chip, a device or a graphics card's cooler as unchecked, **Prove writing** takes one output over, drives it, hands it back and checks each step by the measured speed. The window offers to save the record of the run. Open an issue with the form **Proof run** and attach the record together with a hardware report of the same machine.

A record alone lifts nothing in the project: it shows that an output followed on one machine, not that the map is right. Together with a report it is what a family's level is raised on. On your own machine a passed run counts at once, and only there - a card or a device proven elsewhere is still proven on yours before HardwareCockpit writes to it.

## What happens with a report

1. The detection is held against `docs/01-requirements/hardware-matrix.md`.
2. The register block is kept as a fixture in `docs/03-hardware/register-dumps/` (its `README.md` says in which form), looked through for names and serial numbers once more before it is committed.
3. A test reads the fixture and holds the map to it. From then on a change that breaks the map on that chip fails the tests.
4. With a second source beside the registers, the family's level in the matrix and in `docs/user-guide/compatibility.md` is raised; with a proof run as well, its writing.

For a chip HardwareCockpit does not know, the report carries the configuration space of every slot that answered, which is enough to name it. A new chip is ported from LibreHardwareMonitor's source and nothing else (`docs/03-hardware/porting-checklist.md`); it is read before it is ever written.

## Code

- `AGENTS.md` is the guide for everybody who changes this repository, people included: the hard rules, the way of working, the commands.
- One topic per branch and pull request. Tests belong to the change.
- `cargo fmt --all` and `.\scripts\test.ps1` before every commit - the script, not `cargo test` alone.
- A decision about the architecture is a proposed entry in the decision register, not a change in passing (`docs/02-architecture/decisions.md`).
- A change to a hardware write path comes with its `restore()` and the test that checks it. Nobody is asked to run a hardware test on their machine for a pull request; say what you could not check.

### Where code comes from

- A new file begins with the licence header the other files carry (`scripts/check-licence-headers.ps1` holds every file to it).
- Code from elsewhere names its source in the file's header - project, file and commit - and keeps the copyright lines of the file it was taken from. Logic ported from LibreHardwareMonitor does so as well, under its MPL-2.0 header.
- Code under a GPL licence is not accepted, nor code whose licence you cannot name.
- Generated code counts like any other: whoever submits it has read it and vouches for it.
