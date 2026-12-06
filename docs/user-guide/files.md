Status: Draft | Updated: 2026-11-16

# Files and folders

HardwareCockpit keeps the service's files in one place for the whole machine and the window's files in the profile of each account that uses it. The window names the configuration, the log folder and its own settings file on the info page, under **Configuration**, **Log files** and **Window settings**.

<!-- Evidence: `crates/hwcockpit-ui/src/words/en.rs` info_config_file, info_log_folder, info_ui_file -->

![The info page, with the files at the bottom right](images/info.png)

## The service's folder: `C:\ProgramData\HardwareCockpit`

| Path | What it holds | Who may read it |
|---|---|---|
| `config.json` | The configuration: profiles, curves, outputs, the emergency rule, the settings | Administrators |
| `backups\` | Earlier versions of `config.json` | Administrators |
| `logs\` | The service's log, one file a day | Everyone |
| `audit\` | Who changed what, one file a day | Administrators |
| `config.v<N>.json` | The last configuration of an older format, kept when a newer version changed the format | Administrators |
| `state\` | The restore file: the fan chip's original state; the proofs passed here; which drive, network adapter and graphics card holds which number, and the mainboard's name (`places.json`) | Administrators |

Everyone may open the folder and see what is in it, so that `logs\` can be found, but only administrators may open the configuration and its copies: they name the accounts allowed to operate and the accounts of programs that deliver sensors. To read the configuration without administrator rights, use the window or `hwcockpit-cli config export <file>`; files written by an earlier version become administrators-only at the next start of the service.

<!-- Evidence: `crates/hwcockpitd/src/folders.rs` ROOT, FOLDERS, test the_configuration_and_its_copies_are_kept_from_other_readers_and_the_log_is_not; `crates/hwcockpit-platform/src/folder.rs` access_list (Readers::Listing), set, tests the_data_directory_lets_users_list_it_and_hands_them_nothing_down, what_is_made_in_the_data_directory_is_not_the_users_to_read, a_file_already_there_takes_the_list_its_folder_is_set_to (ADR-0265) -->

Only the service and administrators may change anything else in the folder. A sub-folder that another account created is moved aside as `<name>.untrusted-<number>-<code>` and made again, so that nobody can plant a file for the service to read. Where the service cannot make the folder its own at all, it shows only readings and reads nothing from it: no configuration and no saved fan state.

<!-- Evidence: `crates/hwcockpit-platform/src/lib.rs` data_dir, test the_data_directory_sits_under_program_data; `crates/hwcockpitd/src/folders.rs` FOLDERS, prepare_at, move_aside, tests a_fresh_data_directory_is_made_with_its_folders_and_a_place_for_the_log, the_audit_is_kept_from_other_readers, a_folder_another_account_made_is_moved_aside_with_what_is_in_it; `crates/hwcockpit-platform/src/folder.rs` access_list, tests the_state_is_for_the_service_and_the_administrators_only -->

### The configuration

`config.json` is a JSON file of at most 1 MiB. Change it through the window or the command line rather than by hand: the service checks every change before it takes it, and writes the file whole, through a temporary `config.json.new`, so that a power cut cannot leave half a file.

Without a `config.json`, the service starts from the defaults and regulates nothing – every fan stays with the BIOS.

If the file cannot be read – damaged, or edited into something the service does not accept – the service never overwrites it. It drives no fan until the file is repaired or an earlier version is put back, and the window says so. After repairing the file by hand – in an editor started as administrator, the only kind that may open it – run `hwcockpit-cli config reload`.

<!-- Evidence: `crates/hwcockpitd/src/settings.rs` Store::at, SIZE_LIMIT, save, Sealed, tests a_machine_nobody_configured_starts_from_the_default, a_file_past_the_size_limit_is_refused_and_one_at_it_is_read, a_damaged_file_is_reported_rather_than_replaced -->

A file written by a newer HardwareCockpit version, in a format this version does not know, is not damaged and is not to be repaired: the window says **Configuration of a newer version**, with both formats. The service drives no fan from it either. When the newer version changed the format, the file as it was is kept as `config.v<N>.json`; it is listed first among the earlier versions, marked **before the change · format N**, and putting it back is the way back. What was changed after the newer version took over is not in it. Where there is no such copy, install the newer version again.

<!-- Evidence: `crates/hwcockpitd/src/settings.rs` Sealed::of, Store::keep_format, Store::way_back, tests a_file_of_a_newer_format_is_sealed_as_too_new, the_copy_of_the_older_format_is_the_way_back, the_copy_of_an_older_format_is_never_pruned; `crates/hwcockpit-ui/src/words/en.rs` config_too_new, config_too_new_why, backup_format -->

The numbers of drives, network adapters and graphics cards (`storage/0`, `gpu/nvidia/1`) are kept in `state\places.json`, not in the configuration: a drive that comes or goes changes no configuration and makes no earlier version. They do not travel with an export, so a reinstalled machine numbers its devices anew.

<!-- Evidence: `crates/hwcockpitd/src/places.rs`; `crates/hwcockpitd/src/control/places.rs` test a_new_drive_makes_no_revision_and_no_backup -->

### Earlier versions

Before every change, the service copies the previous `config.json` into `backups\` as `config-<number>.json`; the ten newest are kept. A copy dated later than now – made while the computer's clock was ahead – counts as the oldest: it is the first to go and the last in the list, so that once the clock is right again the copies made since are kept. On the settings page, **Restore earlier versions** → **Choose version…** lists them, and **Restore this version** puts one back. The file it replaces is set aside as `config.json.broken-<number>`, so nothing is lost, and where it could be read it is in the list of earlier versions as well. Restoring needs the right **Manage**.

<!-- Evidence: `crates/hwcockpitd/src/settings.rs` KEEP_BACKUPS, keep_a_copy_at, set_aside, Writable::restore, tests the_previous_state_is_kept_before_it_is_replaced, old_backups_are_thrown_away, the_copies_dated_ahead_go_before_the_ones_taken_since_the_clock_was_put_right, a_backup_dated_ahead_is_listed_last, a_restore_sets_the_file_aside_and_writes_the_copy, a_restore_over_a_readable_file_keeps_it_as_a_backup; `crates/hwcockpitd/src/ipc/handlers/config.rs` config.backups (Right::Manage); `crates/hwcockpit-ui/src/words/en.rs` backups_earlier, backups_earlier_button, backup_restore, needs_manage_backups -->

### Exporting and importing

Under **Back up the configuration** on the settings page, **Export…** saves the configuration to a file of your choice and **Import…** loads one. The file dialog runs in your own account, so the file can be anywhere you can write. An import is checked like any other change and needs the right **Operate**; after it, the window asks whether to keep it. An exported file names the mainboard it was exported on; importing it on another mainboard asks first, because a fan header there may be wired to the pump here. On the command line the same is `hwcockpit-cli config export <file>` and `hwcockpit-cli config import <file>` (see [The command line](cli.md)).

<!-- Evidence: `crates/hwcockpit-ui/src/files.rs` test an_exported_file_is_read_back; `crates/hwcockpit-ui/src/transfer.rs` export, import; `crates/hwcockpit-ui/src/control.rs` export_config, open_config; `crates/hwcockpit-platform/src/desktop/file_dialog.rs` save, open; `crates/hwcockpit/src/config.rs` parse, tests the_verbs_are_read, an_import_may_accept_its_warnings; `crates/hwcockpit-ui/src/words/en.rs` backup_section, export_button, import_button, import_kept -->

### The restore file

Before HardwareCockpit writes a fan chip for the first time, it saves the chip's original state in `state\restore.json`. Whatever ends the service – a normal stop, a crash, the third failure in a row – that file is how the fans get back to the BIOS. It is valid for one boot only: a file left from an earlier boot is set aside as `restore.json.stale-<number>` and not used, because a restart has already handed the chip back to the BIOS. A damaged file that was last changed before the computer started is set aside the same way, and the service's log says so. Do not delete or edit it.

<!-- Evidence: `crates/hwcockpitd/src/restore.rs` Store::open, set_aside, tests a_file_from_another_boot_is_not_used, a_file_from_an_earlier_boot_is_set_aside_and_the_run_starts_clean, a_damaged_file_from_before_the_boot_is_set_aside_and_one_from_this_boot_blocks -->

### Readings of your own

HardwareCockpit reads no files as sensors. A script or program of your own that measures something delivers its readings to the service instead, once it has been allowed (see [Rights and approval](rights-and-approval.md#programs-that-deliver-sensors-of-their-own)). A configuration from an earlier version whose curve follows a file sensor (`file/<name>`) still loads; the curve has no reading, and the window warns at it.

<!-- Evidence: `crates/hwcockpitd/src/folders.rs` FOLDERS; `crates/hwcockpit-config/src/validate.rs` file_sensor, test a_file_sensor_named_is_a_warning_and_nothing_more; `crates/hwcockpitd/src/settings.rs` test a_file_that_names_a_file_sensor_is_loaded_with_a_warning; `crates/hwcockpit-ui/src/words/issues.rs` english (file_sensor_gone) -->

## Logs

| Log | Where | Kept |
|---|---|---|
| The service | `C:\ProgramData\HardwareCockpit\logs\hwcockpitd.<date>.log` | 7 days |
| Changes and who made them | `C:\ProgramData\HardwareCockpit\audit\hwcockpitd-audit.<date>.log` | 7 days |
| The window | `%LOCALAPPDATA%\HardwareCockpit\logs\ui.<date>.log` | 7 days |
| The command line | `%LOCALAPPDATA%\HardwareCockpit\logs\cli.<date>.log` | 7 days |

The logs record warnings and errors by default; the command line's names a command that did not succeed, without its arguments, and an internal error of the program. **Log level** on the **Service** page raises the service's level to **Info** or **Verbose** (and back), which is worth doing before reproducing a problem; `hwcockpit-cli log-level` does the same on the command line. Changing it needs the right **Manage**, so Windows asks for administrator rights. A day's log stops taking detail after 50 MB and keeps only the important lines.

<!-- Evidence: `crates/hwcockpitd/src/logging.rs` FILES_KEPT, log_file, audit_file, LEVEL_VARIABLE, tests the_audit_has_a_file_of_its_own, a_full_day_keeps_the_important_lines_and_drops_the_detail; `crates/hwcockpit-platform/src/logsize.rs` DAY_LIMIT; `crates/hwcockpit-config/src/lib.rs` LogLevel; `crates/hwcockpit-platform/src/userlog.rs` directory, KEEP_FILES, DEFAULT_LEVEL, WINDOW, COMMAND_LINE, tests the_logs_live_under_local_app_data, a_warning_reaches_the_file_and_information_does_not, the_command_line_writes_a_file_of_its_own; `crates/hwcockpit/src/main.rs` log_the_end, report_panics, test a_command_that_failed_is_a_line_of_the_log; `crates/hwcockpit/src/log_level.rs`; `crates/hwcockpit-ui/src/pages/service/logging.rs`; `crates/hwcockpit-ui/src/words/en.rs` log_level -->

**Windows event log**, beside it on the **Service** page and off by default, additionally writes a fixed list of important events – such as the emergency rule taking over – to the Application log under the source `HardwareCockpit`. Switching it needs the right **Manage**. The events an administrator must be able to find in any case go there even while it is off – among them a crash's report, another program holding the bus while fans are taken over, and a second run of the service turned away because another one already controls the fans.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/service/logging.rs`; `crates/hwcockpit-config/src/lib.rs` event_log; `crates/hwcockpitd/src/eventlog.rs` ALWAYS, test the_list_holds_every_occasion_there_is; `crates/hwcockpit-ui/src/words/en.rs` event_log, event_log_default, event_log_hint; `crates/hwcockpit/src/words/de.rs` and `crates/hwcockpit/src/words/en.rs` EVENT_LOG_ALWAYS -->

## History

The readings behind the charts are kept in the service's memory only, and are gone when the service stops. They reach back 60 minutes by default; of a longer history, the last hour keeps every reading and anything older one summary per minute. Nothing of it is written to disk. To keep it, export it: `hwcockpit-cli history export <file>` writes a CSV file.

<!-- Evidence: `crates/hwcockpitd/src/history.rs` module doc, FINE_MINUTES; `crates/hwcockpit-config/src/lib.rs` history_minutes; `crates/hwcockpit/src/history.rs` -->

## The window's files

Every account that opens the window has its own:

- `%APPDATA%\HardwareCockpit\ui.json` – window position, theme, language and the like.
- `%LOCALAPPDATA%\HardwareCockpit\logs\` – the window's log and the command line's. Beside them, `ui.panicked` or `ui.undrawn` where the window had an internal error or could not be drawn at all; the window says so once at its next start and then removes the file.

<!-- Evidence: `crates/hwcockpit-ui/src/preferences.rs` path, test preferences_survive_the_round_trip; `crates/hwcockpit-platform/src/userlog.rs` directory; `crates/hwcockpit-ui/src/last_run.rs` Mishap, record, say, tests what_the_last_run_left_is_said_once_at_the_next_start, what_could_not_be_said_is_kept_for_the_start_after -->

## Replacing a driver module

The PawnIO modules HardwareCockpit uses are built into the service and checked against their known digest. A file `modules\<name>.bin` beside the service in `C:\Program Files\HardwareCockpit` takes precedence over the built-in one, for example a newer official release. PawnIO itself only loads modules signed by its author.

<!-- Evidence: `crates/hwcockpit-hw/src/modules.rs` Module::resolve, override_path, tests override_path_sits_next_to_the_program, resolve_uses_the_embedded_blob_when_no_replacement_exists; `crates/hwcockpit-hw/src/pawnio.rs` test the_driver_refuses_a_module_whose_prefix_was_changed -->
