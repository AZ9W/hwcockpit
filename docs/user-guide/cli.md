Status: Draft | Updated: 2026-11-18

# The command line

`hwcockpit-cli.exe` in `C:\Program Files\HardwareCockpit` talks to the running service the way the window does, for scripts and for a look without the window. The installer does not put it on the `PATH`; call it with its full path, or open a terminal in that folder:

```
cd "C:\Program Files\HardwareCockpit"
.\hwcockpit-cli status
```

`hwcockpit-cli` without a command lists every command. The command words are English in every language; what the command line prints is German or English (see [Language](#language)).

<!-- Evidence: `scripts/build-installer.ps1` (Sidecar hwcockpit-cli); `crates/hwcockpit/src/main.rs` module doc, usage_lines, test the_help_shows_only_the_english_words; `crates/hwcockpit/src/words/tests.rs` test the_usage_names_the_same_commands_in_both_languages -->

## Language

The command line speaks the language HardwareCockpit speaks on your account: the one the window was set to under Settings, or - where nobody chose one there - the one chosen in the installer, or else the Windows display language (German where Windows is German, English otherwise). It only reads the window's setting and never changes it.

For a single call, or a script that reads the output, the environment variable `HWCOCKPIT_LANG` sets the language and wins over everything else:

```
set HWCOCKPIT_LANG=en
.\hwcockpit-cli status
```

or, in PowerShell, `$env:HWCOCKPIT_LANG = "en"`. It takes `de` or `en`; any other value is ignored and the language is chosen as above. Set in a profile, it stays in force until it is removed.

Scripts should rely on the exit codes rather than on the text, which differs by language. `version --plain` prints the same in every language.

The setting read is the one of the account the command line runs as: in a terminal started with "Run as administrator" under another administrator's account, it is that account's.

Numbers are written with a decimal point in both languages; dates follow the language (`15.01.2027, 08:00` in German, `15/01/2027, 08:00` in English), and temperatures are always in °C - the window's °C/°F setting does not apply here.

<!-- Evidence: `crates/hwcockpit/src/language.rs` at_start, chosen, tests the_variable_wins_over_the_window_the_installer_and_windows, a_variable_that_is_neither_de_nor_en_is_ignored, the_window_s_language_decides_without_the_variable, the_installer_s_language_decides_where_the_window_stored_none, the_display_language_decides_last, the_window_s_preferences_are_only_read; `crates/hwcockpit-platform/src/desktop/language.rs` account_language, preferences_file; `crates/hwcockpit/src/main.rs` main (words::speak), version_plain; `crates/hwcockpit/src/words.rs` reading, speech; `moment` in `crates/hwcockpit/src/words/de.rs` and `crates/hwcockpit/src/words/en.rs`; ADR-0240 -->

## Commands

The right a command needs is the same as for the matching action in the window (see [Rights and approval](rights-and-approval.md)).

| Command | What it does | Needs |
|---|---|---|
| `status` | The service's state | Read |
| `sensors` | Every reading, once | Read |
| `sensors refresh` | Detect the hardware again, as after waking | Operate |
| `watch` | Readings continuously, until Ctrl+C | Read |
| `config` | Print the configuration as JSON | Read |
| `config export <file>` | Write the configuration to a file | Read |
| `config check <file>` | Check whether a file would be accepted, without saving it | Read |
| `config import <file> [--accept-warnings]` | Take a file as the whole configuration, at once | Operate |
| `config reload` | Read the service's `config.json` again after editing it by hand | Manage |
| `config backups` | List the saved copies of the configuration, newest first; putting one back is the window's | Manage |
| `history export <file> [prefix]` | The recorded history as CSV, only sensors whose ID begins with the prefix | Read |
| `report [<file>]` | The service's hardware report | Operate |
| `report --detailed [--load] [--firmware] [--registers] [--seconds <N>] [<file>]` | A detailed report, measured for a minute, also without a running service | Administrator |
| `calibrate <output> [--tachometer <sensor>]` | Calibrate a fan and store the result; Ctrl+C cancels | Operate |
| `identify <output>` | Find out which speed sensor the fan is connected to | Operate |
| `prove <output> [--tachometer <sensor>]` | Prove on this machine that writing the output works; Ctrl+C cancels | Operate; Manage for the first proof of a chip, a device or a graphics card model on this computer |
| `consent <chip> [<output>]` | Agree to the first takeover of a chip behind an EC window; with an output, to the takeover of that output, which cannot be checked beforehand | Manage; Operate for a consent given before |
| `floor <output> pump off\|no-pump\|may-stand\|minimum <percent>\|stop <percent\|none>` | Change one limit of an output; see below | Operate; Manage to take a floor away or lower it |
| `external [list]` | The programs that deliver sensors of their own: the ones waiting and the ones allowed | Read |
| `external allow\|deny\|revoke <id>` | Allow what a program asks for, refuse it, or take the program's approval back. `deny` refuses a request that waits and nothing else: where none waits it says so and changes nothing, also for a program allowed. `revoke` takes the approval back and refuses a request still waiting with it, in one step | Operate |
| `full-speed` | Every fan at 100 %, without a saved state, in a run whose saved hardware state could not be read; no question first | Manage |
| `log-level [error\|warn\|info\|debug]` | Show or change how much the service logs | Read; Manage to change |
| `event-log [on\|off]` | Show or switch the Windows event log entries | Read; Manage to change |
| `embedded-controller [on\|off]` | Show or switch reading the embedded controller | Read; Manage to change |
| `smu-table [on\|off]` | Show or switch reading the processor's SMU table | Read; Manage to change |
| `asus-fans [on\|off]` | Show or switch reading the fans through the ASUS firmware | Read; Manage to change |
| `service stop\|start\|restart` | Stop, start or restart the service through Windows | Administrator |
| `service start-type automatic\|manual\|disabled` | How Windows starts the service | Administrator |
| `driver install` | Install the PawnIO setup that came with HardwareCockpit, then restart the service | Administrator |
| `window show\|hide` | Open the window, or close it to the notification area | – |
| `version [--plain]` | Versions and build | – |

Commands marked "Administrator" never ask for rights themselves: run them in a terminal started with "Run as administrator".

<!-- Evidence: `crates/hwcockpit/src/main.rs` usage_lines, main; `crates/hwcockpit-ipc/src/methods.rs` (rights per method), test every_method_asks_for_the_right_its_type_names in `crates/hwcockpitd/src/ipc.rs`; module docs of `crates/hwcockpit/src/service.rs`, `crates/hwcockpit/src/driver.rs`, `crates/hwcockpit/src/report.rs`, `crates/hwcockpit/src/log_level.rs`, `crates/hwcockpit/src/window.rs`, `crates/hwcockpit/src/external.rs`, `crates/hwcockpit/src/full_speed.rs`; `backups` in `crates/hwcockpit/src/config.rs`; `deny` and `revoke` (ADR-0270): `Decision` in `crates/hwcockpit/src/external.rs`, tests revoke_sends_one_decision_that_takes_everything_back, deny_refuses_a_request_only_and_says_a_request_gone_as_nothing_waiting, a_decision_needs_something_to_decide_and_the_right in `crates/hwcockpit/src/external/tests.rs` -->

`<output>` and `<sensor>` are IDs: an output of the mainboard's chip is named like `lpc/nct6791d/control/0`, a speed sensor like `lpc/nct6791d/fan/0`; `sensors` lists them.

<!-- Evidence: `crates/hwcockpitd/src/hardware.rs` (format of "{prefix}/control/{index}") -->

### Changing one limit of an output

`floor` changes one setting of one output and nothing else - exactly one of these:

| Change | What it sets |
|---|---|
| `pump off` | Takes the role **Pump** off; the output has no role afterwards. Another role is left alone. |
| `no-pump` | Confirms that no pump is connected to the header, so that it can be calibrated |
| `may-stand` | Allows the output to stand still at 0 % |
| `minimum <percent>` | The output's **Minimum**, 0 to 100 |
| `stop <percent\|none>` | The duty below which the output is stopped, 0 to 100, or none |

It reads the configuration, makes the one change and saves it against the revision it read; if someone else saved in between, nothing is saved and it ends with code 8 - run it again. A change the configuration already holds saves nothing. What takes away a fan's floor or lowers it - all of the above except a raised **Minimum** or **Stop**, or one on a fan that may stand still anyway - needs **Manage**: run it in a terminal started with "Run as administrator". The window runs this command itself, asking Windows once, when an account without **Manage** makes one of these changes (see [Rights and approval](rights-and-approval.md#the-three-rights)).

```
.\hwcockpit-cli floor lpc/nct6791d/control/0 may-stand
.\hwcockpit-cli floor lpc/nct6791d/control/3 minimum 50
```

<!-- Evidence: `crates/hwcockpit/src/floor.rs` parse, change_of, percent, changed, run, ending_of, tests each_change_of_the_closed_set_is_read, anything_outside_the_closed_set_is_refused, each_change_touches_only_its_own_field_of_its_own_output, each_refusal_ends_with_its_own_code; `crates/hwcockpit-config/src/floor.rs` FloorChange::applied, FloorTaken, tests each_change_touches_only_its_own_field, what_takes_a_floor_away_is_judged_per_field; `crates/hwcockpitd/src/ipc/handlers/config.rs` ManageOnly; `crates/hwcockpit-ui/src/control.rs` change_floor -->

### Taking over a chip and proving it

`consent <chip>` agrees to the first takeover of a chip behind an EC window, and `prove <output>` runs a proof run and follows it to its end. `consent <chip> <output>` agrees to the takeover of one output of a chip not yet proven on this computer that cannot be checked beforehand - a pump, or a header without a speed signal; `status` lists such outputs under "Wartet", and until one of these two has happened - the consent, or a proof run on another fan output of that chip - the mainboard keeps them. A new consent and the first proof run of a chip, a device or a graphics card model on this computer need **Manage**: run them in a terminal started with "Run as administrator", or they end with code 7. A consent given before, and a proof run of what has been proven here already, need only **Operate**. The window runs these commands itself, asking Windows once, when an account without **Manage** presses **Take over** or **Start proof run**, and follows the run in its dialog (see [Rights and approval](rights-and-approval.md#the-three-rights)).

<!-- Evidence: `crates/hwcockpit/src/consent.rs` parse, give, tests a_consent_refused_for_the_right_to_manage_ends_with_its_own_code, a_consent_to_one_output_takes_the_right_to_manage_as_a_chip_s, a_chip_is_all_it_takes_and_an_output_is_named_after_it; `crates/hwcockpit/src/main.rs` the line "Wartet" for `uncheckable`; `crates/hwcockpit-engine/src/plan.rs` uncheckable; `crates/hwcockpit/src/prove.rs` prove, test a_first_run_refused_for_the_right_to_manage_ends_with_its_own_code; `crates/hwcockpitd/src/ipc/handlers/controls.rs` consented; `crates/hwcockpitd/src/ipc/handlers/calibration.rs` proves_anew; `crates/hwcockpit-ui/src/control.rs` consent, prove, consent_arguments, prove_arguments -->




## Exit codes

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | Failed |
| 2 | Wrong usage |
| 3 | The service cannot be reached |
| 4 | The computer has to be restarted (only `driver install`) |
| 5 | The driver's setup beside the command line is not the one that came with HardwareCockpit and was not started; installing HardwareCockpit again puts the right one back (only `driver install`) |
| 6 | The service ended again at once because another run of the service already controls the fans, such as one started with `--console`; end that one first (`service start`, `service restart`, and `driver install`, which restarts the service) |
| 7 | The service refused for a right the session lacks - **Manage** where `floor` takes a floor away, for a new `consent`, and for the first `prove` of a chip, a device or a graphics card model on this computer (`floor`, `consent`, `prove`) |
| 8 | Someone else saved the configuration between reading and saving; nothing was saved (only `floor`) |
| 9 | The service has no output of that ID (only `floor`) |
| 10 | The service refused the value - a stop above the start, a pump allowed to stand still, or a change that brings a warning; nothing was saved (only `floor`) |

<!-- Evidence: `crates/hwcockpit-ipc/src/exit_code.rs` OK, FAILED, MISUSE, UNREACHABLE, REBOOT, SETUP_ALTERED, SERVICE_HELD, UNAUTHORIZED, CONFLICT, UNKNOWN_OUTPUT, INVALID; `crates/hwcockpit/src/floor.rs` ending_of; `crates/hwcockpit/src/consent.rs` give, wants_manage, test a_consent_refused_for_the_right_to_manage_ends_with_its_own_code; `crates/hwcockpit/src/prove.rs` prove, test a_first_run_refused_for_the_right_to_manage_ends_with_its_own_code; `crates/hwcockpit/src/driver.rs` install_with, test a_setup_that_is_not_the_pinned_one_is_not_started; `crates/hwcockpit/src/service.rs` ended_code, test a_service_turned_away_by_another_run_is_said_so; `crates/hwcockpit/src/main.rs` usage_lines -->

## The service's own options

`hwcockpit-service.exe` is the service. Run from an administrator terminal, it also has options for diagnostics; see [Troubleshooting](troubleshooting.md#reports).

| Option | What it does |
|---|---|
| `--console` | Run in the console instead of as a service – stop the service first. Ctrl+C stops it the way a service stop would. |
| `--diagnose` | Read the hardware once and write a report file, without regulating anything |
| `--diagnose --measure` | A detailed report, measured over a minute |
| `--rehearse` | Walk through a calibration, a sleep and a stall on a simulated fan, then end; touches no real fan |

<!-- Evidence: `crates/hwcockpitd/src/main.rs` run_in_console, rehearse_a_suspend, rehearse_a_stall, tests rehearsing_is_where_the_simulator_lives, a_rehearsal_drives_the_simulator_and_nothing_else_does; `crates/hwcockpitd/src/diagnose.rs` run; `crates/hwcockpitd/src/measure.rs` USAGE -->
