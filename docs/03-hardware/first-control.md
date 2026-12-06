Status: Valid | Updated: 2026-10-16

# The first control loop end to end

Plan for the proof that **the service** drives a fan along an assigned curve – and gives it back again. The write proof from ADR-0014 has been delivered (`first-write-enable.md`); what it proves is the path up to `takeover::apply`. Everything above that has never run on real hardware.

**This document executes nothing.**

## What is missing, and why it is not the same thing

Stage 2 took an output over **once**, wrote a fixed value and handed it back – from a test that bypasses `drive_output`. The service does something else:

| Path | proven? |
|---|---|
| `takeover::apply` / `restore` on the chip | yes, 2026-10-06 |
| `may_write` lets the family through | yes, since 2026-10-06 |
| `Engine::tick` computes a duty every second | only in unit tests |
| the service writes that duty through `drive_output` | **never on hardware** |
| assignment curve → output from `config.json` | **never on hardware** |
| `controls.release_all` and `resume` | **never on hardware** |
| handback on a clean stop (F-006) | **never on hardware** |
| handback after a crash (`--restore-only`) | **never on hardware** |

The difference is not academic: stage 2 wrote once and looked. The service writes every second, compares against what it last wrote, and has to give everything back at the end.

## The one rule that carries everything

**No duty below what the firmware wanted at the moment of the takeover.**

On the test machine that is 36.5 to 39.6 % – the value wanders with the temperature (stage 1 measured `0x5D`, stage 2 `0x65`). All curves in this plan are therefore **flat** and sit at 60 % or above.

Three things follow from this, and they are the reason this plan can be carried out safely at all:

1. The processor is cooled better than before, not worse.
2. The crash case is harmless: a service that dies leaves the output in manual mode at the last written value – that is, above what the board would have wanted. On top of that, ADR-0078 goes to full speed when nothing works any more.
3. **Flat means independent of temperature**, and that is the proof itself: if the speed stays put while the processor temperature moves, the board is no longer in control. A real curve could happen to do the same as the firmware.

A curve that follows the temperature comes only once all of this stands.

## Preconditions

- **The service must be the new build.** The version installed on the test machine is a build from **before** the enablement – it refuses every output. Without this step nothing happens at all, and this is the one place where "reads" becomes "writes".
- **Output P1**, as in stages 1 and 2: the weaker of the two fans on the processor cooler. P0 stays with the firmware the whole time.
- **The assignment** lives in `%ProgramData%\HardwareCockpit\config.json`, in the active profile:

  ```json
  "assignments": {
    "lpc/nct6779d/control/1": { "mode": "curve", "curve": "probe-flat" }
  }
  ```

  and next to it the curve itself, flat:

  ```json
  { "kind": "flat", "id": "probe-flat", "name": "Nachweis", "percent": 60 }
  ```

  The exact ID of the output (`lpc/nct6779d/control/1`) is the one the service itself named on the test machine, in its proof run of 2026-10-19 (`docs/03-hardware/register-dumps/proof-nct6779d-asus-p8z77-i-deluxe-2026-10-19.txt`, "Output", measured on `lpc/nct6779d/fan/1`). Before a run `hwcockpit status` lists it again; written from memory it would be a guess.
- A backup of `config.json` before it is touched.

## The stages

Each to be approved individually, each with its own observation.

### 3a – The service takes over and holds

Stop the service, set the configuration, start the service. Then watch for 60 seconds.

**Evidence, and all three together:**

| | How to tell |
|---|---|
| The speed goes to the curve's value | ~60 % should give around 1700 min⁻¹ (1089 at 36.5 %, 2428 at 100 %) |
| It **holds still** while the temperature moves | the board would let it wander; stage 0 measured 34 min⁻¹ of drift in thirty seconds for that |
| The mode register is on manual | `hwcockpitd --diagnose` no longer shows "Smart Fan IV" for P1 |

The third piece of evidence doubles as a counter-check for yesterday's fix: diagnosis and service access the bus at the same time. Before the fix, exactly that would have been the situation in which they locked each other out.

### 3b – The curve is followed, not written once

Change the curve to 80 % while running, then back to 60 %.

The speed must follow both, within a few cycles. **Downwards too** – that is allowed, because 60 % is still above what the firmware wanted, and it is the sharper proof: a one-off write would look like 3a, a loop would not.

### 3c – "Everything to the firmware", and back

`controls.release_all`, then `controls.resume`.

This is the handback, **deliberate and reversible**, without stopping anything. The speed must return to the board and go back onto the curve on `resume`. This is the path a person uses when something does not feel right to them – it should be checked before anyone relies on it.

### 3d – The clean stop

`Stop-Service HardwareCockpit` while the service is regulating.

The speed must return to the board, and a `hwcockpitd --diagnose` afterwards must show P1 under Smart Fan IV again. That is F-006 and the path with a deadline.

### 3e – The crash

Terminate the service **hard** while it is regulating, then start it again.

Expected: the output initially stays in manual mode at 60 % – above what the board wanted, so harmless – and the next start gives it back before starting over (`--restore-only` at service start, `install.rs`).

This stage last, and only if 3a to 3d were clean. It checks what happens after a real crash, and that is the question rule 1 of `AGENTS.md` lives on.

## What can go wrong

- **The duty is not the expected one.** It is still above the firmware as long as the curve is flat and high. Stop, look.
- **The output is not taken over** (the ID is wrong, the profile is not active, the configuration was rejected). Then nothing happens at all – the service logs it, and the speed stays where it was.
- **A write HardwareCockpit did not make is reported**. Then a process outside HardwareCockpit writes the chip; stop immediately and look before carrying on.
- **The handback fails.** ADR-0078: full speed. On a processor cooler loud and cooling; a restart restores the firmware's automatic control.

## What gets written down afterwards

1. A log per stage, with speeds and the diagnostic output before and after, next to the register dumps.
2. What turned out to be wrong along the way – the write proof found a wrong order on its first run, and it would be reckless to expect less here.
3. Only once 3a to 3e stand: a curve that really follows the temperature. That is then no longer a proof, but use.

## Run on 2026-10-16 - every stage stood

On the test machine, with installers from two commits of 2026-10-16; read in the service's log, two hardware reports and screenshots of the window. **Not as this plan has it:** both outputs, P0 and P1, not P1 alone; and the curve the setup wizard made from the calibration and the preset "Leise" (CPU Package, 4 K of hysteresis), not a flat 60 %. Both outputs drive the two fans of the one cooler and were calibrated first (start 10 %, stop 5 %, 1834 and 2402 rpm at full duty).

| Stage | What the log and the reports say |
|---|---|
| 3a | 15:32:29 `control plan in force driving=2 released=4`, a decision every second with `reason="curve"`; 36.5 % to 27.3 % within 40 s; the fans from 1544 / 1044 rpm under the BIOS to about 906 / 893. The report: P0 and P1 `manual`, mode `0x0102=0x00` and `0x0202=0x00`, at 26.7 and 28.2 %. |
| 3b | Profiles switched at 15:37:39, 15:39:10 and 15:40:12: up at once (27 to 40.9 to 64.9 %), down at about 3.3 % a second (58.8, 55.5, 52.1 ... 25.4 %), the fall the preset sets. |
| 3c | 16:55:07 `every control was handed to the firmware on request controls=5 failed=0`; the fans to 1636 / 1299 rpm; 16:55:47 `the curves decide again`, to 1015 / 998 rpm. |
| 3d | 16:56:52 `asked to stop`, `everything handed back controls=5 failed=0`, `stopped`. The report taken while stopped (`cc1f3802`, 16:57:43): P0 and P1 `Smart Fan IV`, mode `0x0102=0x40` and `0x0202=0x40`, 1679 / 1261 rpm. |
| 3e | A start at 16:58:28 with no `stopped` before it: `an earlier run of this boot left controls driven - taking them back over controls=2`, `original state adopted` for both, then the plan in force again. |

**3e does not do what this plan expected, and the code says why.** The plan expected the next start to hand back first (`--restore-only`). What happens is `Start::Adopted` (`crates/hwcockpitd/src/restore.rs`, reported by `report_start` in `crates/hwcockpitd/src/startup.rs`): the new run takes over the original state the killed run had saved - the firmware's - and drives on, so that a later hand-back still returns to the firmware and not to the last duty written. `--restore-only` is the recovery action from the third failure in a day (`crates/hwcockpit-platform/src/registration.rs`). When the process was killed is not in the log; the restart a second after a crash is what the registration sets, not what was measured.

Not run: the stand-alone `--restore-only`, and a stop under the emergency rule.

## References

- ADR-0014 (the write enablement, whose proof has been delivered), ADR-0078 (a handback that fails), ADR-0005 (the service is the only hardware writer), ADR-0025 (what an output does when its curve says nothing), ADR-0020 (the emergency rule)
- `docs/03-hardware/first-write-enable.md` – the proof this plan builds on
- `crates/hwcockpit-engine/src/regulation.rs` – `Engine::tick`
- `crates/hwcockpitd/src/control.rs` – the stopping and `controls.release_all`
- `crates/hwcockpitd/src/hardware.rs` – where the duty goes onto the chip
