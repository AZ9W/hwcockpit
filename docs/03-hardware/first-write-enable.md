Status: Draft | Updated: 2026-12-05

# The first write enablement

Plan for the proof that moved the family **NCT6775-Banked** from `ReadVerified` to `WriteVerified` (ADR-0014). **Carried out on 2026-10-06** on an NCT6779D (ASUS P8Z77-I DELUXE), with the run `taking_an_output_over_moves_the_fan_and_giving_it_back_brings_it_home`; the record is `docs/03-hardware/register-dumps/write-proof-nct6779d-asus-p8z77-i-deluxe-2026-10-06.txt`. Since then `ChipModel::verification` gives the group – NCT6779D, NCT6791D, NCT6792D, NCT6792D-A, NCT6793D and NCT6795D – `WriteVerified`, and `ChipModel::writing` gives it `Writing::Proven` (`crates/hwcockpit-hw/src/motherboard/superio.rs`; test `the_family_with_a_fixture_is_the_one_marked_as_write_verified`).

What follows is the plan as it was drawn up before the run, with the record of stage 1 beside it. Where it speaks of a gate that refuses every family, that was the state then. Today the gate, `may_write` in the same file, lets through the proven group and the families written unproven under ADR-0173 – the newer Nuvoton chips, the ITE, Winbond and Fintek chips and the chips behind an EC window –, and refuses a chip known only by its family, a chip whose own registers contradict its map, and every family without a write path. The tests, in the same file: for the level, `only_the_proven_family_is_writable` and `a_family_without_its_own_proof_is_still_refused`; for the gate, `a_chip_known_only_by_its_family_is_never_written`, `the_newer_nuvoton_chips_are_written_unproven` and `the_write_gate_asks_the_table_not_the_chip`. Two more tests this plan once named, `no_family_may_be_written_to_yet` and `no_chip_is_writable_yet`, no longer exist.

**This document executes nothing.** It says what would be measured, how to recognise success, what can go wrong – and names the one decision that has to be made before any hardware run.

## What already stands, and what is really missing

The machinery is complete and finished:

| What | Where | State |
|---|---|---|
| Save the original state as raw bytes | `crates/hwcockpit-hw/src/motherboard/takeover.rs`, `SavedState` and `save` | built |
| Take an output over and drive it | `superio.rs`, `drive_output` (behind the gate) | built |
| Give it back, without the gate | `superio.rs`, `restore_output` | built |
| Check that every saved byte comes back | `takeover.rs`, `giving_it_back_restores_every_saved_byte_exactly` | built, simulated |
| Detect a write HardwareCockpit did not make | `takeover.rs`, `apply` and `Applied::displaced`; after a wake `superio.rs`, `look_at_output_again` (ADR-0067) | built |
| Register dump of a real board of the family | `docs/03-hardware/register-dumps/nct6791d-asus-h87m-pro-2026-09-20.txt` | available |

Rule 1 of `AGENTS.md` – no write path without `restore()` and without a test that checks the restore – is thus **met in software**. What is missing is only the second half of ADR-0014: the proof on a machine with fans on the mainboard header and a tacho signal.

## The decision that has to be made first

**The gate prevents its own proof.** `drive_output` refuses as long as the family is not `WriteVerified` – and it only becomes `WriteVerified` through a run that writes. That is not a flaw in the design, but it is a knot, and it does not get untied in passing.

**Answered in ADR-0100** (proposed): no way around the gate at all. The proof is a `#[test]` in the test module of `superio.rs`, behind the feature `hw-tests`, and uses the private parts of its own module. Not a line of the library changes, and no second path to the write register comes into being.

With it comes a condition from the same ADR: the test does nothing as long as no environment variable says **which output** is to be driven. `cfg(test)` rules out every build, but not every run – and `cargo test --all-features` is a command somebody types. There is no default value: which index hangs on which header is known to no constant, only to the person in front of the device. Stage 0 below establishes that number.

## The test machine and the output

What is needed is the machine the dump comes from: **ASUS H87M-PRO, NCT6791D**.

**That is not the development machine.** That one is a notebook (ASUS Vivobook S 16 S5606MA), and there is no Super I/O chip there that HardwareCockpit can talk to – `hwcockpitd --diagnose` on 2026-10-06: zero chips detected, one slot with the unknown answer `0x5120`, and both entry sequences return the same configuration space, which means that nothing entered configuration mode. On notebooks the embedded controller drives the fans.

So every stage runs **on the test machine**, not on the development machine, as a built package. For stages 1 and 2 this means something that would otherwise easily get lost: what runs there is a build that nobody accompanies in the debugger. The watchdog for the handback (ADR-0100) is therefore not a cosmetic flaw, but the only thing that gives the fan back when something goes wrong.

To be settled beforehand:

- **Which fan – and the answer reverses a rule.** This plan first required a case fan and excluded the CPU fan. Measured and confirmed on the test machine: it has a **dual CPU fan**, and both outputs belong to it. That also explains what stage 0 showed – P0 and P1 both follow PECI_0, not by coincidence of the curves, but because it is one cooler. There is no case fan there.

  The rule is therefore not bent, but replaced by the argument that stood behind it. The fear was a fan that **stands still** after a failed swap back. Against that stand three things here, and all three are already decided:

  1. **It is only driven upwards**, never downwards (stage 2, step 3). A CPU fan at 255 cools better than before, not worse.
  2. **The failure case is full speed** (ADR-0078). For a CPU fan that is the *best* reachable state when nobody is regulating any more – unlike for a case fan, where it is merely loud. The original rule had the danger exactly the wrong way round.
  3. **Only one of the two outputs is taken over.** The other stays with the firmware, so the processor is never without a regulated fan.

  What remains a real residual risk: not the swap back, but a write whose mode value means something other than the register map says – then the output could end up at 0. The only thing that helps against that is to log the speed **during** the run and abort if it falls instead of rising. That is step 4 anyway, and from now on it is also an abort condition and not just a measurement.

  **P1 it is.** It runs at 36.5 % at around 1100 min⁻¹, so the way to 255 gives the largest measurable change; and the stronger output P0 (64.7 %, around 1600 min⁻¹) stays with the firmware meanwhile.
- **Which machine.** The test machine, which may run at 100 % fan for a while. Noise is therefore no obstacle here – which cancels the only drawback of "always upwards".
- **The service is not running meanwhile.** `hwcockpitd` is the only hardware writer (ADR-0005); two writers on one output are exactly the state that the detection of a foreign write is meant for, and not a state to measure in.

## Three stages, each with its own approval

### Stage 0 – reading only, no fan moves

Runs with what exists:

```
cargo run -p hwcockpit-hw --example watch-board -- 30
```

The tool reads once per second and writes not a single fan, mode or configuration register (`crates/hwcockpit-hw/examples/watch-board.rs`, section "What it does to the machine").

What it prints: the chip and its slot, then once a second one line with every temperature input and the speed of every fan input (`line` in `crates/hwcockpit-hw/src/probe/board.rs`), and at the end which inputs stopped answering after the first cycle and whether that is the effect of entering configuration mode at every cycle. How steady a speed is over thirty seconds is read off those thirty lines; the tool computes no spread. That number decides what may count as a "measurable change" in stage 2: a fan whose speed wobbles by 80 min⁻¹ on its own proves nothing with an 80 min⁻¹ change.

It prints neither an output's mode nor its duty. Those are in the hardware report, `hwcockpitd --diagnose`: per output the duty in per cent, PWM or DC and the mode (Smart Fan IV and siblings), then the registers a takeover would save, with their bytes – the `mode 0x0202` and `setpoint 0x0209` stage 1 is checked against below (`write_sensors` in `crates/hwcockpitd/src/diagnose.rs`, test `the_report_shows_the_fan_output_registers`).

Beside each speed `watch-board` names the output the chip pairs with that fan input – the output of the same number, where the chip has one: `rpm [1100 (out 0), 1600 (out 1), 0 (out 2), -, 900]` for a chip with five inputs and three outputs (`paired_output` in `crates/hwcockpit-hw/src/probe/board.rs`, test `the_line_puts_the_output_beside_its_speed`). That is the chip's pairing, the candidate the service offers as well, not what the cable does: which fan really turns on an output only an identification shows (F-003), and a pairing it stored is in the service's configuration, which the tool does not read.

### Stage 1 – the first write, without effect

Save and write back immediately, without changing anything in between. Something is written – the same bytes that are already there – so it is a hardware run and not a read.

What it proves: that `save` hits the right registers, that `restore` writes them back in the right order (duty before mode, ADR-0014), and that the read-back comparison takes hold. What it does **not** prove: that HardwareCockpit can move a fan.

Expectation: no fan changes audibly or measurably, and every byte read equals the saved one.

Built as `saving_an_output_and_giving_it_straight_back_leaves_it_as_it_was` in the test module of `crates/hwcockpit-hw/src/motherboard/superio.rs`, behind `feature = "hw-tests"` – the form ADR-0100 decided on. It does nothing as long as `HWCOCKPIT_HW_TEST_OUTPUT` names no index, and there is no default value.

The read-back comparison is not written anew, but is `look_at_output_again`: its answer `Afterwards::Untouched` means exactly "every register still holds the saved byte" (ADR-0067).

**No watchdog around the handback, unlike in stage 2.** Nothing is written here that differs from what is already there – a panic at any point leaves the output as it was found. The watchdog comes with the duty.

**What can still go wrong**, and it belongs named rather than calling the run harmless: the *values* are certainly right, because they were just read. The *addresses* are only as right as `nct::state_registers`. A wrong address would put a right byte in a place where it does not belong. That is exactly what `Untouched` at the end is for, and exactly why this stage exists instead of driving a fan straight away.

#### Run on 2026-10-06, on the NCT6779D

```
chip:   Nuvoton NCT6779D (layout 0xC560)
output: 1
saved:  0x0202 = 0x40
saved:  0x0209 = 0x65
after:  untouched - every saved byte is back where it was
test result: ok. 1 passed
```

Checked against stage 0, three things agree:

- **The addresses.** Stage 0 reported `mode 0x0202` and `setpoint 0x0209` for P1 – exactly these two were hit by `save`, and only these two. P0 has a third one there (`dc 0x0004`), P1 does not; so the register map tells the two outputs apart correctly.
- **The mode** is unchanged at `0x40`, Smart Fan IV.
- **The duty has moved:** `0x65` against `0x5D` in stage 0, so 39.6 % instead of 36.5 %. That is not a contradiction, but the evidence that the firmware really is regulating. What was saved was the live value, and exactly that came back.

This last point has a consequence for stage 2, see criterion 3 below.

### Stage 2 – the actual proof

Built as `taking_an_output_over_moves_the_fan_and_giving_it_back_brings_it_home` in the test module of `crates/hwcockpit-hw/src/motherboard/superio.rs`, behind `feature = "hw-tests"`. Three things about it are decisions and not implementation details:

- **A key of its own**, `HWCOCKPIT_HW_TEST_DRIVE`, and not the one from stage 1. Stage 1 writes what is there anyway; this run moves a fan. Anyone who had set the key from stage 1 and then let the whole test suite run would otherwise find a fan at full speed and not know why.
- **The watchdog** that gives back on leaving the scope if the run did not (ADR-0100). A failed assertion is a panic in Rust; a run that only gives back on success would be the write path without `restore()` that rule 1 forbids – of all places in the test that is supposed to prove rule 1. If the watchdog fails too, it says so and names the state in which the output remains (ADR-0078).
- **The threshold is measured on the fan and not set.** What counts as a "clear change" is derived by the run from how much the same fan wobbled on its own in the fifteen seconds before: more than three times that, and at least a tenth of the starting value. Two proportional checks, no speed from somebody else's machine.

It **deliberately goes past `drive_output`**: that is the gate, it refuses, and this run is the one that would make it stop refusing. The write goes through `takeover::apply` under `with_monitor` – reachable from the test module, unreachable from outside the crate (ADR-0100).

In this order:

1. Choose the output, save the state (`takeover::save`), print the raw bytes.
2. Log the speed for 15 seconds – the starting value.
3. Drive **upwards**, never downwards. A fan set slower than the firmware wanted is a thermal risk; one set faster is loud. Target value 255 of 255 if the starting value is clearly below it.
4. Let it settle, log the speed for 15 seconds – **and abort if it falls.** It is supposed to rise; if it falls, the written mode value means something other than the register map says, and then it is to be given back immediately instead of measuring on. On a processor cooler that is the only danger the "always upwards" principle does not already guard against.
5. `restore_output`.
6. Read the state registers and compare byte for byte with what was saved.
7. Let it settle, log the speed again for 15 seconds.

## What counts as evidence

All three must hold; one alone is not enough:

| # | Criterion | Why this one in particular |
|---|---|---|
| 1 | The speed changes between step 2 and 4 **clearly more** than it wobbled on its own in stage 0 | ADR-0014 requires the change as evidence, and "clearly more than the noise" is the only version of that which is not a guess |
| 2 | After `restore`, **every** state register reads exactly the saved byte | That is rule 1 of `AGENTS.md`, on hardware instead of in the simulation |
| 3 | The speed returns to the band from step 2 | Registers can be right while the firmware has lost its automatic control – ADR-0014. Only the speed shows that the control is really back |

Criterion 2 is not the same as criterion 3, and both are needed. It was at exactly this point that ADR-0014 came into being.

**Criterion 3 must not be an exact comparison**, and that has only been known since stage 1. The firmware's duty wanders with the temperature – between stage 0 and stage 1 it went from `0x5D` to `0x65` without anybody having written anything. The band from step 2 has to absorb this drift; stage 0 measured it for F1 at 34 min⁻¹ over thirty seconds. A comparison to the exact mark would otherwise fail on the firmware doing its job, and be read as a failed handback.

What is usable, therefore: the speed after the handback is **closer to the starting band than to the driven value**, and it lies in the direction in which the temperature has pulled it since step 2. Anything sharper claims an accuracy the test setup does not have.

## What can go wrong

- **`restore` fails.** ADR-0078 is decided: an output HardwareCockpit cannot get rid of runs at full speed. For a case fan that means: loud, not dangerous. That is the reason stage 2 drives upwards – the failure case and the test case are then the same state.
- **The run aborts** – panic, failed assertion, Ctrl+C. The handback is in a guard that runs on leaving the scope, not at the end of the happy path: `GivesBack` in `crates/hwcockpit-hw/src/motherboard/superio.rs`, whose `Drop` restores the output if the run has not handed it back itself, used by the proof run `taking_an_output_over_moves_the_fan_and_giving_it_back_brings_it_home` (ADR-0100). A proof run that only gives back on success is exactly the write path without `restore()` that rule 1 forbids.
- **A second writer.** See above: service off. In addition, `look_at_output_again` says whether a write the run did not make came between saving and giving back; if that triggers, the measurement is invalid and not merely unsightly.
- **The BIOS sets something different on the next boot.** No problem for the proof, but the comparison from criterion 3 only holds within one run. Compare none of it across a restart.
- **The board's firmware is updated later.** A proof that passed stays: on a user's machine it is kept for the chip on the board, by the chip and the board's maker and product, and the firmware's version is no part of that key (`Entry` and `Board` in `crates/hwcockpitd/src/proven.rs`; test `a_proof_holds_for_its_chip_on_its_board_across_a_restart`). A proof is about the chip's map on the board, which an update does not change; how the firmware sets the outputs up, which it can change, is saved afresh at every boot (`crates/hwcockpitd/src/restore.rs`). HardwareCockpit does read the version - for an ASUS notebook's fans and for the reports (`firmware_version` in `crates/hwcockpit-hw/src/memory/firmware.rs`) - and the proof does not use it (ADR-0289, ADR-0294). A proof run can be repeated at any time.

## What gets written down afterwards

1. A log of the run with all raw values – raw bytes before, target value, the three speed series, raw bytes after – as a dated file next to the register dumps.
2. The family's level moves to `WriteVerified`, with the citation of the log in the comment. That is the execution of ADR-0014 and not a new decision.
3. The four tests that today check that the gate refuses will afterwards check something else – they have to be brought up to date, in such a way that an unconfirmed family is still refused.
4. The new state goes into this document and into `docs/01-requirements/hardware-matrix.md` in the same commit; the register's entry ADR-0014 changes only where what it describes moves.

## What does not happen without explicit approval

Execute no command that writes a fan, mode or configuration register – not even stage 1, although it changes nothing. Every stage is announced individually, with the command and what happens, before it runs.

## References

- ADR-0014 (the levels and what hardware requires), ADR-0100 (how the proof writes without opening the gate), ADR-0078 (a handback that fails), ADR-0005 (the service is the only hardware writer), ADR-0083 (the bus is not bypassed)
- `AGENTS.md`, rule 1 – no write path without `restore()` and without a test
- `docs/03-hardware/super-io.md` – access path and bus lock
- `docs/03-hardware/register-dumps/nct6791d-asus-h87m-pro-2026-09-20.txt`
