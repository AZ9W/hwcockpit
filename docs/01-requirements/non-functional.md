Status: Draft | Updated: 2026-12-06

# Non-functional requirements

The figures of NF-003, NF-004, NF-008, NF-018 and NF-020 are targets no measurement has shown yet: on 2026-11-28 the repository holds no record of one, and no test times them.

| ID | Requirement | Prio |
|---|---|---|
| NF-001 | **Fail-safe:** Every hardware write path has a documented restore path; a watchdog restores the safe state if the control loop fails | Must |
| NF-002 | **No register writes without chip detection:** Unknown chips are only read, never written. What counts as reading is ADR-0087's; a family whose map is ported and not yet proven on a machine is NF-032's | Must |
| NF-003 | Control cycle: configurable from 100 ms to 10 s, default 1 s; a changed cycle holds from the next start of the service, and the window says so. Jitter at the default cycle < 100 ms in 99.9 % of the cycles of a run of 24 h, and never above 250 ms (decided on 2026-11-28) | Must |
| NF-004 | Resources when idle: service < 1 % CPU, < 50 MB RAM - as the mean of 10 minutes at the default cycle, on a machine with one Super I/O chip, one graphics card, four drives and up to 150 sensors; at a cycle of 100 ms < 5 % CPU. The window draws nothing while it is minimised or closed into the tray, holds < 64 MB there and < 100 MB while it is shown, and follows a curve point being dragged at 30 frames a second or more (decided on 2026-11-28) | Should |
| NF-005 | No legacy port I/O driver of the kind Windows Defender flags. Kernel access exclusively via a signed, maintained driver (ADR-0004). What is checked before it is used, and the one exception, is NF-041's | Must |
| NF-006 | The service runs with the minimum necessary rights; the UI runs unprivileged | Must |
| NF-007 | IPC is local, authenticated by the Windows token of the client - the user, not the process, whose ID authorises nothing (ADR-0006) - and writes only with the right the method asks for (NF-038; decided on 2026-11-28, until then "process/user binding" and "only after approval") | Must |
| NF-008 | Start-up to first control < 3 s; sleep/resume without user intervention, the regulation running again within 10 s of the wake (NF-020) | Must |
| NF-009 | The configuration format is backward compatible (migrations) | Should |
| NF-010 | No network: the service, the window and the CLI open no network connection of their own (ADR-0005). There is no update check before 1.0 (ADR-0227) - until 2026-11-28 this requirement described one that could be switched off. **Planned:** the build holds it - the crates that speak to a network are banned in `deny.toml`, and a test finds no network library among what the service's program imports (decided on 2026-11-28) | Must |
| NF-011 | Ported hardware logic can be tested against register dumps, without real hardware. Before a chip family is released for writing, a test holds at least one dump of a real chip of it (decided on 2026-11-28); on that day only the banked Nuvoton family has one, and the dump of an IT8688E lies in `docs/03-hardware/register-dumps/` unused | Should |
| NF-012 | German and English in the UI; English in the documentation. Until the user chooses, the language is that of Windows' display language: German there, English everywhere else (ADR-0107; decided on 2026-11-28) | Should |
| NF-013 | **Accessibility:** The window meets WCAG 2.2 level AA as W3C's WCAG2ICT applies it to software, and EN 301 549, chapter 11. Excepted: 2.2.2 does not apply to the live readings, whose movement is essential; 1.4.12 is not applicable, because the window has no text spacing a user could override. Checked by automated sweeps and, before a release, by a pass with Narrator and NVDA along a written list; what is known not to be met is listed with its criterion in `06-quality/accessibility.md` (ADR-0246). Decided on 2026-11-28: two of the listed gaps are closed before the first release and are a Must - a box that scrolls takes keys (G-01), and the sliders offer their actions to assistive technology (G-02); the readings and captions the pointer alone reaches (G-03, G-04) stay a Should. The first release is the first version, 0.1.0, not a pre-release before it (ADR-0296), decided on 2026-12-06 | Should |
| NF-014 | **Honest about what is protected (ADR-0253).** The window names the components of this machine that no emergency rule watches - in the setup wizard and on the info page - so that nobody takes a curve for protection it does not give. Built: the setup's first step and the info page list the processor, the graphics and the drives, each with the temperature its rule takes hold at, or "ohne Messwert" / "ohne Notfallregel" where none watches it - a drive whose medium can be taken out, a card reader or a USB stick, has no rule and is not listed (decided on 2026-11-21; `for_drive` in `crates/hwcockpitd/src/emergency.rs`) -, and say in one sentence that no rule watches the voltage regulators, the chipset, the memory, the case or anything else not listed (`parts` and `said` in `crates/hwcockpit-ui/src/watched.rs`, drawn by `crates/hwcockpit-ui/src/pages/setup_wizard/hardware.rs` and `crates/hwcockpit-ui/src/pages/info/watched.rs`; tests `says_what_is_watched_and_what_is_not` in `watched.rs`, `the_first_step_names_what_the_emergency_rules_watch_and_what_not` in `crates/hwcockpit-ui/src/pages/setup_wizard/cases.rs`, `names_what_the_emergency_rules_watch_and_what_not` in `crates/hwcockpit-ui/src/pages/info/cases.rs`) | Should |

## The safe state

The safe state is the hardware's own automatic control; where an output cannot be handed back to it, or has none, 100 %; never "off". The exceptions are named where they apply: NF-016, NF-034 and the USB output of ADR-0254, handed back at the duty it was found at and at half at least. `docs/02-architecture/security-model.md` describes how the service gets there.

| ID | Requirement | Prio |
|---|---|---|
| NF-015 | When the service is stopped or Windows shuts down, every output taken over is handed back within 3 s (decided on 2026-11-28, as are the times of NF-017, NF-019 and NF-020) | Must |
| NF-016 | An output that cannot be handed back runs at 100 % (ADR-0078) - except one another program has written to, which is left to that program (ADR-0272) | Must |
| NF-017 | A panic in the service hands every output back within 1 s and ends the process with code 3 (ADR-0052) | Must |
| NF-018 | A service process that ends without handing back is started again by Windows, twice after 1 s each; the third failure within 24 h runs the restore alone (ADR-0052). The run that follows hands back what the ended one drove, or runs it at 100 %. The outputs are in the safe state or regulated again within 5 s of the process's end (decided on 2026-11-28) | Must |
| NF-019 | While an output is taken over, a watchdog watches the control loop: a loop that reports no pass for five cycles, and for 3 s at least, has every output handed back, or the process ended with code 3 where that cannot be done. After outputs of an earlier run are adopted, the first pass is reported within 7 s (ADR-0256) | Must |
| NF-020 | Before the machine sleeps, every output is handed back within 1.5 s; what could not be handed back in that time is handed back after the wake. After the wake the original state is read again and the configuration applied again, without the user, within 10 s (ADR-0067; decided on 2026-11-28) | Must |
| NF-021 | No output is taken over while the emergency rule has no source, the watchdog or the notice of standby is not running, the data directory is not secured or the saved state cannot be read (ADR-0020, ADR-0082, ADR-0221) | Must |

## The emergency rules

| ID | Requirement | Prio |
|---|---|---|
| NF-022 | When the processor reaches its entry temperature - on Intel the throttling point, or 5 K under the limit where that is higher; on AMD the limit the part states, 95 °C Tctl where it states none -, every regulated output runs at 100 % at once, until the temperature has been 10 K lower for 10 s (ADR-0020, ADR-0076, ADR-0142) | Must |
| NF-023 | The same holds for a graphics card and for a drive that is built in, at the limit the device reports - 85 °C for a graphics card, 55 °C for a hard disk and 70 °C for a drive that does not spin where it reports none; the card's own cooler goes to the card's automatic instead (ADR-0041, ADR-0253). A Must since 2026-11-28 | Must |
| NF-024 | The processor's rule is set within bounds and with the right "manage" alone: entry from 60 °C to the machine's limit, exit 5 to 30 K below it, hold 0 to 60 s. A value outside is refused, not clamped, and the rule cannot be switched off (ADR-0142) | Must |
| NF-025 | A source of an emergency rule that reads outside 5 to 130 °C, or has not changed for 10 minutes while the load did, counts as failed (ADR-0081) | Must |
| NF-026 | When the source of the emergency rule has been lost for 30 s, every output goes back to the BIOS, and is taken over again once the source has delivered for as long (ADR-0223, ADR-0258) | Must |
| NF-027 | An output whose curve has had no valid reading for 3 s goes to its error behaviour: the BIOS, or a fixed duty above 0 %; an output without an automatic of its own runs at 100 % (ADR-0025, ADR-0250) | Must |

## Floors

| ID | Requirement | Prio |
|---|---|---|
| NF-028 | An output with the role "pump" is never driven below its minimum - 60 % where none is entered -, is never calibrated and never stands (ADR-0019, ADR-0079) | Must |
| NF-029 | A fan that may not stand still runs at its minimum or its stop threshold at least, at 30 % where it has neither (ADR-0198); the fan with the role "CPU" stands only after that was allowed for it | Must |
| NF-030 | Lowering a floor, taking the role "pump" from an output, consenting to a chip and proving a family take the right "manage" (ADR-0225, ADR-0251, ADR-0262) | Must |

## What is written, and when not

| ID | Requirement | Prio |
|---|---|---|
| NF-031 | An output another program has written to is handed back at once and left alone until the user takes it back (ADR-0065, ADR-0272) | Must |
| NF-032 | The outputs of a chip family that is ported and not yet proven on a machine are regulated only after a calibration or a proof run on this board has shown that the fan follows; a pump, an output without a speed signal and a chip behind an EC window wait for a consent given with the right "manage" as well (ADR-0173, ADR-0252, ADR-0262) | Must |
| NF-033 | A chip that contradicts its register map at the check of a start is not written, whatever its family (ADR-0043) | Must |
| NF-034 | While another program holds the bus, nothing is written past the lock (ADR-0083). The output then keeps its last duty, which may be 0 % - the one fault that does not end in the safe state | Must |
| NF-035 | One run of the service at a time writes to the hardware of a machine (ADR-0248) | Must |
| NF-036 | A configuration that holds a fan at 0 %, lets a curve fall, or asks for too little at a critical temperature is stored only after it was confirmed - by whichever way it comes in (ADR-0039, ADR-0109) | Must |
| NF-037 | A configuration file that is missing, damaged or of a newer format drives nothing and is not overwritten (ADR-0231) | Must |

## The pipe, the driver and what is kept

| ID | Requirement | Prio |
|---|---|---|
| NF-038 | Three rights on the pipe: "read" for every signed-in user, "operate" for the administrators and the accounts named as operators, "manage" for an elevated administrator (ADR-0006) | Must |
| NF-039 | The service takes 32 connections at most, 8 per account, 2 of them kept for managing sessions; a frame of 4 MiB at most; 100 requests a second per connection. A connection that has not greeted within 5 s, has asked nothing for 60 s, or cannot be given its answer for 5 s is closed (ADR-0053, ADR-0061) | Must |
| NF-040 | Before their first request the window and the CLI make sure the server of the pipe is the registered service, and stop where it is not (decided on 2026-11-28) | Must |
| NF-041 | Before they are used, the embedded PawnIO modules are checked against their pinned digests, PawnIOLib against its publisher's signature, issuer, key and lowest version, and the PawnIO setup against its digest (ADR-0234, ADR-0266). The one exception: a module file put beside the program in its place is loaded without the digest check and its digest reported, in a folder only administrators can write to - the PawnIO driver itself refuses a module whose signature fails, so only another signed module can take the embedded one's place (ADR-0064) | Must |
| NF-042 | The configuration, the saved state, the backups and the audit can be read and written by SYSTEM and the administrators alone; a data directory the service could not secure is not written to (ADR-0221, ADR-0265) | Must |
| NF-043 | Every request that changes something is recorded with its account in an audit only administrators read; no other log names an account (ADR-0084, ADR-0203) | Should |
| NF-044 | Every session that may read is told the programs that use the processor and the memory most, across all sessions of the machine. Known, and decided on 2026-11-28 to stay | - |

## Platform and first use

| ID | Requirement | Prio |
|---|---|---|
| NF-045 | Windows 11 and Windows 10 from 22H2, x64 (decided on 2026-11-28) | Must |
| NF-046 | Four of five people who have not seen HardwareCockpit get from the installed package to a machine that is regulated and watched in under 15 minutes without the manual. Checked once there is a package to hand out (decided on 2026-11-28) | Should |
