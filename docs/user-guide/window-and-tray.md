Status: Draft | Updated: 2026-11-22

# The window and the notification area

The window shows what the service measures and decides; closing it changes nothing about the fans. The service regulates whether the window is open or not, and whether anyone is signed in.

## Pages

The side bar groups the pages:

| Group | Pages |
|---|---|
| Monitor | **Overview**, **Sensors**, **Events** |
| Hardware | **Processor**, **Graphics**, and **Memory**, **Drives**, **Network** and **Battery** where the machine has them |
| Regulate | **Profiles & curves**, **Outputs** |
| System | **Service**, **Log**, **Settings**, **Info** |

A machine with more than one graphics unit gets one numbered page for each. Without a connection to the service, the hardware pages do not appear and the window shows why (see [Troubleshooting](troubleshooting.md)).

<!-- Evidence: `crates/hwcockpit-ui/src/shell/sidebar.rs` -->

The pictures in this guide are drawn from a made-up machine (`scripts/guide-screenshots.ps1`); its fans carry the German names it was given.

<!-- Evidence: `crates/hwcockpit-ui/src/pictures/guide.rs` module doc; `crates/hwcockpit-ui/src/mock/config.rs` -->

### Overview

The state of the machine at a glance: the warmest reading, the battery where there is one, every output HardwareCockpit drives with its curve, the active profile, the mainboard's readings, a card each for processor, graphics, memory and drives, and one for the network. Each card's name has the symbol of its part before it, the one its page has in the side bar; the cards on the pages of the hardware carry it as well, and a card of one kind of reading – the processor's temperatures, a graphics card's fans – the symbol of that kind.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/overview/head.rs` glyph; `crates/hwcockpit-ui/src/shell/route.rs` Page::glyph; `crates/hwcockpit-ui/src/pages/card_glyphs.rs` tests every_card_of_the_overview_carries_its_glyph_before_its_name, the_processor_s_cards_carry_the_device_s_glyph_and_the_kinds, the_graphics_unit_s_cards_carry_the_device_s_glyph_and_the_kinds -->

On a machine with a battery, the battery stands right after the warmest reading: how full it is, large and with a bar under it, what it is doing – **Critical** after it where Windows says so – and the time left while it runs on battery. With two batteries each has a line of its own with what it is doing. **BATTERY** over it opens the **Battery** page, where the rate, the capacity and the charge cycles are; the battery has no card of its own on the overview. It stands beside the warmest reading where there is room for it, and under it where beside it the cards of your outputs would stand fewer to a row or the band's parts would not fit; in a narrow window it stands under the warmest reading as well.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/overview/state/battery.rs`; `crates/hwcockpit-ui/src/pages/overview/state.rs` Part::Battery, lay, beside_fits; `crates/hwcockpit-ui/src/pages/overview/hero.rs` show_name, Extra; tests in `crates/hwcockpit-ui/src/testing/sweeps/overview.rs` the_battery_follows_the_warmest_reading_and_a_desktop_has_none, a_notebook_without_outputs_keeps_the_battery_beside_the_warmest_reading, with_four_outputs_the_battery_stands_under_the_warmest_reading_and_the_band_keeps_its_height, at_900_with_alarms_waiting_the_battery_stands_under_and_nothing_runs_past_its_part, the_battery_s_part_says_its_level_with_a_bar_its_state_and_its_time_left_only_while_discharging, several_batteries_stand_a_line_each_with_their_state_and_no_large_figure, the_label_akku_leads_to_the_battery_s_page_by_the_pointer_and_the_keyboard, on_a_narrow_page_the_battery_s_part_stands_under_the_warmest_reading, the_battery_has_no_card_and_the_cards_left_share_their_rows_as_before -->

An output in trouble – its curve's sensor fails, another program writes to it, HardwareCockpit gave it up after its writes kept failing, or the emergency rule has no reading – has a card of its own before the others: who drives it now, why, and its alarm with **Acknowledge**. A press on the card opens its row on the **Outputs** page. An output you left to the BIOS on purpose gets no card.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/overview/trouble.rs` TROUBLE, troubled_of, who_of; `crates/hwcockpit-ui/src/pages/overview/state/trouble_card.rs`; `crates/hwcockpit-ui/src/pages/overview/pressed.rs` tests draws_a_card_for_each_output_in_trouble_and_none_for_one_left_to_its_board_by_choice, acknowledges_that_alarm_with_quittieren_on_the_card, leads_to_the_control_page_with_that_output_s_row_opened -->

A drive's card shows how full the drive is as a ring with a row per part, and under the rows its temperature – with the warning threshold the drive names for itself and a thin bar up to it, where the drive names one. Beside the ring in a wide window, under it in a narrower one, it shows **Life** – how much of its rated life the drive has left, with its spare blocks – where the drive counts its wear, and **Activity** – how busy it is, what it reads and writes per second, and the last hour – for every drive the service counts, a USB stick as well. A drive without a temperature sensor, such as a USB stick, has no temperature line; a dash means the sensor is there and has no reading right now. A card reader with no card in it has no card on the overview; it appears as soon as a card is in, and the **Drives** page lists the reader either way.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/overview/drives.rs` warmth, threshold_bar, Columns, SECOND_FROM, carded; `crates/hwcockpit-ui/src/pages/overview/drives/column.rs` life_of, LifeBlock, ActivityBlock; tests in `crates/hwcockpit-ui/src/pages/overview/drives.rs` a_drive_that_counts_its_wear_has_the_life_block_and_a_stick_none, the_activity_says_each_rate_only_where_the_frame_has_one, the_temperature_names_the_drive_s_warning_threshold_with_a_bar_to_it, the_temperature_is_left_out_without_a_sensor_and_a_dash_without_a_reading, the_second_column_stands_beside_the_rows_in_a_wide_card_and_under_them_in_a_narrow_one; `crates/hwcockpit-ui/src/pages/overview/pressed.rs` an_empty_reader_has_no_card_on_the_overview_and_one_with_a_card_has -->

The network card has a line for each connected interface: its name, what sort of connection it is and how fast its link is – both directions where they differ, nothing where the driver does not say. A Wi-Fi connection also shows its Wi-Fi standard, its channel and its signal in dBm; a standard Windows withholds while location is off is left out. Under that what the interface receives and sends right now, what it has received and sent since the interface started, and the last hour of both directions – received as a solid line, sent as a dashed one – beside it in a wide window and under it in a narrower one. Interfaces nothing is plugged into are named together in the card's last line, **Not connected: …**; the **Network** page keeps a card for each of them.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/overview/network.rs` links_of, tags_of, lay, tests the_medium_and_the_link_speed_stand_beside_the_name_and_a_speed_not_named_is_left_out, a_wireless_connection_shows_its_standard_channel_and_signal_and_leaves_out_what_is_withheld, the_amounts_stand_in_one_line_and_say_since_when, the_hour_stands_beside_the_line_in_a_wide_card_and_under_it_in_a_narrow_one, the_interfaces_nothing_is_plugged_into_are_named_in_one_line_at_the_foot; `crates/hwcockpit-ui/src/pages/overview/network/column.rs` hours_of, Column; `crates/hwcockpit-ui/src/pages/overview/pressed.rs` an_interface_moves_between_its_own_line_and_the_foot_line_as_it_connects; `crates/hwcockpit-ui/src/words/en.rs` network_carried_both, network_off_named; `crates/hwcockpit-hw/src/network.rs` module doc (the counters since the interface started) -->

![The overview](images/overview.png)

### Sensors

Every reading the service has, grouped by the hardware it comes from. A device's name has a symbol before it – a part with a page of its own the one its page has in the side bar, the board's sensor chip a circuit board –, and so has each kind of reading: temperature, speed, voltage, current, flow and the others. Your favourites stand first, under a star. In the tree, the readings of a kind begin right under the kind's name, and your favourites right under "Favourites".

<!-- Evidence: `crates/hwcockpit-ui/src/pages/sensors/glyphs.rs` of_device, of_kind, FAVOURITES, tests each_device_class_has_the_glyph_of_its_page, a_hardware_page_s_device_has_the_side_bar_s_glyph, every_kind_the_switches_name_has_a_glyph_of_its_own, a_chip_on_the_board_has_the_board_and_not_the_processor_s_glyph; `crates/hwcockpit-ui/src/pages/sensors/cases.rs` the_tree_draws_a_device_s_glyph_and_a_kind_s_before_their_names, the_favourites_group_draws_the_outlined_star_before_its_name, the_current_and_the_flow_draw_the_plug_and_the_drop_and_a_board_s_chip_the_board, in_the_tree_a_kind_s_sensors_begin_where_the_kind_s_name_begins, in_the_tree_the_favourites_begin_where_the_favourites_name_begins; `crates/hwcockpit-ui/src/pages/sensors/tree_grid.rs` sensor_indent -->

![The sensors page](images/sensors.png)

### Events

What the service noticed and when – emergencies, alarms, outputs handed back, changes of the configuration.

Over that list, **What is open now**: the emergency, the alarms as the list under the light shows them, and what the service misses right now. It says **Nothing to report.** only when nothing at all is open.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/events.rs` now_card, Open, tests in its module open_now; `crates/hwcockpit-ui/src/words/en.rs` events_now -->

![The events page](images/events.png)

### Processor, Graphics, Memory, Drives, Network, Battery

One page for each part of the machine, with its readings and the last hour as charts.

On the **Network** page, what each direction has transferred counts since the interface started, not since HardwareCockpit or the computer did, and says so under its reading.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/network.rs` heroes_of, test says_since_when_an_amount_counts_and_keeps_the_quiet_card; `crates/hwcockpit-ui/src/words/en.rs` network_carried, network_since; `crates/hwcockpit-hw/src/network.rs` module doc -->

![The processor page](images/processor.png)

![The graphics page](images/graphics.png)

![The memory page](images/memory.png)

![The drives page](images/drives.png)

![The network page](images/network.png)

![The battery page of a notebook](images/battery.png)

### Profiles & curves

The profiles as tabs, the profile's curves as cards on the left with your custom sensors under them, and beside them the editor of the selected curve: its graph, its points, and under them the outputs it drives and its settings, each section opened and closed by its heading. In a narrow window the cards stand above the editor. See [Fan control](fan-control.md#curves).

<!-- Evidence (ADR-0275): `crates/hwcockpit-ui/src/pages/curve_editor.rs` areas, tests the_editor_stands_beside_the_cards_and_its_settings_under_its_table, below_900_px_of_page_the_cards_stand_over_the_editor -->

![The profiles and curves page](images/profiles-and-curves.png)

### Outputs

The signal path – which sensor feeds which curve, which curve drives which output – and below it every output with its mode, duty, speed and last hour. See [Fan control](fan-control.md#what-you-can-set-per-output).

![The outputs page](images/outputs.png)

### Service

Whether the service runs, how Windows starts it, what it controls, how much it logs and whether it writes to the Windows event log, and its recent log lines.

![The service page](images/service.png)

### Log

The service's recent log, filtered by level and by where a line comes from.

![The log page](images/log.png)

### Settings

Language, zoom, units, theme and starting with Windows, the emergency rule, approved accounts, programs with sensors of their own, notifications, backups and the hardware report.

![The settings page](images/settings.png)

### Info

The versions of window, service and command line, the driver and its modules, and where HardwareCockpit keeps its files.

![The info page](images/info.png)

<!-- Evidence: the pages under `crates/hwcockpit-ui/src/pages/` (overview, sensors, events, processor, graphics, memory, storage, network, battery, curve-editor, control, service, logs, settings, info); `crates/hwcockpit-ui/src/pictures/guide.rs` -->


The header's status light sums up the state: **No connection**, **Emergency**, **BIOS controls all outputs**, open alarms, **Limited**, **Readings only**, or how many outputs HardwareCockpit controls (see [Troubleshooting](troubleshooting.md#no-fan-is-controlled)). It is red for an emergency and for an urgent alarm nobody has acknowledged yet, and amber for any other alarm, for a limited state and while there is no connection.

<!-- Evidence: `crates/hwcockpit-ui/src/shell/light.rs` light_of and its tests, shows_the_highest_open_priority, says_there_is_no_connection_and_reads_nothing_left_from_before_it -->

The status bar at the foot of the window says what the control loop does in the light's colour – green only when all is well, **Emergency** during an emergency. Without a connection to the service it shows the profile last known, marked **(last known)**.

<!-- Evidence: `crates/hwcockpit-ui/src/shell/status_bar.rs` doing, doing_ink, in_force, tests the_regulation_says_the_emergency_in_the_colour_of_alarm, the_regulation_keeps_the_count_in_the_light_s_colour, the_profile_is_the_last_known_without_a_connection; `crates/hwcockpit-ui/src/words/en.rs` profile_last_known -->

During an emergency a band over every page says what happened, what to do, and under that what tripped it: the sensor, its temperature, the rule's threshold and since when – for example *CPU Package 107 °C ≥ 105 °C · since 09:05:12* –, as far as the window knows them.

<!-- Evidence: `crates/hwcockpit-ui/src/shell/alarm.rs`; `crates/hwcockpit-ui/src/emergency.rs` tripped and the tests in its module tripped -->


## Keyboard

| Keys | Does |
|---|---|
| Ctrl+K | **Command palette**: go to a page, a sensor or a command; start with `>` for commands only, `@` for sensors only |
| Ctrl+J | **Log strip**: the service's log at the bottom of the window |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Zoom in, out, back to 100 % (25 % to 500 %) |
| Ctrl+S, Ctrl+Z, Ctrl+Y | On **Profiles & curves**: apply the draft, undo, redo |
| Alt+Space | Windows' window menu: move, size, minimise, maximise, close – a right click on a free part of the header opens it too |

While the zoom is not 100 %, the status bar shows it.

![The command palette](images/command-palette.png)

![The log strip under the overview](images/log-strip.png)

<!-- Evidence: `crates/hwcockpit-ui/src/words/en.rs` palette_keys, log_strip_key, zoom_in_key, zoom_out_key, zoom_reset_key, apply_tip, undo_tip, redo_tip; `crates/hwcockpit-ui/src/shell/command_palette.rs`; `crates/hwcockpit-ui/src/shell/zoom.rs` STEPS; `crates/hwcockpit-ui/src/shell/status_zoom.rs`; `crates/hwcockpit-ui/src/pages/curve_editor.rs` apply_now, tests stores_with_ctrl_s_as_the_button_does, takes_ctrl_z_back_and_ctrl_y_or_ctrl_shift_z_forward; `crates/hwcockpit-ui/src/shell/keys.rs` window_menu; `crates/hwcockpit-ui/src/shell/header.rs` title_bar, test a_right_click_on_the_bar_and_alt_space_open_the_window_menu -->

## The window's place

HardwareCockpit opens where you left it, at the size you left it – also after you sign out or restart, because it notes the place a second after you move the window or change its size, not only when you close it. It can be made as small as half of a 1920 × 1080 screen at 150 %, so Windows+Left and Windows+Right put it into one half.

<!-- Evidence: `crates/hwcockpit-ui/src/app.rs` Settling, remember_settled, LEAST_SIZE, tests the_place_is_written_a_moment_after_the_window_stood_still; `crates/hwcockpit-ui/src/preferences.rs` is_reachable -->

## Appearance

On the settings page:

- **Language**: Deutsch or English. Until you choose, the window follows the language chosen in the installer, and otherwise Windows' display language: German if that is German, English for any other.
- **Temperature in**: °C or °F.
- The theme: light, dark, or following Windows.

<!-- Evidence: `crates/hwcockpit-ui/src/words/locale.rs` wanted_language, Unit, tests the_display_language_is_followed_where_nothing_is_stored, the_unit_is_fahrenheit_where_a_stored_word_says_so; `crates/hwcockpit-ui/src/preferences.rs` adopt_installer_language; `crates/hwcockpit-ui/src/words/en.rs` appearance_language, appearance_unit -->

## The notification area

Closing the window keeps HardwareCockpit in the notification area; the first time, a notice says so. Only **Quit** in its menu, or **Quit HardwareCockpit** in the command palette, ends it; the service goes on controlling the fans. Starting HardwareCockpit again while it runs brings up the window that is already there.

Closing the window with changes on **Profiles & curves** not applied asks first: **Apply and close** applies them - after whatever applying asks - and then closes, **Close without saving** drops them, **Keep editing** goes back to them.

Quitting with such changes asks the same first, and brings the window to the front for it: **Apply and quit** applies them and then quits, **Quit without saving** drops them and quits, **Keep editing** quits nothing and goes back to them.

<!-- Evidence: `crates/hwcockpit-ui/src/app.rs` close_asked, after_close, quit_asked, quit; `crates/hwcockpit-ui/src/tray.rs` hint_due, test the_hint_comes_on_a_person_s_first_close_only; `crates/hwcockpit-platform/src/instance.rs` test a_second_start_fetches_the_first; `crates/hwcockpit-ui/src/shell/command_palette.rs` test quit_ends_the_program_as_the_tray_does; `crates/hwcockpit-ui/src/shell/closing.rs` tests applying_stores_asks_after_the_store_and_closes_once_it_is_kept, staying_keeps_the_window_and_leads_to_the_editor, quitting_from_the_palette_ends_the_program_once_on_discarding, quitting_from_the_tray_over_a_draft_asks_first_and_ends_on_discarding, applying_from_the_tray_s_question_ends_the_program_once_the_store_is_kept, staying_quits_nothing_and_leads_to_the_editor; `crates/hwcockpit-ui/src/words/en.rs` close_apply, close_discard, close_keep_editing, quit_app, quit_apply, quit_discard -->

The icon changes colour with the state – normal, warning, emergency, or no connection to the service – and its tooltip names the state, the warmest sensor and the busiest fan. A left click opens the window; a right click opens the menu:

- **Open**
- **Profile** – switch the active profile (with at least two profiles and the right **Operate**)
- **Everything to the BIOS** / **Resume control** (with the right **Operate**)
- **Start with Windows**
- **Quit**

<!-- Evidence: `crates/hwcockpit-ui/src/tray.rs` Tray::build, Tray::show, WARNING_ICON, EMERGENCY_ICON, DISCONNECTED_ICON, tests it_shows_the_warmest_sensor_and_the_busiest_fan, the_submenu_is_closed_without_the_right_or_a_choice, every_state_image_is_an_icon_of_the_tray_s_size; `crates/hwcockpit-ui/src/watch.rs` test the_tray_is_told_what_changed_and_nothing_twice; `crates/hwcockpit-ui/src/words/en.rs` HOST -->

**Everything to the BIOS** and **Resume control** act at once, without a question, as they do in the window. A Windows notification then says what happened: **Every output with the BIOS**, with the way back – right-click the icon › **Resume control** –, or **Control resumed**. If it did not work, the notification says so and why: the right **Operate** is missing, the service cannot be reached or did not answer; for anything else it says where the log is.

<!-- Evidence: `crates/hwcockpit-ui/src/app.rs` hand_over, tell_handed, test the_tray_s_hand_over_says_its_receipt_and_its_failure; `crates/hwcockpit-ui/src/tray.rs` handed_notice, test the_hand_over_s_notice_is_the_receipt_or_the_failure_and_why; `crates/hwcockpit-ui/src/words/en.rs` HOST (handed) -->

**Start with Windows** starts HardwareCockpit in the notification area when you sign in, without a window, for your account only. If you switched HardwareCockpit off in Windows' list of startup apps – in the Task Manager or in Windows' settings –, the box is off, and on the settings page a line under it says so; ticking it switches HardwareCockpit on there again. An entry left by a HardwareCockpit installed in another place shows as off too, and ticking the box replaces it with this one.

<!-- Evidence: `crates/hwcockpit-ui/src/control.rs` Autostart, autostart_of, set_autostart, MINIMIZED, test autostart_is_on_only_where_windows_starts_this_program; `crates/hwcockpit-ui/src/app.rs` choose (Choice::Autostart); `crates/hwcockpit-platform/src/desktop/autostart.rs` RUN_KEY, APPROVED_KEY, approved, approve; `crates/hwcockpit-ui/src/pages/settings/cases.rs` test an_entry_switched_off_in_windows_is_shown_off_and_said_under_the_box; `crates/hwcockpit-ui/src/words/en.rs` autostart_switched_off -->

## Windows notifications

The window, while it runs, tells Windows about:

- an emergency, once when it begins;
- an urgent alarm – a pump or the processor fan has stopped, the emergency rule has no reading, an output cannot be controlled any more, or the saved hardware state could not be read;
- the service being unreachable for more than ten seconds.

Both switches on the settings page, **On an emergency or an urgent alarm** and **When the service cannot be reached**, are on by default. They do not cover what **Everything to the BIOS** or **Resume control** from the notification area came to: that notification answers your own click, and comes whatever the switches say. Windows' own notification settings still apply to it.

<!-- Evidence: `crates/hwcockpit-ui/src/notify.rs` LOST_AFTER, tests an_emergency_is_told_once_when_it_takes_hold, the_lost_service_is_told_after_ten_seconds_and_once, each_occasion_goes_out_behind_its_switch_with_its_title; `crates/hwcockpit-ui/src/watch.rs` test an_emergency_and_a_high_alarm_are_each_told_once; `crates/hwcockpit-ui/src/preferences.rs` test the_notifications_are_on_by_default; `crates/hwcockpit-ui/src/words/en.rs` notify_emergency, notify_service_lost; `crates/hwcockpit-ui/src/standing.rs` Urgent; `crates/hwcockpit-ui/src/app.rs` tell_handed (reads no switch) -->

The notifications of an emergency and of an urgent alarm make a sound – Windows' default notification sound – and stay on screen longer, so that they are noticed when you are not looking. The one about the service stays silent and short, and so do the notifications that answer your own click. Windows' settings for HardwareCockpit's notifications and sounds, and do not disturb, still decide what you hear.

<!-- Evidence: `crates/hwcockpit-ui/src/notify.rs` Occasion::urgency, module doc, section "Heard, or not", test each_occasion_is_heard_or_not_and_carries_where_a_press_leads; `crates/hwcockpit-platform/src/desktop/toast.rs` content, tests an_urgent_toast_is_long_and_heard, a_quiet_toast_is_short_and_silent_and_says_what_a_press_asks -->

Clicking the notification of an emergency or an urgent alarm opens the window with the list of alarms under the light in the header open, where you can see what happened and acknowledge it; once no alarm is open any more, it opens the **Events** page instead. Clicking the one about the service opens the **Events** page.

<!-- Evidence: `crates/hwcockpit-ui/src/shell/state.rs` notification_pressed, open_asked_alarms, test a_pressed_notification_leads_to_the_events_page; `crates/hwcockpit-ui/src/shell/header.rs` tests a_pressed_notification_opens_the_alarm_list_while_an_alarm_is_open, a_window_opened_by_a_press_comes_up_with_the_alarm_list_open, a_pressed_notification_leads_to_the_events_page_once_no_alarm_is_open; `crates/hwcockpit-ui/src/app.rs` UserEvent::Pressed -->

That holds while the notification is on screen. In an installed HardwareCockpit, a notification clicked later in Windows' notification centre is meant to do the same, starting HardwareCockpit where it is not running – but that has not been tried on an installed HardwareCockpit yet.

<!-- Evidence: `crates/hwcockpit-platform/src/desktop/activator.rs` module doc, receive, test a_press_hands_back_what_the_toast_carried; `crates/hwcockpit-ui/src/window.rs` activated, hand_over; `crates/hwcockpit-platform/src/instance.rs` test a_press_in_the_notification_centre_reaches_the_instance_by_where_it_leads; `crates/hwcockpit-ui/windows/installer.nsi` RegisterActivator; `crates/hwcockpit-ui/windows/shortcut.nsh` NameShortcut -->
