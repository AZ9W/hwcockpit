Status: Valid | Updated: 2026-12-06

# Tests of the UI

The window's tests are Rust tests of the crate that draws it (ADR-0218), `crates/hwcockpit-ui/src/`. They once covered only pure helper functions, and nothing ran the window itself. This page describes what answers both now - the logic beside its subject, the whole window driven against a made-up service, sweeps over every page, the screen reader's tree, the colours and the pictures - and, at the end, what none of it can see.

## How they run

Two runs of one crate, both in `scripts/test.ps1`:

- **`cargo test --workspace`** runs the crate's tests that need nothing but the crate: the arithmetic, the catalogues, the reckoning of every page that can be asked without a window.
- **`cargo test -p hwcockpit-ui --features mock`** runs all of them again with the made-up service, and with it every test that opens the window, the sweeps and the kept pictures. The feature `mock` is switched on by nothing in the workspace, so the script names it; until 2026-11-04 a filter by name ran only part of them (the comment at that line of `scripts/test.ps1`).

With the feature the crate had 3331 tests and 2 ignored on 2026-11-08. The two ignored ones are the products of their own scripts, not checks: `every_picture_beside_an_earlier_one` in `crates/hwcockpit-ui/src/pictures.rs` (run by `scripts/compare-pictures.ps1`) and `pictures_of_the_user_guide` in `crates/hwcockpit-ui/src/pictures/guide.rs` (run by `scripts/guide-screenshots.ps1`).

The made-up service never ships: `mock.rs`, `testing.rs` and `pictures.rs` are compiled only with the feature (`#[cfg(feature = "mock")]` at their `mod` lines in `crates/hwcockpit-ui/src/window.rs`; the feature's comment in `crates/hwcockpit-ui/Cargo.toml`), and `scripts/build-installer.ps1` builds the window without it.

**The same on every Windows.** Every test reads the display language as German, `de-DE`, in place of the one Windows reports (`TEST_DISPLAY` and `windows_display` in `crates/hwcockpit-ui/src/words/locale.rs`), and a test whose instant is read as a time of day pins the zone on its thread (`pin_zone`; `a_value_that_went_stale_before_midnight_says_the_day_as_well` in `crates/hwcockpit-ui/src/pages/sensors/cases.rs`, the kept pictures in `crates/hwcockpit-ui/src/pictures/kept.rs`). So the window's tests read the same on an English Windows in UTC, as the CI's runner is (`05-development/build.md`).

## The logic, beside its subject

The window's state is a module of the crate each, tested in that module. That is where the things that are expensive to get wrong are:

| Module | What it could get wrong |
|---|---|
| `crates/hwcockpit-ui/src/curves/editor.rs` | lose unpublished work; save with the wrong revision |
| `crates/hwcockpit-ui-core/src/calibration.rs` | assign a speed to the wrong duty – every curve in RPM based on it is then shifted |
| `crates/hwcockpit-ui/src/setup.rs` | measure a pump (ADR-0019); measure a fan on another one's tachometer |
| `crates/hwcockpit-ui/src/charts/history.rs` | draw a line over minutes that nobody measured – across a lost connection, or across a silence of more than three cycles with the connection standing (`breaks_the_record_off_after_a_silence_of_more_than_three_cycles`); lose a chosen line on a re-enumeration or quietly fill it in (ADR-0093; `keeps_the_record_when_the_same_hardware_is_enumerated_again_and_starts_over_otherwise`) |
| `crates/hwcockpit-ui/src/model.rs`, `crates/hwcockpit-ui/src/quality.rs` | show readings under the wrong sensors; keep a value's staleness after the value is valid again, or invent one from a frame without `q` (ADR-0117; `a_stale_reading_shows_its_last_value` and the tests beside it in `quality.rs`) |
| `crates/hwcockpit-ui/src/transfer.rs` | lose the only copy of the previous configuration (ADR-0023) |
| `crates/hwcockpit-ui/src/identify.rs` | let an answer stand for too long |
| `crates/hwcockpit-ui/src/polled.rs` | ask while the window is hidden (NF-004; `hidden_a_turn_is_owed_and_goes_out_once_when_shown`); ask a slow service twice at once; go on asking after the last page has gone |
| `crates/hwcockpit-ui/src/inventory.rs` | ask for the drives once per page instead of once per window; miss a service that came back |
| `crates/hwcockpit-ui/src/app.rs` | draw a minimised window on every frame of the service (NF-004; `a_minimised_window_is_not_drawn`, `a_repaint_egui_asked_for_waits_while_the_window_is_minimised`); say the hint on closing twice or on the command line's close (`the_hint_on_closing_goes_out_on_a_person_s_first_close_only`); find no renderer where WARP would draw (`the_renderers_are_tried_opengl_then_wgpu_s_choice_then_warp`, `warp_is_found_among_direct3d_12_s_adapters_and_gives_a_device`); try a renderer that failed again in the same run, or say nothing at once, or to a press on the tray, once none is left (`a_renderer_that_failed_is_not_tried_again`, `a_press_on_the_tray_says_the_window_cannot_be_drawn`, `a_window_no_renderer_draws_is_said_at_once_and_recorded_for_the_next_start`); write the window's place on every frame of a drag, or lose it until the window closes (`the_place_is_written_a_moment_after_the_window_stood_still`). The window and the event loop themselves are not built in a test: what is decided there is in functions of its own |
| `crates/hwcockpit-ui/src/last_run.rs`, `crates/hwcockpit-ui/src/logging.rs` | forget a panic or a run without a renderer by the next start, say it twice, or lose it where the notification could not be handed over (`a_panic_is_written_to_the_log_and_recorded_for_the_next_start`, `what_the_last_run_left_is_said_once_at_the_next_start`, `what_could_not_be_said_is_kept_for_the_start_after`) |

None of this can be seen by looking at a page, and none of it is noticed right away when using it. A page shows what its state says; whether the state is right is decided one level below.

**The curve arithmetic and the engine read the same vectors.** What the editor draws is a promise about what the fan will do, and the window's arithmetic (`graph_at` and `output_at` in `crates/hwcockpit-ui/src/curves/math.rs`, `effective` in `crates/hwcockpit-ui/src/curves/shape.rs`) is a second implementation of the engine's rule. Both are held to `crates/hwcockpit-engine/tests/vectors/effective-duty.json`: the engine by `crates/hwcockpit-engine/tests/effective_duty.rs`, the window by the test in `shape.rs` that includes the same file (ADR-0111). The other counterparts - `duty_for_rpm` in `math.rs` against `Profile` in `crates/hwcockpit-engine/src/calibration.rs`, `may_stand` in `shape.rs` against `crates/hwcockpit-engine/src/plan.rs` - are held together by their own tests on each side and by care.

## The whole window, driven

`crates/hwcockpit-ui/src/testing.rs` opens the whole window against the made-up service for a test: `Opening` says where - the service's switches (`crates/hwcockpit-ui/src/mock/address.rs`), the instant and the second it is drawn at, the page, the size, the zoom - and `Window` is the window then, the frame drawn as `App::paint` draws it, on egui's own input. A test runs time on (`run_to`, `leap_to`, `pass_to`), resizes, minimises and maximises the window, presses keys and types, presses, hovers, drags and turns the wheel, and answers the questions the pages put, by hand or from the made-up service at the window's moment.

**A control is found as a screen reader finds it**: by its AccessKit role and name (`find`, `try_find`, `find_all`, through `egui_kittest`'s queries), with its box, its value and its states; where the keyboard is (`focused`); the whole tree as it is read (`spoken`). What no screen reader is told is read from the frame's output: every painted text with its box (`painted`), the colours in a box (`colours_in`), the clipboard and the viewport's commands - the title, a drag, a close. Why `egui_kittest`'s own `Harness` is not used - its margin, its order of passes and its animations - is at the top of `testing.rs`.

Nothing is written: what the window would keep in `ui.json` stays in the frame's state for the test to read, and the language is not made the process's own (`testing.rs`, "What it leaves out").

Sixty files of the crate open a window this way (counted on 2026-11-08 as the files that name `Opening::`): the pages' cases (`pages/*/cases.rs`, `pages/control/pressed.rs`, `pages/overview/pressed.rs`, the curve editor's in `pages/curve_editor.rs`), the frame's parts under `shell/`, the dialogs under `dialogs/`, and the sweeps. What such a test holds is behaviour - what a page asks for when it opens, what a press sends, what a refusal leaves on the screen, where the keyboard goes - and, since the window lays itself out in the test exactly as on the screen, boxes as well.

**Where the keyboard goes** is the frame's own work (`crates/hwcockpit-ui/src/shell/focus.rs`): the order Tab walks, the ring, the landing on a page's heading, and a dialog that keeps the keyboard and gives it back when it closes (`a_dialog_keeps_the_keyboard_and_gives_it_back`, `a_dialog_that_found_nothing_with_the_keyboard_leaves_it_on_the_heading`).

## The made-up service

`cargo run -p hwcockpit-ui --features mock -- --mock` opens the window against a made-up service and machine instead of the named pipe (`crates/hwcockpit-ui/src/mock.rs`); `--mock-<parameter>=<word>` chooses a state or another machine (`crates/hwcockpit-ui/src/mock/address.rs`, which lists them). The tests open the same service. Its readings are functions of the time, so the hour it hands over on connecting and the frames after it run on without a seam, and a test opens it at a fixed instant (`INSTANT` in `testing.rs`). What each output runs at is decided by a sketch of the regulation (`crates/hwcockpit-ui/src/mock/simulation.rs`), not by the engine.

The scenario `normal` is held still: its answers at two instants are kept in `crates/hwcockpit-ui/src/mock/golden.json`, and `crates/hwcockpit-ui/src/mock/parity.rs` asks the made-up service at the same moments and compares every answer, so that the pictures and the measurements taken against it stay valid.

For development, design review, the pictures and the tests - it tests nothing about the service itself.

## Sweeps over every page

`crates/hwcockpit-ui/src/testing/sweeps.rs` and the files under `crates/hwcockpit-ui/src/testing/sweeps/` ask every page, or every page of a kind, the same question at several sizes, asked of what the window painted and told a screen reader:

- `sweeps.rs`: nothing reaches past the window's edge, nothing written on a card stands against its frame, text that wraps fills its room, every page as wide as the widest.
- `sweeps/axes.rs`: every chart's value axis fits its numbers.
- `sweeps/overview.rs`, `sweeps/processor.rs`, `sweeps/graphics.rs`, `sweeps/sensors.rs`, `sweeps/programs.rs`, `sweeps/rows.rs`, `sweeps/pages.rs`, `sweeps/hysteresis.rs`: the boxes of single pages, as each file's header lists them.
- `sweeps/forced.rs` and `sweeps/forced/marks.rs`: while Windows forces its own colours, every page stays readable and every bar, mark and line stands apart from what it stands on.
- `sweeps/accessibility.rs`: the screen reader's tree (below).
- `sweeps/legibility.rs`: every page at 200 % and in the smallest window, the contrast of every painted text, the curve's plot's type and points (below).

## Accessibility

**The screen reader's tree, swept.** `crates/hwcockpit-ui/src/testing/sweeps/accessibility.rs` holds the tree the window hands UI Automation (AccessKit) to a set of rules, each a question about roles, names, states, values and relations (`RULES` lists each rule with the check that stands for it, or why none can; `every_accessibility_rule_is_held_or_said_why`). It sweeps every page the side bar leads to and the states that bring their own words, in both themes (`there_is_a_case_for_every_page_the_side_bar_leads_to` fails on a page added without a case). What it finds and is left to fix stands in `KNOWN`, with its reason - empty at present -, and an entry no case needs any more fails as well. `the_sweep_does_report_what_it_is_there_for` hands it a tree with a button without a name, a list holding no item, a heading two levels under the one before it and more, and expects each to be found, so that a sweep that checked nothing would not pass for one that found nothing.

**Contrast, counted.** `crates/hwcockpit-ui/src/look/contrast.rs` counts every token of `crates/hwcockpit-ui/src/look.rs` against every ground of its theme (text 4.5:1, graphical elements 3:1, `docs/04-design/design-system.md`, section 3), and every tinted fill with the mix it is painted with, each held against the module that paints it.

**The smallest type.** `crates/hwcockpit-ui/src/look/smallest_type.rs` reads the crate's sources for the sizes text is laid out at and fails on one below the bottom rung that has no reason written down (ADR-0072). A size worked out from a scale is not in the source to be read; the curve's plot's is measured where it is painted (below).

**What is painted, reached and read** (NF-013, ADR-0246). `crates/hwcockpit-ui/src/testing/sweeps/legibility.rs` asks what the tree does not say, with four probes:

- every page the side bar leads to at 200 % in the window as it opens, in the smallest window (640 by 520, `LEAST_SIZE` in `crates/hwcockpit-ui/src/app.rs`) and at 200 % in it: nothing painted past `main`'s edge or the window's and cut off there (`past_the_edge`), and every stop of the Tab key, once the window has brought it into sight, at least partly in sight (`out_of_reach`) - `the_overview_at_200_percent_and_in_the_smallest_window` and one test per page beside it;
- the contrast of every painted text against the fills painted under it, 4.5:1 or 3:1 for large text, on every page in both themes and with the processor past its throttling point and a curve on the plot (`low_contrast`; `the_contrast_of_every_page_s_texts` and the three beside it);
- the curve's plot's type at least the bottom rung after its scale, and its points at least a pointer's target, at five sizes (`the_curve_s_plot_keeps_its_type_and_its_points_at_every_size`).

What they find and is left to fix stands in its `KNOWN`, each entry named by its row of the list of gaps, `06-quality/accessibility.md`; a finding no entry names fails, and so does an entry no longer found, so that the list shrinks as the gaps close. `every_entry_names_a_gap_of_the_list_and_a_case_the_probes_run` holds the entries and the list's rows to each other, and `the_probes_do_find_what_they_are_there_for` holds the probes to a page narrowed by hand and to a ground painted by hand.

## The pictures

The window draws without a window from its made-up service, by wgpu on the adapter `egui_kittest` prefers - the processor's own, WARP on Windows - so no graphics card is needed. The shots are `SHOTS` in `crates/hwcockpit-ui/src/pictures.rs`, each a page or state at a fixed second; they serve three ways:

- **The kept pictures, in the gate.** 56 shots (`KEPT` in `crates/hwcockpit-ui/src/pictures/kept.rs`) are kept as PNGs in `crates/hwcockpit-ui/pictures/`, and `the_window_draws_its_kept_pictures` draws each and fails on a pixel that parts from the kept one by more than `CHANGE` in a channel, leaving the new picture and where it differs in `target/pictures/kept/`. A change that is meant is accepted by running the test once with `UPDATE_SNAPSHOTS=1`; the changed pictures are looked at and committed with the change. `the_kept_pictures_are_the_kept_shots` holds that the folder holds a picture of each kept shot and nothing else. The pictures say days and times of day; every shot is drawn with the zone pinned to UTC+2, so the test compares on a machine in any zone (`pin_zone` in `crates/hwcockpit-ui/src/words/locale.rs`, `hold` in `kept.rs`; test `every_kept_shot_is_drawn_in_the_zone_it_was_kept_in`).
- **Every shot beside an earlier one, by hand.** `scripts/compare-pictures.ps1` draws every shot into `target/pictures/egui/` and compares each with the picture of the same name in `target/pictures/reference/`, whole and per region of the frame; `-Keep` makes the pictures just drawn the earlier ones, so that a change is drawn first, then made, then drawn again and compared. A shot of the overview's hour is drawn and compared as the hour alone, cut out where it was drawn whether an earlier picture is there or not, so that the picture kept is of the size the next run cuts (`compared_part` in `crates/hwcockpit-ui/src/pictures.rs`; test `a_shot_of_the_hour_is_compared_as_the_hour_alone`). Not in the gate: it draws every shot, which takes minutes.
- **The user guide's pictures, by hand.** `scripts/guide-screenshots.ps1` draws the pictures of `docs/user-guide/images/` in English (`crates/hwcockpit-ui/src/pictures/guide.rs`), and `the_pictures_are_the_guide_s`, in the gate, holds that the folder holds a picture of each and nothing else.

## Counter-checks

On 2026-10-01, 36 counter-checks broke one place of the window's state at a time and asked whether a test noticed. What they found stands in the code:

- **Four expectations were wrong, not the code**, and in three cases a line that was right would have been "fixed": `graph_at` answers for two points at the same temperature with the earlier one; `output_at` draws a reversed linear curve as two flat pieces (both in `crates/hwcockpit-ui/src/curves/math.rs`); `effective` does bring a duty below the threshold to nought where standstill is permitted (`crates/hwcockpit-ui/src/curves/shape.rs`); the point at the standstill of a calibration belongs to the way down.
- **Three branches were unreachable** and were removed that day: a span of nought in `graph_at` and in `output_at`, and a pump filter in the setup's walk whose only caller passed nothing a pump could be in.
- **The rule "no pump on the test bench" (ADR-0019) hangs on two places**, and each alone could be removed without a test noticing, because the other stepped in: taking the connector out of the queue as soon as it becomes a pump (`held_as_pump` in `crates/hwcockpit-ui/src/setup.rs`), and starting only a connector that waits or has failed (`next` there). Two things are covered only by the first, and each has a test of its own in `crates/hwcockpit-ui/src/setup/tests.rs`: a measurement already running is stopped when the fan is named a pump in the middle of it (`a_fan_that_turns_out_to_be_a_pump_while_measured_is_stopped`), and the count stays honest (`a_pump_is_never_measured_and_leaves_the_queue_and_its_count`).

## What remains open

- **The real window.** Every test draws the frame the window draws, but none opens it through winit on a screen: the operating system's window, its frame, the tray, the notifications and the elevation prompt are looked at by hand, as each step's note records.
- **The screen reader itself.** The sweep holds the tree AccessKit is given; what Narrator or another reader makes of it through UI Automation is not asked by any test. It is walked by hand with Narrator and NVDA before every release, along `06-quality/screen-reader-check.md`.
- **The service.** The window is tested against the made-up service. The bridge's conversation is written against a trait (`Sink` in `crates/hwcockpit-ui-core/src/bridge.rs`) so that it can be driven without a window, but no test runs the window against a real service over the named pipe. Still open.
