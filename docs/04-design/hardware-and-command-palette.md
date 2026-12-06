Status: Draft | Updated: 2026-11-14

# Hardware pages, side bar and command palette

Proposal for three things:

- a page of its own per device, the processor first;
- a side bar that leads to them;
- a command palette with Ctrl+K.

Drawn in `mockups/hardware-navigation.html`, with three switchable variants and an AMD and an Intel example. The window is drawn with egui (ADR-0218), and its components with behaviour are its own (`crates/hwcockpit-ui/src/components/`, the palette in `crates/hwcockpit-ui/src/shell/command_palette.rs`).

## 1. Starting point

- **The side bar is already planned.** `information-architecture.md`, section 2, provides for a narrow left bar with the groups "Überwachen" ("Monitor"), "Regeln" ("Control") and "System". The drafts draw it (`dashboard-a-control-room.html`, `sensor-explorer.html` and others).
- **Three tabs were implemented:** "Übersicht" ("Overview"), "Kurven" ("Curves"), "Einstellungen" ("Settings"). Since 2026-09-22 the side bar replaces them (`crates/hwcockpit-ui/src/shell/sidebar.rs`, `crates/hwcockpit-ui/src/shell/route.rs`).
- **Pages per device do not exist yet.** What the service knows about the processor (ADR-0020) has so far only reached the user interface as the sensor `cpu/0/temp/package` or `cpu/0/temp/tctl`.

## 2. Side bar – three variants

| | Structure | Strength | Weakness |
|---|---|---|---|
| **A Group "Hardware"** | New group between Monitor and Control; every detected device an entry with a live value (processor 47 °C, mainboard, drives 3) | One click to every device; state visible in passing | The bar grows with the hardware |
| **B One entry "Hardware"** | The devices stand in a second column, like the curve list in the curve editor | Does not grow; many drives or two graphics cards fit | One step more; one column less space for the content |
| **C Narrow bar** | Icons only (56 px), expandable and pinnable | Most space for content | Labels only as a tooltip |

**Proposal: A**, and C as the behaviour below 1180 px window width, as the existing drafts already do.

- Only devices that were detected stand in the bar. The information architecture forbids empty placeholders (section 8).
- Several devices of one kind are combined into one entry, for example "Laufwerke 3" ("Drives 3"); the page then lists them.

## 3. Processor page

The cards of the draft, and where their values come from:

| Card | Content | In the service today | In the UI today |
|---|---|---|---|
| Temperature | Package or Tctl, distance to the emergency threshold, scale | yes | yes, as a sensor |
| Emergency rule | armed / active, entry, exit, hold time | yes | only `status.emergency` |
| Thermal limit | Intel: TjMax, TCC offset, throttle point. AMD: "nicht gemeldet, angenommen 95 °C" ("not reported, assumed 95 °C") | yes | no |
| History | one series with entry and exit as lines | yes (`sensors.history`) | yes |
| Identification | Vendor, family, model | yes | no |
| Source | Register, PawnIO module, release, embedded or replaced | yes | no |
| Power | Package power from the energy counter, with history; without a counter, a sentence saying why | yes (`processor.power`) | yes |
| Coming later | Core temperatures, clock, load | no | no |

- The "Folgt" ("Coming later") card is dashed and names what each item needs, for example MSR `0x19C` per core with thread binding. That is what the style contract demands ("Honest about the hardware").
- **For this the service has to say more**, namely as a new, compatible field in `system.info`:
  - `processor` with vendor, name, family, model, kind of reading, sensor, TjMax, TCC offset, throttle point and module source;
  - `emergency` with sources, entry, exit, hold time and armed yes/no.

  That is an extension of `ipc.md`, not a new method.

## 3b. Graphics page (ADR-0024)

One page per graphics adapter under `#/hardware/gpu/<n>`, in the side bar as an entry of its own under "Hardware" with the total load as its key figure. Implemented in `crates/hwcockpit-ui/src/pages/graphics.rs`, its reckoning in `crates/hwcockpit-ui/src/pages/graphics/unit.rs`.

Since 2026-10-11 the page has the form of the processor's (ADR-0134): one card in bands, where it had a row of readings over two columns.

| Band | Content | Source |
|---|---|---|
| Readings | At most four, the first the unit reports of temperature, fan speed, load, power, clock, memory, each in a colour of its own - each with its hour behind the figure and the hour's lowest, highest and mean under it | `sensors.history` |
| Engines | A row per engine in the driver's order, the span of the last hour behind its bar; those that did nothing in that hour are one line that opens | D3DKMT |
| Memory | Shared used of total, with its span; dedicated memory only where it exists | D3DKMT |
| Coolers | Only where the unit has them - a card on the bus; the graphics in the processor has none and says so in the card's last line | NVAPI |
| Further sensors | Whatever the unit reports beyond the named readings - a voltage, and a clock where the band has no room for it | `system.info.graphics` |
| The hour | One chart with a switch for which of the readings it draws, never two axes | `sensors.history` |
| The foot | Vendor, PCI identifier, where the card's driver says it throttles, which interface each reading comes through with a sentence behind each mark, and once which readings the unit does not report | `system.info.graphics` |

- **Where a card throttles** (ADR-0215, since 2026-10-28): "Drosselt ab 83 °C" ("Throttles from") on the GTX 1650, after the PCI identifier, in the unit chosen, with a sheet behind it saying that the driver reports it through Windows and - where the driver also states the highest temperature before damage - that the card stays undamaged up to it and that a curve on its temperature is checked ten kelvin under it. No entry where the service has no number: a driver that says nought, the graphics in a processor, an older service (`facts_of` in `crates/hwcockpit-ui/src/pages/graphics/unit.rs`, `graphics_throttles_why` in `crates/hwcockpit-ui/src/words/de.rs`; tests `where_a_card_s_driver_says_it_throttles` and `where_a_card_s_driver_says_it_throttles_in_fahrenheit` in `crates/hwcockpit-ui/src/pages/graphics/unit.rs`, and `the_gtx_1650_carries_its_cooler_s_mark_and_its_throttling_point` in `crates/hwcockpit-ui/src/pages/graphics.rs`).

- **What HardwareCockpit does with the card's coolers** is said by its head's badge and its last line, and follows their controls in the layout, not the vendor (`coolers_stand` in `crates/hwcockpit-ui/src/pages/graphics/unit.rs`, `card_fans_foot` in `crates/hwcockpit-ui/src/words/de.rs`; tests `a_card_s_coolers_stand_by_their_controls` in `crates/hwcockpit-ui/src/pages/graphics/unit.rs` and `carries_the_cooler_s_mark_in_its_head_offers_the_proof_and_says_the_card_regulates_until_it` in `crates/hwcockpit-ui/src/pages/graphics.rs`): "nur lesend" ("read-only") for coolers read only; the mark "Gerät ungeprüft" for a cooler on the newer interface that waits for its proof (ADR-0188), with "Schreiben nachweisen" under its rows in the group "Lüfter" (`crates/hwcockpit-ui/src/pages/graphics/fans.rs`); "Lüfter regelbar" ("Fans controllable") once a cooler is writable. The group's first row, "Ansteuerung", shows the duty where the frame carries one - a cooler HardwareCockpit drives - and "nicht gelesen" otherwise: the level the card holds a cooler at by itself is not sent (`crates/hwcockpitd/src/nvidia.rs`, `cooler_fans_of`).
- **One entry per adapter:** this deviates from section 2, where devices of the same kind are to be combined. With graphics in the processor and a card next to it, these are two different devices; combining would only happen with several identical cards.
- **The overview draws no load charts.** Otherwise it would take the first four of thirteen load sensors, that is, a random selection. The load is in the sensor list and on the graphics page.

## 4. Command palette

- **Invocation:** Ctrl+K or the search field in the title bar. Esc closes, ↑ ↓ select, Enter opens.
- **Results by group:** Recent, Pages, Sensors (with live value), control outputs (with power and speed) and Commands.
- **Filters:** `>` shows only commands, `@` only sensors. The search covers name, ID and keywords, so that "tjmax" finds the processor page.
- **Safety:**
  - Commands that move fans first open their dialog, such as "Lüfter kalibrieren …" ("Calibrate fan …") or "Drehzahlsensor erkennen …" ("Detect speed sensor …"). The palette itself writes nothing that a click in the user interface would not also write directly, for example a profile switch.
  - Commands for which a right is missing are listed with the right next to them instead of disappearing ("Braucht 'Verwalten'" – "Needs 'Manage'").
- **Sources:** the service's layout, the saved configuration (curves, profiles) and the last frame. No new method is needed.
- **Not possible at all, or not possible now** (ADR-0103): what cannot be done at all is not listed – an output this build may not write; what cannot be done now is listed, locked, with the reason beside it, because whoever searches for a command is owed the answer that it exists (`disabled` and `aside` on `Entry` in `crates/hwcockpit-ui/src/shell/palette.rs`). The command that folds the side bar is one of these: below 1180 px, where the width decides and neither button nor key offers anything, it stands locked and says why; its title turns round with what a press would do. An entry with a key of its own shows it on the right (`shortcut` on `Entry`). Tests: `the_fold_is_listed_with_its_key_and_locked_where_the_window_is_too_narrow` in `crates/hwcockpit-ui/src/shell/palette.rs`, `folds_the_bar_when_it_is_run_and_turns_its_own_title_round` in `crates/hwcockpit-ui/src/shell/command_palette.rs`.

**Since then (2026-10-09):** the commands below were added. The entries are built in `crates/hwcockpit-ui/src/shell/palette.rs` (`actions`, `pages`, `controls`) and drawn by `crates/hwcockpit-ui/src/shell/command_palette.rs`, whose tests hold the commands.

- **"Alles ans BIOS"** ("Everything to the BIOS") hands every output over at once, without a question, as the button on the control page, the overview and the tray do since ADR-0244 (2026-11-13) - until then it opened the window's question, and its title ended in an ellipsis. It goes through one store for every place (`release` in `crates/hwcockpit-ui/src/handover.rs`), and what came of it is a toast, because the page that would otherwise say it need not be on screen: the receipt with "Regelung wieder aufnehmen" on it, or a failure that stays (`answered` in `handover.rs`; test `release_hands_everything_over_at_once_and_says_so_with_the_way_back` in `crates/hwcockpit-ui/src/shell/command_palette.rs`). Its line under the title says so: "Ohne Rückfrage: …" (`release_all_why_palette` in `crates/hwcockpit-ui/src/words/de.rs`).
- **"Regelung wieder aufnehmen"** ("Resume regulation") sends at once, without a question, as the page's button does (`resume` in `crates/hwcockpit-ui/src/handover.rs`; test `resume_is_offered_while_everything_is_with_the_bios_and_done_at_once`). Only one of the two is listed at a time, read off `holding` in the status, as the page shows one button at a time, and neither where the service says the machine has no output HardwareCockpit may write (`no_control`, `no_writable_control` - `nothing_to_control` in `crates/hwcockpit-ui/src/processor.rs`), as neither button stands on the overview, the control page or the service's page then (test `neither_is_offered_where_the_machine_has_no_output_to_hand_over` in `crates/hwcockpit-ui/src/shell/command_palette.rs`). Both are locked without the service or the right "operate", with the reason beside them (test `release_is_locked_without_the_right_to_operate_and_says_which`). The rule "commands that move fans first open their dialog" therefore has three exceptions, none of which asks anything where it is clicked either: the profile switch, "Alles ans BIOS" and this one (`crates/hwcockpit-ui/src/shell/palette.rs`, header). The palette's foot says it of the two that take every fan off its curve: "„Alles ans BIOS“ gilt sofort, „Dienst beenden“ fragt erst." (`palette_safety` in `crates/hwcockpit-ui/src/words/de.rs`; test `the_palette_s_foot_names_what_acts_at_once_and_what_asks_first` in `crates/hwcockpit-ui/src/words.rs`) - until ADR-0244 it said that commands taking outputs off their curves ask first.
- **"Frühere Stände wiederherstellen …"** ("Restore earlier states …") opens the list of the copies the service keeps (ADR-0069) – the dialog the band over an unreadable configuration and the row on the settings page open as well (`crates/hwcockpit-ui/src/backups.rs`). Locked without the right "manage", which `config.backups` requires (test `the_saved_copies_are_locked_without_the_right_to_manage`). "Backup", "Sicherung" and "wiederherstellen" lead here; the import keeps "importieren" and "Datei" (`palette_words` in `crates/hwcockpit-ui/src/words/de.rs`, `Finds::RestoreBackup`, `Finds::ImportConfig`; tests `backup_words_lead_to_the_saved_copies_and_not_to_the_import` and `file_words_are_left_to_the_import` in `crates/hwcockpit-ui/src/shell/command_palette.rs`).
- **"Thema: System / Hell / Dunkel"** ("Theme: …"), one entry per choice in the order of `ThemeChoice::ALL`, the chosen one locked; needs no service (`crates/hwcockpit-ui/src/shell/theme.rs`; `choose_theme` in `crates/hwcockpit-ui/src/shell/state.rs`; test `the_three_themes_are_listed_and_the_one_chosen_is_locked` in `crates/hwcockpit-ui/src/shell/palette.rs`).
- **"Zoom vergrößern"**, **"Zoom verkleinern"** and **"Zoom auf 100 % zurücksetzen"** (since 2026-10-11), each with its key and with the step it would go to under it; at the ends of the steps and at 100 % the entry is listed and locked with its reason, as a chosen theme is (`step_up`, `step_down`, `reset` in `crates/hwcockpit-ui/src/shell/zoom.rs`; test `the_zoom_is_listed_with_where_each_leads_and_locked_where_it_has_nothing_to_do` in `crates/hwcockpit-ui/src/shell/palette.rs`).
- **"HardwareCockpit beenden"** ("Quit HardwareCockpit", since 2026-11-14) ends the program - the window and the tray - as "Beenden" in the tray's menu does, asking nothing where nothing is unsaved, and needs neither the service nor a right; the line under it says that fan control carries on. Over a curve draft not stored it asks first, as the tray's does, in the words of ending ("HardwareCockpit trotzdem beenden?", `curve-editor.md`, section 8). It stands before "Dienst beenden …", so that "beenden" lists it first and Enter runs it, while "Dienst beenden" finds the stop alone, since the line under the program's command does not name the service (`Run::Quit` in `crates/hwcockpit-ui/src/shell/palette.rs`, `quit_requested` and `take_quit` in `crates/hwcockpit-ui/src/shell/state.rs`, carried out by `quit` in `crates/hwcockpit-ui/src/app.rs` after the frame; tests `quit_ends_the_program_as_the_tray_does`, `quit_is_found_by_its_words` and `stop_is_found_by_its_words` in `crates/hwcockpit-ui/src/shell/command_palette.rs`, `quitting_from_the_palette_over_a_draft_asks_first_in_the_words_of_ending` in `crates/hwcockpit-ui/src/shell/closing.rs`).
- **The settings page** is found, since 2026-11-14, by what is chosen there as well: "Sprache" and "Language" in either language, "Einheit" ("Unit"), "Celsius", "Fahrenheit", and the units' symbols "°C" and "°F" as the locale writes them (`palette_words`, `Finds::Settings` in `crates/hwcockpit-ui/src/words/de.rs`; `pages` in `crates/hwcockpit-ui/src/shell/palette.rs`; test `the_settings_page_is_found_by_the_language_and_the_unit` in `crates/hwcockpit-ui/src/shell/command_palette.rs`).
- **The info page** is found by "Version", "Lizenz", "Lizenzen", "Treiber", "Info" and "Über" (`palette_words`, `Finds::Info`; test `the_info_page_is_found_by_its_words`). "Über" also finds "Übersicht", since the search matches parts of words (`matches` in `crates/hwcockpit-ui/src/shell/palette.rs`).
- **A control output** leads to its card on the control page and brings it into view, no longer to its row on the overview: the palette asks the control page for the output's row (`seek` in `crates/hwcockpit-ui/src/pages/control.rs`). It is scrolled to, not focused: the keyboard lands on the page's title. Since the control page is a list of rows (ADR-0163, 2026-10-17) the palette puts the output into the page's address as `open` before it goes there, so its row arrives opened (`Run::Control` in `run`, `crates/hwcockpit-ui/src/shell/state.rs`).
- **A sensor without a page of its own** leads to its row on the sensors page and brings it into view. Since 2026-10-10 the palette asks the page for the row instead of looking for it (`seek` in `crates/hwcockpit-ui/src/pages/sensors.rs`): a sensor hidden from the list, or left out by the search or the kind the page's address still holds, has no row until the page shows the hidden ones or takes that filter off (`information-architecture.md`, **Sensoren**). The sensor stays hidden in the stored preference (tests `it_leads_to_the_row_of_a_hidden_sensor_and_leaves_it_hidden` and `it_leads_to_a_row_the_kept_search_left_out_and_empties_it` in `crates/hwcockpit-ui/src/shell/command_palette.rs`). It is scrolled to, not focused, as before.
- **The pages under "Regeln"** since ADR-0193 (2026-10-22): "Profile & Kurven", then "Ausgänge", as in the side bar. The page of profiles (ADR-0191) is gone from the palette with the page; "Profilübersicht" and "Zuordnung" find "Profile & Kurven" now (`palette_words`, `Finds::Curves`), and "Ausgänge" is found by "Steuerung", its name until then, and by "Erkennen" and "Schreiben nachweisen" (`Finds::Control`, in `crates/hwcockpit-ui/src/words/de.rs`). Not by "Kalibrieren" since 2026-10-23: a page stands above the commands, so "kalibrieren" and Enter opened the page and not "Lüfter kalibrieren …". Each profile switch is still found by its profile's name. Tests: `profiles_and_curves_are_found_by_the_words_of_the_pages_they_took_in`, `the_outputs_are_found_by_their_words`, `calibrating_is_left_to_the_command` and `the_outputs_stand_behind_the_profiles_and_their_curves` in `crates/hwcockpit-ui/src/shell/command_palette.rs`.

## 5. Changing pages

- **No router, no library for it.** A page is named by an address (`#/hardware/cpu`); `Route` in `crates/hwcockpit-ui/src/shell/route.rs` holds it, and `ui.json` stores it as `last_page`.
- That brings back and forward - the mouse's own buttons, `Route::back` and `Route::forward` - and jump targets for the palette along with it.
- A framework with routing of its own would be too much for this.

## 6. Decided (2026-09-21)

- **Side bar:** variant A, the group "Hardware" with one entry per detected device. Below 1180 px it collapses to icons.
- **Command palette in version 1:** pages, sensors and commands, as in the draft.

**Since then:** width is no longer the only thing that folds the bar. ADR-0098 gave it a button with which it can be folded even in a wide window; ADR-0102 added the key **Ctrl+B**. (The window's other keys of that kind, both since 2026-10-10: **Ctrl+J** opens and closes the log strip at the foot of the window, ADR-0126, `crates/hwcockpit-ui/src/shell/strip.rs`; **Ctrl+0** puts the zoom back to 100 %, `crates/hwcockpit-ui/src/shell/zoom.rs`. What a key rests behind is one rule for Ctrl+B and Ctrl+J, `crates/hwcockpit-ui/src/shell/keys.rs`.) On 2026-10-10 that button first stood in the header, left of the name; with ADR-0127, the same day, it stands at the foot of the side bar - a double chevron at the bar's right edge, centred in the column of icons when the bar is folded - and the application's icon stands in its place in the header (drawn by `crates/hwcockpit-ui/src/shell/sidebar.rs` as the bar's last thing; tests `the_button_stands_at_the_foot_of_the_open_bar_at_its_right_edge`, `folded_the_button_stands_at_the_foot_of_the_column_in_its_middle` and `the_button_is_the_last_thing_in_the_bar_and_in_none_of_its_lists` there). The entries above it scroll when they are many; the foot does not. Since 2026-10-11 the group "System" has four entries - Dienst, Protokoll, Einstellungen, Info (ADR-0129). The bar reckons an entry from its line and `look::SPACE[2]` above and below it (`item_height` in `crates/hwcockpit-ui/src/shell/sidebar.rs`) and scrolls its entries where they do not fit. The palette's command for folding draws the same chevron as the button, the one for what a press will do (since 2026-10-11; test `draws_the_button_s_glyph_the_one_that_fits_what_running_it_would_do` in `crates/hwcockpit-ui/src/shell/command_palette.rs`; the glyph of a window with a column at its left, which both drew until ADR-0127, is not among the window's glyphs, `crates/hwcockpit-ui/src/shell/icons.rs`). Below 1180 px it stays as described above – there the width decides, and neither button nor key offers anything there (`narrow` in `crates/hwcockpit-ui/src/shell/sidebar.rs`, `choosable` in `crates/hwcockpit-ui/src/shell/palette.rs`; test `folds_where_the_window_is_too_narrow_although_nothing_was_chosen` in `sidebar.rs`).

**Folded, the entries name themselves to the pointer** (since 2026-10-09). Each link carries a `Tip` of kind `hint` on its right with the link's name – and ", ungespeicherte Änderungen" ("unsaved changes") where the entry carries the dot – while the bar is folded, and nothing while it is open and the label is on the screen (`crates/hwcockpit-ui/src/shell/sidebar.rs`). The link is the trigger, so there is no extra tab stop; the tip does not describe the link, because a screen reader already reads the name from the link and would otherwise hear it twice. Tested in `crates/hwcockpit-ui/src/shell/sidebar.rs`, `folded_an_entry_s_name_is_a_tip_on_its_link` and `open_an_entry_has_no_tip`.

## 7. Open questions

- How do "Sensoren" ("Sensors") and the hardware pages relate to each other?
  - Proposal: "Sensoren" shows all readings for searching and comparing.
  - A hardware page shows one device: identification, limits, safety, capabilities.
