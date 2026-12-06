Status: Draft | Updated: 2026-11-28

# Troubleshooting

## The window says the service is not running

Without the service, the window shows a panel instead of the hardware pages and says why: the service is not running or cannot be reached, it is not answering, or – after an incomplete update – it speaks another version than the window. The window cannot tell whether the service still controls the fans or the BIOS does, and says that too. It keeps trying to connect every two seconds by itself – where the versions differ or another process holds the service's line, less and less often, at least once a minute.

<!-- Evidence: `crates/hwcockpit-ui/src/shell/connection.rs`; `crates/hwcockpit-ui/src/words/en.rs` problem, connection_consequence, connection_retries; `crates/hwcockpit-ui-core/src/bridge.rs` RETRY_AFTER, Retry, lasting, test the_bridge_waits_longer_only_after_a_refusal_that_lasts -->

When the service is not running, **Start service** starts it; Windows asks for administrator rights first. The panel also shows the way by hand: Windows Services → HardwareCockpit, or `sc start HardwareCockpit` in an administrator terminal. If starting fails, the panel says whether you declined, Windows refused, or the service started and ended again – in that case the reason is in the service's log (see [Files and folders](files.md#logs)).

![The overview without a connection to the service](images/not-connected.png)

<!-- Evidence: `crates/hwcockpit-ui/src/shell/connection.rs` offered, tests the_button_is_offered_where_the_pipe_could_not_be_opened_alone, in_english_the_button_and_the_ways_by_hand; `crates/hwcockpit-ui/src/words/en.rs` service_start, service_start_asks, service_start_refusal, service_runs_silent -->

The **Service** page shows the service's state and start type and offers **Start service**, **Stop service…** and **Restart service…**. Stopping hands every fan back to the BIOS. A start type of "Disabled" has to be changed before the service can start.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/service/band.rs`, test a_stopped_service_that_is_disabled_says_why_it_is_not_offered_a_start; `crates/hwcockpit-ui/src/pages/service/standing.rs` test what_the_page_offers; `crates/hwcockpit-ui/src/control.rs` start, stop, restart, set_start_type; `crates/hwcockpit-ui/src/words/en.rs` service_stop_button, service_restart_button -->

**Readings stale** in the header means the connection stands but the service has sent no readings for three cycles – usually a service that is very busy or stuck; the watchdog deals with a stuck control cycle by itself (see [Fan control](fan-control.md#when-something-goes-wrong)).

<!-- Evidence: `crates/hwcockpit-ui/src/shell/light.rs` light_of, test says_the_readings_are_stale_while_frames_stop_and_the_pipe_stands; `crates/hwcockpit-ui/src/model.rs` overdue_since, test frames_that_stop_while_the_connection_stands_are_overdue_after_three_cycles; `crates/hwcockpit-ui/src/words/en.rs` state_overdue -->

## Mainboard sensors are missing

"The kernel driver is not available" or "The kernel driver is too old" means PawnIO is missing or older than 2.2.0. Graphics, drives, memory, network, USB devices and the battery are still read; the mainboard's sensors and fans and the processor's temperature are not. Without the processor's temperature the emergency rule has no source, and HardwareCockpit takes over no fan at all. **Install driver** or **Update driver** beside the warning fixes it (see [Installing](installing.md#without-the-driver)). If Windows then asks for a restart, HardwareCockpit only reads until you have restarted. If the window says the driver's setup program is not the one that came with HardwareCockpit, the file beside HardwareCockpit has been replaced or is damaged and was not started; installing HardwareCockpit again puts the right one back.

Three warnings mean PawnIO is installed, but its file `PawnIOLib.dll` was not loaded. The consequences are the same as above; what helps differs, and the warning says it:

- "The kernel driver's library carries no valid signature": Windows did not confirm its signature, or it does not come from PawnIO's publisher – the file has been replaced or is damaged. **Install driver** puts it back.
- "PawnIO is signed with a certificate this version of HardwareCockpit does not know yet": the file is PawnIO's publisher's, signed with a certificate this HardwareCockpit does not know, as a newer PawnIO brings it once its publisher has renewed the certificate. An update of HardwareCockpit helps; installing PawnIO again does not, so there is no button.
- "The kernel driver's library is too old": the file is older than the PawnIO that comes with HardwareCockpit. **Update driver** puts the right one back.

Where more than one of these is true at once, the warning names the first in this order. The service's log names each part that did not match.

A computer that has been offline for a long time may have no record of withdrawn certificates, and HardwareCockpit does not go to the network to fetch one. If the file carries a valid signature of PawnIO's publisher and only that question stays open, it is loaded all the same, and the service's log says that the revocation could not be checked.

<!-- Evidence: `crates/hwcockpitd/src/startup.rs` facts_about, tests the_facts_say_which_chip_and_warn_when_the_driver_is_missing, an_older_driver_is_its_own_warning; `crates/hwcockpitd/src/cpu.rs` CpuBackend; `crates/hwcockpitd/src/control.rs` (unarmed); `crates/hwcockpit-ui/src/components/driver_install.rs`, test a_setup_not_the_one_carried_is_said_with_the_way_out; `crates/hwcockpit/src/driver.rs` install_with; `crates/hwcockpit-ui/src/words/en.rs` warning, driver_versions, driver_reboot, driver_install_refusal -->

<!-- Evidence: `crates/hwcockpit-hw/src/pawnio/signature.rs` judge, compare, PAWNIO_PUBLISHER, PAWNIO_ISSUER, PAWNIO_KEYS, LOWEST_LIBRARY_VERSION, tests a_library_matching_the_pin_in_all_four_is_trusted, a_library_differing_only_in_its_subject_is_refused, a_library_differing_only_in_its_issuer_is_refused, a_library_differing_only_in_its_key_is_refused, a_library_differing_only_in_its_version_is_refused, each_part_that_differs_is_named, an_unsigned_program_is_refused, an_unchecked_revocation_holds_only_where_everything_else_matches; `crates/hwcockpitd/src/startup.rs` report_driver, facts_about, test a_refused_library_is_logged_with_each_part_whatever_its_kind; `crates/hwcockpitd/src/hardware.rs` tests a_refused_library_is_its_own_warning, a_refused_library_is_warned_by_what_helps; `crates/hwcockpit-hw/src/pawnio/signature.rs` Untrusted::refusal, tests each_refusal_alone_is_told_by_what_helps, more_than_one_part_off_is_told_by_the_first_in_order; `crates/hwcockpit-ui/src/components/driver_install.rs` offered_for, word, tests it_stands_beside_the_driver_s_warnings_and_no_other, a_refused_library_is_said_and_installed_again, a_certificate_this_build_does_not_know_is_said_without_the_button, an_older_library_is_said_and_renewed; `crates/hwcockpit-ui/src/words/en.rs` warning, warning_why -->

## No fan is controlled

The header and the Overview say why:

| Shown | Means | What to do |
|---|---|---|
| **BIOS controls all outputs** | **Everything to the BIOS** is active | **Resume control** |
| "0 of 6 controlled", in green | No profile drives an output yet – the outputs follow the BIOS as asked | Run the **First-run setup**, or assign curves on **Profiles & curves** |
| **Readings only** | The machine reports no output HardwareCockpit may write – an unknown chip, a notebook whose fans the firmware runs | Nothing; HardwareCockpit reads, the BIOS controls. For a chip HardwareCockpit does not know, a [report](#reports) is what lets it be added - see [Compatibility](compatibility.md) |
| "The emergency rule has no source" | The processor's temperature cannot be read | Install the driver; see above |
| "A safeguard of the service has not started" | The watchdog or the sleep notification could not start | Restart the service; if it stays, report it |
| "the saved hardware state is unreadable", with a band over every page | The service could not read its saved hardware state at the start; an earlier run may have left fans where it stopped, and nothing can be handed back | **All fans to 100 %** in the band (right **Manage**), or restart the computer – after a restart, a file that is merely damaged is set aside by itself |
| "handed back to the BIOS – the emergency rule has no reading" | The emergency rule has had no reading for 30 seconds; every output is with the BIOS | Nothing; HardwareCockpit takes over again by itself 30 seconds after the reading is back. Look on the **Processor** page why it went |
| **Calibrate first**, **Prove first**, **Awaiting consent** on an output | The output waits for you | See [Fan control](fan-control.md#proving-writing) |

<!-- Evidence: `crates/hwcockpit-ui/src/shell/light.rs` light_of, safeguards_of; `crates/hwcockpitd/src/restore.rs` test a_damaged_file_from_before_the_boot_is_set_aside_and_one_from_this_boot_blocks; `crates/hwcockpit-ui/src/processor.rs` nothing_to_control; `crates/hwcockpit-ui/src/words/en.rs` holding, warning, calibrate_first, prove_first, consent_waiting; `crates/hwcockpitd/src/main.rs` test a_takeover_needs_both_safeguards; `crates/hwcockpit-ui/src/shell/unreadable.rs`; `crates/hwcockpitd/src/control.rs` holding, or_unreadable -->

**Limited**, or the count of controlled outputs in amber, means HardwareCockpit controls some outputs but not all as asked – a sensor has failed, the chip is written from outside HardwareCockpit, the bus was busy, or an output's writes kept failing and it was given up on (**not controllable**; take it back from its alarm once the cause is fixed). The **Outputs** page names the reason on each output.

<!-- Evidence: `crates/hwcockpit-ui/src/shell/light.rs` light_of; `crates/hwcockpit-ui/src/words/en.rs` reason, reason_why, foreign_write, bus_busy -->

"Processor at the emergency threshold" without an emergency means the rule holds but has nothing to move, because no output is driven by HardwareCockpit – not an emergency.

<!-- Evidence: `crates/hwcockpit-ui/src/shell/light.rs` test does_not_go_to_alarm_for_a_rule_that_holds_with_nothing_to_move; `crates/hwcockpit-ui/src/words/en.rs` at_emergency_threshold, rule_nothing_to_move_why -->

## "Configuration unreadable"

The service cannot read `config.json` and leaves it untouched, controlling nothing. Restore a saved version on the settings page, or repair the file and run `hwcockpit-cli config reload` (see [Files and folders](files.md#the-configuration)).

<!-- Evidence: `crates/hwcockpit-ui/src/words/en.rs` config_sealed, config_sealed_why; `crates/hwcockpitd/src/settings.rs` test a_damaged_file_is_reported_rather_than_replaced -->

## "Configuration of a newer version"

A newer HardwareCockpit version wrote `config.json` in a format this version does not know, for instance after going back to an older version. Nothing is damaged; HardwareCockpit controls nothing until it has a configuration it understands. **Restore a backup** offers the version from before the newer version changed the format, by its date – what was changed since is not in it. Without such a version, install the newer version again (see [Files and folders](files.md#the-configuration)).

<!-- Evidence: `crates/hwcockpit-ui/src/words/en.rs` config_too_new, config_too_new_why; `crates/hwcockpit-ui/src/shell/sealed.rs` test a_file_of_a_newer_version_is_said_as_such_and_not_as_damaged -->

## The Events page

The **Events** page lists what the service noticed: emergencies beginning and ending, alarms raised and cleared, outputs handed back or taken over again, a configuration restored, the processor's throttling point moving, Windows changing its power mode, a sensor standing still, a program asking to deliver sensors and what was decided about it. Turning on **Windows event log** on the **Service** page writes the important ones to Windows' Application log as well.

<!-- Evidence: `crates/hwcockpit-ui/src/words/en.rs` event_code, alarm_event_code; `crates/hwcockpitd/src/eventlog.rs` Event::facts, test every_occasion_has_a_code_and_a_number_of_its_own; `crates/hwcockpitd/src/power_plan.rs` test a_change_of_the_plan_or_the_mode_is_counted_and_kept; `crates/hwcockpitd/src/external.rs` EXTERNAL_REQUESTED, EXTERNAL_GRANTED, EXTERNAL_DECLINED, EXTERNAL_REVOKED; `crates/hwcockpit-ui/src/words/cases.rs` -->

## Reports

To report a problem, the settings page has three ways to collect what is needed, under **Hardware report**:

- **Create report…** – what the service sees of the hardware right now. Needs the running service and the right **Operate**.
- **Create detailed report…** – measures for a minute, also without the service. **In addition**, you may tick **Generate load** (the fans get loud), **Send firmware commands** and **Read extended registers**; each says what it risks. Windows asks for administrator rights once.
- **Create diagnostic bundle…** – the hardware report together with the service's state, the configuration and the last two days of the service's, the window's and the command line's logs. It needs neither the service nor a right. Your account, domain, computer name and profile folder are replaced before it is saved, and so is the part of an account's SID that identifies your computer or domain.

Every report is shown to you before you save it, and saved only where you choose. HardwareCockpit sends nothing anywhere.

![The hardware report on the settings page](images/hardware-report.png)

<!-- Evidence: `crates/hwcockpit-ui/src/pages/settings/report.rs`; `crates/hwcockpit-ui/src/pages/settings/detailed.rs` and its tests; `crates/hwcockpit-ui/src/detailed.rs`; `crates/hwcockpit-ui/src/bundle.rs` LOG_DAYS, LOG_TAIL, tests the_names_of_this_session_are_replaced, every_account_of_the_service_s_log_is_replaced, the_sids_of_accounts_are_hidden_and_the_well_known_ones_stay; `crates/hwcockpit-ui/src/control.rs` bundle, save_text; `crates/hwcockpit-ui/src/bundle.rs` service_sections, log_sections, tests the_service_s_sections_say_what_it_did_not_answer, a_log_without_a_file_says_so; `crates/hwcockpit-ui/src/words/en.rs` report_section, report_button, report_needs_service, report_needs_operate, detailed_button, detailed_ticks, detailed_load, detailed_firmware, detailed_registers, bundle_button -->

Without the window, `hwcockpit-service.exe --diagnose` in an administrator terminal writes the hardware report beside the program, or into the current folder; `hwcockpit-cli report --detailed` writes the detailed one.

If the detailed report says that its folder leads somewhere else through a link, HardwareCockpit did not write it: with administrator rights it writes only where the file really lies in the folder that was asked for. That happens when the folder `HardwareCockpit` in your account's temp folder, or the temp folder itself, is a link - also where a profile was moved to another drive that way. `hwcockpit-cli report --detailed <file>` writes it to a folder of your choice.

<!-- Evidence: `crates/hwcockpitd/src/measure.rs` create, misplaced, test a_report_behind_a_junction_is_misplaced; `crates/hwcockpit-ui/src/words/en.rs` detailed_problem; `crates/hwcockpit/src/report.rs` Ended::Misplaced --> Neither
report names the computer, and serial numbers are replaced.

<!-- Evidence: `crates/hwcockpitd/src/diagnose.rs` run, report_place, tests a_report_names_neither_the_machine_nor_a_serial_number, nothing_is_pseudonymised_without_a_salt; `crates/hwcockpitd/src/measure.rs` USAGE; `crates/hwcockpit/src/report.rs` -->

Before reproducing a problem, raise the **Log level** to **Verbose** (see [Files and folders](files.md#logs)), and set it back afterwards.

## Seeing the safety paths without real fans

`hwcockpit-service.exe --rehearse` walks a simulated fan through a calibration, a sleep and a stalled control cycle and then ends. It touches no real fan.

<!-- Evidence: `crates/hwcockpitd/src/main.rs` rehearse_a_suspend, rehearse_a_stall, tests rehearsing_is_where_the_simulator_lives, a_rehearsal_drives_the_simulator_and_nothing_else_does -->
