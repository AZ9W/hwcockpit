// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A made-up HardwareCockpit service and machine for the window, behind the
//! feature `mock`: for development, design review, the pictures and the
//! tests, every page with live readings and nothing written to hardware.
//!
//! **Never in a build that ships.** The feature is off by default, and
//! without it nothing of this module exists. With it, the program started
//! with `--mock` talks to this instead of the named pipe:
//!
//! ```text
//! cargo run -p hwcockpit-ui --features mock -- --mock
//! cargo run -p hwcockpit-ui --features mock -- --mock --mock-at=2026-10-12T07:06:00Z
//! ```
//!
//! `--mock-at` opens the made-up machine at an instant, and its clock runs
//! on from there; without it, at the wall clock. The window reads its
//! moments by the same clock (`model::Clock`).
//!
//! # The switches
//!
//! The made-up machine is switched by arguments named after its
//! parameters, one each:
//!
//! ```text
//! cargo run -p hwcockpit-ui --features mock -- --mock --mock-scenario=offline
//! cargo run -p hwcockpit-ui --features mock -- --mock --mock-scenario=offline --mock-start=declined
//! cargo run -p hwcockpit-ui --features mock -- --mock --mock-boot=slow
//! ```
//!
//! For the start: `--mock-scenario=normal|offline`,
//! `--mock-start=ok| declined|failed|timeout|missing|silent|held`,
//! `--mock-boot=quick|slow| stuck|down` and
//! `--mock-history=hour|minutes|day`; how the made-up service goes and comes
//! back for the first three is `standing.rs`, how it keeps its history the
//! last (`Simulation::minutes_of`). `held` is a start that ends at once
//! because another run of the service holds the hardware, `service_held`,
//! which the connection panel says in the command line's words (ADR-0248;
//! decided on 2026-11-15). "Dienst starten" asks a made-up Windows
//! there ([`MockConnector::control`]), never the real one. So does a change
//! only the right to manage may make, from a window without it (ADR-0263):
//! "Darf stillstehen" ticked in the curve editor, "Hier hängt keine Pumpe -
//! messen" in the setup and the calibration's dialog, the role "Pumpe" taken
//! off in the setup, a minimum lowered on the page "Ausgänge" - each the
//! command line's `floor` run elevated,
//! `--mock-floor=ok|declined|failed|conflict`:
//! refused with that code and nothing stored, or the one field stored in
//! the made-up configuration, its revision moved on and every connection
//! told, the window then merging it as any other client's change
//! (`MadeUpControl::change_floor` in `standing.rs`). To see a window
//! without the right: `--mock-rights=operate`, as without the switch; with
//! `--mock-rights=manage` the same changes go into the draft or are stored
//! by the window itself.
//!
//! For the overview's band: `--mock-scenario=emergency|throttling|unarmed`: the
//! processor climbing past its throttle point in the first two, the emergency
//! rule holding every regulated output at 100 % with its alarm unacknowledged,
//! or everything handed to the BIOS so that the rule moves nothing; the rule
//! without a source in the third. `--mock-scenario=unsecured` (ADR-0221): a
//! data directory another account made that Windows would not let be moved
//! aside - the run reads only, its status holding with `data_directory_unsafe`
//! and `system.info` warning of it, every output with its board, the bench
//! refused for it, a configuration stored by nothing - `config.put`,
//! `config.import` and `profiles.activate` fail with `internal_error`, the
//! reason in the log -, and the event `data_directory_unsafe` in the log from
//! the start. `--mock-scenario=unreadable` (ADR-0223): a saved hardware state
//! of this boot the service could not read - the run writes nothing, its status
//! holding with `state_unreadable`, every output with its board, the bench
//! refused for it, the high alarm `state_unreadable` standing from the start
//! and its event in the log. The band over every page offers "Alle Lüfter auf
//! 100 %" behind the right "Verwalten" (with `--mock-rights=manage`):
//! `controls.full` then runs every output at 100 % with the reason `all_full`,
//! the status says `all_full`, and the notice `controls_full` stands in the
//! log. In every other scenario `controls.full` is refused as `unsupported`,
//! reason `not_unreadable`, as the service refuses it.
//! `--mock-outputs=all|none|readonly`: no output at all, or none of them
//! writable, the status holding with `no_control` or `no_writable_control`.
//! `--mock-board=plain|implausible|table`: the test machine's inputs with
//! nothing on them, and the case curve of "Leise" following one of them; or a
//! board the table has a row for - "+5V" and "+12V" through the board's
//! divider, reading near 5 and 12 V, and "CPU Fan" and "Chassis Fan #1" on the
//! first two headers. `--mock-scenario=limited`: running, with trouble - the
//! board's SYSTIN gone stale 95 s before the start, the frame saying so with
//! its last value and since when (`q`, ADR-0117), so that the front case fan
//! whose curve follows it is `blind`; another program wrote to the rear case
//! fan (`foreign`, until somebody takes it back), its fan at 55 %; the hard
//! disk answered nothing (`drive_silent`) and its readings are missing; the
//! alarms of the foreign writer and of a sensor that failed and came back, and
//! the lines that say all of it. `--mock-scenario=undriveable` (ADR-0223): the
//! rear case fan given up on three minutes before the start after its writes
//! kept failing - in `undriveable` in the status, `[null, "undriveable"]` in
//! the frame, its high alarm `control_undriveable` and its event in the log;
//! `controls.reclaim` takes it back, clears the alarm and says
//! `control_driven_again`, which the events page pairs with the event before
//! (`given_up.rs`). `--mock-scenario=unreached` (decided on 2026-11-18): the
//! same output given up on whose hand-back nothing confirmed and that full
//! speed does not reach - `[null, "undriveable_unreached"]` in the frame, its
//! alarm carrying `unreached` and its event `stands="unreached"`, taken back
//! the same way (`given_up.rs`). `--mock-scenario=unreturned` (ADR-0272):
//! another program wrote to the rear case fan five minutes before the start and
//! its hand-back after that was refused - `[null, "foreign_unreturned"]` in the
//! frame, its fan at 55 %, the alarm `foreign_writer` carrying `unreturned`,
//! the events `foreign_write` and `hand_back_failed`, and the outputs' page's
//! band saying that the other program alone controls it; `controls.reclaim`
//! takes it back (`unreturned.rs`). `--mock-scenario=card-emergency`
//! (ADR-0253): the card's core climbed past its own rule's entry - 85 °C on the
//! made-up card, which states no limit - and stays at 89 °C, the processor
//! cool: every regulated output at 100 % with the reason `emergency`, the
//! status's `emergency` beside the processor's rule `armed` and the card's
//! temperature in `emergency_devices`, the high alarm `emergency` with that
//! temperature as its source, and the event `device_emergency_on`; the band
//! over every page names the card and leads to its page (`card_emergency.rs`).
//! `--mock-scenario=source-lost` (ADR-0223): the emergency rule's source - the
//! processor's temperature - reads nothing from 40 s before the start to 20 s
//! after it: `emergency_state: "source_lost"`, the high alarm
//! `emergency_source_lost` until it is back; the rule's grace time of 30 s
//! after the loss every output it would take over is with its board - `[null,
//! "source_lost"]`, `holding: "emergency_source_lost"` - until 30 s after the
//! source came back; and the four events `emergency_source_lost`,
//! `lost_source_handback`, `emergency_source_back` and `lost_source_takeover`
//! at their moments, paired on the events page (`lost.rs`).
//!
//! For a machine the made-up one is not, its answers changed on their way
//! into the window:
//! `--mock-machine=own|unmatched|two-adapters|three-adapters|boardless` -
//! the card read for its temperature and its fan alone (ADR-0161), its
//! other sensors gone from the description, the layout, the frames and the
//! hour; two or three graphics adapters, the card repeated under other
//! prefixes; or no board chip found, a failed sensor's alarm, nothing to
//! move and one profile (`another.rs`).
//!
//! For the page "Ausgänge" and the bench's dialogs: `--mock-writing=proven|unproven|ec` (ADR-0173):
//! the board's chip one written before it is proven on a machine - its outputs marked, a driven one
//! with a speed sensor and no calibration waiting with the board, and the pump of "Leise" waiting with
//! it for a consent of its own until `controls.consent` names it, the page asking about it and the
//! bench refusing to identify it as `uncheckable` - its calibration is refused as a pump's, which is
//! asked first, as the service asks it (ADR-0252; `held_back` in `bench.rs`) -, or the same behind an
//! EC window whose first takeover is asked for, which counts for the pump as well (`simulation.rs`,
//! `service.rs`). `--mock-proof=passes|fails` (ADR-0173): how the proof run ends that `proof.start`
//! begins - over some ten seconds through its four parts, with the record at the end and the chip
//! proven, its outputs listed anew without their marks; or, the write landing where the fan does not
//! feel it, with `did_not_move` after the driven part and the marks kept (`bench.rs`). The made-up
//! service refuses a run as the service does: an output a profile drives, a pump that already runs
//! high, an output of no chip. A new consent and the first run of what a proof proves - an output
//! still marked - take the right to manage (ADR-0262): the made-up service refuses them to a session
//! without it as `unauthorized` naming `manage`, and such a window runs the command line's `consent`
//! or `prove` elevated instead, `--mock-first=ok|declined|failed`: refused with that code before
//! anything is done, or the consent given - the outputs listed anew - or the run begun as by another
//! session, its words told to every connection and the errand answered once the run has ended
//! (`MadeUpControl::consent`, `MadeUpControl::prove` in `standing.rs`). With `--mock-rights=manage`
//! the window asks the made-up service itself.
//!
//! For the overview's band (ADR-0276) and the battery's page:
//! `--mock-battery=none|notebook|discharging|relative|critical|two`: the
//! notebook's battery on mains and charging, in `system.info`'s `batteries`
//! and with its sensors under `battery/0`; the same battery unplugged, the
//! rate negative and a time left; a battery in no unit, without
//! watt-hours and without a rate, with a chemistry and a cycle count; the
//! notebook's battery unplugged at some 4 % with Windows' "critical"; or
//! two batteries, the notebook's charging and a second under `battery/1`
//! on mains at 64 % and not charging.
//!
//! For the network page: `--mock-wifi=disconnected|connected|withheld`
//! (ADR-0157): the wireless interface associated, a signal
//! wandering round -55 dBm, channel 116, Wi-Fi 6 on an adapter that can do
//! it, link speeds of 573.5 and 480.4 Mbit/s and a trickle each way; or the
//! same with the standard withheld, as Windows does with location off.
//!
//! For the curve editor: `--mock-curve=plain|falling` (ADR-0146): one curve
//! more, "Abluft · fallend", a graph that falls as it gets warmer, assigned
//! to nothing. `config.validate` answers every graph that falls with
//! `curve_falls`, and `config.put` asks about the ones a document brings with
//! `needs_confirmation` until it comes with `accept_warnings` (`curve.rs`).
//!
//! For the sensors page: `--mock-usb=cooler`: an NZXT Kraken X
//! read under `hid/kraken-x/0`, its pump and fans outputs marked until
//! proven, and an NZXT GRID+ V3 the service knows and does not read - the
//! line "wird von HardwareCockpit nicht gelesen". A proof run on one of the
//! cooler's outputs takes both marks once it passed (`Simulation::prove_usb`).
//! `--mock-usb=firmware`: the same, the Kraken X of firmware 4.0.2 - its
//! pump and fans marked "Andere Firmware" and not writable (ADR-0288).
//!
//! For the events page: the occasions the scenarios start with, and
//! `--mock-offset=late`: the processor without its TCC offset for a minute,
//! then 18 K, the notice `throttle_point_changed` in the log and
//! `system.changed` to every session; `--mock-power=switches`: the power mode
//! switched every minute, each a change of `power_plan`, a notice
//! `power_plan_changed` and a `system.changed`; `--mock-source=still`: SYSTIN
//! standing at 31.5 °C, the rear case fan of "Leise" following it, `frozen`
//! in the status and the notice `curve_source_frozen` (`offset.rs`,
//! `power.rs`, `still.rs`). What the processor's page, the page "Ausgänge"
//! and the curve editor draw of them comes with those pages.
//!
//! For the processor's page: `--mock-cpu=intel|amd|i9`: a Ryzen 3 3300X in
//! place of the quad-core Intel - Tctl `cpu/0/temp/tctl`, one chiplet, per
//! core the voltage it asks for ("CPU Core #n VID"), its clock and its power,
//! the regulator's core and SoC voltage; the rule and every curve and custom
//! sensor that followed the package follow Tctl, the log names `AMDFamily17`,
//! and the memory is two Corsair sticks of DDR4-3200 -, or a Core i9-12900K
//! with sixteen cores, eight performance cores ranked above eight efficient
//! ones (`machine.rs`). The made-up Ryzen offers its SMU table, off as the
//! service ships it (`smu.rs`); the settings page's switch turns it on.
//! `--mock-telemetry=none|mtl`: the Intel becomes the notebook's Core Ultra 7
//! 155H, with `processor.telemetry`, its sixteen sensors after the hardware's
//! and its NPU's load `cpu/0/load/npu` after them (`telemetry.rs`); not with
//! `amd` or `i9`. The graphics die's three stand under the processor beside
//! the card, and under the graphics in the processor with
//! `--mock-graphics=integrated`.
//! `--mock-graphics=card|integrated|passive|gtx1650`: the processor's own
//! graphics before the card, an Intel HD Graphics 4000 with eight engines,
//! its memory, its power and its clock; the card's cooler without a speed
//! sensor, as the test machine's passively cooled GT 1030 reports its own; or
//! the card as the Ryzen machine's GTX 1650, its fan round 1990 rpm and
//! declared "from tables", its cooler at 41 % at least, not writable and
//! marked unproven, and its driver's throttling point of 83 °C and highest of
//! 92 °C (`graphics.rs`). A proof run on the cooler drives it away from where
//! the card holds it, and once it passed the cooler is writable and unmarked
//! (`Simulation::prove_card`).
//!
//! For the memory page: `--mock-service=ok|older`, as far as the memory and
//! the window's pages built so far need it - a service older than the window,
//! whose memory's seventh sensor is the system cache (`memory/0/data/cache`)
//! and not the standby list, which reads none of the modules' temperatures,
//! names no memory devices, board, Windows, embedded controller, notebook's
//! fans or power plan, describes the emergency rule it had before ADR-0142,
//! names an older build, says nothing in its status of the memory its process
//! holds, and refuses `memory.programs` and `processor.programs` as methods
//! it does not know.
//!
//! For the service's page: what a made-up Windows says of the installed
//! service (`standing.rs`, asked through [`MockConnector::control`] as the
//! real window asks Windows): `--mock-service=missing|console|manual|
//! disabled|unknown` - no service installed while something
//! answers, an installed one that is stopped while something answers, the
//! start type "Manuell" or "Deaktiviert", or the question refused with
//! `service_unknown` -, and `--mock-stop=stays`, the service
//! stopped by Windows' account from the start; `--mock-stop=declined|failed|
//! timeout|missing` end "Dienst beenden" and the stop in "Dienst neu
//! starten" with that refusal, and without it the made-up service goes after
//! 1.2 s as a stopped service goes - and a restart brings it back as
//! "Dienst starten" does, `--mock-start=` its second half (`standing.rs`).
//! A start of a service Windows will not start fails with `elevated_failed`;
//! the start type, the level of the log and the Windows application log are
//! set after 800 ms, the last two stored in the made-up configuration with
//! `config.changed` to every connection.
//!
//! For the drives' page: `--mock-drive=plain|samsung|asleep|pending|
//! protected|stick`: the SATA port's hard disk becomes the test
//! machine's Samsung SSD 830, named by its maker's profile, with the life
//! and the amount written the profile reads (ADR-0162); or the hard disk
//! sleeps since four minutes before the start, its table and verdict as
//! last read and no valid temperature nor activity since; or it counts
//! eight pending sectors and is judged "watch"; or Windows cannot say it
//! runs and it was never read - no table, no verdict, no sensors
//! (ADR-0166); or, with the hard disk running, a USB stick takes the card
//! reader's place - one letter, what it is doing, no temperature and no
//! health (`drive.rs`).
//!
//! For the settings page: `--mock-rights=operate|manage`: the session with
//! `manage` besides `read` and `operate`, as a window run as administrator -
//! `config.put` refuses a change of the emergency rule's thresholds, of the
//! approved accounts and of the three switches of the hardware's readings
//! with `unauthorized` without it, judges the thresholds against their bounds
//! (`rule.rs`), says a change of them in the log, and `system.info` describes
//! the rule with what is stored. The made-up Windows knows the accounts of
//! `accounts.rs` (`PC\Bediener`, `PC\Lüftergruppe`, the users) and starts
//! HardwareCockpit with Windows until the page's box says otherwise (`standing.rs`).
//! The three switches turn the sensors they stand for into the next layout
//! and out of it (`Simulation::groups`): `--mock-cpu=amd`'s SMU table,
//! `--mock-ec=none|asus` (ADR-0181) - a ROG CROSSHAIR VIII HERO whose
//! embedded controller the service has a map for, five of its sensors under
//! `ec/asus` -, and `--mock-notebook=none|asus|asus-unlisted` (ADR-0185) -
//! the notebook whose fans are read from the start under `acpi/asus/fan/`, or
//! another ASUS notebook whose fans come behind the switch, marked "from
//! tables" (`ec.rs`, `notebook.rs`). `--mock-external=none|asks` (ADR-0214):
//! "Wasser-Brücke" asks four seconds in to deliver three sensors of its own -
//! the connections are told `api.consent_requested`, `api.consents.list`
//! lists the request, `api.consents.decide` allows it into `api_clients` (its
//! sensors under `ext/wasser-bruecke/`), refuses it or takes the approval
//! back with `revoke` - by the service's rules, ADR-0270 -, each a notice in
//! the log (`external.rs`). `diagnostics.report` is
//! answered after 700 ms with the made-up report, and the made-up Windows
//! runs the detailed report in three seconds,
//! `--mock-detailed=ok|declined|failed|timeout|missing|misplaced` choosing
//! how it ends - `misplaced` with the exit code of a `%TEMP%` behind a
//! junction (`report_exit::MISPLACED`) - (ADR-0187; `detailed.rs`,
//! `MadeUpControl::detailed`). The made-up Windows
//! opens no file dialog and writes no file: the open dialog hands over
//! `hwcockpit-config.json` after 200 ms, the export says
//! `C:\Users\demo\Documents\hwcockpit-config.json` after 300 ms and remembers
//! it, "Ordner öffnen" on that path is taken and kept - any other is refused
//! with `not_exported` -, a saved text goes to the demo's documents after 300
//! ms, and the diagnostic bundle is put together from the made-up service
//! after 900 ms (`bundle.rs`).
//!
//! For the info page: `--mock-cli=ok|missing|older` (ADR-0128):
//! which build the made-up command line beside the window names - the
//! window's own, none (the answer for one that is missing or too
//! old), or the window's version with the commit and day `--mock-service=
//! older` gives the service (`standing::cli_build`). What the made-up
//! window's process holds wanders round 9.6 MiB by the mock's clock, so that
//! its figure gains a digit while the page is looked at
//! (`standing::memory_held`); `--mock-service=older` takes the
//! service's own figure out of its status, as above.
//!
//! For the button beside the driver's warning (ADR-0013, F-046):
//! `--mock-driver=ok|missing|outdated|untrusted|certificate-new|library-outdated|too-new`:
//! no driver the made-up service can load - `usable: false`, the library's problem and the
//! warning `driver_unavailable` -, one installed as 2.1.0.0 against a minimum of 2.2.0.0
//! with `driver_outdated`, one whose library was refused for its signature with
//! `driver_untrusted` and the reason (ADR-0234), one whose library PawnIO's publisher
//! signed with a certificate the made-up service does not know, from a package 2.3.0.0,
//! with `driver_certificate_new` and no button to install, one whose library is older than
//! the made-up service loads, 2.1.0.0 in a package 2.2.0.0, with `driver_library_outdated`
//! (ADR-0269), or one whose library speaks a newer interface, 3.0.0 from a package
//! 3.0.0.0, with `driver_too_new` and no button to install; `system.info` and the
//! service's first line about its driver change, nothing else (`machine.rs`, `log.rs`).
//! "Treiber installieren" waits 1.5 s for the setup, then restarts the made-up service
//! with the timings of "Dienst neu starten" - the window loses it and gets it back - and
//! the driver is in use from then on; `--mock-install=ok|declined|failed|reboot|altered`
//! ends it otherwise, with `declined`, `elevated_failed`, `reboot_needed` or
//! `setup_altered` - a setup refused for its checksum, as `hwcockpit driver install`
//! refuses one that is not the one carried - and nothing restarted
//! (`MadeUpControl::install_driver` in `standing.rs`). `--mock-stop=` and `--mock-start=`
//! do not reach it.
//!
//! For the band over a configuration that could not be read (ADR-0062):
//! `--mock-config=readable|sealed|too_new`: the status names the code
//! `unreadable` in `config_sealed`, `config.put`, `config.import` and
//! `profiles.activate` are refused with `config_sealed` and the reason's
//! words, and a saved copy put back with
//! `config.restore_backup` lifts the seal (`service.rs`). The made-up
//! configuration stays as it is. `too_new` is a file written by a newer
//! version (ADR-0231): `config_sealed: "too_new"` with `config_too_new`
//! naming format 2 against format 1 and the copy kept before the change,
//! which `config.backups` lists first, with its format.
//!
//! For the other bands over every page: with `--mock-rule=kept|lost` the status
//! says `emergency_state: "source_lost"` where the rule does not hold
//! (ADR-0059); with `--mock-bus=free|held` it names the board chip's prefix in
//! `busy` (ADR-0083) - with `--mock-bus=stuck` from four seconds in, and five
//! seconds later, the watchdog's patience, the outputs taken over meanwhile,
//! the high alarm `bus_held` for that prefix and its event in the log
//! (ADR-0220; none where nothing is taken over); and with
//! `--mock-frames=flow|stop` the frame of the first second comes and none after
//! it, the connection standing, so that the readings are overdue three cycles
//! later. Only the status and the frames change, and for `stuck` the log.
//!
//! `--mock-zoom=<factor>`: the window opens at that zoom, 1.5 for 150 %, in
//! place of the one `ui.json` holds - from a quarter to five, 100 % for
//! anything else. The zoom is the factor the window draws at, so the window
//! is drawn at it.
//!
//! `--mock-contrast=none|black|white` and `--mock-motion=full|reduced`
//! (ADR-0218, "Accessibility"): a contrast theme in fixed colours
//! (`look::CONTRAST_BLACK`, `look::CONTRAST_WHITE`), on a dark or a light
//! ground, or none; and nothing moving, as with Windows' animation effects
//! off. Without them the window asks Windows, with `--mock` as without
//! ([`look_from`]).
//!
//! Every other word, of these parameters or of others, is said in the log
//! and left out.
//!
//! # What it is
//!
//! The service side of the protocol, in process: a [`Connector`] whose
//! [`Transport`] decodes what the bridge sends, answers it as the service
//! would, and pushes a `sensors.frame` once a second while subscribed.
//! Without a switch it answers as the scenario `normal` (`machine.rs`,
//! `simulation.rs`, `config.rs`, `service.rs`), the same identifiers,
//! names, order and numbers for the same second every time: `parity.rs`
//! holds its answers to `golden.json`.
//!
//! Besides what the window asks on connecting, it answers `log.tail` from the
//! lines it said (`log.rs`), for the strip with the log; and
//! `profiles.activate` and `config.put`, stored as far as the overview stores
//! with them, telling every connection of the change with `config.changed`;
//! and `memory.programs` with the programs of `programs.rs`, for the
//! overview's memory card; `processor.programs` with the busiest of them,
//! `measuring` at the first question and at one after a minute without, for
//! the processor's page; and `storage.list` and `network.list` with the
//! drives and interfaces of `inventory.rs`, for the overview's tiles under
//! the hour.
//!
//! A method the made-up service does not have is refused as the real one
//! refuses a method it does not offer: `method_not_found`, naming it.
//!
//! # The notifications
//!
//! A window run against it sends its notifications - an emergency, a lost
//! service, a high alarm, the hint on the first close (`notify.rs`) - to a
//! recorder instead of Windows ([`MockConnector::notifier`],
//! `notices.rs`), which keeps each and says it in the log: a run for a
//! picture or a test never reaches the notification centre of the machine
//! it runs on. `--mock-scenario=offline` loses the service four seconds in,
//! and the lost service is kept ten seconds after that.
//! `--mock-notice=kept|pressed`: with `pressed` the recorder presses each
//! notification two seconds after it kept it, as somebody pressing the
//! toast would, and the window opens on the Events page (ADR-0106).
//!
//! # Its own files
//!
//! A window run against it keeps what the window keeps of its own in a
//! folder of the made-up service's, `%TEMP%\HardwareCockpit-mock\` ([`own_folder`]):
//! `ui.json` there in place of the person's (`preferences::keep_in`), the
//! log and what a run leaves for the next start in its `logs\`
//! (`logging::install`, `last_run.rs`). Decided before anything reads the
//! preferences or opens the log (`own_folder` in `window.rs`), and the
//! language chosen in the installer is not taken into it. The folder is kept
//! from run to run; a run with `TEMP` and `TMP` pointed elsewhere gets a
//! fresh one. Its tray icon is the installed one's, and its tooltip leads
//! with "Erfundener Dienst (--mock)" (`tray::marked`). The registry is never
//! asked either: "Mit Windows starten", as every other errand to Windows,
//! goes to the made-up Windows (`standing.rs`).
//!
//! The notice before the setup's first step (ADR-0286) is shown there as
//! in the installed window: once, until that folder's `ui.json` holds it as
//! read. `--mock-told=yes` opens the window as an account that has read it,
//! for a run that wants the setup's first step at once, and `--mock-told=no`
//! as one that has not, whatever the file says ([`told_from`]); neither
//! changes the file.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod accounts;
pub(crate) mod address;
mod another;
mod bench;
mod bundle;
mod card_emergency;
mod config;
mod curve;
mod detailed;
mod drive;
mod ec;
mod external;
mod given_up;
mod graphics;
mod inventory;
mod log;
mod lost;
mod machine;
mod notebook;
mod notices;
mod offset;
#[cfg(test)]
mod parity;
mod power;
pub(crate) mod programs;
mod rule;
mod service;
mod signals;
mod simulation;
mod smu;
pub(crate) mod standing;
mod still;
mod telemetry;
mod unreturned;
mod usb;
// A made-up search for the networks in range (ADR-0278).
pub(crate) mod wireless;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hwcockpit_ipc::{
    Decoder, HistoryRequest, Id, LogTail, Notification, Request, Response, RpcError, Transport,
    encode, error_code,
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::bridge::{Connector, FailureCode};
use crate::control::Control;
use crate::words::Words;
use address::Address;
use service::MadeUp;
use standing::{MadeUpControl, Standing};

/// The argument that starts the window against the made-up service.
const MOCK: &str = "--mock";

/// The argument that opens it at an instant, `--mock-at=2026-10-12T07:06:00Z`.
const MOCK_AT: &str = "--mock-at=";

/// The argument that opens the window at a zoom (`--mock-zoom=`).
const MOCK_ZOOM: &str = "--mock-zoom=";

/// The made-up service's clock: an instant it was opened at, running on
/// with the wall clock from there.
#[derive(Debug, Clone, Copy)]
struct Clock {
    /// The instant, in milliseconds since the epoch.
    opened_at: u64,
    /// When it was opened, by the monotonic clock.
    since: Instant,
}

impl Clock {
    /// A clock that reads `opened_at` now and runs on.
    fn at(opened_at: u64) -> Self {
        Self {
            opened_at,
            since: Instant::now(),
        }
    }

    /// What it reads now, in milliseconds since the epoch.
    fn now_ms(&self) -> u64 {
        let elapsed = u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.opened_at.saturating_add(elapsed)
    }
}

/// The wall clock, in milliseconds since the epoch.
fn wall_clock_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Whether the program's arguments ask for the made-up service at all.
pub(crate) fn asked(arguments: &[String]) -> bool {
    arguments.iter().any(|argument| argument == MOCK)
}

/// The name of the made-up service's own folder in the temporary one.
const OWN_FOLDER: &str = "HardwareCockpit-mock";

/// The folder a window against the made-up service keeps its own files in,
/// its preferences, its log and what a run leaves for the next
/// (`preferences::keep_in`, `logging::install`, `last_run.rs`):
/// `%TEMP%\HardwareCockpit-mock`. Nothing without `--mock`, and the window keeps
/// the person's own.
///
/// **Not the installed window's**: a run for a picture, a measurement or a
/// look would otherwise move the installed window's place, change its zoom,
/// language and page, fill its log and clear what its last run left to be
/// said. **Under the temporary folder, not beside the build**: this user's
/// and this machine's, and writable wherever the build lies - a build copied
/// to the test machines through a share as well; nothing in it is worth more
/// than a run, and Windows' disk cleanup may empty it. **Kept from run to
/// run**, as the installed window keeps its own: a made-up window opens
/// where the last one closed. Another temporary folder (`TEMP`, `TMP`) gives
/// a run a fresh one, as `scripts/measure-window.ps1` does.
pub(crate) fn own_folder(arguments: &[String]) -> Option<std::path::PathBuf> {
    asked(arguments).then(|| std::env::temp_dir().join(OWN_FOLDER))
}

/// The argument that opens the window as an account that has read the
/// notice before the setup, or has not (`--mock-told=yes`, `no`).
const MOCK_TOLD: &str = "--mock-told=";

/// Whether `--mock-told=` opens the window as an account that has read the
/// notice before the setup (ADR-0286): nothing without `--mock` or the argument -
/// then `ui.json` of the made-up service's folder says -, and nothing for a
/// word that is neither, with a word in the log.
pub(crate) fn told_from(arguments: &[String]) -> Option<bool> {
    if !asked(arguments) {
        return None;
    }
    let word = arguments
        .iter()
        .rev()
        .find_map(|argument| argument.strip_prefix(MOCK_TOLD))?;
    match word {
        "yes" => Some(true),
        "no" => Some(false),
        _ => {
            tracing::warn!(
                told = word,
                "neither yes nor no - the notice before the setup as the stored preferences have it"
            );
            None
        }
    }
}

/// The zoom `--mock-zoom=` opens the window at: nothing without `--mock` or
/// the argument, nothing for what is no zoom a window can have - with a word
/// in the log.
pub(crate) fn zoom_from(arguments: &[String]) -> Option<f64> {
    if !asked(arguments) {
        return None;
    }
    let asked = arguments
        .iter()
        .rev()
        .find_map(|argument| argument.strip_prefix(MOCK_ZOOM))?;
    let factor = asked
        .parse::<f64>()
        .ok()
        .and_then(|factor| crate::preferences::zoom_of(factor, 1.0));
    if factor.is_none() {
        tracing::warn!(
            zoom = asked,
            "no zoom a window can have - opening at the one stored (a factor from 0.25 to 5, 1.5 for 150 %)"
        );
    }
    factor
}

/// The argument that fixes the contrast theme, `--mock-contrast=black`.
const MOCK_CONTRAST: &str = "--mock-contrast=";

/// The argument that fixes whether the window animates,
/// `--mock-motion=reduced`.
const MOCK_MOTION: &str = "--mock-motion=";

/// What `--mock-contrast=` and `--mock-motion=` fix of the window's look in
/// place of asking Windows (`look::Fixed`), with `--mock` only:
///
/// - `--mock-contrast=black` and `white`: a contrast theme in fixed colours
///   on a dark and on a light ground (`look::CONTRAST_BLACK`,
///   `look::CONTRAST_WHITE`) - the colours of the pictures in that mode -,
///   and `none` for no contrast theme whatever Windows is set to;
/// - `--mock-motion=reduced`: nothing moves, as with Windows'
///   animation effects off; `full` for animations whatever it says.
///
/// A word it does not know is said in the log and Windows asked instead.
pub(crate) fn look_from(arguments: &[String]) -> crate::look::Fixed {
    use crate::look::Held;
    let mut fixed = crate::look::Fixed::default();
    if !asked(arguments) {
        return fixed;
    }
    let last = |prefix: &str| {
        arguments
            .iter()
            .rev()
            .find_map(|argument| argument.strip_prefix(prefix))
    };
    if let Some(word) = last(MOCK_CONTRAST) {
        fixed.contrast = match word {
            "none" => Held::Fixed(None),
            "black" => Held::Fixed(Some(crate::look::CONTRAST_BLACK)),
            "white" => Held::Fixed(Some(crate::look::CONTRAST_WHITE)),
            _ => {
                tracing::warn!(
                    contrast = word,
                    "no contrast theme the mock knows - asking Windows (none, black, white)"
                );
                Held::Asked
            }
        };
    }
    if let Some(word) = last(MOCK_MOTION) {
        fixed.still = match word {
            "full" => Held::Fixed(false),
            "reduced" => Held::Fixed(true),
            _ => {
                tracing::warn!(
                    motion = word,
                    "no motion the mock knows - asking Windows (full, reduced)"
                );
                Held::Asked
            }
        };
    }
    fixed
}

/// What the program's arguments ask of the made-up service: nothing
/// without `--mock`, the connector with it - at the instant `--mock-at`
/// names, or at the wall clock -, its setup's profiles and curves named in
/// the language the window speaks (`config.rs`).
///
/// An instant that cannot be read is said in the log and the wall clock
/// taken instead, as a word the switches do not know is replaced by the
/// default rather than not starting.
pub(crate) fn from_arguments(arguments: &[String], words: &dyn Words) -> Option<MockConnector> {
    if !asked(arguments) {
        return None;
    }
    let asked = arguments
        .iter()
        .find_map(|argument| argument.strip_prefix(MOCK_AT));
    let opened_at = match asked.map(instant_ms) {
        Some(Some(at)) => at,
        Some(None) => {
            tracing::warn!(
                instant = asked.unwrap_or_default(),
                "no instant to open the made-up service at - taking the wall clock"
            );
            wall_clock_ms()
        }
        None => wall_clock_ms(),
    };
    let address = Address::from_arguments(arguments);
    let connector = MockConnector::opened_at(opened_at, address, words);
    if connector.is_some() {
        tracing::info!(opened_at, address = ?address, "the window talks to a made-up service");
    }
    connector
}

/// An instant as `--mock-at` takes one, `2026-10-12T07:06:00Z`, in
/// milliseconds since the epoch: UTC, seconds and a fraction of them
/// optional.
pub(crate) fn instant_ms(text: &str) -> Option<u64> {
    let text = text.strip_suffix('Z')?;
    let (date, time) = text.split_once('T')?;
    let mut day = date.splitn(3, '-').map(str::parse::<i64>);
    let (year, month, date) = (day.next()?.ok()?, day.next()?.ok()?, day.next()?.ok()?);
    let (time, fraction) = time.split_once('.').unwrap_or((time, ""));
    let mut clock = time.splitn(3, ':').map(str::parse::<u64>);
    let hours = clock.next()?.ok()?;
    let minutes = clock.next()?.ok()?;
    let seconds = clock.next().transpose().ok()?.unwrap_or(0);
    let millis = if fraction.is_empty() {
        0
    } else {
        // The first three digits; more are finer than the clock counts.
        let digits: String = fraction.chars().chain("00".chars()).take(3).collect();
        digits.parse::<u64>().ok()?
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&date)
        || hours > 23
        || minutes > 59
        || seconds > 60
    {
        return None;
    }
    let days = u64::try_from(days_from_civil(year, month, date)).ok()?;
    Some((((days * 24 + hours) * 60 + minutes) * 60 + seconds) * 1000 + millis)
}

/// Days since 1970-01-01 of a date of the proleptic Gregorian calendar
/// (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let shifted = if month > 2 { month - 3 } else { month + 9 };
    let of_year = (153 * shifted + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// Hands the bridge a connection to the made-up service - the same service
/// on every connection, as a service outlives a window's sessions.
#[derive(Debug, Clone)]
pub(crate) struct MockConnector {
    service: Arc<Mutex<MadeUp>>,
    standing: Arc<Mutex<Standing>>,
    clock: Clock,
    /// The notifications the window handed over (`notices.rs`).
    notices: Arc<notices::Recorder>,
}

impl MockConnector {
    /// The made-up service, opened at `opened_at` (milliseconds since the
    /// epoch), switched as `address` says.
    fn opened_at(opened_at: u64, address: Address, words: &dyn Words) -> Option<Self> {
        Some(Self {
            service: Arc::new(Mutex::new(MadeUp::keeping(opened_at, words, address)?)),
            standing: Arc::new(Mutex::new(Standing::new(address, opened_at))),
            clock: Clock::at(opened_at),
            notices: Arc::new(notices::Recorder::new(address.notice)),
        })
    }

    /// The made-up service's clock, for the window to read its moments by.
    pub(crate) fn clock(&self) -> crate::model::Clock {
        let clock = self.clock;
        crate::model::Clock::of(move || clock.now_ms())
    }

    /// What the window's notifications go to instead of Windows: a recorder
    /// that keeps them (`notices.rs`).
    pub(crate) fn notifier(&self) -> Arc<dyn crate::notify::Notifier> {
        Arc::clone(&self.notices) as Arc<dyn crate::notify::Notifier>
    }

    /// The made-up Windows that "Dienst starten" asks (`standing.rs`).
    pub(crate) fn control(&self) -> Arc<dyn Control> {
        Arc::new(MadeUpControl {
            standing: Arc::clone(&self.standing),
            service: Arc::clone(&self.service),
            clock: self.clock(),
        })
    }
}

impl Connector for MockConnector {
    type Channel = MockChannel;

    fn connect(&mut self) -> Result<Self::Channel, FailureCode> {
        // A slow start: the first connection takes until the session stands,
        // as a pipe that is slow to open (`standing.rs`).
        let wait = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .session_wait(self.clock.now_ms());
        if wait > 0 {
            std::thread::sleep(Duration::from_millis(wait));
        }
        let now = self.clock.now_ms();
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        // A service that is gone is a pipe that will not open.
        standing::reach(&mut standing, &self.service, now)?;
        let (heard, asked) = {
            let service = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            (service.progress_told(), service.consents_asked(now))
        };
        Ok(MockChannel {
            service: Arc::clone(&self.service),
            standing: Arc::clone(&self.standing),
            generation: standing.generation(),
            clock: self.clock,
            inbox: Mutex::new(Decoder::new()),
            outbox: Mutex::new(VecDeque::new()),
            subscribed: Mutex::new(false),
            sent: None,
            told: None,
            described: None,
            heard,
            asked,
        })
    }
}

/// One connection to the made-up service.
#[derive(Debug)]
pub(crate) struct MockChannel {
    service: Arc<Mutex<MadeUp>>,
    standing: Arc<Mutex<Standing>>,
    /// The time the service had been away when this was opened: it breaks
    /// when the service goes again.
    generation: u64,
    clock: Clock,
    /// What the bridge sent and was not yet read whole.
    inbox: Mutex<Decoder>,
    /// The answers, framed, each with the moment it may be read from.
    outbox: Mutex<VecDeque<(u64, Vec<u8>)>>,
    /// Whether this connection asked for frames.
    subscribed: Mutex<bool>,
    /// The second of the last frame this connection was handed.
    sent: Option<i64>,
    /// The revision of the configuration this connection last told of.
    told: Option<u64>,
    /// How often the description had changed when this connection last
    /// told of it (`system.changed`).
    described: Option<u64>,
    /// How many words of the workbench this connection has told.
    heard: usize,
    /// How many programs' requests this connection has told.
    asked: u64,
}

/// How long the made-up service reads its chips for the hardware report, in
/// milliseconds.
const REPORT_MS: u64 = 700;

/// Reads a method's parameters, or refuses them as the service refuses
/// parameters it cannot read.
fn params_of<T: serde::de::DeserializeOwned>(params: Option<Value>) -> Result<T, RpcError> {
    serde_json::from_value(params.unwrap_or(Value::Null)).map_err(|error| {
        RpcError::with_data(
            error_code::INVALID_PARAMS,
            "invalid_params",
            json!({ "reason": error.to_string() }),
        )
    })
}

/// The made-up service's answer to one of its methods at `now`, in
/// milliseconds since the epoch, or the refusal: for a connection, which
/// keeps its subscription itself ([`MockChannel`]), and for a picture, which
/// asks at the shot's second ([`answer_at`]).
#[expect(
    clippy::too_many_lines,
    reason = "one arm for each method of the made-up service"
)]
fn answer_by(
    service: &mut MadeUp,
    now: u64,
    method: &str,
    params: Option<Value>,
) -> Result<Value, RpcError> {
    match method {
        "session.hello" => Ok(service.hello()),
        "session.ping" => Ok(json!({})),
        "system.info" => Ok(service.info(now)),
        "system.status" => {
            service.follow_the_rule(now);
            service.follow_the_bus(now);
            service.follow_the_source(now);
            Ok(service.status(now))
        }
        "sensors.list" => Ok(service.layout()),
        "sensors.history" => {
            let asked: HistoryRequest = params_of(params)?;
            Ok(service.history(now, &asked.ids, asked.from, asked.to))
        }
        "config.get" => Ok(service.config()),
        // The page "Ausgänge": everything to the BIOS and back,
        // outputs another program had taken asked back, a chip's first
        // takeover agreed to, and an identification started and stopped.
        "controls.release_all" => Ok(service.release(true)),
        "controls.resume" => Ok(service.release(false)),
        // Every output at full without a saved state (ADR-0223), under
        // `--mock-scenario=unreadable` alone.
        "controls.full" => service.all_full(now),
        "controls.reclaim" => {
            let asked: Value = params_of(params)?;
            let controls: Vec<String> =
                serde_json::from_value(asked["controls"].clone()).unwrap_or_default();
            Ok(service.reclaim(&controls, now))
        }
        // The alarm list under the header's light (`alarms_acknowledge`).
        "alarms.acknowledge" => {
            let asked: hwcockpit_ipc::AlarmAcknowledge = params_of(params)?;
            Ok(service.acknowledge(&asked.alarms, asked.all))
        }
        // A new consent and a first proof run take the right to manage
        // (ADR-0262): the session's, as `--mock-rights=` gives it.
        "controls.consent" => {
            let asked: hwcockpit_ipc::ConsentGive = params_of(params)?;
            let manage = service.manages();
            match asked.control.as_deref() {
                Some(control) => service.consent_output(&asked.chip, control, manage),
                None => service.consent(&asked.chip, manage),
            }
        }
        "identify.start" => {
            let asked: hwcockpit_ipc::IdentifyStart = params_of(params)?;
            service.identify(&asked.control, now)
        }
        "identify.cancel" => Ok(service.identify_cancel()),
        // The setup's calibration and its cancelling.
        "calibration.start" => {
            let asked: hwcockpit_ipc::CalibrationStart = params_of(params)?;
            service.calibrate(&asked.control, asked.tachometer.as_deref(), now)
        }
        "calibration.cancel" => Ok(service.calibration_cancel()),
        // The proof run and its cancelling (ADR-0173).
        "proof.start" => {
            let asked: hwcockpit_ipc::ProofStart = params_of(params)?;
            let manage = service.manages();
            service.prove(&asked.control, asked.tachometer.as_deref(), now, manage)
        }
        "proof.cancel" => Ok(service.proof_cancel(now)),
        "log.tail" => {
            let asked: LogTail = params_of(params)?;
            Ok(service.log_tail(now, asked.level.as_deref(), asked.limit))
        }
        "profiles.activate" => {
            let asked: hwcockpit_ipc::ProfileActivate = params_of(params)?;
            service.activate(&asked.profile, now)
        }
        "config.put" => {
            let asked: Value = params_of(params)?;
            let base = asked["base_revision"].as_u64().unwrap_or_default();
            let accepted = asked["accept_warnings"].as_bool().unwrap_or(false);
            service.put(base, asked["config"].clone(), accepted, now)
        }
        // The saved copies and putting one back (ADR-0069), and the import
        // (ADR-0023).
        "config.backups" => Ok(service.backups()),
        "config.restore_backup" => {
            let asked: hwcockpit_ipc::RestoreBackup = params_of(params)?;
            service.restore(asked.taken, now)
        }
        "config.import" => {
            let asked: Value = params_of(params)?;
            let base = asked["base_revision"].as_u64().unwrap_or_default();
            service.import(base, asked["config"].clone(), now)
        }
        // The running check of the curve editor: every warning of the
        // document, not only what it brings.
        "config.validate" => {
            let asked: Value = params_of(params)?;
            let issues = curve::curve_warnings(&asked["config"]);
            Ok(json!({ "ok": issues.is_empty(), "issues": issues }))
        }
        // A service from before ADR-0153 and ADR-0155 does not know the
        // questions for the programs, and answers them as every unknown
        // method (`--mock-service=older`).
        "memory.programs" | "processor.programs" if service.older() => Err(RpcError::with_data(
            error_code::METHOD_NOT_FOUND,
            "method_not_found",
            json!({ "method": method }),
        )),
        // The programs that hold the most memory (ADR-0153), at the
        // moment asked.
        "memory.programs" => {
            let asked: Value = params_of(params)?;
            let limit = asked["limit"]
                .as_u64()
                .and_then(|limit| u32::try_from(limit).ok())
                .unwrap_or(0);
            Ok(programs::programs_at(now, limit))
        }
        // The programs that use the processor most (F-033, ADR-0155):
        // `measuring` at the first question, and at one after a minute
        // without.
        "processor.programs" => {
            let asked: Value = params_of(params)?;
            let limit = asked["limit"]
                .as_u64()
                .and_then(|limit| u32::try_from(limit).ok())
                .unwrap_or(0);
            Ok(service.busy_programs(now, limit))
        }
        // The drives and the interfaces, at the moment asked.
        "storage.list" => Ok(inventory::drives(
            now,
            service.started(),
            service.drive(),
            service.limited(),
        )),
        "network.list" => Ok(inventory::interfaces(service.wifi())),
        // The programs that deliver sensors of their own (ADR-0214).
        "api.consents.list" => Ok(service.consents(now)),
        "api.consents.decide" => {
            let asked: hwcockpit_ipc::ConsentDecide = params_of(params)?;
            service.decide(&asked.id, asked.allow, asked.revoke, now)
        }
        // The hardware report (ADR-0043).
        "diagnostics.report" => Ok(service.report(now)),
        other => Err(RpcError::with_data(
            error_code::METHOD_NOT_FOUND,
            "method_not_found",
            json!({ "method": other }),
        )),
    }
}

/// A message on the wire: JSON behind its length (`codec.rs`).
fn framed<T: Serialize>(message: &T) -> Option<Vec<u8>> {
    let payload = serde_json::to_vec(message).ok()?;
    encode(&payload).ok()
}

impl MockChannel {
    /// The answer to one request, or the refusal.
    fn answer(&self, method: &str, params: Option<Value>) -> Result<Value, RpcError> {
        let now = self.clock.now_ms();
        let service = || self.service.lock().unwrap_or_else(PoisonError::into_inner);
        match method {
            "sensors.subscribe" => {
                *self
                    .subscribed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = true;
                Ok(service().layout())
            }
            "sensors.unsubscribe" => {
                *self
                    .subscribed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = false;
                Ok(json!({}))
            }
            other => answer_by(&mut service(), now, other, params),
        }
    }

    /// Answers every whole request that has arrived.
    fn answer_arrived(&self) {
        let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        let mut outbox = self.outbox.lock().unwrap_or_else(PoisonError::into_inner);
        while let Ok(Some(payload)) = inbox.next_frame() {
            let now = self.clock.now_ms();
            let mut release = now;
            let response = match serde_json::from_slice::<Request>(&payload) {
                // A notification wants no answer.
                Ok(Request { id: None, .. }) => continue,
                Ok(request) => {
                    // A batch of the hour of a slow start is held until its
                    // share of the hour is due (`standing.rs`).
                    if request.method == "sensors.history" {
                        let count = request
                            .params
                            .as_ref()
                            .and_then(|params| params.get("ids"))
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        let total = self
                            .service
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .sensor_count();
                        release = self
                            .standing
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .hour_release(now, count, total);
                    }
                    // The report takes the chips their while to read.
                    if request.method == "diagnostics.report" {
                        release = now + REPORT_MS;
                    }
                    match self.answer(&request.method, request.params) {
                        Ok(result) => Response::ok(request.id, result),
                        Err(error) => Response::failed(request.id, error),
                    }
                }
                Err(_) => Response::failed(
                    None::<Id>,
                    RpcError::new(error_code::PARSE_ERROR, "parse_error"),
                ),
            };
            if let Some(bytes) = framed(&response) {
                outbox.push_back((release, bytes));
            }
        }
    }

    /// Whether the service this connection was opened to still answers: a
    /// service gone, or gone and back, breaks it, as a pipe breaks.
    fn alive(&self) -> Result<(), std::io::Error> {
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        if standing.answering(self.clock.now_ms()) && standing.generation() == self.generation {
            Ok(())
        } else {
            Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
        }
    }
}

impl Transport for MockChannel {
    fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
        self.alive()?;
        self.inbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(bytes);
        self.answer_arrived();
        Ok(())
    }

    fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
        self.alive()?;
        let before = out.len();
        let now = self.clock.now_ms();
        {
            // In the order they were asked, each once it is due.
            let mut outbox = self.outbox.lock().unwrap_or_else(PoisonError::into_inner);
            while outbox.front().is_some_and(|(release, _)| *release <= now) {
                if let Some((_, bytes)) = outbox.pop_front() {
                    out.extend_from_slice(&bytes);
                }
            }
        }
        let subscribed = *self
            .subscribed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if subscribed {
            // A slow start's session brings a frame at once; otherwise the
            // first comes on the next whole second.
            let slow = self
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .slow();
            let mut service = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            let now = self.clock.now_ms();
            let ticked = if slow {
                service.tick_at_once(now)
            } else {
                service.tick(now)
            };
            if let Some((second, frame)) = ticked
                && self.sent.is_none_or(|sent| second > sent)
                && let Some(bytes) = framed(&Notification::new("sensors.frame", frame.clone()))
            {
                out.extend_from_slice(&bytes);
                self.sent = Some(second);
            }
            // A change stored since this connection last looked, by
            // whoever stored it: told to every window, this one included.
            let revision = service.revision();
            if self.told.is_some_and(|told| revision > told)
                && let Some(bytes) = framed(&Notification::new(
                    "config.changed",
                    json!({ "revision": revision, "by": service::USER }),
                ))
            {
                out.extend_from_slice(&bytes);
            }
            self.told = Some(revision);
            // What `system.info` says changed without the configuration: the
            // late offset, a switch of the power plan.
            let described = service.described(now);
            if self.described.is_some_and(|told| described > told)
                && let Some(bytes) = framed(&Notification::new("system.changed", json!({})))
            {
                out.extend_from_slice(&bytes);
            }
            self.described = Some(described);
            // The workbench's words since this connection last looked, told
            // to every window whoever started the run.
            service.advance(now);
            for (method, progress) in service.progress_since(self.heard) {
                if let Some(bytes) = framed(&Notification::new(*method, progress.clone())) {
                    out.extend_from_slice(&bytes);
                }
            }
            self.heard = service.progress_told();
            // A program that asked since this connection was opened, told to
            // every window then connected; one that connects later finds the
            // request in `api.consents.list`.
            let asked = service.consents_asked(now);
            if asked > self.asked
                && let Some(bytes) = framed(&Notification::new(
                    "api.consent_requested",
                    MadeUp::consent_request(),
                ))
            {
                out.extend_from_slice(&bytes);
            }
            self.asked = asked;
        }
        Ok(out.len() - before)
    }
}

/// The model the window holds `seconds` and `after_ms` after it was opened
/// at `instant` on the made-up service switched as `address` says, for a
/// picture of it (`pictures.rs`).
///
/// Built without the bridge's thread and without a running clock: the
/// made-up service's answers are handed to the window's own listener in the
/// order the bridge hands them - the description, the layout, the hour, the
/// profiles, a frame for every second, the status, and the connection - so
/// that the second drawn is the one asked for and not the one the machine
/// happens to have reached; and the window's clock stands at that moment.
///
/// Of the switches: `offline` loses the service at its fourth second, after
/// that second's frame; a slow start leaves the hour out until it is due.
/// `None` where an answer does not read as its protocol type.
#[cfg(test)]
pub(crate) fn model_at(
    instant: &str,
    seconds: u64,
    after_ms: u64,
    address: Address,
    words: &dyn Words,
) -> Option<crate::model::Model> {
    model_after(instant, seconds, after_ms, address, words, &[])
}

/// What was done to the made-up service before a picture, as a person
/// presses it on its page: the made-up program's request allowed half
/// a second after it asked (`--mock-external=asks`), or a switch of the
/// hardware's readings stored on (with "Verwalten"), or a calibration of an
/// output started so many milliseconds in, as the setup's "Lüfter
/// kalibrieren" starts it, or every output handed to the BIOS.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Allow,
    Switch(&'static str),
    Calibrate(&'static str, u64),
    /// A proof run of an output started so many milliseconds in, as its
    /// dialog's "Nachweis starten" starts it.
    Prove(&'static str, u64),
    /// An account approved by its SID, as the settings page's card of
    /// approved accounts stores it with "Freigeben" (with "Verwalten").
    Approve(&'static str),
    /// Every output handed to the BIOS, as "Alles ans BIOS" hands them over
    /// (ADR-0244).
    Release,
}

/// The made-up service opened at `opened` with the steps done to it.
#[cfg(test)]
fn opened_with(opened: u64, address: Address, words: &dyn Words, steps: &[Step]) -> Option<MadeUp> {
    let mut service = MadeUp::keeping(opened, words, address)?;
    for step in steps {
        let done = match step {
            Step::Allow => service.decide(
                external::PROGRAM_ID,
                true,
                false,
                opened + external::ASKS_AFTER_MS + 500,
            ),
            Step::Switch(key) => service.switch(key, true, opened),
            Step::Calibrate(control, after) => service.calibrate(control, None, opened + after),
            Step::Prove(control, after) => {
                service.ask_proof(control, opened + after);
                Ok(Value::Null)
            }
            Step::Approve(sid) => {
                let mut config = service.config()["config"].clone();
                let mut operators = config["security"]["operators"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                operators.push(Value::from(*sid));
                config["security"]["operators"] = Value::Array(operators);
                service.put(service.revision(), config, true, opened)
            }
            Step::Release => Ok(service.release(true)),
        };
        if let Err(refused) = done {
            tracing::warn!(?refused, ?step, "a step before a picture was refused");
        }
    }
    Some(service)
}

/// [`model_at`] with the steps done to the made-up service first.
#[cfg(test)]
pub(crate) fn model_after(
    instant: &str,
    seconds: u64,
    after_ms: u64,
    address: Address,
    words: &dyn Words,
    steps: &[Step],
) -> Option<crate::model::Model> {
    use std::sync::atomic::{AtomicU64, Ordering};

    use hwcockpit_ipc::{
        ConfigResult, Frame, HelloResult, HistoryResult, Layout, SystemInfo, SystemStatus,
    };

    use crate::bridge::{Connection, Profiles, Sink};
    use crate::model::{Feed, Model};

    fn read<T: serde::de::DeserializeOwned>(value: Value) -> Option<T> {
        serde_json::from_value(value).ok()
    }

    let opened = instant_ms(instant)?;
    let at = |second: u64| opened.saturating_add(second.saturating_mul(1000));
    let mut service = opened_with(opened, address, words, steps)?;
    let now = Arc::new(AtomicU64::new(opened));
    let read_now = Arc::clone(&now);
    let model = Arc::new(Mutex::new(Model {
        clock: crate::model::Clock::of(move || read_now.load(Ordering::Relaxed)),
        ..Model::default()
    }));
    let feed = Feed::quiet(Arc::clone(&model));

    let lost = (address.scenario == address::Scenario::Offline)
        .then_some(standing::OFFLINE_AFTER_MS / 1000)
        .filter(|lost| *lost <= seconds);
    let hour_due = address
        .boot
        .hour_after_ms()
        .map_or(0, |after| address::SESSION_AFTER_MS + after);
    let hello: HelloResult = read(service.hello())?;
    feed.info(&read::<SystemInfo>(service.info(opened))?);
    feed.layout(&read::<Layout>(service.layout())?);
    if hour_due <= seconds.saturating_mul(1000).saturating_add(after_ms) {
        feed.history(&read::<HistoryResult>(service.hour(opened))?);
    }
    feed.connection(&Connection {
        connected: true,
        server: Some(hello.server),
        user: Some(hello.user),
        rights: hello.rights,
        problem: None,
    });
    // The profiles as the bridge asks for them on connecting
    // (`fetch_profiles` in `bridge.rs`).
    feed.profiles(&Profiles::of(&read::<ConfigResult>(service.config())?));
    let framed_to = lost.unwrap_or(seconds);
    let revision = service.revision();
    let mut relisted = service.relisted();
    let mut described = service.described(opened);
    let mut newest: Option<i64> = None;
    for second in 1..=framed_to {
        // The workbench moved on to the second, as the channel moves it on
        // with every look (`MockChannel::receive`) - in steps of 50 ms, so
        // that a run is told each of its steps.
        for ms in (0..1000).step_by(50) {
            service.advance(at(second - 1).saturating_add(ms));
        }
        service.advance(at(second));
        // The outputs listed anew - a proof that passed took their marks -,
        // and what the service says of the chip, read again as the bridge
        // reads them on `sensors.layout_changed` and `system.changed`.
        if service.relisted() != relisted {
            relisted = service.relisted();
            feed.info(&read::<SystemInfo>(service.info(at(second)))?);
            feed.layout(&read::<Layout>(service.layout())?);
        }
        // What the made-up service says of itself changed without the
        // layout - the late offset, a switch of the power plan -: read
        // again as the bridge reads it on `system.changed`, which the
        // channel sends then (`MockChannel::receive`).
        if service.described(at(second)) != described {
            described = service.described(at(second));
            feed.info(&read::<SystemInfo>(service.info(at(second)))?);
        }
        // Each frame as it comes, at its second, and only a new one, as the
        // channel sends them (`MockChannel::receive`): what the readings
        // are counted from when they stop (`Model::heard_at`).
        if let Some((made, frame)) = service.tick(at(second))
            && newest.is_none_or(|newest| made > newest)
        {
            newest = Some(made);
            now.store(at(second), Ordering::Relaxed);
            feed.frame(&read::<Frame>(frame.clone())?);
        }
    }
    // A configuration the made-up service stored since - a calibration's
    // result -, read again as the bridge reads it on `config.changed`.
    service.advance(at(seconds).saturating_add(after_ms));
    if service.revision() != revision {
        feed.profiles(&Profiles::of(&read::<ConfigResult>(service.config())?));
    }
    if service.relisted() != relisted {
        let now_ms = at(seconds).saturating_add(after_ms);
        feed.info(&read::<SystemInfo>(service.info(now_ms))?);
        feed.layout(&read::<Layout>(service.layout())?);
    }
    // The status as the window last asked for it: every four seconds from its
    // start, so that a picture of the second holds the status the window
    // holds - its cycles counted to the last question, not to the second. Fed
    // at its moment, which the service's page counts since when the service
    // runs from (`Model::status_at`).
    now.store(at(framed_to / 4 * 4), Ordering::Relaxed);
    feed.status(&read::<SystemStatus>(
        service.status(at(framed_to / 4 * 4)),
    )?);
    if let Some(lost) = lost {
        now.store(at(lost), Ordering::Relaxed);
        let connection = Connection {
            connected: false,
            problem: Some(FailureCode::Unreachable),
            ..Connection::default()
        };
        feed.connection(&connection);
        feed.profiles(&Profiles::default());
    }
    now.store(at(seconds).saturating_add(after_ms), Ordering::Relaxed);
    drop(feed);
    // Named in the picture's language, not in whatever the process speaks
    // while the tests run side by side (`wiring.rs`).
    let mut model = Arc::try_unwrap(model).ok()?.into_inner().ok()?;
    model.name_sensors(words);
    Some(model)
}

/// What the made-up service opened at `instant` and switched as `address`
/// says answers `method` at `seconds` and `after_ms` past it, for a picture
/// whose page asks while it is drawn (`pictures.rs`): the drives, the
/// interfaces, the programs.
#[cfg(test)]
pub(crate) fn answer_at(
    instant: &str,
    seconds: u64,
    after_ms: u64,
    address: Address,
    words: &dyn Words,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    answer_after(
        instant,
        seconds,
        after_ms,
        address,
        words,
        &[],
        method,
        params,
    )
}

/// [`answer_at`] with the steps done to the made-up service first.
#[cfg(test)]
#[expect(
    clippy::too_many_arguments,
    reason = "the moment, the switches, the steps and the question"
)]
pub(crate) fn answer_after(
    instant: &str,
    seconds: u64,
    after_ms: u64,
    address: Address,
    words: &dyn Words,
    steps: &[Step],
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    let refused = || RpcError::new(error_code::INTERNAL_ERROR, "internal_error");
    let opened = instant_ms(instant).ok_or_else(refused)?;
    let mut service = opened_with(opened, address, words, steps).ok_or_else(refused)?;
    for second in 1..=seconds {
        let at = opened.saturating_add(second.saturating_mul(1000));
        service.advance(at);
        let _ = service.tick(at);
    }
    let now = opened
        .saturating_add(seconds.saturating_mul(1000))
        .saturating_add(after_ms);
    answer_by(&mut service, now, method, Some(params))
}

/// What the made-up service told of its workbench by `seconds` and
/// `after_ms` past `instant`, with the steps done to it: the words a window
/// heard of a calibration (`calibration.progress`) and an identification,
/// oldest first, for a picture of a run under way (`pictures.rs`).
#[cfg(test)]
pub(crate) fn workbench_after(
    instant: &str,
    seconds: u64,
    after_ms: u64,
    address: Address,
    words: &dyn Words,
    steps: &[Step],
) -> Vec<(&'static str, Value)> {
    let Some(opened) = instant_ms(instant) else {
        return Vec::new();
    };
    let Some(mut service) = opened_with(opened, address, words, steps) else {
        return Vec::new();
    };
    // Every word told, as the channel looks far oftener than a step: every
    // 50 ms, the frames on their seconds.
    let until = opened
        .saturating_add(seconds.saturating_mul(1000))
        .saturating_add(after_ms);
    let mut at = opened;
    while at <= until {
        service.advance(at);
        if at > opened && (at - opened) % 1000 == 0 {
            let _ = service.tick(at);
        }
        at += 50;
    }
    service.advance(until);
    service.progress_since(0).to_vec()
}

/// The file the made-up Windows hands over for an import at `seconds` past
/// `instant`: what the made-up service stores then, for a picture of the
/// import's summary.
#[cfg(test)]
pub(crate) fn opened_at(
    instant: &str,
    seconds: u64,
    address: Address,
    words: &dyn Words,
) -> Option<Value> {
    let stored = answer_at(instant, seconds, 0, address, words, "config.get", json!({})).ok()?;
    Some(standing::opened(&stored["config"]))
}

/// When the info page's first question about the window's memory is
/// answered in a picture, in ms after the opening (see `errand_at`).
#[cfg(test)]
const ASKED_HELD_AFTER_MS: u64 = 500;

/// What the made-up Windows opened at `instant` and switched as `address`
/// says answers an errand at `seconds` and `after_ms` past it, for a
/// picture whose page asks Windows while it is drawn (`pictures.rs`): what
/// it says of the installed service, and which build the window is. The
/// changes are not asked for in a picture, and come back done - a stop, a
/// restart, the driver's setup, a change of an output's floor, and a new
/// consent or a first proof run refused first as `--mock-stop=`,
/// `--mock-start=`, `--mock-install=`, `--mock-floor=` and `--mock-first=`
/// say (`MadeUpControl`), for the tests' window (`testing.rs`); what they
/// change is the test's to say.
#[cfg(test)]
pub(crate) fn errand_at(
    instant: &str,
    seconds: u64,
    after_ms: u64,
    address: Address,
    errand: crate::requests::Errand,
) -> crate::requests::Answer {
    use crate::bridge::Failure;
    use crate::requests::Errand;

    let opened = instant_ms(instant).ok_or_else(|| Failure::of(FailureCode::InternalError))?;
    let now = opened
        .saturating_add(seconds.saturating_mul(1000))
        .saturating_add(after_ms);
    let mut standing = Standing::new(address, opened);
    let value = match errand {
        Errand::Facts => serde_json::to_value(standing.facts(now).map_err(Failure::of)?),
        Errand::WindowBuild => serde_json::to_value(standing::window_build()),
        Errand::Stop => match address.stop.refusal() {
            Some(code) => return Err(Failure::of(code)),
            None => Ok(Value::Null),
        },
        Errand::Restart => match address.stop.refusal().or(address.start.refusal()) {
            Some(code) => return Err(Failure::of(code)),
            None => Ok(Value::Null),
        },
        Errand::InstallDriver => match address.install.refusal() {
            Some(code) => return Err(Failure::of(code)),
            None => Ok(Value::Null),
        },
        // Refused as `--mock-floor=` says; otherwise done, and what it
        // stored is the test's to tell the window, as `config.changed`
        // would (ADR-0263).
        Errand::Floor { .. } => match address.floor.refusal() {
            Some(code) => return Err(Failure::of(code)),
            None => Ok(Value::Null),
        },
        // Refused as `--mock-first=` says; otherwise done, and what it
        // changed is the test's to tell the window (ADR-0262).
        Errand::Consent { .. } | Errand::Prove { .. } => match address.first.refusal() {
            Some(code) => return Err(Failure::of(code)),
            None => Ok(Value::Null),
        },
        Errand::StartType(_)
        | Errand::LogLevel(_)
        | Errand::EventLog(_)
        | Errand::SetAutostart(_)
        // The file of an import is the made-up service's own and comes from
        // `opened_at`, which knows the language its names are in. Nothing
        // opens for a folder; a picture shows none.
        | Errand::OpenConfig
        | Errand::Reveal(_) => Ok(Value::Null),
        // On, as on a first start, and the accounts of `accounts.rs`.
        Errand::Autostart => serde_json::to_value(crate::control::Autostart::On),
        Errand::AccountSid(name) => Ok(accounts::sid_of(&name).map_or(Value::Null, Value::String)),
        Errand::AccountNames(sids) => serde_json::to_value(
            sids.iter()
                .map(|sid| accounts::name_of(sid))
                .collect::<Vec<_>>(),
        ),
        // Done at once: a picture of a run that ended (`detailed.rs`).
        Errand::Detailed {
            load,
            firmware,
            registers,
        } => Ok(detailed::report(load, firmware, registers)),
        Errand::CliBuild => serde_json::to_value(standing::cli_build(address.cli)),
        // What the page is answered as it opens, once the start screen has
        // given way - between 0.35 and 1.07 s into the mock, the figure it
        // shows at five seconds being "9,7 MiB" -; its next turn falls after
        // the picture.
        Errand::MemoryHeld => serde_json::to_value(standing::memory_held(
            opened,
            opened.saturating_add(ASKED_HELD_AFTER_MS),
        )),
        // The export where the made-up Windows says it wrote.
        Errand::ExportConfig => Ok(Value::String(standing::EXPORTED_TO.to_owned())),
        Errand::SaveReport { report, .. } => Ok(Value::String(standing::saved_to(
            crate::control::Saving::Report,
            &report,
        ))),
        Errand::SaveRecord { name, .. } => Ok(Value::String(standing::saved_to(
            crate::control::Saving::Record,
            &name,
        ))),
        Errand::SaveBundle { name, .. } => Ok(Value::String(standing::saved_to(
            crate::control::Saving::Bundle,
            &name,
        ))),
        Errand::Bundle => {
            let service = MadeUp::new(opened, &*crate::words::Speech::default())
                .ok_or_else(|| Failure::of(FailureCode::InternalError))?;
            let connected = standing.answering(now);
            Ok(bundle::made_up(&service, connected, now))
        }
    };
    value.map_err(|error| Failure::logged(FailureCode::InternalError, &error))
}

/// What `log.tail` answers at `level` for five hundred lines on the made-up
/// service opened at `instant`, for a picture of the strip with the log: the
/// strip asks once as it opens, and in the scenarios nothing is said between
/// the opening and the picture.
#[cfg(test)]
pub(crate) fn log_at(
    instant: &str,
    level: &str,
    words: &dyn Words,
) -> Option<Vec<hwcockpit_ipc::LogEntry>> {
    let opened = instant_ms(instant)?;
    let service = MadeUp::new(opened, words)?;
    let answer: hwcockpit_ipc::LogEntries =
        serde_json::from_value(service.log_tail(opened, Some(level), Some(500))).ok()?;
    Some(answer.entries)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    use hwcockpit_ipc::{
        CalibrationProgress, ConfigChanged, ConsentRequest, Frame, HistoryResult, IdentifyProgress,
        Layout, ProofProgress, SystemInfo, SystemStatus,
    };

    use super::*;
    use crate::bridge::{Connection, Profiles, Shared, Sink, hatch, run};
    use crate::words::Speech;

    #[test]
    fn an_instant_is_read_in_milliseconds_since_the_epoch() {
        // 2026-10-12T07:06:00Z in milliseconds since the epoch.
        assert_eq!(instant_ms("2026-10-12T07:06:00Z"), Some(1_791_788_760_000));
        assert_eq!(instant_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(instant_ms("2026-10-12T07:06Z"), Some(1_791_788_760_000));
        assert_eq!(
            instant_ms("2026-10-12T07:06:00.25Z"),
            Some(1_791_788_760_250)
        );
        assert_eq!(instant_ms("2026-10-12T07:06:00"), None);
        assert_eq!(instant_ms("2026-13-12T07:06:00Z"), None);
        assert_eq!(instant_ms("yesterday"), None);
    }

    #[test]
    fn without_the_argument_there_is_no_made_up_service() {
        assert!(from_arguments(&["hwcockpit-ui".to_owned()], &*Speech::default()).is_none());
        assert!(
            from_arguments(
                &["hwcockpit-ui".to_owned(), "--mock".to_owned()],
                &*Speech::default()
            )
            .is_some()
        );
    }

    /// A run with `--mock` keeps its preferences and its log in a folder of
    /// its own under the temporary one, and never in the person's roaming
    /// or local profile, where the installed window keeps them; a run
    /// without it has none.
    #[test]
    fn a_made_up_window_keeps_its_own_files_apart() {
        assert_eq!(own_folder(&["hwcockpit-ui".to_owned()]), None);
        let own = own_folder(&["hwcockpit-ui".to_owned(), "--mock".to_owned()])
            .expect("a folder of its own");
        assert_eq!(own, std::env::temp_dir().join("HardwareCockpit-mock"));
        let preferences = crate::preferences::file_in(&own);
        assert!(preferences.starts_with(&own), "{preferences:?}");
        for profile in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(profile) = std::env::var_os(profile) {
                let installed = std::path::PathBuf::from(profile).join("HardwareCockpit");
                assert!(!own.starts_with(&installed), "{own:?} in {installed:?}");
                assert!(!preferences.starts_with(&installed), "{preferences:?}");
            }
        }
    }

    #[test]
    fn a_request_the_made_up_service_does_not_offer_is_refused_by_name() {
        let connector =
            MockConnector::opened_at(1_791_788_760_000, Address::default(), &*Speech::default())
                .expect("a made-up service");
        let channel = connector.clone().connect().expect("a connection");
        let refused = channel
            .answer("config.restore", None)
            .expect_err("not offered");
        assert_eq!(refused.code, error_code::METHOD_NOT_FOUND);
        assert_eq!(refused.message, "method_not_found");
        assert_eq!(refused.data, Some(json!({ "method": "config.restore" })));
    }

    /// `log.tail` is answered from the lines the made-up service said, a
    /// level and everything worse, as the service answers it.
    #[test]
    fn the_made_up_service_answers_for_its_log() {
        let connector =
            MockConnector::opened_at(1_791_788_760_000, Address::default(), &*Speech::default())
                .expect("a made-up service");
        let channel = connector.clone().connect().expect("a connection");
        let answer = channel
            .answer("log.tail", Some(json!({ "level": "warn", "limit": 500 })))
            .expect("answered");
        let tail: hwcockpit_ipc::LogEntries = serde_json::from_value(answer).expect("its type");
        assert_eq!(tail.entries.len(), 1);
        assert_eq!(tail.entries[0].message, "NVAPI answered slowly");
        let refused = channel
            .answer("log.tail", Some(json!({ "limit": "many" })))
            .expect_err("not a number");
        assert_eq!(refused.code, error_code::INVALID_PARAMS);
        // A service brought back says so in its log.
        connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .restarted(1_791_788_770_000);
        let answer = channel
            .answer("log.tail", Some(json!({})))
            .expect("answered");
        let tail: hwcockpit_ipc::LogEntries = serde_json::from_value(answer).expect("its type");
        let last = tail.entries.last().expect("a line");
        assert_eq!(
            (last.at, last.message.as_str()),
            (1_791_788_770_000, "session opened")
        );
    }

    /// `processor.programs`: `measuring` at the first question, the busiest
    /// programs at the next, `measuring` again after a minute without a
    /// question.
    #[test]
    fn the_busy_programs_are_measured_first() {
        use hwcockpit_ipc::ProgramsBusy;

        let at = 1_791_788_760_000;
        let mut service = MadeUp::new(at, &*Speech::default()).expect("a made-up service");
        let mut ask = |now: u64| -> ProgramsBusy {
            let answer = answer_by(
                &mut service,
                now,
                "processor.programs",
                Some(json!({ "limit": 10 })),
            )
            .expect("answered");
            serde_json::from_value(answer).expect("its type")
        };
        let first = ask(at);
        assert!(first.measuring);
        assert_eq!(first.programs, []);
        let next = ask(at + 5_000);
        assert!(!next.measuring);
        assert_eq!(next.programs.len(), 10);
        assert_eq!(
            next.programs.first().map(|program| program.name.as_str()),
            programs::busiest_at(at + 5_000, 10)["programs"][0]["name"].as_str()
        );
        // A minute to the millisecond is not yet a minute without.
        assert_eq!(ask(at + 65_000).programs.len(), 10);
        let late = ask(at + 125_001);
        assert!(late.measuring);
        assert_eq!(late.programs, []);
    }

    /// A service older than the window does not know the questions for the
    /// programs (`--mock-service=older`): `method_not_found`,
    /// naming the method.
    #[test]
    fn an_older_service_does_not_know_the_programs() {
        let at = 1_791_788_760_000;
        let address = Address {
            service: address::ServiceWord::Older,
            ..Address::default()
        };
        let mut service =
            MadeUp::keeping(at, &*Speech::default(), address).expect("a made-up service");
        for method in ["memory.programs", "processor.programs"] {
            let refused = answer_by(&mut service, at, method, Some(json!({ "limit": 10 })))
                .expect_err("not known");
            assert_eq!(refused.code, error_code::METHOD_NOT_FOUND);
            assert_eq!(refused.data, Some(json!({ "method": method })));
        }
    }

    /// What the window was told.
    #[derive(Debug)]
    enum Heard {
        Connection(Connection),
        Layout(Layout),
        Frame(Frame),
        History(HistoryResult),
        Profiles(Profiles),
    }

    struct Ear(Sender<Heard>);

    impl Sink for Ear {
        fn connection(&self, connection: &Connection) {
            let _ = self.0.send(Heard::Connection(connection.clone()));
        }
        fn info(&self, _info: &SystemInfo) {}
        fn status(&self, _status: &SystemStatus) {}
        fn layout(&self, layout: &Layout) {
            let _ = self.0.send(Heard::Layout(layout.clone()));
        }
        fn frame(&self, frame: &Frame) {
            let _ = self.0.send(Heard::Frame(frame.clone()));
        }
        fn history(&self, history: &HistoryResult) {
            let _ = self.0.send(Heard::History(history.clone()));
        }
        fn config_changed(&self, _changed: &ConfigChanged) {}
        fn calibration(&self, _progress: &CalibrationProgress) {}
        fn identify(&self, _progress: &IdentifyProgress) {}
        fn proof(&self, _progress: &ProofProgress) {}
        fn consent_requested(&self, _request: &ConsentRequest) {}
        fn profiles(&self, profiles: &Profiles) {
            let _ = self.0.send(Heard::Profiles(profiles.clone()));
        }
        fn stored_here(&self, _revision: u64) {}
    }

    /// The window's start against the made-up service as `--mock-boot=` starts
    /// it: the bridge as the window runs it, feeding the window's model, and
    /// the start screen's steps and ending read from that model as the screen
    /// reads them, until the start ends. How it ended, and the steps that
    /// were done by then in the screen's order.
    fn start_on(
        boot: address::Boot,
    ) -> (
        crate::shell::start::Ending,
        Vec<crate::shell::start::StepName>,
    ) {
        use crate::model::{Feed, Model};
        use crate::shell::start::{LIMIT, StepState, ending, steps};

        let address = Address {
            boot,
            ..Address::default()
        };
        let connector = MockConnector::opened_at(wall_clock_ms(), address, &*Speech::default())
            .expect("a made-up service");
        let model = Arc::new(Mutex::new(Model {
            clock: connector.clock(),
            ..Model::default()
        }));
        let feed = Feed::quiet(Arc::clone(&model));
        let (desk, jobs) = hatch();
        let began = Instant::now();
        std::thread::spawn(move || run(connector, &feed, &Shared::new(), &jobs));
        loop {
            let late = began.elapsed().as_secs_f64() >= LIMIT;
            {
                let model = model.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(ended) = ending(&model, late) {
                    let done = steps(&model)
                        .iter()
                        .filter(|(_, state)| *state == StepState::Done)
                        .map(|(name, _)| *name)
                        .collect();
                    drop(desk);
                    return (ended, done);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The start ends ready where the hour comes quickly: under
    /// `slow` the session after 0.3 s, the hour 0.5 s after it - every step
    /// done well within the start screen's three seconds.
    #[test]
    fn a_slow_start_ends_ready_with_every_step_done() {
        use crate::shell::start::{Ending, StepName};
        assert_eq!(
            start_on(address::Boot::Slow),
            (
                Ending::Ready,
                vec![
                    StepName::Connected,
                    StepName::Described,
                    StepName::Sensors,
                    StepName::Configured,
                    StepName::Hour,
                ]
            )
        );
    }

    /// The start ends at the limit with all but the hour where the hour
    /// takes long: under `stuck` the readings and the configuration do
    /// not wait behind the hour, which comes five seconds after the session.
    #[test]
    fn a_stuck_start_ends_at_the_limit_with_all_but_the_hour() {
        use crate::shell::start::{Ending, StepName};
        assert_eq!(
            start_on(address::Boot::Stuck),
            (
                Ending::Limit,
                vec![
                    StepName::Connected,
                    StepName::Described,
                    StepName::Sensors,
                    StepName::Configured,
                ]
            )
        );
    }

    /// A start whose hour is stuck (`--mock-boot=stuck`), through the
    /// bridge as the window runs it: the session after its moment, a frame
    /// soon after it, and the hour whole only when it is due - five seconds
    /// after the session, past the start screen's limit.
    #[test]
    fn a_stuck_start_brings_the_frames_before_the_hour() {
        let address = Address {
            boot: address::Boot::Stuck,
            ..Address::default()
        };
        let connector = MockConnector::opened_at(wall_clock_ms(), address, &*Speech::default())
            .expect("a made-up service");
        let (told, heard) = channel();
        let (desk, jobs) = hatch();
        let began = Instant::now();
        std::thread::spawn(move || run(connector, &Ear(told), &Shared::new(), &jobs));
        let mut connected = None;
        let mut framed = None;
        let mut hour = None;
        while hour.is_none() {
            let told = heard
                .recv_timeout(Duration::from_secs(30))
                .expect("the bridge hears");
            let at = began.elapsed();
            match told {
                Heard::Connection(connection) if connection.connected => {
                    connected.get_or_insert(at);
                }
                Heard::Frame(_) => {
                    framed.get_or_insert(at);
                }
                Heard::History(_) => hour = Some(at),
                _ => {}
            }
        }
        drop(desk);
        let connected = connected.expect("a session");
        let framed = framed.expect("a frame");
        let hour = hour.expect("the hour");
        assert!(connected >= Duration::from_millis(290), "{connected:?}");
        assert!(
            framed < connected + Duration::from_millis(1500),
            "{framed:?} after {connected:?}"
        );
        assert!(
            hour >= connected + Duration::from_millis(4900),
            "{hour:?} after {connected:?}"
        );
    }

    /// The bridge as the window runs it, against the made-up service: it
    /// greets, describes, subscribes, fetches the hour in its batches and
    /// passes the frames on - everything the made-up service says reads as
    /// the protocol's types.
    #[test]
    fn the_bridge_talks_to_the_made_up_service() {
        let connector =
            MockConnector::opened_at(1_791_788_760_000, Address::default(), &*Speech::default())
                .expect("a made-up service");
        let (told, heard) = channel();
        let (desk, jobs) = hatch();
        // The bridge runs as long as the program: this thread is left to the
        // end of the test run.
        std::thread::spawn(move || run(connector, &Ear(told), &Shared::new(), &jobs));

        let mut connected = None;
        let mut layout = None;
        let mut hour = None;
        let mut frame = None;
        let mut profiles = None;
        while hour.is_none() || frame.is_none() {
            match heard
                .recv_timeout(Duration::from_secs(30))
                .expect("the bridge hears")
            {
                Heard::Connection(connection) => connected = Some(connection),
                Heard::Layout(told) => layout = Some(told),
                Heard::History(told) => hour = Some(told),
                Heard::Frame(told) => frame = Some(told),
                Heard::Profiles(told) => profiles = Some(told),
            }
        }
        drop(desk);

        let connected = connected.expect("a connection");
        assert!(connected.connected);
        assert_eq!(connected.user.as_deref(), Some(r"WORKSTATION\demo"));
        let layout = layout.expect("a layout");
        let hour = hour.expect("the hour");
        // Every sensor of the layout, in batches of 32 laid against the
        // first one's moments.
        assert_eq!(hour.series.len(), layout.sensors.len());
        assert_eq!(hour.t.len(), 3600);
        assert!(hour.series.iter().all(|series| series.values.len() == 3600));
        let frame = frame.expect("a frame");
        assert_eq!(frame.layout, layout.layout);
        assert_eq!(frame.s.len(), layout.sensors.len());
        let profiles = profiles.expect("the profiles");
        assert_eq!(profiles.active_name(), Some("Leise"));
    }

    /// The made-up Windows' files: an export it remembers and
    /// then shows in its folder - nothing opens, the asking is kept -, any
    /// other path refused; the texts "saved" in the demo's documents; and
    /// the bundle in the real one's shape.
    #[test]
    fn the_made_up_windows_exports_shows_saves_and_bundles() {
        use crate::control::Saving;
        use crate::requests::Errand;
        let connector =
            MockConnector::opened_at(1_791_788_760_000, Address::default(), &*Speech::default())
                .expect("a made-up service");
        let control = connector.control();
        let refused = control.run(Errand::Reveal(standing::EXPORTED_TO.to_owned()));
        assert_eq!(
            refused.map_err(|failure| failure.code),
            Err(FailureCode::NotExported)
        );
        let exported = control.run(Errand::ExportConfig).expect("exported");
        assert_eq!(exported, Value::String(standing::EXPORTED_TO.to_owned()));
        assert_eq!(
            control
                .run(Errand::Reveal(standing::EXPORTED_TO.to_owned()))
                .ok(),
            Some(Value::Null)
        );
        assert_eq!(
            connector
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .revealed,
            [standing::EXPORTED_TO]
        );
        assert_eq!(
            control
                .save_text(Saving::Report, "text", "hwcockpit-report-k7q2m9xd")
                .ok(),
            Some(Value::String(
                r"C:\Users\demo\Documents\hwcockpit-report-k7q2m9xd.txt".to_owned()
            ))
        );
        assert_eq!(
            control
                .save_text(
                    Saving::Record,
                    "text",
                    "proof-nct6779d-2026-10-18-14-03.txt"
                )
                .ok(),
            Some(Value::String(
                r"C:\Users\demo\Documents\proof-nct6779d-2026-10-18-14-03.txt".to_owned()
            ))
        );
        let bundle = control.run(Errand::Bundle).expect("a bundle");
        assert!(
            bundle["text"]
                .as_str()
                .is_some_and(|text| text.starts_with("HardwareCockpit diagnostic bundle"))
        );
    }

    /// What the made-up service does with the driver's button: the setup's
    /// moment, a restart of the service, and the driver in use once the
    /// window is back; under `reboot` nothing restarted and the warning kept.
    #[test]
    fn the_made_up_driver_is_installed_with_a_restart_of_the_service() {
        use crate::requests::Errand;
        use address::{DriverWord, InstallWord};
        let warnings = |connector: &MockConnector| {
            let now = connector.clock.now_ms();
            let info = answer_by(
                &mut connector
                    .service
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner),
                now,
                "system.info",
                None,
            )
            .expect("system.info");
            (info["warnings"].clone(), info["driver"]["usable"].clone())
        };
        let generation = |connector: &MockConnector| {
            connector
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .generation()
        };
        let outdated = Address {
            driver: DriverWord::Outdated,
            ..Address::default()
        };
        let connector = MockConnector::opened_at(1_791_788_760_000, outdated, &*Speech::default())
            .expect("a made-up service");
        assert_eq!(
            warnings(&connector),
            (json!(["driver_outdated"]), json!(false))
        );
        let answer = connector.control().run(Errand::InstallDriver);
        assert_eq!(answer.ok(), Some(Value::Null));
        // The service went on the way and is coming back.
        assert_eq!(generation(&connector), 1);
        assert_eq!(warnings(&connector), (json!([]), json!(true)));

        let reboot = Address {
            driver: DriverWord::Missing,
            install: InstallWord::Reboot,
            ..Address::default()
        };
        let connector = MockConnector::opened_at(1_791_788_760_000, reboot, &*Speech::default())
            .expect("a made-up service");
        let answer = connector.control().run(Errand::InstallDriver);
        assert_eq!(
            answer.map_err(|failure| failure.code),
            Err(FailureCode::RebootNeeded)
        );
        assert_eq!(generation(&connector), 0);
        assert_eq!(
            warnings(&connector),
            (json!(["driver_unavailable"]), json!(false))
        );
    }

    /// `--mock-install=altered` (decided on 2026-11-15): the setup refused
    /// for its checksum, as `hwcockpit driver install` refuses one that is not
    /// the one carried - `setup_altered`, said in the window's words
    /// for it, nothing restarted and the driver's warning kept.
    #[test]
    fn a_made_up_setup_refused_for_its_checksum_installs_nothing() {
        use crate::requests::Errand;
        use address::{DriverWord, InstallWord};
        let altered = Address {
            driver: DriverWord::Outdated,
            install: InstallWord::Altered,
            ..Address::default()
        };
        let connector = MockConnector::opened_at(1_791_788_760_000, altered, &*Speech::default())
            .expect("a made-up service");
        let answer = connector.control().run(Errand::InstallDriver);
        let code = answer.map_err(|failure| failure.code);
        assert_eq!(code, Err(FailureCode::SetupAltered));
        let speech = Speech::default();
        assert_eq!(
            speech.driver_install_refusal(&FailureCode::SetupAltered.to_string()),
            speech.driver_install_refusal("setup_altered")
        );
        assert_eq!(
            connector
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .generation(),
            0,
            "nothing restarted"
        );
        let now = connector.clock.now_ms();
        let info = answer_by(
            &mut connector
                .service
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            now,
            "system.info",
            None,
        )
        .expect("system.info");
        assert_eq!(info["warnings"], json!(["driver_outdated"]));
    }

    /// A file of a newer version (ADR-0231): the status says `too_new` with
    /// the formats and the copy kept before the change, which the saved
    /// copies list first with its format and which, put back, lifts the
    /// seal.
    #[test]
    fn a_file_of_a_newer_version_offers_the_copy_from_before_the_change() {
        let too_new = Address {
            config: address::ConfigWord::TooNew,
            ..Address::default()
        };
        let connector = MockConnector::opened_at(1_791_788_760_000, too_new, &*Speech::default())
            .expect("a made-up service");
        let now = connector.clock.now_ms();
        let mut service = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let status = answer_by(&mut service, now, "system.status", None).expect("a status");
        assert_eq!(status["config_sealed"], json!("too_new"));
        assert_eq!(status["config_too_new"]["found"], json!(2));
        let kept = status["config_too_new"]["kept"].as_u64().expect("kept");
        let copies = answer_by(&mut service, now, "config.backups", None).expect("the copies");
        assert_eq!(copies["backups"][0]["format"], json!(1));
        assert_eq!(copies["backups"][0]["taken"], json!(kept));
        answer_by(
            &mut service,
            now,
            "config.restore_backup",
            Some(json!({ "taken": kept, "format": 1 })),
        )
        .expect("put back");
        let status = answer_by(&mut service, now, "system.status", None).expect("a status");
        assert_eq!(status.get("config_sealed"), None);
        assert_eq!(status.get("config_too_new"), None);
    }

    /// A sealed file named in the status, every change refused with the
    /// reason, and a saved copy put back lifting the seal.
    #[test]
    fn a_sealed_configuration_refuses_changes_until_a_copy_is_put_back() {
        let sealed = Address {
            config: address::ConfigWord::Sealed,
            ..Address::default()
        };
        let connector = MockConnector::opened_at(1_791_788_760_000, sealed, &*Speech::default())
            .expect("a made-up service");
        let now = connector.clock.now_ms();
        let mut service = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let status = answer_by(&mut service, now, "system.status", None).expect("a status");
        assert_eq!(status["config_sealed"], json!("unreadable"));
        let refused = answer_by(
            &mut service,
            now,
            "profiles.activate",
            Some(json!({ "profile": "leistung" })),
        )
        .expect_err("refused");
        assert_eq!(refused.message, "config_sealed");
        assert_eq!(refused.code, error_code::CONFIG_SEALED);
        assert_eq!(
            refused.data,
            Some(json!({ "reason": machine::SEALED_WHY, "code": "unreadable" }))
        );
        let copies = answer_by(&mut service, now, "config.backups", None).expect("the copies");
        let taken = copies["backups"]
            .as_array()
            .and_then(|copies| copies.iter().find(|copy| copy.get("revision").is_some()))
            .and_then(|copy| copy["taken"].as_u64())
            .expect("a copy that can be put back");
        answer_by(
            &mut service,
            now,
            "config.restore_backup",
            Some(json!({ "taken": taken })),
        )
        .expect("put back");
        let status = answer_by(&mut service, now, "system.status", None).expect("a status");
        assert_eq!(status.get("config_sealed"), None);
        assert!(
            answer_by(
                &mut service,
                now,
                "profiles.activate",
                Some(json!({ "profile": "leistung" })),
            )
            .is_ok()
        );
    }

    /// `--mock-contrast=` and `--mock-motion=` fix what they name, and
    /// nothing without `--mock`, without the argument or with a word the
    /// mock does not know.
    #[test]
    fn the_look_is_fixed_by_the_arguments() {
        use crate::look::{CONTRAST_BLACK, CONTRAST_WHITE, Fixed, Held};
        let read = |arguments: &[&str]| {
            let arguments: Vec<String> = arguments.iter().map(|one| (*one).to_owned()).collect();
            look_from(&arguments)
        };
        assert_eq!(
            read(&["--mock", "--mock-contrast=black"]),
            Fixed {
                contrast: Held::Fixed(Some(CONTRAST_BLACK)),
                still: Held::Asked
            }
        );
        assert_eq!(
            read(&["--mock", "--mock-contrast=white", "--mock-motion=reduced"]),
            Fixed {
                contrast: Held::Fixed(Some(CONTRAST_WHITE)),
                still: Held::Fixed(true)
            }
        );
        assert_eq!(
            read(&["--mock", "--mock-contrast=none", "--mock-motion=full"]),
            Fixed {
                contrast: Held::Fixed(None),
                still: Held::Fixed(false)
            }
        );
        assert_eq!(read(&["--mock-contrast=black"]), Fixed::default());
        assert_eq!(
            read(&["--mock", "--mock-contrast=purple"]),
            Fixed::default()
        );
        assert_eq!(read(&["--mock"]), Fixed::default());
    }

    /// `--mock-told` says whether the notice before the setup was read, and
    /// nothing for another word or without the made-up service (ADR-0286).
    #[test]
    fn whether_the_notice_was_read_is_read_from_the_address() {
        let read = |arguments: &[&str]| {
            let arguments: Vec<String> = arguments.iter().map(|one| (*one).to_owned()).collect();
            told_from(&arguments)
        };
        assert_eq!(read(&["--mock", "--mock-told=yes"]), Some(true));
        assert_eq!(read(&["--mock", "--mock-told=no"]), Some(false));
        assert_eq!(read(&["--mock-told=yes"]), None);
        assert_eq!(read(&["--mock", "--mock-told=maybe"]), None);
        assert_eq!(read(&["--mock"]), None);
    }

    /// The factor `--mock-zoom` asks for, and none for what no window can
    /// have or without the made-up service.
    #[test]
    fn the_zoom_is_read_from_the_address() {
        let read = |arguments: &[&str]| {
            let arguments: Vec<String> = arguments.iter().map(|one| (*one).to_owned()).collect();
            zoom_from(&arguments)
        };
        assert_eq!(read(&["--mock", "--mock-zoom=1.5"]), Some(1.5));
        assert_eq!(read(&["--mock-zoom=1.5"]), None);
        assert_eq!(read(&["--mock", "--mock-zoom=150"]), None);
        assert_eq!(read(&["--mock", "--mock-zoom=wide"]), None);
        assert_eq!(read(&["--mock"]), None);
    }
}
