Status: Draft | Updated: 2026-11-18

# Rights and approval

The service runs for the whole machine; the window and the command line are only its clients. What an account may do through them is decided by the service, by three rights.

## The three rights

| Right | Who has it | What it allows |
|---|---|---|
| **Read** | Every account signed in at this computer | Readings, history, status, the configuration, the log |
| **Operate** | Members of the Administrators group, and the accounts approved below | Switching profiles, changing curves and outputs, calibrating and identifying fans, proving again what has been proven on this computer and stopping a proof run, **Everything to the BIOS** and resuming control, allowing a program to deliver sensors and taking that back, acknowledging alarms, importing a configuration, the hardware report |
| **Manage** | Members of the Administrators group, while the window or the command line runs as administrator | The emergency rule's thresholds, approved accounts, the log level and the Windows event log, the switches for the embedded controller, the SMU table and the ASUS firmware's fans, reloading and restoring the configuration; what takes away a fan's floor or lowers it: allowing an output to stand still, taking the role **Pump** off an output, confirming that no pump is connected to it, and lowering **Minimum** or **Stop** of a pump or of a fan that may not stand still; and the first write of an untried path: taking over a chip behind an EC window, and the first **Prove writing** of a chip, a device or a graphics card model on this computer |

An administrator does not need to confirm a Windows prompt to operate. To manage, quit the window from its icon in the notification area (**Quit**) and start it again with right-click → "Run as administrator". Three kinds of change are the exception, where the window asks Windows for administrator rights itself, once per change, and stays as it is:

- the log level and the Windows event log;
- what takes away a fan's floor or lowers it: ticking **May stand still (0 %)** in the curve editor, **No pump here – measure** in the setup's step "Calibrate fans" and in a fan's calibration, choosing another role than **Pump** for a pump in the setup, and on the Outputs page a lower **Minimum** or **Adopt measured values** with a lower **Stop**, for a pump or a fan that may not stand still;
- the first write of an untried path: **Take over** for a chip behind an EC window on the Outputs page, **Take over** for a pump or an output without a speed signal on a chip marked **Chip unchecked**, and **Start proof run** for an output marked **Chip unchecked** or **Device unchecked**. The window says beside the button that Windows asks once. The proof run then runs in the dialog as any other, and **Cancel** stops it without a prompt; a proof run of what has been proven on this computer already needs only **Operate**, and so does a consent given before.

Such a change is made at once by the command line started as administrator (`hwcockpit-cli floor`, `consent` and `prove`, see [The command line](cli.md#commands)) and is not kept with the curve editor's unsaved changes, which stay as they are. If the Windows prompt is declined, nothing changes and the window says so under the field, in the band or in the dialog. After **No pump here – measure** the fan is measured, and the setup goes on, without administrator rights. A window started as administrator by hand makes these changes itself, as every other.

Where an account lacks a right, the window shows the control and says which right it needs instead of hiding it. Giving an output the role **Pump**, forbidding it to stand still and raising its **Minimum** or **Stop** need only **Operate**: they raise a floor rather than take one away. So does taking the role **CPU** off a fan nobody has allowed or forbidden to stand still, under **Name and role** or in the setup: the window stores "may not stand still" with the new role, so the fan keeps turning as before (see [Fan control](fan-control.md#what-you-can-set-per-output)). What a calibration measures for **Start** and **Stop** is stored by the service and needs no more than the calibration itself. An account with only **Read** sees neither which accounts are approved to operate nor under which account another program delivers sensors - the window says "Another account" there -, and a configuration it exports goes without both.

<!-- Evidence: `crates/hwcockpitd/src/ipc/handlers/config.rs` ManageOnly, held, tests taking_a_floor_away_takes_the_right_to_manage, raising_a_floor_stays_with_operate, lowering_a_floor_takes_the_right_to_manage, raising_or_keeping_a_floor_stays_with_operate; `crates/hwcockpit-config/src/validate.rs` held_floor; `crates/hwcockpitd/src/calibrating.rs` store; `crates/hwcockpitd/src/ipc/handlers/external.rs` listed, test a_reader_is_shown_no_account_but_its_own; `crates/hwcockpit-ipc/src/protocol.rs` ConfigResult::exportable; `crates/hwcockpit-ui/src/words/en.rs` another_account, operators_withheld; `crates/hwcockpitd/src/ipc/rights.rs` rights_of; tests in `crates/hwcockpitd/src/ipc.rs` an_administrator_may_operate_and_only_an_elevated_one_may_manage, managing_is_never_granted_without_operating, an_account_or_a_group_named_as_an_operator_may_operate, every_method_asks_for_the_right_its_type_names; `crates/hwcockpit-ipc/src/methods.rs`; `crates/hwcockpitd/src/ipc/handlers/config.rs` ONLY_MANAGE_MAY, tests the_thresholds_of_the_rule_take_the_right_to_manage, listing_and_restoring_need_the_right_to_manage; `crates/hwcockpit-platform/src/pipe.rs` PIPE_SDDL; `crates/hwcockpit-ui/src/control.rs` set_log_level, set_event_log, change_floor, tests a_floor_is_changed_by_the_command_line_with_its_words, the_floor_s_ends_are_said_each_as_its_own_code; `crates/hwcockpit/src/floor.rs` (the verb, its closed set and exit codes); `crates/hwcockpit-config/src/floor.rs` FloorTaken, FloorChange; `crates/hwcockpit-ui/src/curves/editor.rs` allow_standing_elevated, standing_takes_manage; tests in `crates/hwcockpit-ui/src/pages/curve_editor.rs` the_processor_fan_is_allowed_to_stand_by_the_command_line_without_the_right, the_command_line_s_revision_is_merged_with_what_is_unsaved, with_the_right_to_manage_the_box_changes_the_draft; `crates/hwcockpit-ui-core/src/calibration.rs` rule_out_pump, test without_manage_the_answer_about_a_pump_is_the_command_line_s; `crates/hwcockpit-ui/src/setup.rs` take_pump_off; tests in `crates/hwcockpit-ui/src/pages/setup_wizard/cases.rs` without_manage_no_pump_is_the_command_line_s_and_the_measuring_goes_on, a_declined_answer_about_a_pump_is_said_and_offered_again, without_manage_a_pump_s_role_is_taken_off_by_the_command_line, with_manage_the_answer_about_a_pump_is_stored_by_the_window; `crates/hwcockpit-ui/src/outputs.rs` floor_lowered_by; tests in `crates/hwcockpit-ui/src/pages/control/pressed.rs` (mod floors); `crates/hwcockpit-ui/src/words/en.rs` needs_manage_standing, needs_manage_no_pump, needs_manage_pump_role, floor_refusal; `crates/hwcockpit-ui/src/words/en.rs` needs_manage_rule, needs_manage_operators, needs_operate_profile, needs_operate_release (each with what was `MANAGE_HOW` or `OPERATE_HOW` in it); ADR-0262: `crates/hwcockpitd/src/ipc/handlers/controls.rs` consented, `crates/hwcockpitd/src/ipc/handlers/calibration.rs` proves_anew, tests in `crates/hwcockpitd/src/ipc.rs` a_new_consent_takes_the_right_to_manage_and_one_given_before_stays, a_chip_s_first_proof_run_takes_the_right_to_manage, a_proof_run_is_cancelled_with_the_right_to_operate; `crates/hwcockpit-ui/src/control.rs` consent, prove, tests a_consent_and_a_proof_are_asked_of_the_command_line_with_its_words, a_consent_s_and_a_proof_s_ends_are_said_each_as_its_own_code; `crates/hwcockpit-ui-core/src/proof.rs` begin_elevated, tests without_manage_a_first_run_is_the_command_line_s_and_followed_by_the_service_s_word, a_run_started_elevated_is_cancelled_at_once; tests in `crates/hwcockpit-ui/src/dialogs/proof.rs` a_first_run_without_manage_is_the_command_line_s_and_with_it_the_window_s, a_run_of_what_is_proven_here_stays_the_window_s_without_manage; test in `crates/hwcockpit-ui/src/pages/control/pressed.rs` without_manage_a_new_consent_is_the_command_line_s; `crates/hwcockpit-ui/src/words/en.rs` needs_manage_consent, needs_manage_proof, consent_elevated_refusal, proof_elevated_refusal; ADR-0271: `crates/hwcockpit-ui/src/presets.rs` give_role, `crates/hwcockpit-ui/src/outputs.rs` with_identity, tests takes_the_processor_s_role_off_without_manage_and_keeps_the_fan_turning in `crates/hwcockpit-ui/src/pages/control/pressed.rs` and without_manage_the_processor_s_role_is_taken_off_and_its_fan_kept_turning in `crates/hwcockpit-ui/src/pages/setup_wizard/cases.rs`, test the_processor_s_role_off_with_standing_forbidden_stays_with_operate in `crates/hwcockpitd/src/ipc/handlers/config.rs` -->

### Changes that need Manage, made without it

Saving a change that touches a setting only **Manage** may change is refused. Importing a configuration without **Manage** takes everything else and keeps those settings as they were, and the window says which ones it kept.

<!-- Evidence: `crates/hwcockpitd/src/ipc/handlers/config.rs` stored, imported; tests without_manage_an_import_keeps_the_thresholds, without_manage_an_import_keeps_what_takes_a_floor_away, without_manage_an_import_keeps_a_lowered_floor -->

## Approving accounts to operate

Under **Approved accounts** on the settings page, an administrator running as administrator can name further accounts or groups that may operate HardwareCockpit: enter it under **Account or group** and press **Approve**; **Remove** takes it off again. An approved account can set fans, change curves and profiles and calibrate, but never manage. Approving the group of everyone who signs in approves exactly that, and the window warns about it.

![Approved accounts on the settings page, with one account approved](images/approved-accounts.png)

<!-- Evidence: `crates/hwcockpit-ui/src/pages/settings/operators.rs`; `crates/hwcockpit-ui/src/words/en.rs` operators, operators_what, operator_field, operator_add, operator_remove, operator_everyone; `crates/hwcockpitd/src/ipc/handlers/config.rs` test naming_an_operator_takes_the_right_to_manage; `crates/hwcockpitd/src/ipc/rights.rs` rights_of -->

A window or command line that is already connected follows the change: the service checks its rights again after every stored change, using the groups the account belonged to when it connected.

<!-- Evidence: `crates/hwcockpitd/src/ipc/transport.rs` rights_again, test rights_follow_the_list_of_operators; `crates/hwcockpit-ui-core/src/bridge.rs` (session.rights) -->

## Programs that deliver sensors of their own

Another program on this computer – one that reads a water loop off a microcontroller, for example – can deliver readings of its own to HardwareCockpit: temperatures, speeds and flow. It delivers nothing until someone with the right **Operate** has allowed it. Any program may ask; asking takes no more than an account signed in at this computer.

<!-- Evidence: `crates/hwcockpitd/src/external.rs` module doc, Deliveries::push, kind_of; `crates/hwcockpit-config/src/external.rs` ExternalKind; `crates/hwcockpitd/src/ipc/handlers/external.rs` module doc, delivered (Right::Read), consents (Right::Operate); tests in `crates/hwcockpitd/src/external/tests.rs` a_program_waits_until_it_is_allowed_and_then_is_granted, a_value_is_taken_only_from_a_program_allowed_for_that_sensor; tests in `crates/hwcockpitd/src/ipc/handlers/external.rs` a_push_before_the_registration_is_refused, a_decision_needs_a_program_and_the_right_to_operate -->

### The question

When a program asks, the window shows **A program wants to deliver sensors** over whatever page is open. It names the program, the account it runs under and every sensor with what it measures:

- **Refuse** – the program is not allowed what it asks for. This answer has the focus.
- **Allow** – the sensors it names join HardwareCockpit's, and the approval is kept in the configuration.

Escape answers nothing: the request goes on waiting, and this window asks about it again only when the program asks again. Meanwhile it stands on the settings page with the same two answers. Several requests are asked one after the other.

The window asks only where its account may operate. A window opened after a program asked asks about the requests still waiting when it connects. A request nobody answered is not kept when the service restarts, nor once the program that asked has closed its connection to the service; the program asks again when it connects again.

The window is not told when a request goes, so the question stays until it is answered. An answer to a request that has gone meanwhile changes nothing: the question closes, and a message says that the program no longer asks. **Refuse** never takes back what a program was allowed before – a program allowed that asked for one sensor more and went away keeps the sensors it had. If the program asks again, the window asks again.

![The window asking about a program that wants to deliver three sensors](images/program-asks.png)

<!-- Evidence: `crates/hwcockpit-ui/src/dialogs/program.rs`, tests it_names_the_program_its_account_and_every_sensor_with_its_kind, the_keyboard_starts_on_the_answer_that_lets_nothing_in; `crates/hwcockpit-ui/src/consents.rs` module doc, tests the_question_asks_each_request_once_in_the_order_they_came, a_refusal_stays_with_the_question_and_later_sends_nothing, it_reads_when_the_session_may_operate_when_a_program_asks_and_on_a_change, what_waited_is_asked_once_the_right_comes_and_never_twice, a_question_answered_after_its_request_left_says_so_and_goes (ADR-0270); test a_refusal_after_the_request_left_keeps_the_approval_and_says_so in `crates/hwcockpit-ui/src/dialogs/program.rs`; `crates/hwcockpitd/src/ipc/handlers/external.rs` decided, tests a_refusal_with_nothing_waiting_changes_nothing_and_is_not_found, an_answer_to_a_request_that_left_with_its_connection_changes_nothing; `crates/hwcockpit-ui/src/words/en.rs` program_no_longer_asks; `crates/hwcockpitd/src/external.rs` module doc (in memory only), Deliveries::disconnected; `crates/hwcockpitd/src/external/tests.rs` test a_request_goes_with_the_session_that_asked; `crates/hwcockpitd/src/ipc/transport.rs` test a_program_s_request_goes_when_its_connection_closes; `crates/hwcockpit-ui/src/words/en.rs` program_asks_title, program_asks, program_asks_what, program_asks_later, program_allow, program_decline; `crates/hwcockpit-ui/src/pictures/guide.rs` (program-asks) -->

### Where the sensors appear

An allowed program's sensors stand on the **Sensors** page under **Program**, with `ext/<program>` beside it; each is named with the program in brackets, and its identifier is `ext/<program>/<sensor>`. A curve can follow the program's temperatures like any other sensor's – the curve editor offers temperatures only, so its speeds and flow are shown, not followed.

The emergency rules never follow a program's sensor, whatever the program calls itself: they follow the processor's own temperature, the graphics card's and the drives' (see [Fan control](fan-control.md#the-emergency-rule)).

<!-- Evidence: `crates/hwcockpitd/src/external.rs` ExternalSensors::enumerate (name "<sensor> (<program>)"); `crates/hwcockpit-ui/src/devices.rs` class_of ("ext"), device_of; `crates/hwcockpit-ui/src/words/en.rs` external_program; `crates/hwcockpit-ui/src/pages/curve_editor/curve_sensor.rs` temperatures; `crates/hwcockpitd/src/external/tests.rs` tests the_source_offers_every_sensor_allowed, a_program_s_sensor_is_never_the_processor_s; the rules of the graphics card and the drives, from the card's own temperature and the drive's place: `crates/hwcockpitd/src/emergency.rs` for_graphics, for_drive; `crates/hwcockpit-ui/src/mock/external.rs` test an_approval_brings_its_sensors_under_the_program_s_name -->

### When a program stops sending

A value counts for the time the program names – 5 to 300 seconds, 30 where it names none –, and the settings page shows that time for each program. After it, the sensor shows no reading, and an output whose curve follows it goes to its [failure behaviour](fan-control.md#what-you-can-set-per-output). A program that goes away leaves its sensors on the **Sensors** page, without a reading, until its approval is taken back.

<!-- Evidence: `crates/hwcockpitd/src/external.rs` module doc, Deliveries::reading; `crates/hwcockpit-config/src/external.rs` MIN_VALIDITY_S, MAX_VALIDITY_S, DEFAULT_VALIDITY_S; tests in `crates/hwcockpitd/src/external/tests.rs` a_value_counts_for_its_validity_time_and_null_for_nothing, the_source_reads_what_was_delivered_and_nothing_else; `crates/hwcockpit-config/src/external.rs` test a_program_without_a_time_counts_its_values_thirty_seconds; `crates/hwcockpit-engine/src/regulation.rs` test by_default_a_silent_sensor_hands_the_fan_back_to_the_board; `crates/hwcockpit-ui/src/words/en.rs` program_validity -->

### Seeing and taking back approvals

**Programs with sensors of their own** on the settings page lists every program allowed and every one asking, with its account, its sensors and how long a value counts:

- a program asking has **Allow** and **Refuse**;
- a program allowed has **Take back**: its approval leaves the configuration, its sensors leave the **Sensors** page at once, and its last values are forgotten;
- a program allowed that asks for more sensors has all three, and goes on delivering what it was allowed until someone answers. **Refuse** keeps its approval as it was; **Take back** takes the approval back and refuses the request with it, in one step.

Without the right **Operate** the card shows the list and says which right it needs. On the command line, `hwcockpit-cli external` does the same (see [The command line](cli.md#commands)). Every request, approval, refusal and approval taken back is a notice on the **Events** page.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/settings/programs.rs`, tests it_lists_the_programs_allowed_and_asking_with_what_each_is, what_is_locked_is_said_in_the_order_it_matters; `crates/hwcockpit-ui/src/consents.rs` test taking_back_is_one_request_with_revoke_and_says_so_once; test a_take_back_on_the_card_is_one_request_with_revoke in `crates/hwcockpit-ui/src/pages/settings/cases.rs`; `crates/hwcockpitd/src/ipc/handlers/external.rs` decided, tests a_program_asking_for_more_is_replaced_or_kept, a_request_refused_is_dropped_and_an_approval_taken_back_leaves, revoke_takes_back_an_approval_and_a_request_waiting_in_one_call; `crates/hwcockpitd/src/external.rs` Deliveries::push; `crates/hwcockpitd/src/external/tests.rs` tests a_program_is_asked_again_for_what_it_was_not_allowed, the_source_follows_the_approvals; `crates/hwcockpit/src/external.rs` module doc; `crates/hwcockpit-ui/src/words/en.rs` programs, program_revoke, program_revoked, needs_operate_programs, event_code (external_requested, external_granted, external_declined, external_revoked); `crates/hwcockpit-ui/src/words/cases.rs` -->

### What an approval vouches for

An approval is for the program's identifier and the account it runs under – not for the program file. A program under another account cannot use an identifier already allowed, but another program of the same account that gives the same identifier delivers in its place. At most eight programs can be allowed and eight can wait at once, no more than two of the waiting under the same account, each with up to 32 sensors and one value per sensor and second.

<!-- Evidence: `crates/hwcockpitd/src/external.rs` Deliveries::register (name_taken), Deliveries::push (identifier and SID), SPACING, MAX_WAITING, MAX_WAITING_PER_ACCOUNT; `crates/hwcockpit-config/src/external.rs` MAX_API_CLIENTS, MAX_EXTERNAL_SENSORS; tests in `crates/hwcockpitd/src/external/tests.rs` a_name_another_account_holds_is_taken, no_more_programs_than_may_be_ask, an_account_waits_with_two_programs_and_no_more, a_second_value_within_a_second_is_too_often; `crates/hwcockpit-config/src/validate.rs` test a_program_may_reach_every_limit_and_no_further -->

## Who changed what

Every request that changes something is written to the audit log in `C:\ProgramData\HardwareCockpit\audit\` with the account, what it asked and how it ended – refusals included. Only administrators can read that folder (see [Files and folders](files.md)). An account with only **Read** is not told which account changed the configuration.

<!-- Evidence: `crates/hwcockpitd/src/ipc.rs` dispatch, audit_entry, test every_write_request_is_audited_with_what_and_how_it_ended; `crates/hwcockpitd/src/logging.rs` audit_file; `crates/hwcockpitd/src/ipc/transport.rs` test a_reader_is_not_shown_who_else_changed_what -->

## What HardwareCockpit asks before it acts

HardwareCockpit does not take over hardware it is not sure of without asking. These questions and switches exist:

- **Taking over a chip behind an EC window.** Some newer Nuvoton chips are written through the board's embedded controller, and that path has not been checked on any device. Until someone with **Manage** answers "Take over?" with **Take over** on the Outputs page – or runs `hwcockpit-cli consent
  <chip>` as administrator –, their outputs stay with the BIOS and show
  **Awaiting consent**. A window without **Manage** keeps the button, and Windows asks once for administrator rights when it is pressed. The answer is stored, beside the proofs and not in the configuration: importing a configuration does not touch it.
- **Taking over an output that cannot be checked beforehand.** On a chip marked **Chip unchecked**, a pump and an output without a speed signal cannot be checked by a calibration. Until someone with **Manage** answers the question about that output with **Take over** – or runs `hwcockpit-cli consent <chip> <output>` as administrator –, or a proof run has passed on one of the chip's fan outputs, the output stays with the BIOS and shows **Awaiting consent**. The answer is stored for that output alone, as the chip's is; an output added later is asked about again. Behind an EC window the chip's answer counts for these outputs too.
- **Proving an output.** Outputs written on their published maps rather than proven on a real machine are marked **Chip unchecked** or **Device unchecked**; the first proof run of one needs **Manage**, as above; see [Fan control](fan-control.md#proving-writing).
- **Reading the embedded controller**, **the processor's SMU table** and **the fans through the ASUS firmware** are switches on the settings page, off as HardwareCockpit ships them, each with its risk written beside it. Switching them needs **Manage**.
- **A program delivering sensors of its own.** The window asks first; see [Programs that deliver sensors of their own](#programs-that-deliver-sensors-of-their-own).
- **Installing the driver.** Windows asks for administrator rights; nothing is downloaded.

![The outputs page asking to take over a chip behind an EC window](images/ec-consent.png)

<!-- Evidence: `crates/hwcockpit-ui/src/pages/control/bands.rs`; `crates/hwcockpitd/src/ipc/handlers/controls.rs` consented, output_consented; tests in `crates/hwcockpitd/src/ipc.rs` a_new_consent_takes_the_right_to_manage_and_one_given_before_stays, a_consent_to_an_output_takes_the_right_to_manage, an_import_without_manage_keeps_the_consents; `crates/hwcockpit-engine/src/plan.rs` tests a_pump_or_an_output_without_a_speed_sensor_waits_for_a_consent, an_output_behind_an_ec_window_waits_for_consent_before_anything; `crates/hwcockpitd/src/proven.rs` test a_consent_to_an_output_is_kept_per_output_and_an_older_file_loads; `crates/hwcockpitd/src/hardware.rs` test a_chip_behind_an_ec_window_waits_for_consent_until_it_is_given; `crates/hwcockpitd/src/proven.rs` test a_consent_is_kept_beside_the_proofs; `crates/hwcockpit-ui/src/words/en.rs` consent_question, consent_give, consent_waiting, ec_switch, smu_switch, af_switch; `crates/hwcockpit-config/src/lib.rs` embedded_controller, smu_table, asus_firmware_fans; `crates/hwcockpit-ui/src/pages/settings/firmware.rs` -->
