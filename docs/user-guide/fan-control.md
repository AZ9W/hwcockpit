Status: Draft | Updated: 2026-11-21

# Fan control

## How it works

The service, not the window, controls the fans. Once per **Control cycle** – one second unless the configuration says otherwise (100 ms to 10 s) – it:

1. reads every sensor;
2. computes your custom sensors;
3. works out, for every output it controls, the duty the active profile asks for, then applies the emergency rule and the output's own limits;
4. writes the duties to the hardware;
5. hands the readings to the window and keeps them for the charts.

Closing the window, signing out or losing the window's connection changes none of this. A saved change takes effect from the next cycle, and a fan moves from where it is to its new duty within its limits rather than jumping.

<!-- Evidence: `crates/hwcockpitd/src/control.rs` Regulating::run, carry_states_from; `crates/hwcockpit-config/src/lib.rs` DEFAULT_CYCLE_MS; `crates/hwcockpit-config/src/validate.rs` general; `crates/hwcockpit-engine/src/regulation.rs` module doc, drive, test a_saved_configuration_keeps_a_fan_within_its_step_limit -->

What the engine does with each output, in this order: the emergency rule → the curve → the offset → a stop where the curve asks for 0 % → the minimum → start and stop → how fast the duty may rise or fall.

<!-- Evidence: `crates/hwcockpit-engine/src/regulation.rs` module doc, drive -->

## Outputs, curves and profiles

- An **output** is something HardwareCockpit can drive: a fan or pump header on the mainboard, a graphics card's cooler, a channel of a USB fan controller. The **Outputs** page lists them, with their speed sensor, their limits and their state.
- A **curve** says which duty an output gets, usually from a temperature.
- A **profile** says which curve drives which output. Exactly one profile is active; you can keep up to 32 – for example a quiet and a gaming one – and switch between them on **Profiles & curves** or from the icon in the notification area. Switching needs the right **Operate**.

<!-- Evidence: `crates/hwcockpit-config/src/profiles.rs` Mode, MAX_PROFILES; `crates/hwcockpit-config/src/curves.rs` CurveDef; `crates/hwcockpitd/src/ipc/handlers/controls.rs` activated; `crates/hwcockpitd/src/ipc.rs` test a_profile_is_activated_and_the_status_says_so; `crates/hwcockpit-ui/src/tray.rs` test the_submenu_names_the_profile_in_force_and_ticks_it -->

In a profile, each output is set to one of:

| Mode | Means |
|---|---|
| **BIOS** | HardwareCockpit leaves the output to the mainboard's own control |
| **Curve** | One of the profile's curves drives it |

An output the active profile does not name stays with the BIOS. Without an active profile, HardwareCockpit drives nothing. For a fixed duty, use a curve of the kind **Fixed**.

<!-- Evidence: `crates/hwcockpit-config/src/profiles.rs` Mode (Manual documented as no longer written by the window); `crates/hwcockpit-engine/src/plan.rs` tests without_a_profile_nothing_is_driven, a_flat_curve_is_still_a_curve; `crates/hwcockpit-ui/src/words/en.rs` mode_auto, mode_curve -->

A profile with no curve yet – a new, empty one – says so on **Profiles & curves**, beside your custom sensors on the left, and offers what to start from, each as a card you press or reach with Tab and press with Enter: the templates **Quiet**, **Balanced** and **Performance** – the setup's presets, **Quiet** marked as its recommendation – and **Empty**, each with its shape drawn small and a line on what it does; **Create fixed curve**; and **Copy a curve from another profile …**, which needs another profile with a curve – where there is none, the card is switched off and its tip says why. Under them – beside them in a wide window – **Controllable here** lists the outputs of this machine with what each does now: its speed, else its duty, and **with the BIOS** where nothing drives it. An output HardwareCockpit only reads is marked **read-only** beside its name, and one that waits is marked with what it waits for, in the words of **Outputs** – **Awaiting consent**, **Prove first**, **Calibrate first**; the mark's tip says why. On a machine that reports no output, it says so instead: curves can still be made and looked at against a sensor, but they drive nothing there. Where the machine has no output HardwareCockpit can drive – none at all, or only read-only ones – the sentence at the top says so too: there is no fan to control on it.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/curve_editor/empty_profile.rs` cards, doing_now, laid, any_controllable, tests the_cards_are_the_templates_the_fixed_duty_and_the_copy, says_what_an_output_does_now, the_head_says_there_is_no_fan_to_control_where_no_output_can_be_driven, the_outputs_stand_beside_the_offers_from_900_px_of_room_and_under_them_below; `crates/hwcockpit-ui/src/pages/curve_editor.rs` test an_empty_profile_shows_its_start_page_beside_the_cards; `crates/hwcockpit-ui/src/pages/curve_editor.rs` controllable_of, controllable_tag, copy_from_refused, tests offers_a_card_per_template_the_fixed_duty_and_the_copy_switched_off_alone, a_card_with_the_keyboard_makes_what_its_press_makes, lists_the_outputs_with_what_each_does_now, says_that_curves_drive_nothing_on_a_machine_without_an_output, says_there_is_no_fan_to_control_where_every_output_is_only_read, marks_an_output_only_read_or_waiting_with_the_tag_of_the_outputs_page, the_copy_is_switched_off_where_no_other_profile_has_a_curve_and_says_why; `crates/hwcockpit-ui/src/words/en.rs` template_name, new_of_kind, copy_curve_from_profile, no_other_profile_curve, controllable_here, no_outputs_here, output_left, profile_has_no_curve, read_only_tag, consent_waiting, prove_first, calibrate_first -->

What belongs to an output – its limits, its calibration, its failure behaviour – is shared by every profile. What belongs to a profile is which curve drives it.

The **Outputs** page draws the whole path, from the sensors through the curves to the outputs; a solid line takes effect now, a dashed one is saved but held back – by the BIOS, an emergency, a failed sensor, a write from outside HardwareCockpit or a measurement.

![The outputs page with its signal path](images/outputs.png)

<!-- Evidence: `crates/hwcockpit-config/src/controls.rs` ControlParams; `crates/hwcockpit-config/src/curves.rs` CurveDef doc -->

## Curves

| Kind | What it does |
|---|---|
| **Graph** | You set 2 to 32 points – which duty at which temperature – joined by straight lines |
| **Linear** | A straight line between two temperatures: the lowest duty below it, the highest above it |
| **Fixed** | Always the same duty |
| **Trigger** | Two steps: up at once from one temperature, down again only below a lower one, after its **Hold time** (up to an hour) |
| **Target** | Adjusts the duty step by step until the temperature stands at a **Target temperature**, within a **Deadband** of up to 20 K |
| **Sync** | Follows the duty another output has in this very cycle, with a **Shift** in points or as a factor |
| **Combination** | Combines 2 to 8 curves: the highest, the lowest, the average, the sum or the difference |

On **Profiles & curves** each curve of the profile shown is a card on the left: its name and kind, its duty now, its shape drawn small with a dot where it stands now, and the fans that follow it – or **no fan**. A combination, a sync curve and a target curve have no shape over the temperature, and their card says so. Press a card, or reach it with Tab and press Enter, to open its editor beside the cards: the graph, the table of points, and under them the curve's settings, each section under a heading you press to open or close it – **Fans of this curve** first, where fans are put on the curve and taken off it, then the curve's kind, **Source**, **Behaviour**, **Limits** and **Now**. The fans and the kind start open, the others closed; a section you open or close stays so for every curve until HardwareCockpit ends. The page opens on the first curve. The menu **⋯** on a card renames, duplicates, copies or deletes its curve, and **+** over the cards makes a new one. Your **Custom sensors** stand as cards under the curves', with **New sensor** after them. In a narrow window the cards stand above the editor.

![The curve editor on the profiles and curves page](images/profiles-and-curves.png)

<!-- Evidence (ADR-0275): `crates/hwcockpit-ui/src/pages/curve_editor/curve_cards.rs` tests a_card_shows_name_kind_value_shape_with_its_dot_and_the_fans_chips, a_card_with_the_keyboard_opens_its_editor, hands_the_curve_over_for_each_of_the_others; `crates/hwcockpit-ui/src/pages/curve_editor/folds.rs` Folds::default; `crates/hwcockpit-ui/src/pages/curve_editor.rs` areas, tests the_sections_fold_by_pointer_and_keyboard_and_keep_their_state_for_another_curve, the_page_opens_on_the_first_curve_with_its_editor_open, the_custom_sensors_cards_stand_under_the_curves_in_the_same_grid, below_900_px_of_page_the_cards_stand_over_the_editor; `crates/hwcockpit-ui/src/words/en.rs` fans_of_curve, source, behaviour, limits, right_now_heading, no_fan, card_no_shape, custom_sensors, new_sensor -->

<!-- Evidence: `crates/hwcockpit-config/src/curves.rs` CurveDef; `crates/hwcockpit-engine/src/plan.rs` build; `crates/hwcockpit-config/src/validate.rs` MIN_POINTS, MAX_POINTS, MAX_HOLD_S, MAX_MIX_INPUTS; tests in `crates/hwcockpit-engine/src/curve.rs` a_graph_interpolates_between_its_points, a_linear_curve_is_flat_outside_its_ends, a_trigger_rises_at_once_and_falls_only_after_its_hold, an_auto_curve_works_its_way_towards_the_target, an_auto_curve_holds_still_inside_its_dead_band, a_mix_curve_combines_two_to_eight; `crates/hwcockpit-engine/src/regulation.rs` test a_sync_curve_follows_the_duty_of_this_very_cycle; `crates/hwcockpit-ui/src/words/en.rs` curve_kind, curve_kind_hint -->

**Hysteresis** (graph and linear, 0 to 20 K, off by default) holds the duty until the temperature has really moved, so that a fan does not hunt up and down around a point. **Ignore at the ends**, on by default, lets the curve reach its lowest and highest duty without waiting for the hysteresis.

<!-- Evidence: `crates/hwcockpit-config/src/curves.rs` Hysteresis::default; `crates/hwcockpit-config/src/validate.rs` MAX_HYSTERESIS; `crates/hwcockpit-ui/src/pages/curve_editor/curve_hysteresis.rs` WIDEST; `crates/hwcockpit-engine/src/curve.rs` test hysteresis_holds_the_output_until_the_input_really_moves; `crates/hwcockpit-ui/src/words/en.rs` hysteresis, ignore_at_limits -->

A curve works in **Percentage** or, on a calibrated output, in **Speed** (rpm): HardwareCockpit then turns the wanted speed into a duty from the output's calibration.

<!-- Evidence: `crates/hwcockpit-engine/src/plan.rs` tests a_calibrated_control_is_driven_in_rpm, an_uncalibrated_control_is_not_driven_in_rpm; `crates/hwcockpit-ui/src/words/en.rs` rpm_mode, percent_mode -->

### Custom sensors

A curve follows a sensor. Besides the hardware's own, you can make:

- **Time average** – a sensor's average over 1 s to an hour, for a fan that should not react to every spike;
- **Mix** – the highest, lowest, average, sum or difference of up to 8 sensors, for example the warmer of processor and graphics card;
- **Offset** – a sensor shifted by up to ±50 K or scaled by a factor.

A temperature another program delivers can be a sensor as well, once it is allowed (see [Rights and approval](rights-and-approval.md#programs-that-deliver-sensors-of-their-own)).

<!-- Evidence: `crates/hwcockpit-config/src/validate.rs` MIN_WINDOW_S, MAX_OFFSET_CELSIUS, MAX_SENSOR_FACTOR; `crates/hwcockpit-engine/src/custom.rs` tests every_mix_operation_combines_as_a_mix_curve_does, an_offset_shifts_or_scales; `crates/hwcockpit-ui/src/words/en.rs` custom_type; `crates/hwcockpit-ui/src/pages/curve_editor/curve_sensor.rs` temperatures -->

### When saving a curve asks first

Some curves are allowed but probably not meant, and saving them asks **Save this curve anyway?**:

- a curve that gets slower as it gets warmer;
- a curve that stands the fan still at its warmest point;
- too little duty at the critical temperature of a sensor no emergency rule watches – not the processor's temperature, nor the one temperature a graphics card's or a drive's own rule watches;
- a duty that rises or falls slower than 0.5 % per second;
- a duty of 0 % set by hand, or a **Fixed** curve at 0 % – the fan stands still however warm it gets, and only an emergency rule takes it up;
- an offset that takes a curve to 0 % in the heat – at the critical temperature above, or, for a curve on the processor's temperature, where the processor's emergency rule steps in;
- an offset that takes a **Fixed** curve to 0 % – a fixed curve at 20 % with an offset of −20 holds the fan still however warm it gets;
- an offset that takes a duty set by hand to 0 % – 20 % by hand with an offset of −20 holds the fan still the same way.

A warning, or a refusal, that names a curve names it by the name the curve editor shows – by its identifier only where the curve has no name, or where the identifier itself is what is wrong: no curve has it, or two do. A profile is named by its name the same way, and an output by the name you gave it; an output you have not named is shown by its identifier there. **Save anyway** stores it, and the same warning is not asked again.

<!-- Evidence: `crates/hwcockpit-config/src/validate.rs` cools_the_wrong_way, MIN_STEP_PER_S; tests a_trigger_is_warned_about_only_when_it_falls, a_linear_curve_is_warned_about_only_when_it_falls; `crates/hwcockpitd/src/ipc/handlers/config.rs` tests too_little_in_the_heat_is_asked_about_and_stored_once_accepted, a_change_beside_confirmed_curves_is_stored_without_a_question; `crates/hwcockpit-ui/src/words/en.rs` curve_warning_title, curve_warning_keep; the warnings of ADR-0253: `crates/hwcockpit-config/src/validate.rs` tests a_duty_of_nought_set_by_hand_is_warned_about, a_curve_fest_at_nought_is_warned_about, `crates/hwcockpit-config/src/validate/heat.rs` test an_offset_that_takes_a_processor_curve_to_nought_at_the_rule_s_entry_is_warned_about, `crates/hwcockpit-ui/src/words/issues.rs` test says_what_keeps_a_fan_at_nought; the offset on a fixed curve: `crates/hwcockpit-config/src/validate/heat.rs` offset_on_flat, test an_offset_that_takes_a_fixed_curve_to_nought_is_warned_about, `crates/hwcockpit-ui/src/words/issues.rs` test says_an_offset_that_takes_a_fixed_curve_to_nought; the offset on a duty set by hand: `crates/hwcockpit-config/src/validate/heat.rs` offset_on_manual, test an_offset_that_takes_a_duty_set_by_hand_to_nought_is_warned_about, `crates/hwcockpit-ui/src/words/issues.rs` test says_an_offset_that_takes_a_duty_set_by_hand_to_nought; the curve by its name: `crates/hwcockpit-config/src/validate.rs` named, test the_findings_name_a_curve_by_its_name, `crates/hwcockpit-config/src/validate/heat.rs` test the_offset_s_warnings_name_the_curve_by_its_name; a profile and an output by their names: `crates/hwcockpit-config/src/validate.rs` profile_named, output_named, test the_findings_name_a_profile_and_an_output_by_their_names; no warning in the heat for a curve a rule watches: `crates/hwcockpit-config/src/validate/heat.rs` check_heat, tests the_processor_is_left_to_the_emergency_rule, a_curve_on_a_sensor_a_device_s_rule_watches_is_left_to_that_rule, a_curve_on_a_sensor_no_device_s_rule_watches_is_still_warned_about, `crates/hwcockpitd/src/ipc/handlers/config.rs` test the_heat_leaves_to_each_device_s_rule_the_sensor_it_watches -->

## What you can set per output

On the **Outputs** page, for each output:

| Setting | Range | Does |
|---|---|---|
| **Offset** | −100 to +100 % | Shifts whatever the curve asks for |
| **Minimum** | 0 to 100 % | The duty the output never goes below while HardwareCockpit drives it; never below what the hardware itself requires |
| **Rise**, **Fall** | **Off**, or **Limited** to 1 to 120 s from 0 to 100 % | How fast the duty may change; makes changes of fan noise gradual |
| **Start**, **Stop** | 0 to 100 % | The duty a standing fan needs to start, and below which it stops; filled in by calibration |
| **Hold time** | 0 to 300 s, 30 s by default | How long a fan stays stopped or running before it may change again, so it does not cycle on a threshold; a stopped fan whose curve asks for 50 % or more starts at once |
| **Standstill** | **May stand still (0 %)** or not | Whether the fan may stop at all |
| **Failure behaviour** | Back to the BIOS – **Full speed** on a USB device's output –, or a **Fixed value** | What happens **Without a reading** |

<!-- Evidence: `crates/hwcockpit-config/src/controls.rs` ControlParams; `crates/hwcockpit-config/src/validate.rs` params, MAX_CONTROL_HOLD_S; `crates/hwcockpit-engine/src/plan.rs` parameters, tests the_hardware_minimum_beats_a_lower_one_in_the_file, the_hold_time_is_thirty_seconds_unless_the_output_says; `crates/hwcockpit-engine/src/regulation.rs` tests a_step_limit_bounds_how_fast_a_fan_changes, a_start_kick_is_not_rate_limited, a_fan_told_to_do_less_than_its_stop_duty_is_stopped_instead, a_hold_time_stops_a_fan_cycling_on_its_threshold, a_fan_stopped_a_second_ago_asked_for_seventy_starts_at_once_with_its_kick; `crates/hwcockpit-ui/src/outputs.rs` RAMP_SHORTEST_S, RAMP_LONGEST_S; `crates/hwcockpit-ui/src/words/en.rs` control_offset, control_minimum, control_rise, control_fall, control_start, control_stop, control_hold, control_hold_why, standing, may_stand, fallback, fallback_choice, fallback_fixed, fallback_full -->

Opening an output's row shows its last hour – duty and speed – and its settings below.

![An output's row opened on the outputs page](images/output-open.png)

**Standstill.** A fan may stop only where the hardware can stop it and you have not forbidden it; a graphics card's fan, and an output with the role **CPU**, additionally only once standing still has been allowed for it. A fan that may not stop is held at its stop or minimum duty, or at 30 % where neither is set. Allowing a fan to stand still needs the right **Manage**; forbidding it again needs only **Operate** (see [Rights and approval](rights-and-approval.md#the-three-rights)). Without **Manage**, the curve editor shows the box of a fan nobody has decided about cleared; ticking it asks Windows once for administrator rights and allows it at once, outside the unsaved changes of the curve editor.

**Taking the role CPU off.** A fan with the role **CPU** that nobody has allowed or forbidden to stand still keeps turning when it gets another role or none – under **Name and role** on the Outputs page or in the setup's step "Calibrate fans": the window stores "may not stand still" with the new role and says under the role that the fan keeps turning until **May stand still (0 %)** is ticked for it under **Profiles & curves**. That takes nothing away, so **Operate** is enough and Windows asks nothing. A fan already allowed or forbidden to stand still keeps that.

<!-- Evidence (ADR-0271): `crates/hwcockpit-ui/src/presets.rs` give_role, cpu_taken_off, with_roles, test the_setup_takes_the_processor_s_role_off_with_the_fan_kept_turning; `crates/hwcockpit-ui/src/outputs.rs` with_identity, test the_processor_s_role_taken_off_an_undecided_output_keeps_it_turning; `crates/hwcockpit-ui/src/pages/control/naming.rs` (Draft::keeps_turning); `crates/hwcockpit-ui/src/pages/setup_wizard/calibrate.rs` (role_cpu_keeps_turning under the roles); tests in `crates/hwcockpit-ui/src/pages/control/pressed.rs` takes_the_processor_s_role_off_without_manage_and_keeps_the_fan_turning, with_manage_the_processor_s_role_is_taken_off_the_same, keeps_a_decided_standstill_and_says_nothing_of_one; tests in `crates/hwcockpit-ui/src/pages/setup_wizard/cases.rs` without_manage_the_processor_s_role_is_taken_off_and_its_fan_kept_turning, with_manage_the_processor_s_role_is_taken_off_the_same; `crates/hwcockpit-config/src/floor.rs` standing_rank; `crates/hwcockpitd/src/ipc/handlers/config.rs` test the_processor_s_role_off_with_standing_forbidden_stays_with_operate; `crates/hwcockpit-ui/src/words/en.rs` role_cpu_keeps_turning -->

**Pumps.** An output marked as a pump never stands still, is never calibrated, runs at least at its minimum or 60 %, and runs at 100 % when its sensor gives no reading.

<!-- Evidence: `crates/hwcockpit-config/src/controls.rs` allowed_to_stand, test a_processor_fan_stands_still_only_where_somebody_allowed_it; `crates/hwcockpit-engine/src/plan.rs` test a_processor_fan_stands_still_only_once_somebody_allowed_it; `crates/hwcockpit-ui/src/pages/curve_editor/curve_limits.rs` (held_back, test an_undecided_standstill_is_not_allowed_and_asks_windows_without_the_right_to_manage); `crates/hwcockpit-ui/src/curves/editor.rs` allow_standing_elevated, test the_processor_fan_is_allowed_to_stand_by_the_command_line_without_the_right in `crates/hwcockpit-ui/src/pages/curve_editor.rs`; `crates/hwcockpit-ui/src/curves/derivations.rs` (Standing::shown_allowed); `crates/hwcockpit-ui/src/words/en.rs` standing_processor, needs_manage_standing; `crates/hwcockpit-engine/src/plan.rs` parameters, RUNNING_FLOOR, PUMP_FLOOR, on_error, tests standing_still_needs_the_hardware_to_be_able_to, standing_still_can_be_forbidden_where_it_would_otherwise_be_allowed, a_control_that_needs_a_release_does_not_stop_until_it_has_one, a_pump_never_stands_still, a_pump_held_at_nought_is_driven_at_its_floor -->

**Failure behaviour.** When the sensor an output's curve follows gives no reading for three seconds – or a reading no sensor of its kind can give, such as a temperature outside −40 to 125 °C, which the window marks **implausible** – the output goes back to the BIOS, or to the fixed value you chose (at least its minimum, never 0 %). A USB device's output has no control of its own to go back to – handed back, it would keep the duty it had before (a channel of the Arctic fan controller at least 50 %), however warm it gets – so without a fixed value it runs at 100 %. It returns to its curve after three seconds of good readings.

<!-- Evidence: `crates/hwcockpit-engine/src/regulation.rs` tests by_default_a_silent_sensor_hands_the_fan_back_to_the_board, a_sensor_that_stays_silent_puts_the_fan_to_its_fixed_duty, the_way_back_is_as_long_as_the_way_there, a_source_not_believed_is_given_as_the_reason; `crates/hwcockpit-engine/src/plan.rs` on_error, test a_blind_curve_runs_a_usb_output_at_full_and_hands_a_header_back (ADR-0250); `crates/hwcockpit-config/src/controls.rs` test a_fixed_duty_is_at_least_the_minimum_and_never_nought; `crates/hwcockpit-engine/src/plausibility.rs` CURVE_CELSIUS, test a_curve_s_source_outside_its_kind_s_range_is_not_believed; `crates/hwcockpit-hw/src/controller/writing.rs` ARCTIC_HAND_BACK_FLOOR (ADR-0254); `crates/hwcockpit-ui/src/words/en.rs` implausible, fallback_unregulated -->

A temperature that has not changed for ten minutes while the processor load swung widely is marked **standing still** and reported on the **Events** page; the curve keeps following it, but it is worth checking the sensor.

<!-- Evidence: `crates/hwcockpit-engine/src/plausibility.rs` FROZEN_AFTER_S, LOAD_SWING, test a_curve_s_temperature_that_stands_while_the_load_swings_is_found_and_kept; `crates/hwcockpitd/src/control.rs` say_frozen, test a_still_curve_source_is_said_once_and_its_moving_once; `crates/hwcockpit-ui/src/words/en.rs` source_still_mark -->

## Calibration

**Calibrate** on an output measures the fan: from 100 % it lowers the duty in steps of 5 %, holding each step five seconds, until the fan stands, then raises it again. The result – the start and stop duties, the lowest and highest speed and the speed at every step – is stored with the output, its **Start** and **Stop** are filled in, and the speed sensor that moved is paired with it. A run takes a few minutes and at most ten, and is loud while it runs at full speed.

![The calibration dialog](images/calibrate.png)

<!-- Evidence: `crates/hwcockpit-engine/src/calibration.rs` Settings::default, Profile; `crates/hwcockpitd/src/calibrating.rs`; `crates/hwcockpitd/src/main.rs` test a_calibration_is_measured_stored_and_the_fan_handed_back; `crates/hwcockpit-ui/src/words/en.rs` calibrate, calibrate_title, start_measuring -->

**Cancel measurement** stops it at any time and stores nothing. A run also ends by itself when the window that started it closes or loses its connection, when the emergency rule steps in, when a pump or the processor's fan stands still and every fan runs at full for it, when the speed sensor goes quiet, or when the fan does not follow. Afterwards the fan goes back to its curve or to the BIOS.

<!-- Evidence: `crates/hwcockpitd/src/calibrating.rs` Guard, tests a_dropped_connection_ends_its_calibration, a_lease_that_is_not_renewed_runs_out; `crates/hwcockpit-engine/src/calibration.rs` tests the_emergency_rule_stops_a_run_immediately, a_tachometer_that_goes_quiet_stops_the_run; `crates/hwcockpitd/src/main.rs` tests a_cancelled_calibration_hands_the_fan_back_and_stores_nothing, a_job_on_the_bench_ends_while_a_standing_pump_runs_every_output_at_full; `crates/hwcockpit-ui/src/words/en.rs` stop_measuring, calibration_problem (stall_full) -->

Calibration needs the right **Operate** and is refused for a pump (or until you have confirmed that no pump is connected - which needs the right **Manage**), for a graphics card, for an output that waits with **Awaiting consent** (see [Proving writing](#proving-writing)), while **Everything to the BIOS** is active, without an emergency rule, and while another calibration runs. **Identify** finds out which speed sensor a fan is connected to, without storing a calibration; it too is refused for an output that waits with **Awaiting consent**.

<!-- Evidence: `crates/hwcockpitd/src/ipc/handlers/calibration.rs` not_calibrated, calibrate, held_back, uncheckable; `crates/hwcockpitd/src/ipc.rs` test an_output_waiting_for_its_consent_is_neither_calibrated_nor_identified; `crates/hwcockpitd/src/calibrating.rs` test a_second_request_is_busy_rather_than_queued; `crates/hwcockpit/src/identify.rs`; `crates/hwcockpit-ui/src/words/en.rs` identify, calibration_refusal (uncheckable) -->

## Proving writing

Not every chip HardwareCockpit can write has been tested on a real machine. Chips that have been tested are written without a mark. Others are written on their published register maps and carry a mark on the **Outputs** page:

- **Chip unchecked** – a mainboard chip. An output of it with a speed sensor waits with **Calibrate first** until it has been calibrated on this machine. A pump on it, and an output without a speed signal, cannot be checked that way: they wait with **Awaiting consent** - also while no curve drives them -, and the page asks above the outputs whether to take each over - **Take over** answers, which needs the right **Manage**; **Prove writing** beside it, where the chip has a fan output with a speed signal, opens the proof run on that fan, and a pass takes the wait off every output of the chip.
- **Device unchecked** – a graphics card's cooler or a USB cooler or fan controller. Its outputs are not driven at all until they have been proven: **Prove first**.
- **Not assignable** – a cooler of one of two identical graphics cards that HardwareCockpit cannot tell apart. It tells them apart by the slot each sits in where the graphics driver and Windows both say it; where they do not, it does not know which of them a curve would reach after a restart or a driver update, and the cards keep regulating their fans themselves. Assigning which card is which by hand is not available yet.

![Outputs of a chip written on its published map, marked "Chip unchecked"](images/chip-unchecked.png)

**Prove writing** removes the mark. The proof run watches the output under the BIOS for ten seconds, drives it well away from that, requires the speed to follow clearly, hands it back, checks that every byte is back, and waits for the speed to return. A pass is stored for that chip on that board and survives restarts. A fan that does not follow fails the proof and the mark stays.

The first proof run of a chip, a device or a graphics card model on this computer needs the right **Manage**: a window without it says beside **Start proof run** that Windows asks once for administrator rights, and the run then follows in the dialog as any other. Where the window could not tell beforehand that a run is a first one, the first press is refused with that same sentence, and the next one asks Windows. Proving again what has been proven here, and **Cancel**, need only **Operate** (see [Rights and approval](rights-and-approval.md#the-three-rights)).

<!-- Evidence: `crates/hwcockpitd/src/ipc/handlers/calibration.rs` proves_anew, test a_chip_s_first_proof_run_takes_the_right_to_manage in `crates/hwcockpitd/src/ipc.rs`; `crates/hwcockpit-ui/src/dialogs/proof.rs` tests a_first_run_without_manage_is_the_command_line_s_and_with_it_the_window_s, a_run_started_elevated_is_followed_by_the_service_s_words, a_start_refused_for_manage_is_pressed_again_through_the_command_line; `crates/hwcockpit-ui-core/src/proof.rs` asks_manage, test a_start_refused_for_manage_sends_the_next_press_through_the_command_line; `crates/hwcockpit-ui/src/words/en.rs` needs_manage_proof -->

<!-- Evidence: `crates/hwcockpit-hw/src/motherboard/superio.rs` Writing; `crates/hwcockpitd/src/hardware.rs` may_write, calibrate_first, tests an_unproven_chip_calibrates_its_outputs_first, a_proof_on_this_board_lifts_the_calibration_first, a_chip_not_verified_for_writing_offers_nothing_and_writes_nothing, a_contradicted_chip_is_not_written; `crates/hwcockpit-engine/src/plan.rs` tests an_unproven_output_with_a_sensor_waits_for_its_calibration, a_pump_or_an_output_without_a_speed_sensor_waits_for_a_consent, a_usb_output_waits_for_its_device_s_proof_before_anything_else; `crates/hwcockpitd/src/control.rs` waiting_for_consent; `crates/hwcockpitd/src/main.rs` test a_pump_without_a_curve_on_an_unchecked_chip_waits_for_its_consent; `crates/hwcockpit-ui/src/pages/control/pressed.rs` module output_consent; `crates/hwcockpit-ui/src/words/en.rs` output_consent_question, consent_waiting; `crates/hwcockpit-engine/src/proof.rs` test a_fan_that_moves_and_comes_back_passes; `crates/hwcockpitd/src/proven.rs` test a_proof_holds_for_its_chip_on_its_board_across_a_restart; `crates/hwcockpitd/src/main.rs` test a_proof_run_on_the_gtx_1650_moves_its_fan_hands_it_back_and_proves_its_model; `crates/hwcockpit-ui/src/words/en.rs` writing_mark, calibrate_first, prove_first, prove, start_proof; `crates/hwcockpitd/src/nvidia.rs` test two_cards_of_one_model_are_offered_and_not_regulated -->

A chip HardwareCockpit does not know, or one whose registers contradict what it expects of that chip, is only read, never written. Chips behind an EC window first need your consent (see [Rights and approval](rights-and-approval.md#what-hwcockpit-asks-before-it-acts)).

## The emergency rule

The emergency rule protects the processor whatever a curve says. It follows the processor's temperature – and, each with a rule of its own, the graphics card's and every drive's – nothing else, so a program's sensor or a mistaken curve cannot hold it off.

- **When it steps in.** By default (**Automatic**), on Intel processors where the processor starts throttling itself, or 5 K below its limit where the firmware has it throttle early; on AMD processors at the temperature AMD states for the model, otherwise 95 °C.
- **What it does.** Every output HardwareCockpit drives goes to 100 % at once, past every limit; a graphics card is handed back to its own control instead. Outputs no profile drives stay with the BIOS.
- **When it lets go.** Only when the temperature has stayed 10 K below the entry for 10 seconds. A sensor that stops answering cannot end it.
- **The graphics card and the drives.** Each has a rule of its own that does the same: a graphics card at the temperature its driver says it starts throttling at, or 10 K below the highest it states, otherwise 85 °C; a drive at the warning temperature it reports, otherwise 55 °C for a hard disk and 70 °C for an SSD. Each waits its own 10 seconds and lets go 10 K below its own entry. A drive that sleeps or a card that reports nothing does not trigger its rule, and does not keep it holding. If the reading drops out for less than 30 seconds while the rule holds, the rule takes up again at once as long as the temperature is still above its exit; for the gap the fans follow their curves, but the emergency is not over – the alarm, the band and the tray stay, and the reading back brings no new notification. The emergency ends when the temperature is below the exit, or after 30 seconds without a reading. The graphics in the processor are covered by the processor's rule, and a card reader or a USB stick has no rule. You cannot change these values. The alarm and the band over every page name the device, and their button leads to its page – **Graphics** or **Drives**.
- **What is not watched.** The first step of the setup and the **Info** page list what the rules watch on your computer, and what they do not: a drive whose temperature HardwareCockpit cannot read, and everything without a rule – the voltage regulators, the chipset, the memory, the case. A card reader or a USB stick is not listed. A curve on such a sensor protects it only as far as the curve itself goes.

![The overview during an emergency](images/emergency.png)

<!-- Evidence: `crates/hwcockpitd/src/emergency.rs` for_processor, HOLD_S, tests without_an_offset_the_rule_enters_where_the_chip_throttles, where_the_firmware_throttles_early_the_rule_enters_five_under_the_limit, zen_enters_at_95_tctl_and_may_not_be_set_higher, a_rule_reckons_itself_again_from_a_throttling_point_that_moved; `crates/hwcockpit-engine/src/regulation.rs` Emergency, tests the_emergency_rule_overrides_everything_and_holds_until_it_is_cool, the_emergency_rule_hands_a_card_back_to_its_own_automatic, a_silent_sensor_cannot_end_an_emergency; `crates/hwcockpitd/src/main.rs` test in_an_emergency_a_control_without_a_profile_stays_with_its_board; `crates/hwcockpitd/src/external/tests.rs` test a_program_s_sensor_is_never_the_processor_s; `crates/hwcockpit-ui/src/words/en.rs` rule, rule_automatic; the graphics card and the drives: `crates/hwcockpitd/src/emergency.rs` for_graphics, for_drive, tests a_card_s_rule_enters_where_its_driver_says_it_throttles, a_drive_s_rule_enters_at_its_warning_temperature_or_its_kind_s_figure, the_graphics_in_a_processor_get_no_rule_of_their_own; `crates/hwcockpit-engine/src/regulation.rs` DeviceRule, tests a_hot_card_takes_hold_after_ten_seconds_and_lets_go_ten_kelvin_under, a_device_without_a_reading_neither_takes_hold_nor_holds_its_rule, a_rule_that_held_carries_on_after_a_gap_shorter_than_the_grace, a_rule_that_held_stands_through_a_gap_until_it_really_lets_go; `crates/hwcockpitd/src/main.rs` test a_gap_in_a_card_s_reading_ends_neither_its_emergency_nor_its_alarm; `crates/hwcockpit-ui/src/emergency.rs` test the_band_stays_through_a_gap_in_the_card_s_reading; `crates/hwcockpit-ui/src/watch.rs` test a_gap_in_a_card_s_reading_tells_its_emergency_no_second_time; `crates/hwcockpitd/src/emergency.rs` test a_drive_whose_medium_can_be_taken_out_gets_no_rule; `crates/hwcockpit-ui/src/watched.rs`, `crates/hwcockpit-ui/src/pages/info/watched.rs`, `crates/hwcockpit-ui/src/emergency.rs` tripping, band_page, tests the_band_of_a_device_s_emergency_leads_to_the_device_s_page, the_alarm_of_a_drive_s_rule_leads_to_the_drives_page; `crates/hwcockpit-ui/src/alarms.rs` actions_of; `crates/hwcockpit-ui/src/words/en.rs` alarm_to_graphics, alarm_to_drives -->

With **Own values** on the settings page, you set **Enter** (from 60 °C up to the processor's limit), **Exit** (5 to 30 K below it) and **Hold time** (0 to 60 s). They hold for the whole machine, not per profile, and changing them needs the right **Manage**.

![The emergency rule on the settings page, with own values](images/emergency-rule.png)

<!-- Evidence: `crates/hwcockpit-config/src/safety.rs`, test the_distance_and_the_hold_have_bounds_and_the_entry_is_left_to_the_machine; `crates/hwcockpitd/src/emergency.rs` entry_issue; `crates/hwcockpitd/src/ipc/handlers/config.rs` test the_thresholds_of_the_rule_take_the_right_to_manage; `crates/hwcockpit-ui/src/words/en.rs` rule_own, rule_enter, rule_exit, rule_hold, needs_manage_rule -->

The rule cannot be switched off. Where the processor's temperature cannot be read – no driver, or an unknown processor – HardwareCockpit takes over no fan at all and says so.

<!-- Evidence: `crates/hwcockpitd/src/main.rs` tests without_an_emergency_rule_no_fan_is_taken_over, a_takeover_needs_both_safeguards; `crates/hwcockpit-ui/src/words/en.rs` warning (emergency_unarmed) -->

## When something goes wrong

HardwareCockpit's rule is that a fan is never left without someone in charge of it.

| Situation | What happens |
|---|---|
| The service stops | Every output goes back to the BIOS. An output that will not go back runs at 100 % instead. |
| The service crashes | The same, from the crash handler. |
| The control cycle hangs | A watchdog notices after five cycles, at least three seconds, and hands every output back; if the hardware itself is stuck, it ends the service, and Windows starts it again. |
| The machine goes to sleep | Every output goes back to the BIOS before sleep; HardwareCockpit takes over again after waking. |
| The machine loses power | The BIOS has the fans after the restart; the restore file of the earlier boot is not used. |
| A sensor fails | The output's failure behaviour, above. |
| An output's writes keep failing | After the watchdog's patience, at least three seconds, the output goes back to the BIOS – or runs at 100 % where that fails too – and is marked **not controllable**, with an urgent alarm. Where neither has reached it – a graphics card that has not confirmed taking its fan back – it is marked **not controllable – not reached**, stands at what it was last given, and HardwareCockpit asks again on every pass. It stays so until you take it back from the alarm (**Reclaim**). The other outputs are controlled on. |
| The emergency rule loses its reading | The alarm at once; after 30 seconds without a reading every output goes back to the BIOS – a USB device's to 100 % – and HardwareCockpit takes them over again by itself once the reading has been back for 30 seconds. |
| The saved hardware state cannot be read at the start | HardwareCockpit controls nothing in that run and says so in a band over every page, with an urgent alarm. **All fans to 100 %** in the band – it needs the right **Manage** – runs every fan at full without a saved state – all but those that wait for a consent or a proof run (**Awaiting consent**, **Prove first**) and those another program writes to –; only a restart of the computer gives them back to the BIOS. |

<!-- Evidence: `crates/hwcockpitd/src/machine.rs` finish, release_all, tests a_stop_that_cannot_hand_back_leaves_the_fan_at_full, going_to_sleep_hands_every_control_back; `crates/hwcockpitd/src/panic.rs` test a_panic_hands_the_controls_back; `crates/hwcockpitd/src/watchdog.rs` PATIENCE, SHORTEST_STALL, tests a_stalled_loop_loses_its_controls_to_the_firmware, a_loop_stuck_in_the_hardware_ends_the_process; `crates/hwcockpitd/src/control.rs` test a_refused_hand_back_runs_the_fan_at_full_until_the_board_has_it; `crates/hwcockpitd/src/restore.rs` test a_file_from_another_boot_is_not_used; `crates/hwcockpit-platform/src/registration.rs` ACTIONS; `crates/hwcockpitd/src/main.rs` tests an_output_whose_writes_keep_failing_is_handed_back_and_stays_so_until_taken_back, a_card_whose_driver_keeps_refusing_levels_is_given_up_through_the_loop, a_rule_without_its_source_for_the_grace_time_hands_the_output_back, an_unreadable_state_file_holds_the_run_and_full_speed_is_asked_for; `crates/hwcockpitd/src/machine.rs` all_full, test full_speed_on_request_leaves_out_an_output_that_waits_for_its_consent; `crates/hwcockpitd/src/control.rs` marked_undriveable, waiting_for_consent; `crates/hwcockpit-ui/src/words/en.rs` reason (undriveable_unreached); `crates/hwcockpit-ui/src/shell/unreadable.rs`; `crates/hwcockpit-ui/src/alarms.rs` actions_of -->

**Everything to the BIOS** – on the **Overview**, on the **Outputs** page, on the **Service** page, in the command palette and in the notification area – hands every output back at once and writes nothing until **Resume control**. No question comes first, from any of these places: a notice at the lower right of the window says that every output is with the BIOS and carries **Resume control**, so a click by mistake is undone with the next one; from the notification area, a Windows notification says it (see [The window and the notification area](window-and-tray.md#the-notification-area)). It is meant for a moment, not for keeping: a restart of the service resumes control. It needs the right **Operate**.

<!-- Evidence: `crates/hwcockpitd/src/ipc.rs` Release, test everything_can_be_handed_to_the_firmware_and_taken_back; `crates/hwcockpitd/src/main.rs` test while_everything_is_with_the_bios_the_loop_writes_nothing_and_gives_nothing_up; `crates/hwcockpit-ui/src/pages/overview/state.rs`, `crates/hwcockpit-ui/src/pages/control/head.rs`, `crates/hwcockpit-ui/src/pages/service/regulation.rs`, `crates/hwcockpit-ui/src/shell/palette.rs`; `crates/hwcockpit-ui/src/handover.rs` answered, tests a_hand_over_done_is_said_by_a_receipt_with_the_way_back, the_receipt_goes_once_the_outputs_are_taken_back; `crates/hwcockpit-ui/src/pages/overview/pressed.rs` test offers_everything_to_the_bios_under_the_profile_switch_hands_it_over_at_once_and_says_so_with_the_way_back; `crates/hwcockpit-ui/src/words/en.rs` release_all, resume_all, released_all -->

### Alarms

The service raises an alarm, shown in the header and on the **Events** page, when:

- the emergency rule is active – the processor's, or a graphics card's or a drive's own, which the alarm names;
- a pump has stopped;
- a fan has stopped: its duty is high enough to turn it, but its speed sensor has read 0 rpm for 20 seconds (only for fans with a speed sensor) - or HardwareCockpit started it from standstill and 20 seconds later it still shows no speed, at whatever duty its curve has given it since;
- the emergency rule has lost its temperature;
- a sensor a curve follows has failed or been implausible for 10 seconds;
- the fan chip HardwareCockpit controls is written from outside HardwareCockpit.

**A stopped pump or CPU fan runs every fan at full.** While the alarm for a pump, or for the fan with the role **CPU**, stands, every output HardwareCockpit controls runs at 100 % - the stopped one too, which may start again at full - so that the other fans carry the heat away before the processor reaches the emergency rule's limit. A graphics card's fan goes back to the card's own control instead, as in an emergency. Once the stopped fan has turned again for five seconds, the alarm clears and every output follows its curve again. The outputs say **Pump or CPU fan at a standstill – full speed** meanwhile, and the alarm and its notification say why. A speed sensor paired with the wrong header, or the role given to an empty one, has every fan at full until it is corrected; the alarm names the output.

**Acknowledge** marks an alarm as seen; it needs the right **Operate**.

<!-- Evidence: `crates/hwcockpitd/src/alarms.rs` Kind, stall, starts_of, Book::stall_full, tests a_fan_counts_as_stopped_after_twenty_seconds_and_not_before, without_a_tachometer_there_is_no_stall_alarm, a_start_without_effect_below_the_threshold_raises_after_twenty_seconds, a_stopped_pump_has_every_output_run_at_full_until_it_turns_for_five_seconds; `crates/hwcockpit-engine/src/regulation.rs` Regulator::set_stall_full, tests a_standing_pump_runs_every_control_at_full_as_an_emergency_does, once_it_turns_again_the_controls_go_back_to_their_curves_as_after_an_emergency; `crates/hwcockpitd/src/main.rs` test a_pump_that_stands_runs_the_outputs_at_full_until_it_turns_again; `crates/hwcockpitd/src/ipc.rs` test acknowledging_an_alarm_needs_operate_and_is_audited; `crates/hwcockpit-ui/src/words/en.rs` alarm_title, alarm_acknowledge, reason, PUMP_STOPPED_ACTION, CPU_FAN_STOPPED_ACTION -->
