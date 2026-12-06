// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Everything the window and the tray say, in German and in English
//! (NF-012, ADR-0107): one catalogue for the window, the tray, the
//! notifications and the file dialogs.
//!
//! # A catalogue per language, and the type says each is whole
//!
//! [`Words`] is the list of everything said. Every language is a type that
//! implements it ([`de::German`], [`en::English`]), and no text has a
//! default: a catalogue that leaves one out does not compile. A text is a
//! method, a constant one returning `&'static str` and a sentence about
//! something a function of what it is about. The comments about the wording
//! stand beside the German texts.
//!
//! What is the same in every language - the brand, the dash, the arithmetic
//! of bytes and durations - stands once in [`shared`], and each catalogue
//! says it through its own method. How numbers, dates and temperatures are
//! written is the [`locale::Locale`]'s, which each catalogue carries.
//!
//! # Which catalogue
//!
//! A [`Speech`] is a catalogue with its locale, chosen from `ui.json`
//! ([`Speech::of`]). The frame keeps the window's
//! (`shell::State`), and the drawing functions take their words from it;
//! the process keeps one of its own ([`current`], [`adopt`]), because the
//! tray, the bridge's thread and the notifications all speak, while no
//! window may exist - which is the normal state of this program. The two are
//! the same choice: a change of language or unit is stored and adopted by
//! both at once (`app.rs`, `settle_frame`).
//!
//! The window draws every frame anew, so the next frame after a change is in
//! the new language, on the page it was on.
//!
//! No drawing function writes a visible word itself: every word it draws
//! comes from here.

#[cfg(test)]
mod cases;
mod de;
mod en;
pub(crate) mod issues;
pub(crate) mod locale;
#[cfg(test)]
mod said;
pub(crate) mod shared;

use std::ops::Deref;
use std::sync::{PoisonError, RwLock};

use hwcockpit_ipc::Right;

pub(crate) use self::de::German;
pub(crate) use self::en::English;
use self::locale::Locale;
pub(crate) use self::shared::Safeguards;
use crate::preferences::Preferences;

/// Everything the window says, in one language. Each method's comment says
/// where the text stands; how it is worded and why stands beside the German
/// text (`de.rs`).
pub(crate) trait Words {
    /// The locale the catalogue writes its numbers, moments and temperatures
    /// by. Not a text.
    fn locale(&self) -> &Locale;

    /// The words said outside the window: the tray, its tooltip, the file
    /// dialogs and the notifications.
    fn host(&self) -> &'static Host;

    // The header.

    /// The field that opens the command palette.
    fn palette_open(&self) -> &'static str;
    /// The keys it opens with, as they are labelled on the keyboard.
    fn palette_keys(&self) -> [&'static str; 2];
    /// The connection's word, while there is one.
    fn link_up(&self) -> &'static str;
    /// And while there is none.
    fn link_down(&self) -> &'static str;
    /// The label of what this session may do.
    fn fact_rights(&self) -> &'static str;
    /// A right, by name (`right`).
    fn right(&self, right: Right) -> &'static str;

    // The side bar.

    /// The group of seeing.
    fn nav_monitor(&self) -> &'static str;
    /// The group of the hardware.
    fn nav_hardware(&self) -> &'static str;
    /// The group of regulating.
    fn nav_rules(&self) -> &'static str;
    /// The group of the rest.
    fn nav_system(&self) -> &'static str;
    /// Where the processor's temperature would stand, when there is none.
    fn nav_unreadable(&self) -> &'static str;
    /// A temperature beside an entry.
    fn nav_temperature(&self, celsius: f64) -> String;
    /// A load beside an entry.
    fn nav_load(&self, percent: f64) -> String;

    // The pages' names: the side bar, the title, the palette.

    fn overview(&self) -> &'static str;
    fn sensors_page(&self) -> &'static str;
    fn events(&self) -> &'static str;
    fn processor(&self) -> &'static str;
    fn graphics(&self) -> &'static str;
    /// A graphics unit's page, counted where there are several
    /// (`graphics_label`).
    fn graphics_label(&self, index: usize, count: usize) -> String;
    fn main_memory(&self) -> &'static str;
    fn drives(&self) -> &'static str;
    fn network(&self) -> &'static str;
    fn wireless(&self) -> &'static str;
    fn wireless_absent(&self) -> &'static str;
    fn wireless_never(&self) -> &'static str;
    fn wireless_running(&self) -> &'static str;
    fn wireless_withheld(&self) -> &'static str;
    fn wireless_failed(&self) -> &'static str;
    fn wireless_none(&self) -> &'static str;
    fn wireless_search(&self) -> &'static str;
    fn wireless_found(&self, count: usize) -> String;
    fn wireless_band_tab(&self, band: &str, count: usize) -> String;
    fn wireless_hidden(&self) -> &'static str;
    fn wireless_column(&self, column: &str) -> &'static str;
    fn wireless_band(&self, band: &str) -> String;
    fn wireless_secured(&self, secured: bool) -> &'static str;
    fn rate_of(&self, tenths: u32) -> String;
    fn network_channel_in(&self, channel: u32, band: &str) -> String;
    fn wireless_ours(&self) -> &'static str;
    /// The unit of the figures beside the picture's signal scale,
    /// over the topmost of them (ADR-0281).
    fn wireless_signal_unit(&self) -> &'static str;
    /// A frequency in megahertz, under the channel it is, as the axis
    /// of the picture writes it (ADR-0281).
    fn wireless_megahertz(&self, megahertz: u32) -> String;
    /// How many networks of one channel the picture did not name, under
    /// the ones it did (ADR-0282).
    fn wireless_further(&self, count: usize) -> String;
    /// Over the picture of this connection's signal over the last
    /// hour, beside the spectra (ADR-0284).
    fn wireless_hour(&self, minutes: u32) -> String;
    /// The head of the page's card: how many networks, and when the
    /// search that found them ran.
    fn wireless_searched_at(&self, count: usize, clock: &str, ago: &str) -> String;
    /// The label of one reading in the picked network's detail, by the
    /// name the window knows it by.
    fn wireless_fact(&self, fact: &str) -> &'static str;
    /// The second line under one such reading: what it is worth, where
    /// it comes from, or what is not in it.
    fn wireless_fact_under(&self, fact: &str) -> &'static str;
    /// Where a network stands: its channel and how wide it is.
    fn wireless_stands_on(&self, channel: Option<u32>, width_mhz: Option<u32>) -> String;
    /// The band and the two frequencies a network's channel spans.
    fn wireless_spans(&self, band: &str, from: u32, to: u32) -> String;
    /// How many stations the access point said it carries.
    fn wireless_clients_under(&self, clients: Option<u32>) -> String;
    /// How many networks stand on the same channel as the picked one.
    fn wireless_on_this_channel(&self, count: usize) -> String;
    /// The rate this card has negotiated, which is a reading of the
    /// connection and not of the neighbourhood - so it stands only on
    /// our own.
    fn wireless_negotiated(&self, bits: Option<u64>) -> String;
    fn battery(&self) -> &'static str;
    fn profiles_and_curves(&self) -> &'static str;
    fn control(&self) -> &'static str;
    fn service_page(&self) -> &'static str;
    fn logs_page(&self) -> &'static str;
    fn settings(&self) -> &'static str;
    fn info_page(&self) -> &'static str;

    // The light.

    fn state_disconnected(&self) -> &'static str;
    fn state_emergency(&self) -> &'static str;
    fn state_released(&self) -> &'static str;
    fn state_limited(&self) -> &'static str;
    fn state_readings_only(&self) -> &'static str;
    /// Said before anything is known.
    fn loading(&self) -> &'static str;
    /// How many writable outputs HardwareCockpit holds, of how many.
    fn regulated_of(&self, held: usize, of: usize) -> String;
    /// Alarms nobody has acknowledged.
    fn alarms_unacknowledged(&self, count: usize) -> String;
    /// Alarms acknowledged and still active.
    fn alarms_open(&self, count: usize) -> String;

    // The status bar.

    fn regulation(&self) -> &'static str;
    fn regulating(&self) -> &'static str;
    /// The loop's word while it regulates, with the count.
    fn regulating_of(&self, held: usize, of: usize) -> String;
    /// Why the loop does not regulate (`holding`).
    fn holding(&self, code: Option<&str>) -> String;
    /// Said of anything the service has not answered for yet.
    fn not_known(&self) -> &'static str;
    fn profile(&self) -> &'static str;
    /// The profile's name without a connection: the one last known
    /// (`profile_last_known`).
    fn profile_last_known(&self, name: &str) -> String;
    fn status_safeguards(&self) -> &'static str;
    /// The safeguards' state in a word.
    fn safeguards_word(&self, state: Safeguards) -> &'static str;
    fn status_uptime(&self) -> &'static str;
    /// A running time in words (`duration`).
    fn duration(&self, seconds: u64) -> String;
    fn status_cycles(&self) -> &'static str;
    fn status_sampling(&self) -> &'static str;
    /// How often the service reads.
    fn sampling_rate(&self, cycle_ms: u32) -> String;
    fn log_strip_button(&self) -> &'static str;

    // The strip with the log (ADR-0126), and the list it shares with the
    // log page.

    /// The link in the strip's head to the page (`LOG_STRIP_TO_PAGE`).
    fn log_strip_to_page(&self) -> &'static str;
    fn log_reload(&self) -> &'static str;
    fn log_follow(&self) -> &'static str;
    fn close(&self) -> &'static str;
    /// The level of one line, as the log writes it; a level this build has no
    /// word for as it came.
    fn level_name(&self, level: &str) -> String;
    /// A moment to the millisecond, for the log (`tick`).
    fn tick(&self, unix_ms: u64) -> String;
    fn log_empty(&self) -> &'static str;
    fn log_failed(&self) -> &'static str;
    fn log_offline(&self) -> &'static str;
    /// The connection back after an ask that failed without it, naming the
    /// button that asks again.
    fn log_back(&self, button: &str) -> String;

    // The frame.

    /// The first thing a keyboard reaches (WCAG 2.4.1).
    fn skip_to_content(&self) -> &'static str;
    /// The window's title on a page (`page_title`, WCAG 2.4.2).
    fn page_title(&self, page: &str) -> String;
    /// One reading for its kind (`reading`).
    fn reading(&self, value: Option<f64>, kind: &str) -> String;
    /// The unit beside it (`unit`).
    fn unit(&self, kind: &str, value: Option<f64>) -> String;
    /// For a code this window has no sentence for.
    fn unknown_reason(&self, code: &str) -> String;
    /// The same where only a word fits.
    fn unknown_word(&self, code: &str) -> String;
    /// A control's name with the key that does the same.
    fn with_key(&self, name: &str, key: &str) -> String;

    // The tips of the frame.

    /// The sentence behind "verbunden": the account, the service's version
    /// and the protocol (`connected_as`).
    fn connected_as(&self, user: &str, service: &str, protocol: &str) -> String;
    /// What the safeguards' word means.
    fn safeguards_why(&self, state: Safeguards) -> &'static str;
    /// What the sampling rate means.
    fn sampling_why(&self, cycle_ms: u32) -> String;
    /// The key that opens and closes the strip with the log.
    fn log_strip_key(&self) -> &'static str;
    /// What a press on the strip's button does, while it is closed.
    fn log_strip_show(&self) -> &'static str;
    /// And while it is open.
    fn log_strip_hide(&self) -> &'static str;

    // The command palette.

    /// What its field says while it is empty.
    fn palette_placeholder(&self) -> &'static str;
    /// What the field is named for a screen reader (`PALETTE_SEARCH`).
    fn palette_search(&self) -> &'static str;
    /// Its groups, in the order they are listed.
    fn palette_recent(&self) -> &'static str;
    fn palette_pages(&self) -> &'static str;
    fn palette_sensors(&self) -> &'static str;
    fn palette_controls(&self) -> &'static str;
    fn palette_actions(&self) -> &'static str;
    /// Said where nothing answers what was typed.
    fn palette_empty(&self, query: &str) -> String;
    /// The line under the list.
    fn palette_select(&self) -> &'static str;
    fn palette_enter(&self) -> &'static str;
    fn palette_only_actions(&self) -> &'static str;
    fn palette_only_sensors(&self) -> &'static str;
    fn palette_safety(&self) -> &'static str;
    /// Said above the list while there is no service.
    fn palette_offline(&self) -> &'static str;
    /// Beside the page that is on screen.
    fn palette_current(&self) -> &'static str;
    /// Where an entry leads.
    fn palette_target(&self, page: &str) -> String;
    /// Key names as they are printed on the keyboard.
    fn key_enter(&self) -> &'static str;
    fn key_esc(&self) -> &'static str;
    /// What an entry is found by besides its name (`PALETTE_WORDS`).
    fn palette_words(&self, finds: Finds) -> &'static [&'static str];
    /// A sensor kind, by name; a kind this build does not know as it came.
    fn kind_label<'a>(&self, kind: &'a str) -> &'a str;
    /// What else a kind is called.
    fn kind_words(&self, kind: &str) -> &'static [&'static str];
    /// The reading the processor's temperature is.
    fn reading_name<'a>(&self, reading: &'a str) -> &'a str;
    /// A maker, by name.
    fn vendor_name<'a>(&self, vendor: &'a str) -> &'a str;
    /// What a graphics unit is built as.
    fn build_name(&self, integrated: bool) -> &'static str;
    /// Why an output has the duty it has, in a word or two (`reason`).
    fn reason(&self, code: &str, duty: Option<f64>, control: &str) -> String;
    /// The fold's command, by what it would do (`SIDEBAR_FOLD`,
    /// `SIDEBAR_UNFOLD`), the key that does the same, why, and why not.
    fn sidebar_fold(&self) -> &'static str;
    fn sidebar_unfold(&self) -> &'static str;
    fn sidebar_fold_key(&self) -> &'static str;
    fn sidebar_fold_why(&self) -> &'static str;
    fn sidebar_fold_fixed(&self) -> &'static str;
    /// The command that leads to the service's page for its log level.
    fn change_log_level(&self) -> &'static str;
    fn change_log_level_why(&self) -> &'static str;
    /// The command that ends the program, window and tray, as the tray's
    /// "Beenden" does, and what it leaves running (`QUIT_APP`,
    /// `QUIT_APP_WHY`).
    fn quit_app(&self) -> &'static str;
    fn quit_app_why(&self) -> &'static str;
    /// A theme's command, by the theme's stored word.
    fn theme_command(&self, choice: &str) -> String;
    fn theme_why_palette(&self) -> &'static str;
    /// Beside the theme chosen.
    fn theme_in_force(&self) -> &'static str;

    // The zoom.

    /// The label of the status bar's button, and the field's name.
    fn zoom(&self) -> &'static str;
    /// A zoom in whole per cent.
    fn zoom_percent(&self, percent: u32) -> String;
    /// What a press on the button is for, its tip.
    fn zoom_change(&self) -> &'static str;
    fn zoom_in(&self) -> &'static str;
    fn zoom_out(&self) -> &'static str;
    fn zoom_reset(&self) -> &'static str;
    fn zoom_in_key(&self) -> &'static str;
    fn zoom_out_key(&self) -> &'static str;
    fn zoom_reset_key(&self) -> &'static str;
    /// Where a step leads.
    fn zoom_step_to(&self, percent: u32) -> String;
    /// What the way back goes back from.
    fn zoom_now(&self, percent: u32) -> String;
    /// Why a step or the way back is locked.
    fn zoom_largest(&self) -> &'static str;
    fn zoom_smallest(&self) -> &'static str;
    fn zoom_at_100(&self) -> &'static str;

    // The toasts.

    /// The receipt of a copy (`LOG_COPIED`).
    fn log_copied(&self) -> &'static str;

    // The start screen (ADR-0156).

    fn start_connected(&self) -> &'static str;
    fn start_described(&self) -> &'static str;
    fn start_sensors(&self) -> &'static str;
    fn start_configured(&self) -> &'static str;
    fn start_hour(&self) -> &'static str;

    // The connection panel.

    /// Why there is no connection (`problem`); `None` before the bridge has
    /// said anything.
    fn problem(&self, code: Option<&str>) -> String;
    fn connection_consequence(&self) -> &'static str;
    /// Since when, as a time of day and as how long.
    fn connection_lost_at(&self, at: &str, lasted: &str) -> String;
    /// How long the outage lasts.
    fn outage_lasted(&self, seconds: u64) -> String;
    /// A moment, as this machine's clock writes it (`moment`).
    fn moment(&self, unix_ms: u64) -> String;
    fn stale(&self) -> &'static str;
    /// How old what is still on screen is.
    fn last_readings_at(&self, at: &str) -> String;
    /// That the window comes back by itself.
    fn connection_retries(&self, seconds: u64) -> String;
    /// The same after a refusal that lasts - another version, or another
    /// process answering on the pipe -, where it tries at growing
    /// intervals.
    fn connection_retries_growing(&self) -> &'static str;
    /// What to do where the window offers no button.
    fn connection_start(&self, service: &str) -> String;
    /// The same under the button.
    fn connection_start_by_hand(&self, service: &str) -> String;
    fn copy_command(&self) -> &'static str;
    fn info_copy_path(&self) -> &'static str;
    /// The button beside an address that copies it (ADR-0297).
    fn info_copy_address(&self) -> &'static str;
    fn connection_log(&self) -> &'static str;
    fn connection_log_default(&self) -> &'static str;
    fn service_start(&self) -> &'static str;
    fn service_start_asks(&self) -> &'static str;
    fn service_start_connecting(&self) -> &'static str;
    fn waiting_for_windows(&self) -> &'static str;
    fn service_runs_silent(&self) -> &'static str;
    /// Why the button did not start the service; `log` is whether the panel
    /// shows the log's folder under it.
    fn service_start_refusal(&self, code: &str, log: bool) -> String;

    // The charts and the overview's hour.

    /// The chart of a sensor kind, in its head.
    fn history_title(&self, kind: &str) -> String;
    /// How many of a kind a chart draws, on the control that opens the sheet
    /// which picks them (`charted`, ADR-0093).
    fn charted(&self, drawn: usize, total: usize) -> String;
    /// Why a chart stops at four lines, behind the mark beside the count.
    fn why_four(&self) -> &'static str;
    /// Over the sheet that picks the lines (`PICK_LINES`).
    fn pick_lines(&self) -> &'static str;
    /// What the count's button says about itself (`PICK_OPEN`).
    fn pick_open(&self) -> &'static str;
    /// How many of the places are taken, in the sheet's head (`picked`).
    fn picked(&self, drawn: usize, most: usize) -> String;
    /// What the fifth tick will do (`PICK_FULL`).
    fn pick_full(&self) -> &'static str;
    /// Said where a kind has no more sensors than a chart can draw.
    fn pick_all(&self) -> &'static str;
    /// A span on a chart's label: "5 min", "1 h".
    fn range_label(&self, minutes: u32) -> String;
    /// A span in the list a chart's label opens (ADR-0293): "Letzte 5
    /// Minuten".
    fn span_entry(&self, minutes: u32) -> String;
    /// A large chart's label to a screen reader, with the span it draws:
    /// "Zeitraum: Temperaturverlauf, 5 min" (ADR-0293).
    fn span_of(&self, chart: &str, minutes: u32) -> String;
    /// The words before the span on the label of a page's small hours
    /// (ADR-0293).
    fn span_small(&self) -> &'static str;
    /// That label to a screen reader, with the span they draw.
    fn span_small_of(&self, minutes: u32) -> String;
    /// What a chart's head says it is showing.
    fn chart_window(&self, minutes: u32) -> String;
    /// Under a chart that draws a band (`CHART_BAND`).
    fn chart_band(&self) -> &'static str;
    /// Why, behind the mark beside it (`CHART_BAND_WHY`).
    fn chart_band_why(&self) -> &'static str;
    /// On the chart beside the boundary where it turns from readings to
    /// minutes (`CHART_MINUTES`, ADR-0056).
    fn chart_minutes(&self) -> &'static str;
    /// The same boundary in words, `clock` the moment the readings begin
    /// (`chart_minutes`).
    fn chart_minutes_said(&self, clock: &str) -> String;
    /// A moment marked across a chart's time axis, in words (`chart_moment`,
    /// ADR-0210).
    fn chart_moment(&self, clock: &str, label: &str) -> String;
    /// The moment the crosshair stands on (`CHART_AT`).
    fn chart_at(&self) -> &'static str;
    /// In a chart's panel while nothing is on record (`NO_HISTORY`).
    fn no_history(&self) -> &'static str;
    /// The name of the chart as a slider along its time axis (`CHART_READ`).
    fn chart_read(&self) -> &'static str;
    /// Which keys move its crosshair (`CHART_KEYS`).
    fn chart_keys(&self) -> &'static str;
    /// What the slider says while no moment is chosen (`CHART_READ_NONE`).
    fn chart_read_none(&self) -> &'static str;
    /// The crosshair in words after a key moved it: the moment, then each
    /// line's name and reading.
    fn chart_at_said(&self, when: &str, readings: &[(&str, Option<f64>, &str)]) -> String;
    /// Over the summary of a chart (`CHART_SUMMARY`).
    fn chart_summary(&self) -> &'static str;
    /// One line of a chart summed up in a sentence.
    fn chart_line_summary(
        &self,
        name: &str,
        summary: &crate::charts::text::Summary,
        kind: &str,
    ) -> String;
    /// A chart's heading with the unit its value axis counts in (`with_unit`).
    fn with_unit(&self, title: &str, named: &str) -> String;
    /// The right end of the time under a small hour (`HOUR_NOW`).
    fn hour_now(&self) -> &'static str;
    /// Its left end: how long ago the record begins.
    fn hour_began(&self, seconds: f64) -> String;
    /// After the reading and the moment a mark on a small hour says, where
    /// the point is a minute's mean (ADR-0293).
    fn hour_minute(&self) -> &'static str;
    /// A small hour in one sentence.
    fn hour_summary(&self, name: &str, lowest: &str, highest: &str, now: &str) -> String;
    /// The memory's parts on its ring (ADR-0158): in use, standby, free,
    /// available, and what standby is.
    fn memory_in_use(&self) -> &'static str;
    fn memory_standby(&self) -> &'static str;
    fn memory_standby_why(&self) -> &'static str;
    fn memory_free(&self) -> &'static str;
    fn memory_available(&self) -> &'static str;
    /// A byte amount in the unit and to the place `like` is said in
    /// (`data_like`).
    fn data_like(&self, value: f64, like: f64) -> String;

    // The setup's names, which its profiles and curves are stored under -
    // so far for the made-up service, which names its configuration in the
    // window's language.

    /// A preset by its name, as a profile; a code this build does not know as
    /// it came.
    fn preset_name<'a>(&self, id: &'a str) -> &'a str;
    /// A role by its name, and the name of its curves.
    fn role_name<'a>(&self, role: &'a str) -> &'a str;

    // A reading that is not valid and the trust of the readings of a chip.

    /// "Stand 09:06:04".
    fn value_as_of(&self, at: &str) -> String;
    fn value_stale(&self) -> &'static str;
    /// Behind a stale value, with the moment it was last valid
    /// (`value_stale_why`).
    fn value_stale_why(&self, at: Option<&str>) -> String;
    fn value_missing(&self) -> &'static str;
    /// Behind a missing value.
    fn value_missing_why(&self, at: Option<&str>) -> String;
    fn value_invalid(&self) -> &'static str;
    fn value_invalid_why(&self) -> &'static str;
    /// A moment with its day, for one that was not today.
    fn moment_with_day(&self, unix_ms: u64) -> String;
    /// The trust marking of a chip's readings; empty for none.
    fn trust_mark(&self, code: Option<&str>) -> &'static str;
    /// The sentence behind it.
    fn trust_why(&self, code: Option<&str>) -> &'static str;

    // The overview's grid and the pieces every card draws.

    /// Said where the page would be, before the service named any hardware
    /// (`NO_LAYOUT`).
    fn no_layout(&self) -> &'static str;
    /// And without a connection (`NO_LAYOUT_OFFLINE`).
    fn no_layout_offline(&self) -> &'static str;
    /// What a card's name does where it leads to a page.
    fn open_page(&self, name: &str) -> String;
    /// A big reading that is not there (`NO_READING`).
    fn no_reading(&self) -> &'static str;

    // The overview's band, the choice of the board, the profile's switch
    // and the offer.

    /// The band's name (`SYSTEM_STATE`).
    fn system_state(&self) -> &'static str;
    /// Over the band's one reading (`WARMEST_VALUE`).
    fn warmest_value(&self) -> &'static str;
    /// The emergency's tag beside the band's name (`EMERGENCY`).
    fn emergency(&self) -> &'static str;
    /// Behind it (`RULE_ACTIVE_WHY`).
    fn rule_active_why(&self) -> &'static str;
    /// Behind it while graphics cards' or drives' own rules alone hold the
    /// emergency (ADR-0253; `devices_alone`, `active_why` in
    /// `emergency.rs`): `names` the devices holding, as `system.info` names
    /// them, and `exit` the exit threshold of the one where there is one
    /// and it is known - in the pattern of `rule_active_why`, the device in
    /// the processor's place.
    fn rule_active_devices_why(&self, names: &[&str], exit: Option<&str>) -> String;
    /// The banner over every page while the rule holds outputs
    /// (`EMERGENCY_WHY`, `EMERGENCY_ACTION`, `ALARM_TO_PROCESSOR`).
    fn emergency_why(&self) -> &'static str;
    fn emergency_action(&self) -> &'static str;
    /// The recommended action while a graphics card's or a drive's own rule
    /// holds and the processor's does not (ADR-0253), in the band and under
    /// that rule's alarm, whose title names the device (`alarm_title`).
    fn emergency_device_action(&self) -> &'static str;
    fn alarm_to_processor(&self) -> &'static str;
    /// In the banner's line of what tripped the rule, the rule's entry
    /// threshold where the source's reading does not stand beside it
    /// (`emergency_entry`).
    fn emergency_entry(&self, at: &str) -> String;
    /// The bands over every page that are warnings and not alarms: the
    /// emergency rule without a reading (`EMERGENCY_SOURCE_LOST`,
    /// `EMERGENCY_SOURCE_LOST_WHY`, ADR-0059), a bus another program holds
    /// (`BUS_BUSY`, `bus_busy_why`, ADR-0083) - `bus_held_why` where the
    /// service says some of them hold outputs taken over at their last duty
    /// (`bus_held`, ADR-0220) -, and readings that stopped while the
    /// connection stands (`readings_overdue`), whose word in the light
    /// is `STATE_OVERDUE`.
    fn emergency_source_lost(&self) -> &'static str;
    fn emergency_source_lost_why(&self) -> &'static str;
    fn bus_busy(&self) -> &'static str;
    fn bus_busy_why(&self, prefixes: &[String]) -> String;
    fn bus_held_why(&self, prefixes: &[String], held: &[String]) -> String;
    fn readings_overdue(&self, at: &str) -> String;
    fn state_overdue(&self) -> &'static str;
    /// The list under the light (ADR-0105):
    /// `MESSAGES_DISCONNECTED`, `ALARMS`, `ALARMS_NONE`,
    /// `ALARM_ACKNOWLEDGE`, `ALARMS_ACKNOWLEDGE_ALL`,
    /// `ALARMS_ACKNOWLEDGE_FAILED`, `ALARMS_LOCKED`, `alarm_rank`,
    /// `alarm_title`, `alarm_consequence`, `alarm_since`, `ALARM_ACKNOWLEDGED`,
    /// `alarm_cleared` and the ways out, `ALARM_TO_CONTROL`,
    /// `ALARM_TO_CURVES` and `ALARM_RECLAIM` beside `ALARM_TO_PROCESSOR`.
    fn messages_disconnected(&self) -> &'static str;
    fn alarms_heading(&self) -> &'static str;
    fn alarms_none(&self) -> &'static str;
    fn alarm_acknowledge(&self) -> &'static str;
    fn alarms_acknowledge_all(&self) -> &'static str;
    fn alarms_acknowledge_failed(&self) -> &'static str;
    fn alarms_locked(&self) -> &'static str;
    fn alarm_rank(&self, priority: &str, cleared: bool) -> String;
    fn alarm_title(&self, code: &str, name: Option<&str>) -> String;
    /// `priority` as the alarm carries it: a high `fan_stopped` is the
    /// processor's fan, whose words say that every fan runs at full meanwhile
    /// (ADR-0255).
    fn alarm_consequence(
        &self,
        code: &str,
        priority: &str,
        duty: Option<f32>,
        held_s: Option<f32>,
    ) -> String;
    /// The sentence under `foreign_writer` where the alarm carries
    /// `unreturned` (`FOREIGN_UNRETURNED_ACTION`, ADR-0272): HardwareCockpit could
    /// not give the output to the BIOS, and the other program alone drives
    /// it - in place of `alarm_consequence(foreign_writer)`, which says the
    /// hand-back happened (`consequence_of` in `alarms.rs`).
    fn foreign_unreturned_action(&self) -> &'static str;
    /// The sentence under `control_undriveable` where the alarm carries
    /// `unreached` (`UNDRIVEABLE_UNREACHED_ACTION`, decided on 2026-11-18):
    /// HardwareCockpit gave the output up, its hand-back is not confirmed and full
    /// speed does not reach it - in place of
    /// `alarm_consequence(control_undriveable)`, which says the hand-back
    /// happened (`consequence_of` in `alarms.rs`). The tray's and the
    /// notification's are the same (`Host::unreached`).
    fn undriveable_unreached_action(&self) -> &'static str;
    fn alarm_since(&self, at: &str) -> String;
    fn alarm_acknowledged(&self) -> &'static str;
    fn alarm_cleared(&self, at: &str) -> String;
    fn alarm_to_control(&self) -> &'static str;
    fn alarm_to_curves(&self) -> &'static str;
    /// The way to a graphics card's page and to the drives', for the alarm
    /// of a device's own rule and the band of an emergency held by device
    /// rules alone (`alarm_to_graphics`, `ALARM_TO_DRIVES`; decided on
    /// 2026-11-21), in the pattern of `ALARM_TO_PROCESSOR`: the card's page
    /// by the side bar's name for it (`graphics_label`).
    fn alarm_to_graphics(&self, index: usize, count: usize) -> String;
    fn alarm_to_drives(&self) -> &'static str;
    fn alarm_reclaim(&self) -> &'static str;
    /// Said after a side bar entry's name where its page holds changes not
    /// applied (`UNSAVED_CHANGES`).
    fn unsaved_changes(&self) -> &'static str;
    /// The question when the window is closed with a curve draft unsaved:
    /// the heading, naming the curves the draft changes, what
    /// closing without saving does to the draft (`CLOSE_UNSAVED_BODY`), and
    /// two of its three answers (`CLOSE_DISCARD`, `CLOSE_KEEP_EDITING`).
    fn close_unsaved(&self, names: &[String]) -> String;
    fn close_unsaved_body(&self) -> &'static str;
    fn close_discard(&self) -> &'static str;
    fn close_keep_editing(&self) -> &'static str;
    /// Its first answer, which stores the draft before the window goes
    /// (`CLOSE_APPLY`).
    fn close_apply(&self) -> &'static str;
    /// The same question where the program is ended over such a draft -
    /// "Beenden" in the tray's menu, "HardwareCockpit beenden" in the palette -, in
    /// the words of ending: the heading (`quit_unsaved`), and the answers
    /// that end it without saving (`QUIT_DISCARD`) and after storing
    /// (`QUIT_APPLY`). The body and "Weiter bearbeiten" are the close's.
    fn quit_unsaved(&self, names: &[String]) -> String;
    fn quit_discard(&self) -> &'static str;
    fn quit_apply(&self) -> &'static str;
    /// What a screen reader is told of the frame and nothing shows
    /// (`shell/access.rs`): the light's name (`MESSAGES_OPEN`) and its
    /// list's (`MESSAGES`), the window's buttons (`WINDOW_BUTTONS`,
    /// `WINDOW_MINIMISE`, `WINDOW_MAXIMISE`, `WINDOW_RESTORE`,
    /// `WINDOW_CLOSE`), the side bar (`NAVIGATION`), the status bar
    /// (`STATUS_BAR`), the strip with the log and its edge (`LOG_STRIP`,
    /// `LOG_STRIP_HEIGHT`), the start screen's list and the state of each
    /// step (`START_STEPS`, `START_WAITING`, `START_RUNNING`, `START_DONE`,
    /// `START_FAILED`), a receipt's cross (`DISMISS`), the palette's list
    /// (`PALETTE`), and the curve editor's tabs and buttons that show a
    /// glyph alone (`PROFILE_TABS`, `NEW_FROM_TEMPLATE`, `ADD_CURVE`,
    /// `profile_menu`, `curve_menu`, `profile_name_for`).
    fn messages_open(&self) -> &'static str;
    fn messages(&self) -> &'static str;
    fn window_buttons(&self) -> &'static str;
    fn window_minimise(&self) -> &'static str;
    fn window_maximise(&self) -> &'static str;
    fn window_restore(&self) -> &'static str;
    fn window_close(&self) -> &'static str;
    fn navigation(&self) -> &'static str;
    fn status_bar(&self) -> &'static str;
    fn log_strip(&self) -> &'static str;
    fn log_strip_height(&self) -> &'static str;
    /// The separator's description: what a drag, a press and its keys do
    /// (`LOG_STRIP_PRESS`).
    fn log_strip_press(&self) -> &'static str;
    /// The strip's list of lines, named because nothing beside it says
    /// what a press on a line does (`LOG_STRIP_LINES`).
    fn log_strip_lines(&self) -> &'static str;
    fn start_steps(&self) -> &'static str;
    /// `waiting`, `running`, `done`, `failed`.
    fn start_step_state(&self, state: &str) -> &'static str;
    fn dismiss(&self) -> &'static str;
    fn palette(&self) -> &'static str;
    fn profile_tabs(&self) -> &'static str;
    fn new_from_template(&self) -> &'static str;
    fn add_curve(&self) -> &'static str;
    fn profile_menu(&self, profile: &str) -> String;
    fn curve_menu(&self, curve: &str) -> String;
    fn profile_name_for(&self, profile: &str) -> String;
    /// The zoom's button, its figure and what a press does.
    fn zoom_name(&self, percent: u32) -> String;
    /// An info mark's name and its sheet's (`EXPLANATION_OPEN`,
    /// `EXPLANATION`).
    fn explanation_open(&self) -> &'static str;
    fn explanation(&self) -> &'static str;
    /// The mark and its sheet where the call site knows what it explains
    /// (`explanation_of`): the heading, label or button beside it.
    fn explanation_of(&self, topic: &str) -> String;
    /// The curve's name field (`CURVE_NAME`).
    fn curve_name(&self) -> &'static str;
    /// A point of the curve's plot as a slider: its name, its kind and its
    /// value (`plot_point_label`, `CURVE_POINT_ROLE`, `plot_point_value`).
    fn plot_point_label(&self, index: usize, count: usize) -> String;
    fn curve_point_role(&self) -> &'static str;
    /// Which keys move a point, said where a point has the focus
    /// (`curve_point_keys`).
    fn curve_point_keys(&self, rpm: bool, big_step: f64) -> String;
    /// The operating point in words, the surface's description
    /// (`now_said`): where it stands, what it asks and gets, and why.
    fn now_said(
        &self,
        celsius: f64,
        target: Option<f64>,
        actual: Option<f64>,
        why: Option<&str>,
        si: &str,
    ) -> String;
    /// The band a curve that holds a temperature keeps, in words
    /// (`band_said`, ADR-0120).
    fn band_said(&self, held: f64, from: f64, to: f64, room: f64) -> String;
    fn plot_point_value(&self, celsius: f64, value: f64, si: &str) -> String;
    /// The head's button that opens the board's choice (`BOARD_CHOOSE`).
    fn board_choose(&self) -> &'static str;
    /// The grid of the board's values, by name (`BOARD_VALUES`).
    fn board_values(&self) -> &'static str;
    /// An output's figures, by name (`CONTROL_DUTY`, `CONTROL_SPEED`,
    /// `CONTROL_SOURCE`).
    fn control_duty(&self) -> &'static str;
    fn control_speed(&self) -> &'static str;
    fn control_source(&self) -> &'static str;
    /// Where a curve reads several sensors or none (`CONTROL_SOURCE_MANY`,
    /// `CONTROL_SOURCE_NONE`).
    fn control_source_many(&self) -> &'static str;
    fn control_source_none(&self) -> &'static str;
    /// Before a curve's name, "folgt" (`FOLLOWS_CURVE`).
    fn follows_curve(&self) -> &'static str;
    /// What an output is doing (`control_follows`, `control_fixed`,
    /// `control_by_itself`).
    fn control_follows(&self, curve: &str) -> String;
    fn control_fixed(&self, percent: f64) -> String;
    fn control_by_itself(&self, control: &str) -> String;
    /// A curve's kind and a combination's operation (`curve_kind`,
    /// `mix_operation`).
    fn curve_kind<'a>(&self, kind: &'a str) -> &'a str;
    fn mix_operation<'a>(&self, operation: &'a str) -> &'a str;
    /// The cycle's name, its length and its count (`CYCLE`, `cycle_every`,
    /// `cycles_said`).
    fn cycle(&self) -> &'static str;
    fn cycle_every(&self, seconds: f64, cycles: f64) -> Option<String>;
    fn cycles_said(&self, cycles: u64) -> String;
    /// The outputs held, as a group (`REGULATION_OUTPUTS`), and what a card's
    /// name does.
    fn regulation_outputs(&self) -> &'static str;
    fn output_opens(&self, name: &str) -> String;
    /// Who drives an output in trouble now, on its card in the system
    /// state (ADR-0241), where that is neither its board (`mode_itself`)
    /// nor a fixed duty (`control_fixed`): another program
    /// (`TROUBLE_FOREIGN`), the output at full (`TROUBLE_FULL`), or nothing
    /// that reached it - an output given up on whose hand-back is not
    /// confirmed and that does not run at full (`TROUBLE_UNREACHED`; found
    /// on 2026-11-20).
    fn trouble_foreign(&self) -> &'static str;
    fn trouble_full(&self) -> &'static str;
    fn trouble_unreached(&self) -> &'static str;
    /// The alarms' part (`overview_alarms_waiting`, `overview_alarms_open`,
    /// `OVERVIEW_ALARMS_WHERE`, `OPEN_EVENTS`).
    fn overview_alarms_waiting(&self, count: usize) -> String;
    fn overview_alarms_open(&self, count: usize) -> String;
    fn overview_alarms_where(&self) -> &'static str;
    fn open_events(&self) -> &'static str;
    /// What the service says is missing (`warning`, `warning_why`,
    /// `driver_versions`).
    fn warning(&self, code: &str) -> String;
    fn warning_why(&self, code: &str) -> Option<&'static str>;
    fn driver_versions(&self, installed: &str, minimum: &str) -> String;
    /// The button that installs the kernel driver beside its warning
    /// (ADR-0013): `DRIVER_INSTALL`, `DRIVER_RENEW`,
    /// `DRIVER_INSTALLING`, `DRIVER_INSTALL_ASKS` (which is
    /// `SERVICE_START_ASKS`), `DRIVER_INSTALLED`, `DRIVER_REBOOT` and
    /// `driver_install_refusal`.
    fn driver_install(&self) -> &'static str;
    fn driver_renew(&self) -> &'static str;
    fn driver_installing(&self) -> &'static str;
    fn driver_install_asks(&self) -> &'static str {
        self.service_start_asks()
    }
    fn driver_installed(&self) -> &'static str;
    fn driver_reboot(&self) -> &'static str;
    fn driver_install_refusal(&self, code: &str) -> String;
    /// The switch to the BIOS and back (`RELEASE_ALL`, `RESUME_ALL`,
    /// `NEEDS_OPERATE_RELEASE`, `NEEDS_OPERATE_RESUME`).
    fn release_all(&self) -> &'static str;
    fn resume_all(&self) -> &'static str;
    fn needs_operate_release(&self) -> &'static str;
    fn needs_operate_resume(&self) -> &'static str;
    /// The profile switch (`ACTIVE_PROFILE`, `NEEDS_OPERATE_PROFILE`) and its
    /// receipts (`profile_switched`, `PROFILE_SWITCHED_WHY`,
    /// `PROFILE_REGULATES_NOTHING`, `PROFILE_NOT_SWITCHED`, `profile_refusal`).
    fn active_profile(&self) -> &'static str;
    fn needs_operate_profile(&self) -> &'static str;
    fn profile_switched(&self, name: &str) -> String;
    fn profile_switched_why(&self) -> &'static str;
    fn profile_regulates_nothing(&self) -> &'static str;
    fn profile_not_switched(&self) -> &'static str;
    fn profile_refusal(&self, code: &str) -> String;
    /// The palette's line that puts a profile in force, and the word beside
    /// the one in force (`PROFILE_IN_FORCE`).
    fn activate_profile(&self, name: &str) -> String;
    /// Beside a command while there is no service, or the right is missing
    /// (`NEEDS_SERVICE`, `needs_operate_right`).
    fn needs_service(&self) -> &'static str;
    fn needs_operate_right(&self) -> &'static str;
    fn profile_in_force(&self) -> &'static str;
    /// A board input's name from the board's table, written in the window's
    /// language where it is a rail or a fixed input.
    fn board_name(&self, name: &str) -> String;
    /// The board's choice (`BOARD_CHOICE`, `BOARD_CHOICE_HINT`,
    /// `BOARD_FIRST_CHOICE`, `BOARD_RESTORE`, `BOARD_DIVIDED`,
    /// `BOARD_DIVIDED_WHY`, `NEEDS_OPERATE_BOARD`, `SETTING_NEEDS_SERVICE`,
    /// `board_group`, `board_show`, `board_rename`, `doubt_mark`, `doubt_why`).
    fn board_choice(&self) -> &'static str;
    fn board_choice_hint(&self) -> &'static str;
    fn board_first_choice(&self) -> &'static str;
    fn board_restore(&self) -> &'static str;
    fn board_divided(&self) -> &'static str;
    fn board_divided_why(&self) -> &'static str;
    fn needs_operate_board(&self) -> &'static str;
    fn setting_needs_service(&self) -> &'static str;
    fn board_group<'a>(&self, kind: &'a str) -> &'a str;
    fn board_show(&self, name: &str) -> String;
    fn board_rename(&self, hardware: &str) -> String;
    fn doubt_mark<'a>(&self, doubt: &'a str) -> &'a str;
    fn doubt_why(&self, doubt: &str) -> String;
    /// Why a change was not stored.
    fn store_refusal(&self, code: &str, warnings: &str) -> String;
    fn save_problem(&self, code: &str) -> String;
    /// The offer of the setup (`SETUP_HEADING`, `SETUP_OFFER`, `SETUP_WHAT`,
    /// `START_SETUP`, `SETUP_NOT_NOW`, `SETUP_HIDE`, `SETUP_NO_WRITABLE`,
    /// `SETUP_NEEDS_OPERATE`).
    fn setup_heading(&self) -> &'static str;
    fn setup_offer(&self) -> &'static str;
    fn setup_what(&self) -> &'static str;
    fn start_setup(&self) -> &'static str;
    fn setup_not_now(&self) -> &'static str;
    fn setup_hide(&self) -> &'static str;
    fn setup_no_writable(&self) -> &'static str;
    fn setup_needs_operate(&self) -> &'static str;

    // The overview's row of the hardware: the processor, the graphics and
    // the memory.

    /// The processor's big reading (`CPU_TEMPERATURE`).
    fn cpu_temperature(&self) -> &'static str;
    /// Over the core band (`CPU_CORES`).
    fn cpu_cores(&self) -> &'static str;
    /// The warmest core (`CPU_PEAK`).
    fn cpu_peak(&self) -> &'static str;
    /// The package's power (`CPU_POWER`).
    fn cpu_power(&self) -> &'static str;
    /// How far the coldest core is below the warmest (`CPU_SPREAD`).
    fn cpu_spread(&self) -> &'static str;
    /// The warmest chiplet (`CHIPLET_PEAK`, ADR-0045).
    fn chiplet_peak(&self) -> &'static str;
    /// The chiplets' spread (`CHIPLET_SPREAD`).
    fn chiplet_spread(&self) -> &'static str;
    /// The throttling point's name (`THROTTLE_POINT`, ADR-0150).
    fn throttle_point(&self) -> &'static str;
    /// The band's scale beside its name: "40 – 110 °C".
    fn core_band(&self, low: f64, high: f64) -> String;
    /// The same with the throttling point inside it.
    fn core_band_marked(&self, low: f64, high: f64, mark: f64) -> String;
    /// A difference between two temperatures (`spread`).
    fn spread(&self, kelvin: f64) -> String;
    /// Over an adapter's engines (`GRAPHICS_ENGINES`).
    fn graphics_engines(&self) -> &'static str;
    /// How many of its engines the card shows, of how many.
    fn engine_share(&self, shown: usize, all: usize) -> String;
    /// An adapter's load as its headline (`GRAPHICS_LOAD`).
    fn graphics_load(&self) -> &'static str;
    /// Its own memory, and its share of the machine's (`DEDICATED_MEMORY`,
    /// `SHARED_MEMORY`).
    fn dedicated_memory(&self) -> &'static str;
    fn shared_memory(&self) -> &'static str;

    // A graphics unit's page and its blocks.

    /// The page of an adapter the service does not report there
    /// (`graphics_missing`).
    fn graphics_missing(&self, index: usize, count: usize) -> String;
    /// Behind "nur lesend" beside the unit's name (`GRAPHICS_READ_ONLY_WHY`).
    fn graphics_read_only_why(&self) -> &'static str;
    /// The chart's line of the load: the total of the engines (`LOAD_TOTAL`).
    fn load_total(&self) -> &'static str;
    /// In place of the load while its first cycle has nothing to take a
    /// difference from (`LOAD_NO_READING`).
    fn load_no_reading(&self) -> &'static str;
    /// Behind the load's name: what the total is (`LOAD_TOTAL_WHY`).
    fn load_total_why(&self) -> &'static str;
    /// The engines' scale, over their rows (`ENGINE_SCALE`).
    fn engine_scale(&self) -> &'static str;
    /// How many engines the unit has, as a badge.
    fn engine_count(&self, count: usize) -> String;
    /// The one line for the engines that rested this hour
    /// (`engines_rested`).
    fn engines_rested(&self, count: usize, others: bool) -> String;
    /// Over the unit's chart (`GRAPHICS_HISTORY`).
    fn graphics_history(&self) -> &'static str;
    /// What the switch over the chart chooses (`GRAPHICS_CHART_CHOICE`).
    fn graphics_chart_choice(&self) -> &'static str;
    /// The memory group's name (`MEMORY`).
    fn memory(&self) -> &'static str;
    /// Between what is used and what there is (`OF`).
    fn of(&self) -> &'static str;
    /// How much of an amount is in use: "25 % belegt".
    fn memory_share(&self, percent: f64) -> String;
    /// What the shared memory's bar is measured against.
    fn memory_scale(&self, total: &str) -> String;
    /// What the bar of a card's own memory is measured against
    /// (`own_memory_scale`).
    fn own_memory_scale(&self, total: &str) -> String;
    /// Behind the shared memory's name (`SHARED_MEMORY_WHY`).
    fn shared_memory_why(&self) -> &'static str;
    /// Against a reading nobody takes, in the strip (`NOT_READ`).
    fn not_read(&self) -> &'static str;
    /// Why the power of the graphics in a processor is not read
    /// (`POWER_NEEDS_PAWNIO`).
    fn power_needs_pawnio(&self) -> &'static str;
    /// Why the values of the vendor's library are missing
    /// (`library_missing`).
    fn library_missing(&self, names: &[&str]) -> String;
    /// The entry that lists what the unit does not report
    /// (`GRAPHICS_UNREPORTED`).
    fn graphics_unreported(&self) -> &'static str;
    /// Behind the entry of what nobody asks a card for (`CARD_READ_SO_FAR`).
    fn card_read_so_far(&self) -> &'static str;
    /// That entry's name (`GRAPHICS_REST`).
    fn graphics_rest(&self) -> &'static str;
    /// Over a unit's sensors without a place of their own
    /// (`GRAPHICS_MORE_SENSORS`).
    fn graphics_more_sensors(&self) -> &'static str;
    /// Behind the temperature's name, which sensor it shows
    /// (`temperature_shown`).
    fn temperature_shown(&self, name: &str) -> String;
    /// The PCI identifier's entry (`PCI_ID`).
    fn pci_id(&self) -> &'static str;
    /// Where a card's driver says it throttles (`GRAPHICS_THROTTLES`).
    fn graphics_throttles(&self) -> &'static str;
    /// Behind it.
    fn graphics_throttles_why(&self, highest: Option<f64>) -> String;
    /// What comes from the graphics kernel (`SOURCE_LOAD_MEMORY`).
    fn source_load_memory(&self) -> &'static str;
    /// What would come from the vendor's library (`SOURCE_TELEMETRY`).
    fn source_telemetry(&self) -> &'static str;
    /// What the library gives, named.
    fn source_from(&self, names: &[&str]) -> String;
    /// Behind the prefix in the head's corner (`GRAPHICS_IDS_WHY`).
    fn graphics_ids_why(&self) -> &'static str;
    /// The graphics kernel's interface, and where it comes from (`D3DKMT`,
    /// `D3DKMT_ORIGIN`).
    fn d3dkmt(&self) -> &'static str;
    fn d3dkmt_origin(&self) -> &'static str;
    /// Where the library comes from (`LIBRARY_ORIGIN`).
    fn library_origin(&self) -> &'static str;
    /// Against a library that is not there (`NOT_LOADED`).
    fn not_loaded(&self) -> &'static str;
    /// The coolers' group (`FANS`).
    fn fans(&self) -> &'static str;
    /// The foot of the graphics in a processor (`NO_FAN_INTEGRATED`).
    fn no_fan_integrated(&self) -> &'static str;
    /// The foot of a card, by its coolers.
    fn card_fans_foot(&self, coolers: usize, stand: CoolersStand) -> String;
    /// The head's badge of a card whose coolers may be written, and its
    /// sentence (`GRAPHICS_FANS_WRITTEN_TAG`, `GRAPHICS_FANS_WRITTEN_WHY`).
    fn graphics_fans_written_tag(&self) -> &'static str;
    fn graphics_fans_written_why(&self) -> &'static str;
    /// A cooler's speed sensor, its sentence, and the word where it has none
    /// (`COOLER_TACHO`, `COOLER_TACHO_WHY`, `COOLER_NO_TACHO`,
    /// `COOLER_NO_TACHO_WHY`).
    fn cooler_tacho(&self) -> &'static str;
    fn cooler_tacho_why(&self) -> &'static str;
    fn cooler_no_tacho(&self) -> &'static str;
    fn cooler_no_tacho_why(&self) -> &'static str;
    /// The floor of a cooler whose card measures no speed
    /// (`COOLER_FLOOR_REPORTED`).
    fn cooler_floor_reported(&self) -> &'static str;
    /// Under the rows of such a cooler (`COOLER_UNMEASURED`).
    fn cooler_unmeasured(&self) -> &'static str;
    /// Why the lowest level is a row of its own.
    fn cooler_floor_why(&self, percent: f64) -> String;
    /// Standing still, in a word and a sentence.
    fn cooler_standing(
        &self,
        supports_zero: bool,
        needs_release: bool,
        measured: bool,
    ) -> (&'static str, &'static str);
    /// Why no cooler carries a level (`COOLER_DUTY_WHY`).
    fn cooler_duty_why(&self) -> &'static str;
    /// The lowest level a cooler accepts (`CONTROL_MIN`).
    fn control_min(&self) -> &'static str;
    /// Standing still (`STANDING`).
    fn standing(&self) -> &'static str;
    /// Who made it (`VENDOR`).
    fn vendor(&self) -> &'static str;
    /// What writing to an output rests on, in one word, and why
    /// (`writing_mark`, `writing_why`): empty but for `unproven`,
    /// `unassigned`, `unmeasured` and `firmware`.
    fn writing_mark(&self, code: Option<&str>, id: Option<&str>) -> &'static str;
    fn writing_why(&self, code: Option<&str>, id: Option<&str>) -> &'static str;
    /// The sentence of `firmware` with the version the cooler reported, or
    /// that it reported none (ADR-0288): what `writing_why` says of the code
    /// where the window does not know the device.
    fn writing_why_firmware(&self, version: Option<&str>) -> String;
    /// The proof's button (`PROVE`), and why it cannot be pressed without
    /// the right (`NEEDS_OPERATE_PROOF`).
    fn prove(&self) -> &'static str;
    fn needs_operate_proof(&self) -> &'static str;
    /// Over the memory's ring (`MEMORY_PHYSICAL`).
    fn memory_physical(&self) -> &'static str;
    /// Under it: "13,0 von 15,5 GiB".
    fn memory_used_of(&self, used: &str, whole: &str) -> String;
    /// Modules alike, counted: "2 × 8 GiB".
    fn module_count(&self, count: usize, size: &str) -> String;
    /// A maker taken from the part number.
    fn module_maker_from_part(&self, maker: &str) -> String;
    /// A module's size.
    fn module_size(&self, bytes: f64) -> String;
    /// Modules of several kinds, counted.
    fn modules_counted(&self, count: usize) -> String;
    /// Over the programs that hold the most memory (`PROGRAMS_HEAD`,
    /// ADR-0153), and the sentence behind it.
    fn programs_head(&self) -> &'static str;
    fn programs_head_why(&self) -> &'static str;
    /// Beside a program's name, where it runs as more than one process
    /// (`programs_processes`).
    fn programs_processes(&self, count: u32) -> String;
    /// The bars' scale, and the sentence behind it.
    fn programs_share_of(&self, whole: &str) -> String;
    fn programs_share_why(&self, whole: &str) -> String;
    /// Instead of the rows, by the service's code.
    fn programs_why(&self, code: Option<&str>) -> &'static str;
    /// Instead of the rows: no answer, none named, no connection, a service
    /// older than the question.
    fn programs_no_answer(&self) -> &'static str;
    fn programs_none(&self) -> &'static str;
    fn programs_offline(&self) -> &'static str;
    fn programs_older(&self) -> &'static str;

    // The overview's tiles under the hour: the drives, the network and the
    // battery.

    /// A drive with no medium in it, in place of its readings
    /// (`DRIVE_NO_MEDIUM`), and the sentence behind it.
    fn drive_no_medium(&self) -> &'static str;
    fn drive_no_medium_why(&self) -> &'static str;
    /// The name of a drive's temperature (`DRIVE_TEMPERATURE`).
    fn drive_temperature(&self) -> &'static str;
    /// What to make of a drive's health, in a word.
    fn drive_verdict(&self, code: &str) -> String;
    /// Why, for a drive this window judged.
    fn drive_verdict_why(&self, code: &str) -> String;
    /// Why, for a hard disk the service judged, with the row its verdict
    /// rests on where it named one (`drive_disk_verdict_why`, ADR-0166).
    fn drive_disk_verdict_why(&self, code: &str, attribute: Option<(&str, u32)>) -> String;
    /// A row of a drive's table by its key, with its number where it has
    /// one.
    fn drive_word(&self, key: &str, number: Option<u32>) -> String;
    /// The beat of the health readings, at the far end of a drive's head
    /// (`DRIVES_HEALTH_BEAT`), and the sentences behind it.
    fn drives_health_beat(&self) -> &'static str;
    fn drives_health_beat_why(&self) -> &'static str;
    fn drives_health_beat_disk_why(&self) -> &'static str;
    /// A hard disk asleep since a moment, said at the moment `now`, both in
    /// milliseconds since the epoch.
    fn drive_asleep(&self, since: u64, now: u64) -> String;
    fn drive_asleep_why(&self) -> &'static str;
    /// The parts of a drive's space (`DRIVE_SPACE` and the rest, ADR-0149).
    fn drive_space(&self) -> &'static str;
    fn drive_space_free(&self) -> &'static str;
    fn drive_space_total(&self) -> &'static str;
    fn drive_space_unlettered(&self) -> &'static str;
    fn drive_space_unreported(&self) -> &'static str;
    fn drive_space_used(&self) -> &'static str;
    /// Over the ring of a drive with one letter.
    fn drive_space_on(&self, letter: &str) -> String;
    /// The block of a drive's life on its card: its name, the word after
    /// the share it has left, and its spare blocks with the threshold the
    /// drive names for them (`DRIVE_LIFE`, `DRIVE_LIFE_LEFT`,
    /// `drive_spare_said`).
    fn drive_life(&self) -> &'static str;
    fn drive_life_left(&self) -> &'static str;
    fn drive_spare_said(&self, spare: f64, threshold: Option<f64>) -> String;
    /// The word after the share of the time a drive was busy, on its card
    /// (`DRIVE_BUSY`).
    fn drive_busy(&self) -> &'static str;
    /// The warning threshold a drive names for its temperature, after the
    /// reading on its card (`drive_warns_from`).
    fn drive_warns_from(&self, celsius: f64) -> String;

    // The drives' page.

    /// Said while the service reports no drive at all (`DRIVES_NONE`).
    fn drives_none(&self) -> &'static str;
    /// How a drive is attached, as its card's first badge says it
    /// (`drive_bus`).
    fn drive_bus(&self, bus: &str) -> &'static str;
    /// A drive that can be unplugged (`DRIVE_REMOVABLE`).
    fn drive_removable(&self) -> &'static str;
    /// What the serial number in a drive's head is (`DRIVE_SERIAL`).
    fn drive_serial(&self) -> &'static str;
    /// The word before the firmware revision, and the sentence behind it
    /// (`DRIVE_FIRMWARE`, `DRIVE_FIRMWARE_WHY`).
    fn drive_firmware(&self) -> &'static str;
    fn drive_firmware_why(&self) -> &'static str;
    /// The partitions' heading and the sentence behind it
    /// (`DRIVE_PARTITIONS`, `DRIVE_PARTITIONS_WHY`).
    fn drive_partitions(&self) -> &'static str;
    fn drive_partitions_why(&self) -> &'static str;
    /// The table's style and how many partitions it holds, beside the
    /// heading.
    fn drive_partition_table(&self, style: &str, count: usize) -> String;
    /// In place of the rows, for a disk without a table
    /// (`DRIVE_PARTITIONS_NONE`).
    fn drive_partitions_none(&self) -> &'static str;
    /// What a partition is for, by its type.
    fn drive_partition_kind(&self, kind: &str) -> &'static str;
    /// What a drive is doing (`DRIVE_ACTIVITY` and its sentence, its two
    /// rates; ADR-0216).
    fn drive_activity(&self) -> &'static str;
    fn drive_activity_why(&self) -> &'static str;
    fn drive_read_rate(&self) -> &'static str;
    fn drive_write_rate(&self) -> &'static str;
    /// The spare blocks, and what they are (`DRIVE_SPARE`,
    /// `DRIVE_SPARE_WHY`).
    fn drive_spare(&self) -> &'static str;
    fn drive_spare_why(&self) -> &'static str;
    /// The keys under the amounts' bar (`DRIVE_WRITTEN`, `DRIVE_READ`).
    fn drive_written(&self) -> &'static str;
    fn drive_read(&self) -> &'static str;
    /// The counters of the row under the head (`DRIVE_POWER_ON`,
    /// `DRIVE_ERRORS`, `DRIVE_ERRORS_WHY`).
    fn drive_power_on(&self) -> &'static str;
    fn drive_errors(&self) -> &'static str;
    fn drive_errors_why(&self) -> &'static str;
    /// The thresholds a drive names for its temperature, in words; none
    /// where it names none.
    fn drive_thresholds(&self, warning: Option<f64>, critical: Option<f64>) -> Option<String>;
    /// Why there is no bar where a drive names no threshold
    /// (`DRIVE_TEMP_NO_SCALE`).
    fn drive_temp_no_scale(&self) -> &'static str;
    /// The drive's further temperature sensors (`DRIVE_SENSORS`).
    fn drive_sensors(&self) -> &'static str;
    /// The table of the drive's own rows: its heading, the sentence over it,
    /// how many rows, and its columns (`DRIVE_TABLE` and the rest).
    fn drive_table(&self) -> &'static str;
    fn drive_table_why(&self) -> &'static str;
    fn drive_row_count(&self, count: usize) -> String;
    fn drive_table_name(&self) -> &'static str;
    fn drive_table_value(&self) -> &'static str;
    fn drive_table_current(&self) -> &'static str;
    fn drive_table_worst(&self) -> &'static str;
    fn drive_table_threshold(&self) -> &'static str;
    /// When the table was last read, at the moment `now`, both in
    /// milliseconds since the epoch, and why it can be minutes old
    /// (`DRIVE_READ_AT_WHY`).
    fn drive_read_at(&self, at: u64, now: u64) -> String;
    fn drive_read_at_why(&self) -> &'static str;
    /// Why a drive has no table, by the service's code.
    fn drive_why(&self, code: &str) -> String;
    /// Whose names a drive's table reads in, and where a figure of the card
    /// comes from, where a maker's profile gave them (`drive_profile_names`,
    /// `drive_profile_source`, ADR-0162).
    fn drive_profile_names(&self, code: &str) -> String;
    fn drive_profile_source(&self, code: &str, numbers: &[u32]) -> String;
    /// One value of the table, in the unit its quantity names
    /// (`drive_value`).
    fn drive_value(&self, raw: f64, quantity: &str) -> String;
    /// The critical-warning byte as a reading.
    fn drive_critical_warning(&self, raw: f64) -> String;
    /// An amount a drive has moved, in the decimal units drives are rated
    /// in.
    fn drive_size(&self, bytes: f64) -> String;
    /// The drive's number as Windows calls it.
    fn drive_physical(&self, number: u32) -> String;
    /// What the amounts come to: per running hour, read against written,
    /// the length of a session, and since when no error (`drive_per_hour`,
    /// `drive_ratio`, `drive_session`, `drive_errors_since`).
    fn drive_per_hour(&self, amount: &str) -> String;
    fn drive_ratio(&self, times: f64) -> String;
    fn drive_session(&self, seconds: f64) -> String;
    fn drive_errors_since(&self, cycles: f64) -> String;
    /// The wear a drive has behind it: its name, the figure, what it is
    /// measured against and how coarsely it counts (`DRIVE_USED`,
    /// `drive_used_percent`, `DRIVE_USED_OF`, `DRIVE_USED_STEP`).
    fn drive_used(&self) -> &'static str;
    fn drive_used_percent(&self, used: f64) -> String;
    fn drive_used_of(&self) -> &'static str;
    fn drive_used_step(&self) -> &'static str;
    /// The two amounts held against each other, and what that is not
    /// (`DRIVE_MOVED`, `DRIVE_MOVED_WHY`).
    fn drive_moved(&self) -> &'static str;
    fn drive_moved_why(&self) -> &'static str;
    /// The three marks under the wear bar (`DRIVE_BAR_NEW` and the rest).
    fn drive_bar_new(&self) -> &'static str;
    fn drive_bar_mid(&self) -> &'static str;
    fn drive_bar_end(&self) -> &'static str;
    /// A drive that keeps no wear counter (`DRIVE_NO_WEAR`).
    fn drive_no_wear(&self) -> &'static str;
    /// The spare blocks with the threshold the drive names
    /// (`drive_spare_threshold`).
    fn drive_spare_threshold(&self, percent: f64) -> String;
    /// The projection: its heading, what it says, and where it comes from
    /// (`DRIVE_PROJECTION`, `drive_projection`, `drive_projection_why`).
    fn drive_projection(&self) -> &'static str;
    fn drive_projected(&self, hours: f64) -> String;
    fn drive_projection_why(&self, behind: f64, used: f64, coarse: bool) -> String;
    /// An interface's two rates (`NETWORK_IN`, `NETWORK_OUT`), and the tag
    /// of one nothing is plugged into (`NETWORK_OFF`).
    fn network_in(&self) -> &'static str;
    fn network_out(&self) -> &'static str;
    fn network_off(&self) -> &'static str;
    /// A battery counted where there are several.
    fn battery_numbered(&self, number: usize) -> String;
    /// The name of the charge level (`BATTERY_LEVEL`) and of the time left
    /// (`BATTERY_REMAINING`).
    fn battery_level(&self) -> &'static str;
    fn battery_remaining(&self) -> &'static str;
    /// What a battery is doing, by the service's word.
    fn battery_state(&self, state: &str) -> &'static str;
    /// A battery Windows calls critical (`BATTERY_CRITICAL`).
    fn battery_critical(&self) -> &'static str;
    /// The time left, from seconds.
    fn battery_time_left(&self, seconds: f64) -> String;

    // The network page.

    /// The other half of `NETWORK_OFF`, beside the state's dot
    /// (`NETWORK_ON`).
    fn network_on(&self) -> &'static str;
    /// Said where the machine reports no interface at all (`NETWORK_NONE`).
    fn network_none(&self) -> &'static str;
    /// The rows' names beside the surface of a card (`NETWORK_LINK`,
    /// `NETWORK_LOAD`, `NETWORK_TRANSFERRED`, `NETWORK_MEDIUM`,
    /// `NETWORK_THROUGHPUT`), and the heading over them (`NETWORK_ALL`).
    fn network_link(&self) -> &'static str;
    fn network_load(&self) -> &'static str;
    fn network_transferred(&self) -> &'static str;
    fn network_medium(&self) -> &'static str;
    fn network_throughput(&self) -> &'static str;
    fn network_all(&self) -> &'static str;
    /// The heading over an interface's chart (`NETWORK_HISTORY`).
    fn network_history(&self) -> &'static str;
    /// What stands where a disconnected interface would have its bars and
    /// its chart (`NETWORK_QUIET`).
    fn network_quiet(&self) -> &'static str;
    /// Why a share of a link speed is a number with a footnote
    /// (`NETWORK_LOAD_WHY`).
    fn network_load_why(&self) -> &'static str;
    /// Why the interface index is a remark and not a name
    /// (`NETWORK_NUMBER_WHY`).
    fn network_number_why(&self) -> &'static str;
    /// Said in place of the bars, and of one bar, where the driver reports
    /// no link speed (`NETWORK_NO_SCALE`, `NETWORK_NO_SCALE_WAY`).
    fn network_no_scale(&self) -> &'static str;
    fn network_no_scale_way(&self) -> &'static str;
    /// How old what stands on a card can be, of a wired card and of a
    /// connected wireless one (`NETWORK_FOOT`, `NETWORK_FOOT_WIRELESS`).
    fn network_foot(&self) -> &'static str;
    fn network_foot_wireless(&self) -> &'static str;
    /// A wireless connection's three rows (`NETWORK_SIGNAL`,
    /// `NETWORK_CHANNEL`, `NETWORK_STANDARD`), and why the channel stands
    /// at its number alone (`NETWORK_CHANNEL_WHY`).
    fn network_signal(&self) -> &'static str;
    fn network_channel(&self) -> &'static str;
    fn network_standard(&self) -> &'static str;
    fn network_channel_why(&self) -> &'static str;
    /// What sort of link an interface is.
    fn medium_name(&self, medium: &str) -> &'static str;
    /// How fast the link is each way, for the tag's tip; nothing where the
    /// driver reports no speed.
    fn network_link_of(&self, into: Option<u64>, out: Option<u64>) -> Option<String>;
    /// The link speed of one direction, a dash for none.
    fn network_speed(&self, bits: Option<u64>) -> String;
    /// The interface index as the head's remark.
    fn network_number(&self, number: u32) -> String;
    /// The link speed as the tag beside the name carries it
    /// (`network_link_tag`).
    fn network_link_tag(&self, into: Option<u64>, out: Option<u64>) -> Option<String>;
    /// Since when an interface's counters count (`NETWORK_SINCE`): the words
    /// the two feet carry, said on their own wherever an amount is.
    fn network_since(&self) -> &'static str;
    /// What one direction has carried, under its reading, and since when
    /// (`network_carried`).
    fn network_carried(&self, value: Option<f64>) -> Option<String>;
    /// What an interface has carried both ways, and since when, as one line
    /// of the overview's card; a dash for a direction without a reading
    /// (`network_carried_both`).
    fn network_carried_both(&self, into: Option<f64>, out: Option<f64>) -> String;
    /// A wireless connection's channel and its signal as the overview's
    /// card tags them (`network_channel_tag`, `network_signal_tag`): the
    /// signal a dash where it has no reading now.
    fn network_channel_tag(&self, channel: u32) -> String;
    fn network_signal_tag(&self, value: Option<f64>) -> String;
    /// The interfaces nothing is plugged into, in one line at the foot of
    /// the overview's card (`network_off_named`).
    fn network_off_named(&self, names: &[&str]) -> String;
    /// The scale a load bar is measured against.
    fn network_scale(&self, bits: u64) -> String;
    /// The channel's number, ungrouped.
    fn network_channel_of(&self, channel: u32) -> String;
    /// The standard of a wireless connection, by the service's code
    /// (`wifi_standard`), and why there is none, where this build knows
    /// the reason.
    fn wifi_standard(&self, code: &str) -> &'static str;
    fn wifi_standard_missing(&self, code: &str) -> Option<&'static str>;

    // The battery's page.

    /// The rows' names and the rate's field (`BATTERY_RATE`,
    /// `BATTERY_VOLTAGE`, `BATTERY_TEMPERATURE`, `BATTERY_CAPACITY`,
    /// `BATTERY_CYCLES`, `BATTERY_NAME`, `BATTERY_MAKER`,
    /// `BATTERY_CHEMISTRY`, `BATTERY_SAVER`).
    fn battery_rate(&self) -> &'static str;
    fn battery_voltage(&self) -> &'static str;
    fn battery_temperature(&self) -> &'static str;
    fn battery_capacity(&self) -> &'static str;
    fn battery_cycles(&self) -> &'static str;
    fn battery_name(&self) -> &'static str;
    fn battery_maker(&self) -> &'static str;
    fn battery_chemistry(&self) -> &'static str;
    fn battery_saver(&self) -> &'static str;
    /// The rate in words, by its sign.
    fn battery_rate_of(&self, watts: f64) -> String;
    /// The full charge against the design.
    fn battery_capacity_of(
        &self,
        full_wh: Option<f64>,
        design_wh: Option<f64>,
        percent: Option<f64>,
    ) -> String;
    /// Why the capacity has no colour and no verdict
    /// (`BATTERY_CAPACITY_WHY`).
    fn battery_capacity_why(&self) -> &'static str;
    /// Why a relative battery has no watt-hours and no rate
    /// (`BATTERY_RELATIVE`).
    fn battery_relative(&self) -> &'static str;
    /// What stands where the battery reports nothing
    /// (`BATTERY_NOT_REPORTED`).
    fn battery_not_reported(&self) -> &'static str;
    /// The cycle count, a count of nought not reported.
    fn battery_cycles_of(&self, cycles: Option<u32>) -> String;
    /// The chemistry, where Microsoft's list names it
    /// (`battery_chemistry`).
    fn battery_chemistry_of(&self, code: Option<&str>) -> Option<&'static str>;
    /// Battery saver, as Windows says it.
    fn battery_saver_of(&self, on: bool) -> &'static str;
    /// The two charts' headings and lines (`BATTERY_HISTORY_LEVEL`,
    /// `BATTERY_HISTORY_RATE`).
    fn battery_history_level(&self) -> &'static str;
    fn battery_history_rate(&self) -> &'static str;
    /// The scale under the level's bar (`BATTERY_SCALE`).
    fn battery_scale(&self) -> &'static str;
    /// The page where the service reports none (`BATTERY_NONE`).
    fn battery_none(&self) -> &'static str;
    /// How old what the card shows can be (`BATTERY_FOOT`).
    fn battery_foot(&self) -> &'static str;

    // The sensors page: its tools, its table and tree, a sensor's detail,
    // and the devices' names.

    /// What the page is for, beside its title (`SENSORS_LEDE`).
    fn sensors_lede(&self) -> &'static str;
    /// The name of the table's card (`SENSORS_CARD`).
    fn sensors_card(&self) -> &'static str;
    /// How far the list reaches, on the card's head.
    fn sensors_shown(&self, shown: usize, total: usize) -> String;
    /// The search field's name and placeholder (`SENSORS_SEARCH`), and the
    /// cross that empties it (`SENSORS_SEARCH_CLEAR`).
    fn sensors_search(&self) -> &'static str;
    fn sensors_search_clear(&self) -> &'static str;
    /// What the row of kind switches chooses, its name for a screen reader
    /// (`SENSORS_KIND`).
    fn sensors_kind(&self) -> &'static str;
    /// The kind switches' first answer (`SENSORS_ALL_KINDS`).
    fn sensors_all_kinds(&self) -> &'static str;
    /// The grouping's question (`SENSORS_GROUP`) and its answers by
    /// `Grouping` - `tree`, `kind`, `device`, `none` (`SENSORS_GROUP_*`).
    fn sensors_group(&self) -> &'static str;
    fn sensors_grouping(&self, grouping: &str) -> &'static str;
    /// The tree's group of the favourites (`SENSORS_FAVOURITES`).
    fn sensors_favourites(&self) -> &'static str;
    /// The heads of the star's and the eye's columns, for a screen reader
    /// alone (`SENSORS_FAVOURITE`, `SENSORS_HIDING`): a column of a table
    /// needs a head for whatever reads the table out.
    fn sensors_favourite(&self) -> &'static str;
    fn sensors_hiding(&self) -> &'static str;
    /// The tree's two buttons beside the search (`SENSORS_OPEN_ALL`,
    /// `SENSORS_FOLD_ALL`), and why they wait (`SENSORS_FOLDS_HELD`).
    fn sensors_open_all(&self) -> &'static str;
    fn sensors_fold_all(&self) -> &'static str;
    fn sensors_folds_held(&self) -> &'static str;
    /// A column's head by its key - `sensor` (the tree's name column),
    /// `name`, `kind`, `value`, `low`, `high` (`SENSORS_SENSOR`,
    /// `SENSORS_NAME`, `SENSORS_KIND`, `SENSORS_VALUE`, `SENSORS_LOW`,
    /// `SENSORS_HIGH`); `kind` is the kind switches' question as well.
    fn sensors_column(&self, column: &str) -> &'static str;
    /// How the table is sorted, behind the sorted column's head.
    fn sorted_by(&self, column: &str, ascending: bool) -> String;
    /// How many sensors stand in a group.
    fn sensors_in_kind(&self, many: usize) -> String;
    /// Where the search and the kind leave nothing (`SENSORS_NONE_FOUND`),
    /// and the click that takes them back (`SENSORS_RESET`).
    fn sensors_none_found(&self) -> &'static str;
    fn sensors_reset(&self) -> &'static str;
    /// What a row's star and eye do, with the sensor's name
    /// (`favourite_mark`, `favourite_unmark`, `sensor_hide`, `sensor_unhide`).
    fn favourite_mark(&self, name: &str) -> String;
    fn favourite_unmark(&self, name: &str) -> String;
    fn sensor_hide(&self, name: &str) -> String;
    fn sensor_unhide(&self, name: &str) -> String;
    /// Beside a hidden sensor's name while the hidden ones are shown
    /// (`SENSOR_HIDDEN`).
    fn sensor_hidden(&self) -> &'static str;
    /// The switch that shows the hidden sensors again, with how many
    /// (`sensors_hidden_too`), and what hiding does (`SENSORS_HIDDEN_WHY`).
    fn sensors_hidden_too(&self, many: usize) -> String;
    fn sensors_hidden_why(&self) -> &'static str;
    /// Where what matches is hidden (`SENSORS_ALL_HIDDEN`), and the click
    /// that shows it (`SENSORS_SHOW_HIDDEN`).
    fn sensors_all_hidden(&self) -> &'static str;
    fn sensors_show_hidden(&self) -> &'static str;
    /// The card of the picked sensor (`SENSOR_DETAIL`), and what it says
    /// before a pick (`SENSOR_PICK`).
    fn sensor_detail(&self) -> &'static str;
    fn sensor_pick(&self) -> &'static str;
    /// The three numbers of the hour (`SENSOR_LOWEST`, `SENSOR_HIGHEST`,
    /// `SENSOR_MEAN`), and what they are of (`SENSOR_OVER_HOUR`,
    /// `sensor_over_since`).
    fn sensor_lowest(&self) -> &'static str;
    fn sensor_highest(&self) -> &'static str;
    fn sensor_mean(&self) -> &'static str;
    fn sensor_over_hour(&self) -> &'static str;
    fn sensor_over_since(&self, at: u64) -> String;
    /// The window of a shorter hour, by its beginning, and the moment the
    /// drawn hour ends at.
    fn sensor_hour_since(&self, at: u64) -> String;
    fn sensor_hour_end(&self, at: u64) -> String;
    /// Why the hour stands still beside a reading that moves
    /// (`SENSOR_HOUR_AGE_WHY`).
    fn sensor_hour_age_why(&self) -> &'static str;
    /// In place of the hour: nothing recorded (`SENSOR_HOUR_EMPTY`), nobody
    /// answered (`SENSOR_HOUR_FAILED`).
    fn sensor_hour_empty(&self) -> &'static str;
    fn sensor_hour_failed(&self) -> &'static str;
    /// Why the picked sensor's reading is a dash (`SENSOR_NO_FRAME`,
    /// `SENSOR_NO_READING`).
    fn sensor_no_frame(&self) -> &'static str;
    fn sensor_no_reading(&self) -> &'static str;
    /// Where a reading comes from, read off its identifier.
    fn sensor_source(&self, id: &str) -> &'static str;
    /// What a reader can do about an unconfirmed chip (`TRUST_HELP`).
    fn trust_help(&self) -> &'static str;
    /// A USB device the service knows and does not read, under the table
    /// (`usb_unread`), and why.
    fn usb_unread(&self, name: &str, absent: &str) -> String;
    fn usb_unread_why(&self, absent: &str) -> &'static str;
    /// The board's embedded controller and an ASUS notebook's fans, not
    /// read while their switch is off (`EC_OFF_NOTE`, `AF_OFF_NOTE`).
    fn ec_off_note(&self) -> &'static str;
    fn af_off_note(&self) -> &'static str;
    /// The group of the custom sensors (`CUSTOM_SENSORS`).
    fn custom_sensors(&self) -> &'static str;
    /// The words for a device's class where nothing names it:
    /// `USB_DEVICE`, `EMBEDDED_CONTROLLER`, `NOTEBOOK_FIRMWARE`,
    /// `EXTERNAL_PROGRAM`, and the made-up board (`SIMULATOR`).
    fn usb_device(&self) -> &'static str;
    fn embedded_controller(&self) -> &'static str;
    fn notebook_firmware(&self) -> &'static str;
    fn external_program(&self) -> &'static str;
    fn simulator(&self) -> &'static str;
    /// A drive and an interface without a name of their own (`drive_title`,
    /// `interface_title`).
    fn drive_title(&self, number: u32) -> String;
    fn interface_title(&self, number: u32) -> String;

    // The events page.

    /// The sentence beside the title (`EVENTS_LEDE`).
    fn events_lede(&self) -> &'static str;
    /// The name of the card over the occasions: the emergency, the alarms
    /// and the warnings that stand now (`EVENTS_NOW`).
    fn events_now(&self) -> &'static str;
    /// That card while nothing at all stands (`MESSAGES_NONE`).
    fn messages_none(&self) -> &'static str;
    /// The name over the occasions (`EVENTS_CARD`).
    fn events_card(&self) -> &'static str;
    /// The buffer holds no occasion at all (`EVENTS_NONE`), or none of the
    /// tier chosen (`EVENTS_NONE_AT_TIER`).
    fn events_none(&self) -> &'static str;
    fn events_none_at_tier(&self) -> &'static str;
    /// Under the list: where the rest of the lines are, that
    /// there is no file (`LOG_NO_FOLDER`), or the folder the service writes
    /// to unless that could not be secured.
    fn log_folder(&self, path: &str) -> String;
    fn log_no_folder(&self) -> &'static str;
    fn log_folder_default(&self, path: &str) -> String;
    /// The button that asks again (`REFRESH`).
    fn refresh(&self) -> &'static str;
    /// What an occasion means, the fields of its line read where the sentence
    /// needs them; a code this build has no words for is said as it came.
    fn event_code(&self, code: &str, fields: Option<&str>) -> String;
    /// An entry of the list: the sentence, and how often where it stands
    /// for a run.
    fn event_said(&self, occasion: &crate::events::Occasion) -> String;
    /// How long an occasion lasted.
    fn lasted_for(&self, seconds: u64) -> String;
    /// An entry without an end: still going on as the status confirms it -
    /// the rule "läuft noch", an alarm "besteht noch" (`event_ongoing`,
    /// `EVENT_RUNNING`, `EVENT_STILL`) -, or no end in the buffer
    /// (`EVENT_END_UNKNOWN`).
    fn event_ongoing(&self, code: &str) -> &'static str;
    fn event_end_unknown(&self) -> &'static str;
    /// One tier's count on the card's head, and its dash where the service
    /// keeps no lines of it.
    fn event_count(&self, level: &str, many: usize) -> String;
    fn event_count_none(&self, level: &str) -> &'static str;
    /// Why a tier has a dash, with the level the service keeps lines from by
    /// its setting's name.
    fn events_below_kept(&self, kept: hwcockpit_config::LogLevel) -> String;
    fn log_level_name(&self, level: hwcockpit_config::LogLevel) -> &'static str;
    /// Why a count stands although its completeness is unknown
    /// (`EVENTS_KEPT_UNKNOWN`), and what the counts count
    /// (`EVENTS_COUNT_WHY`).
    fn events_kept_unknown(&self) -> &'static str;
    fn events_count_why(&self) -> &'static str;
    /// How far the list reaches back.
    fn events_reach(&self, at: u64, cut: bool, most: usize) -> String;
    /// The tiers' choice, read out before its first button (`EVENTS_TIER`),
    /// and each tier on its button.
    fn events_tier(&self) -> &'static str;
    fn event_tier_label(&self, tier: EventTier) -> &'static str;
    /// A power mode of Windows by its code, as Windows names it
    /// (`power_mode`, ADR-0210).
    fn power_mode(&self, code: &str) -> &'static str;

    // The processor's page, with its programs and its telemetry.

    /// A temperature as a limit the service reports, to a tenth at most
    /// (`celsius`): the rule's thresholds, the throttling point, TjMax.
    fn celsius(&self, value: f64) -> String;
    /// A difference of temperatures, to a tenth at most (`kelvin`): the TCC
    /// offset.
    fn kelvin(&self, value: f64) -> String;
    /// The tag beside the processor's name (`READ_ONLY_TAG`), and its tip
    /// (`READ_ONLY_WHY`).
    fn read_only_tag(&self) -> &'static str;
    fn read_only_why(&self) -> &'static str;
    /// Said in place of the temperature's number (`CPU_NO_READING`).
    fn cpu_no_reading(&self) -> &'static str;
    /// How far the processor is from the rule's threshold, under the
    /// temperature.
    fn below_the_rule(&self, kelvin: f64) -> String;
    /// The temperature's tip: the rule watches the same (`SAME_SOURCE`).
    fn same_source(&self) -> &'static str;
    /// How many cores, as a badge.
    fn core_count(&self, count: usize) -> String;
    /// The chiplets' card on AMD (`CPU_CHIPLETS`), how many as a badge
    /// (`chiplet_count`), and what their degrees are (`CHIPLET_TDIE`).
    fn cpu_chiplets(&self) -> &'static str;
    fn chiplet_count(&self, count: usize) -> String;
    fn chiplet_tdie(&self) -> &'static str;
    /// Beside the heading of the cores: their order (`CPU_PARTS_ORDER`).
    fn cpu_parts_order(&self) -> &'static str;
    /// Where the package's power comes from, as its tip.
    fn power_source(&self, vendor: &str, module: &str) -> String;
    /// The rule's entry at the foot of the card (`RULE`), its state's tag
    /// (`RULE_ARMED`, `RULE_ACTIVE`), and the lines of the hour
    /// (`RULE_ENTER`, `RULE_EXIT`).
    fn rule(&self) -> &'static str;
    fn rule_armed(&self) -> &'static str;
    fn rule_active(&self) -> &'static str;
    fn rule_enter(&self) -> &'static str;
    fn rule_exit(&self) -> &'static str;
    /// The whole rule in one line.
    fn rule_handover(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String;
    /// Where the thresholds come from, with where the rule would enter by
    /// itself where it was set (`EmergencyInfo.by_itself`).
    fn rule_basis(&self, basis: &str, by_itself: Option<f64>) -> String;
    /// The state of the rule at its threshold with nothing to move
    /// (`AT_EMERGENCY_THRESHOLD`, ADR-0143), what is said of the rule then
    /// (`RULE_NOTHING_TO_MOVE`), the sheet behind its row
    /// (`RULE_NOTHING_TO_MOVE_WHY`), and its threshold in place of the
    /// handover.
    fn at_emergency_threshold(&self) -> &'static str;
    fn rule_nothing_to_move(&self) -> &'static str;
    fn rule_nothing_to_move_why(&self) -> &'static str;
    fn rule_with_nothing_to_move(&self, enter_celsius: f64) -> String;
    /// The limits in the strip at the foot (`TJ_MAX`, `TCC_OFFSET`), a fact
    /// the processor does not report (`NOT_REPORTED`), and what the limit
    /// is by vendor (`LIMIT_WHY_INTEL`, `LIMIT_WHY_AMD`,
    /// `LIMIT_WHY_UNREPORTED`).
    fn tj_max(&self) -> &'static str;
    fn tcc_offset(&self) -> &'static str;
    fn not_reported(&self) -> &'static str;
    fn limit_why_intel(&self) -> &'static str;
    fn limit_why_amd(&self) -> &'static str;
    fn limit_why_unreported(&self) -> &'static str;
    /// What the processor states of its power, as rows of the strip:
    /// the two limits (`POWER_LIMIT_PL1`, `POWER_LIMIT_PL2`), the design
    /// power (`DESIGN_POWER`) and the turbo (`TURBO_CLOCK`).
    fn power_limit_pl1(&self) -> &'static str;
    fn power_limit_pl2(&self) -> &'static str;
    fn design_power(&self) -> &'static str;
    fn turbo_clock(&self) -> &'static str;
    /// A power in watts with its unit.
    fn watts_figure(&self, watts: f64) -> String;
    /// The window a limit is averaged over.
    fn limit_window(&self, seconds: f64) -> String;
    /// One limit's value, and the sheet behind the limits
    /// (`power_limits_why`).
    fn power_limit(&self, watts: f64, window_s: f64, enabled: bool) -> String;
    fn power_limits_why(&self, locked: bool) -> String;
    /// The highest turbo step as the row's value, and every step in the sheet
    /// behind it.
    fn turbo_up_to(&self, megahertz: f64) -> String;
    fn turbo_steps_why(&self, megahertz: &[f64]) -> String;
    /// The reading of the time a power limit held the processor back
    /// (`POWER_LIMITED`), and its tip (`POWER_LIMITED_WHY`).
    fn power_limited(&self) -> &'static str;
    fn power_limited_why(&self) -> &'static str;
    /// The source rows of the strip (`SOURCE_SENSOR`, `SOURCE_MODULE`), and
    /// where the module came from.
    fn source_sensor(&self) -> &'static str;
    fn source_module(&self) -> &'static str;
    fn module_origin(&self, release: &str, file: Option<&str>) -> String;
    /// The groups of the cores' measurements (`CPU_CLOCK`, `CPU_LOAD`,
    /// `CPU_VOLTAGE`), and what the clock is (`CPU_CLOCK_WHY`, beside the
    /// group; `CPU_CLOCK_MEAN_WHY`, beside the mean under the head).
    fn cpu_clock(&self) -> &'static str;
    fn cpu_load(&self) -> &'static str;
    fn cpu_voltage(&self) -> &'static str;
    fn cpu_clock_why(&self) -> &'static str;
    fn cpu_clock_mean_why(&self) -> &'static str;
    /// The NPU's load with its hour (`CPU_NPU`, `CPU_NPU_WHY`, ADR-0215).
    fn cpu_npu(&self) -> &'static str;
    fn cpu_npu_why(&self) -> &'static str;
    /// What an AMD processor gives per core (ADR-0183): the voltage each
    /// core asks for (`CPU_VOLTAGE_REQUESTED`, `CPU_VOLTAGE_REQUESTED_WHY`),
    /// each core's power (`CPU_CORE_POWER`, `CPU_CORE_POWER_WHY`), and the
    /// regulator's two voltages (`REGULATOR_CORE`, `REGULATOR_SOC`,
    /// `REGULATOR_WHY`).
    fn cpu_voltage_requested(&self) -> &'static str;
    fn cpu_voltage_requested_why(&self) -> &'static str;
    fn cpu_core_power(&self) -> &'static str;
    fn cpu_core_power_why(&self) -> &'static str;
    fn regulator_core(&self) -> &'static str;
    fn regulator_soc(&self) -> &'static str;
    fn regulator_why(&self) -> &'static str;
    /// The heading of the processor's hour (`CPU_HISTORY`).
    fn cpu_history(&self) -> &'static str;
    /// The span behind a bar (`OVER_THE_HOUR`), the three numbers beside a
    /// headline (`SPAN_LOWEST`, `SPAN_HIGHEST`, `SPAN_MEAN`), and what the
    /// lighter part of a bar means (`SPAN_LEGEND`).
    fn over_the_hour(&self) -> &'static str;
    fn span_lowest(&self) -> &'static str;
    fn span_highest(&self) -> &'static str;
    fn span_mean(&self) -> &'static str;
    fn span_legend(&self) -> &'static str;
    /// What a group's bars are measured against, in its head; `measurement`
    /// is `temperature`, `clock`, `load`, `voltage` or `power`.
    fn group_scale(&self, measurement: &str, from: f64, to: Option<f64>) -> String;
    /// The temperature's scale with the throttling point as a mark on it
    /// (`group_scale_marked`, ADR-0150).
    fn group_scale_marked(&self, from: f64, to: f64, mark: f64) -> String;
    /// The unit of a clock on the page (`SI_GIGAHERTZ`), and a clock in it
    /// without the unit.
    fn si_gigahertz(&self) -> &'static str;
    fn gigahertz_figure(&self, megahertz: f64) -> String;
    /// A core in the rows of the groups.
    fn core_label(&self, index: usize) -> String;
    /// What a group measured over the hour, as two bare figures
    /// (`group_range`).
    fn group_range(&self, measurement: &str, low: f64, high: f64) -> String;
    /// The switch between the groups' two shapes, read out before its
    /// buttons (`GROUP_SHAPE_CHOICE`), and each on its button
    /// (`group_shape_label`).
    fn group_shape_choice(&self) -> &'static str;
    fn group_shape_label(&self, shape: GroupShape) -> &'static str;
    /// The number on one line of a band's rule.
    fn group_mark(&self, measurement: &str, value: f64, step: f64) -> String;
    /// The page when the processor's temperature cannot be read
    /// (`PROCESSOR_UNREADABLE`).
    fn processor_unreadable(&self) -> &'static str;
    /// A core's class on its badge (ADR-0050): the three ranks
    /// (`CORE_CLASS_FAST`, `CORE_CLASS_MIDDLE`, `CORE_CLASS_THRIFTY`), a rank
    /// beyond them, the badge's tip and the vendor's word for it.
    fn core_class_fast(&self) -> &'static str;
    fn core_class_middle(&self) -> &'static str;
    fn core_class_thrifty(&self) -> &'static str;
    fn core_class_rank_word(&self, rank: usize, count: usize) -> String;
    fn core_class_why(&self, rank: usize, count: usize) -> String;
    fn core_class_vendor_why(&self, vendor: &str, vendor_word: &str) -> String;
    /// One run of equally ranked cores under a band, and what separates the
    /// runs (`CORE_CLASS_RUN_SEPARATOR`).
    fn core_class_run(&self, from: &str, to: &str, badge: &str) -> String;
    fn core_class_run_separator(&self) -> &'static str;
    /// The plan and the mode Windows runs under, for the chip beside the
    /// clock (`power_plan_said`, ADR-0210): once where the two say the same,
    /// each after its name otherwise; and what the chip is (`POWER_PLAN`).
    fn power_plan_said(&self, plan: Option<&str>, mode: Option<&str>) -> String;
    fn power_plan(&self) -> &'static str;
    /// The card of the programs that use the processor most (ADR-0155): its
    /// name (`BUSY_HEAD`), its scale and what that is (`BUSY_SCALE`,
    /// `BUSY_SCALE_WHY`), the first answer (`BUSY_MEASURING`), and why there
    /// are no rows.
    fn busy_head(&self) -> &'static str;
    fn busy_scale(&self) -> &'static str;
    fn busy_scale_why(&self) -> &'static str;
    fn busy_measuring(&self) -> &'static str;
    fn busy_why(&self, code: Option<&str>) -> String;
    /// The processor's particulars (ADR-0285): the badge that opens their
    /// sheet and the sheet's name (`PARTICULARS`), the badge to a screen
    /// reader (`PARTICULARS_OPEN`), the three groups' headings, the names of
    /// the entries, the heading of the instruction sets, a cache's name by
    /// its level and kind (`data`, `instruction`, `unified`, `trace`), and
    /// its associativity - nothing where it is not known.
    fn particulars(&self) -> &'static str;
    fn particulars_open(&self) -> &'static str;
    fn particulars_processor(&self) -> &'static str;
    fn particulars_build(&self) -> &'static str;
    fn particulars_cache(&self) -> &'static str;
    fn particulars_code_name(&self) -> &'static str;
    fn particulars_socket(&self) -> &'static str;
    fn particulars_family(&self) -> &'static str;
    fn particulars_model(&self) -> &'static str;
    fn particulars_stepping(&self) -> &'static str;
    fn particulars_threads(&self) -> &'static str;
    fn particulars_instructions(&self) -> &'static str;
    fn particulars_cache_name(&self, level: u8, kind: &str) -> String;
    fn particulars_cache_ways(&self, ways: Option<u8>, full: bool) -> Option<String>;
    /// What the page shows of the SMU's table (ADR-0183): its heading
    /// (`SMU_TABLE`), the six values' names, and what is not known of TDC and
    /// EDC (`SMU_CURRENTS_WHY`).
    fn smu_table(&self) -> &'static str;
    fn smu_tdc(&self) -> &'static str;
    fn smu_edc(&self) -> &'static str;
    fn smu_fabric_clock(&self) -> &'static str;
    fn smu_uncore_clock(&self) -> &'static str;
    fn smu_memory_clock(&self) -> &'static str;
    fn smu_soc_temperature(&self) -> &'static str;
    fn smu_currents_why(&self) -> &'static str;
    /// The processor's telemetry (ADR-0184): its heading
    /// (`TELEMETRY_HEADING`), what it is (`TELEMETRY_WHAT`), the mark of a
    /// reading on Intel's description alone (`TELEMETRY_UNPROVEN`), the state
    /// the service reports, a region's verdict (`telemetry_region`) and GUID,
    /// and a quantity's name by its field (`telemetry_label`; the field
    /// itself for one this build does not know).
    fn telemetry_heading(&self) -> &'static str;
    fn telemetry_what(&self) -> &'static str;
    fn telemetry_unproven(&self) -> &'static str;
    fn telemetry_state(&self, state: &str, reason: Option<&str>) -> String;
    fn telemetry_region(&self, reason: Option<&str>) -> String;
    fn telemetry_guid(&self, guid: u32) -> String;
    fn telemetry_label<'a>(&self, field: &'a str) -> &'a str;

    // The memory's page (F-035, ADR-0032, ADR-0158).

    /// Behind the first reading and the part in use (`MEMORY_PHYSICAL_WHY`).
    fn memory_physical_why(&self) -> &'static str;
    /// Under the second reading (`MEMORY_AVAILABLE_WHY`), and behind it and
    /// the part available (`MEMORY_AVAILABLE_DIFF`).
    fn memory_available_why(&self) -> &'static str;
    fn memory_available_diff(&self) -> &'static str;
    /// Behind the free part (`MEMORY_FREE_DIFF`).
    fn memory_free_diff(&self) -> &'static str;
    /// The promise (`MEMORY_COMMIT`), what it is (`MEMORY_COMMIT_WHY`), its
    /// scale (`MEMORY_COMMIT_SCALE_WHY`) and the mark across its bar
    /// (`memory_commit_mark_why`).
    fn memory_commit(&self) -> &'static str;
    fn memory_commit_why(&self) -> &'static str;
    fn memory_commit_scale_why(&self) -> &'static str;
    fn memory_commit_mark_why(&self, whole: &str) -> String;
    /// The breakdown's heading and its source (`MEMORY_BREAKDOWN`,
    /// `MEMORY_SOURCE`), its two groups (`MEMORY_PARTS`, `MEMORY_PROMISE`)
    /// and the rows read against the rest (`MEMORY_LIMIT`, `MEMORY_TOTAL`).
    fn memory_breakdown(&self) -> &'static str;
    fn memory_source(&self) -> &'static str;
    fn memory_parts(&self) -> &'static str;
    fn memory_promise(&self) -> &'static str;
    fn memory_limit(&self) -> &'static str;
    fn memory_total(&self) -> &'static str;
    /// The hour's heading (`MEMORY_HISTORY`) and the sentence under it
    /// (`MEMORY_HISTORY_WHY`).
    fn memory_history(&self) -> &'static str;
    fn memory_history_why(&self) -> &'static str;
    /// Behind the identifiers at the head's far end (`MEMORY_IDS_WHY`) and
    /// behind "nur lesend" (`MEMORY_READ_ONLY_WHY`).
    fn memory_ids_why(&self) -> &'static str;
    fn memory_read_only_why(&self) -> &'static str;
    /// Where the service reports no memory (`MEMORY_UNREADABLE`).
    fn memory_unreadable(&self) -> &'static str;
    /// Why a figure is missing: no value this cycle (`MEMORY_NO_READING`),
    /// no whole to take a share of (`MEMORY_NO_SHARE`).
    fn memory_no_reading(&self) -> &'static str;
    fn memory_no_share(&self) -> &'static str;
    /// What the memory is fitted with (ADR-0154): the block's heading, its
    /// source and the sentence behind it (`MODULES_HEAD`, `MODULES_SOURCE`,
    /// `MODULES_SOURCE_WHY`), a size the firmware does not give
    /// (`MODULE_SIZE_UNKNOWN`), a form by its code (`module_form`; the code
    /// itself for one this build does not know), the speeds
    /// (`module_speed`), a place and the places of a line (`module_place`,
    /// `module_places`), and the empty sockets.
    fn modules_head(&self) -> &'static str;
    fn modules_source(&self) -> &'static str;
    fn modules_source_why(&self) -> &'static str;
    fn module_size_unknown(&self) -> &'static str;
    fn module_form<'a>(&self, code: &'a str) -> &'a str;
    fn module_speed(&self, speed: Option<u32>, configured: Option<u32>) -> String;
    fn module_place(&self, place: Option<&str>, bank: Option<&str>) -> String;
    fn module_places(&self, places: &[String]) -> String;
    fn modules_free(&self, count: usize) -> String;
    /// The modules' temperatures (ADR-0180): the block's heading, its source
    /// and the sentence behind it (`MODULE_TEMPS_HEAD`,
    /// `MODULE_TEMPS_SOURCE`, `MODULE_TEMPS_SOURCE_WHY`), a module not read
    /// (`MODULE_TEMP_UNREADABLE`), a module by its place on the bus and what
    /// that place is, and why a module or the bus is not read
    /// (`module_temp_reason`; the code itself for one this build does not
    /// know).
    fn module_temps_head(&self) -> &'static str;
    fn module_temps_source(&self) -> &'static str;
    fn module_temps_source_why(&self) -> &'static str;
    fn module_temp_unreadable(&self) -> &'static str;
    fn module_on_bus(&self, slot: u8) -> String;
    fn module_on_bus_why(&self, slot: u8) -> String;
    fn module_temp_reason<'a>(&self, code: &'a str) -> &'a str;

    // The curve editor's frame and plot: the profiles' tabs, the bar of the
    // changes, the list of curves, a curve's head, history, findings and
    // refusals, the surface, the preview, the plot, the table of points,
    // the reading now and the dialog that applies.

    /// The heading over the list of curves (`CURVES`), and what it says
    /// without one (`NO_CURVES`).
    fn curves_heading(&self) -> &'static str;
    fn no_curves(&self) -> &'static str;
    /// Under a curve no output follows (`NO_FAN`).
    fn no_fan(&self) -> &'static str;
    /// In a curve's card where its kind has no line over the temperature
    /// to draw small - a combination, a sync curve, an auto curve
    /// (ADR-0275).
    fn card_no_shape(&self) -> &'static str;
    /// The fans that follow a curve, for a screen reader, which the row's
    /// button is described by.
    fn fans_listed(&self, fans: &[&str]) -> String;
    /// The mark of a curve the service warned about (`CURVE_DANGEROUS`).
    fn curve_dangerous(&self) -> &'static str;
    /// The tip of the name field over a curve (`RENAME_CURVE`).
    fn rename_curve(&self) -> &'static str;
    /// Undo and redo, and their tips with what the step did (`UNDO`,
    /// `REDO`, `undo_tip`, `redo_tip`, `step_said`).
    fn undo(&self) -> &'static str;
    fn redo(&self) -> &'static str;
    /// The tip of "Übernehmen" in the bar for open changes, with its key
    /// (`APPLY_TIP`).
    fn apply_tip(&self) -> &'static str;
    fn undo_tip(&self, said: Option<&str>) -> String;
    fn redo_tip(&self, said: Option<&str>) -> String;
    fn step_said(&self, what: &str, name: Option<&str>) -> String;
    /// The bar for open changes (`APPLY`, `DISCARD`, `changes_open`).
    fn apply(&self) -> &'static str;
    fn discard(&self) -> &'static str;
    fn changes_open(&self, count: usize) -> String;
    /// The heading over the plot, of duties and of speeds (`PLOT_TITLE`,
    /// `PLOT_TITLE_RPM`).
    fn plot_title(&self) -> &'static str;
    fn plot_title_rpm(&self) -> &'static str;
    /// The choice of a preview (`PREVIEW_AGAINST`, `PREVIEW_NONE`,
    /// `preview_option`, `preview_of`, `PREVIEW_WHY`).
    fn preview_against(&self) -> &'static str;
    fn preview_none(&self) -> &'static str;
    fn preview_option(&self, name: &str, follows: bool, writable: bool) -> String;
    fn preview_of(&self, name: &str) -> String;
    fn preview_why(&self) -> &'static str;
    /// The legend of the plot (`RISING`, `FALLING`, `THIS_CURVE`,
    /// `SAVED_CURVE`, `PLOT_TARGET`, `PLOT_TARGET_HELD`, `PLOT_ACTUAL`,
    /// `PLOT_HYSTERESIS_BAND`, `mark_computed`, `COMPUTED_HERE`).
    fn rising(&self) -> &'static str;
    fn falling(&self) -> &'static str;
    fn this_curve(&self) -> &'static str;
    fn saved_curve(&self) -> &'static str;
    fn plot_target(&self) -> &'static str;
    fn plot_target_held(&self) -> &'static str;
    fn plot_actual(&self) -> &'static str;
    fn plot_hysteresis_band(&self) -> &'static str;
    fn mark_computed(&self, mark: &str) -> String;
    fn computed_here(&self) -> &'static str;
    /// How a point is edited, under the plot (`HOW_TO_EDIT`).
    fn how_to_edit(&self) -> &'static str;
    /// The temperature axis's name, in the unit chosen
    /// (`PLOT_TEMPERATURE_AXIS`).
    fn plot_temperature_axis(&self) -> String;
    /// The operating point's label (`right_now`, `right_now_apart`,
    /// `hysteresis_holds`).
    fn right_now(&self, celsius: f64, value: f64, si: &str) -> String;
    fn right_now_apart(
        &self,
        celsius: f64,
        target: f64,
        actual: Option<f64>,
        why: &str,
        si: &str,
    ) -> String;
    fn hysteresis_holds(&self, room: f64) -> String;
    /// The plot's captions (`unreachable`, `stops_below`, `starts_with`,
    /// `start_why`, `floor_label`, `ceiling_label`, `HOLDS_STILL`).
    fn unreachable(&self, minimum: f64, may_stop: bool, si: &str) -> String;
    fn stops_below(&self, stop: f64, si: &str) -> String;
    fn starts_with(&self, start: f64, si: &str) -> String;
    fn start_why(&self, start: f64, si: &str) -> String;
    fn floor_label(&self, value: f64, si: &str) -> String;
    fn ceiling_label(&self, value: f64, si: &str) -> String;
    fn holds_still(&self) -> &'static str;
    /// The point table (`POINTS`, `TEMPERATURE`, `OUTPUT`, `EFFECTIVE`,
    /// `EFFECTIVE_WHY`, `NO_CONVERSION`, `REMOVE`, `ADD_POINT`,
    /// `NO_ROOM_FOR_POINT`).
    fn points_heading(&self) -> &'static str;
    fn temperature_column(&self) -> &'static str;
    fn output_column(&self) -> &'static str;
    fn effective_column(&self) -> &'static str;
    fn effective_why(&self) -> &'static str;
    fn no_conversion(&self) -> &'static str;
    fn remove(&self) -> &'static str;
    fn add_point(&self) -> &'static str;
    fn no_room_for_point(&self) -> &'static str;
    /// The band of findings and the question before storing
    /// (`CURVE_WARNING_LEAD`, `CURVE_WARNING_TITLE`, `CURVE_WARNING_BODY`,
    /// `CURVE_WARNING_KEEP`, `CANCEL`, `curve_warning`).
    fn curve_warning_lead(&self) -> &'static str;
    fn curve_warning_title(&self) -> &'static str;
    fn curve_warning_body(&self) -> &'static str;
    fn curve_warning_keep(&self) -> &'static str;
    fn cancel(&self) -> &'static str;
    fn curve_warning(&self, issue: &hwcockpit_config::Issue) -> String;
    /// The editor's own findings (`warns_below_minimum`, `warns_stops_hot`,
    /// `NEVER_RUNS`).
    fn warns_below_minimum(&self, minimum: f64) -> String;
    fn warns_stops_hot(&self, celsius: f64) -> String;
    fn never_runs(&self) -> &'static str;
    /// The question after a stored document that is heard (`curve_kept`,
    /// `CONFIRM_TITLE`, `CONFIRM_BODY`, `KEEP`, `TAKE_BACK`), and the receipt
    /// of one that is not yet (`curve_not_in_force`, ADR-0242): every output
    /// with the BIOS - in the words of the page "Ausgänge"
    /// (`tuned_not_in_force`) - or nothing it changed followed by an output
    /// of the running profile.
    fn curve_kept(&self, name: &str) -> String;
    fn curve_not_in_force(&self, released: bool) -> String;
    fn confirm_title(&self) -> &'static str;
    fn confirm_body(&self) -> String;
    fn keep(&self) -> &'static str;
    fn take_back(&self) -> &'static str;
    /// Why nothing can be stored without the service (`NO_SERVICE_EDIT`).
    fn no_service_edit(&self) -> &'static str;
    /// Why the output gets something else than the curve asks for
    /// (`ACTUAL_HELD_AND_RAMPS`, `ACTUAL_LAGS`, `ACTUAL_OTHER_CURVE`,
    /// `ACTUAL_UNAPPLIED`).
    fn actual_held_and_ramps(&self) -> &'static str;
    fn actual_lags(&self) -> &'static str;
    fn actual_other_curve(&self) -> &'static str;
    fn actual_unapplied(&self) -> &'static str;
    /// "+ Profil" after the tabs (`ADD_PROFILE`).
    fn add_profile(&self) -> &'static str;
    /// The bar over a profile that does not run (`profile_not_running`,
    /// `activate_named`).
    fn profile_not_running(&self, shown: &str, running: Option<&str>) -> String;
    fn activate_named(&self, profile: &str) -> String;
    /// The banners over the workbench (`CHANGED_ELSEWHERE`, `RELOAD`,
    /// `REVERT_FAILED`).
    fn changed_elsewhere(&self) -> &'static str;
    fn reload(&self) -> &'static str;
    fn revert_failed(&self) -> &'static str;
    /// The question before "Neu laden" puts what is stored in place of the
    /// draft (ADR-0243; `RELOAD_QUESTION`, `RELOAD_BODY`).
    fn reload_question(&self) -> &'static str;
    fn reload_body(&self) -> &'static str;
    /// A curve, an output, a custom sensor or a profile changed here and
    /// elsewhere (ADR-0243): the banner's sentence by its `kind` - `curve`,
    /// `output`, `sensor`, `profile` - and its two answers (`KEEP_MINE`,
    /// `TAKE_STORED`).
    fn conflict_said(&self, kind: &str, name: &str) -> String;
    fn keep_mine(&self) -> &'static str;
    fn take_stored(&self) -> &'static str;
    /// Why "Übernehmen" waits while a conflict stands: the names of what is
    /// to be decided.
    fn conflicts_first(&self, names: &[&str]) -> String;
    /// Before a configuration (`NO_CONFIG_OFFLINE`).
    fn no_config_offline(&self) -> &'static str;
    /// The configuration could not be read, and why, as one sentence after
    /// the other (`CONFIG_LOAD_FAILED`).
    fn config_load_failed(&self, code: &str) -> String;
    /// Where a kind draws no surface (`NO_POINTS`): its settings stand
    /// under it since ADR-0275.
    fn no_points(&self) -> &'static str;
    /// The operating point's section (`RIGHT_NOW`).
    fn right_now_heading(&self) -> &'static str;
    /// An empty profile (`profile_has_no_curve`, `NO_CURVES_WHY`): every fan
    /// with the BIOS, or, where the machine has no output that can be
    /// driven, that it has no fan to control.
    fn profile_has_no_curve(&self, profile: &str, controllable: bool) -> String;
    fn no_curves_why(&self) -> &'static str;

    // The curve editor's right column.

    /// The unit switch (`UNIT`, `PERCENT_MODE`, `RPM_MODE`, `SI_PERCENT`,
    /// `SI_RPM`, `NOT_CALIBRATED`).
    fn unit_heading(&self) -> &'static str;
    fn percent_mode(&self) -> &'static str;
    fn rpm_mode(&self) -> &'static str;
    fn si_percent(&self) -> &'static str;
    fn si_rpm(&self) -> &'static str;
    fn not_calibrated(&self) -> &'static str;
    /// Why there is no operating point, and where one came from
    /// (`NO_OPERATING_POINT`, `NO_OPERATING_POINT_KIND`,
    /// `NO_OPERATING_POINT_CONTROL`, `POINT_FROM_CONTROL`).
    fn no_operating_point(&self) -> &'static str;
    fn no_operating_point_kind(&self) -> &'static str;
    fn no_operating_point_control(&self) -> &'static str;
    fn point_from_control(&self) -> &'static str;
    /// A linear curve's four numbers (`MIN_TEMPERATURE`, `MAX_TEMPERATURE`,
    /// `MIN_OUTPUT`, `MAX_OUTPUT`).
    fn min_temperature(&self) -> &'static str;
    fn max_temperature(&self) -> &'static str;
    fn min_output(&self) -> &'static str;
    fn max_output(&self) -> &'static str;
    /// A trigger's five (`IDLE_TEMPERATURE`, `LOAD_TEMPERATURE`,
    /// `IDLE_OUTPUT`, `LOAD_OUTPUT`, `HOLD_TIME`, `HOLD_WHY`, `TRIGGER_WHY`).
    fn idle_temperature(&self) -> &'static str;
    fn load_temperature(&self) -> &'static str;
    fn idle_output(&self) -> &'static str;
    fn load_output(&self) -> &'static str;
    fn hold_time(&self) -> &'static str;
    fn hold_why(&self) -> &'static str;
    fn trigger_why(&self) -> &'static str;
    /// A mix's function and inputs (`ADD`, `ADD_INPUT`, `MIX_FUNCTION`,
    /// `MIX_INPUTS`, `MOVE_UP`, `MOVE_DOWN`, `ORDER_MATTERS`,
    /// `TOO_FEW_INPUTS`, `TOO_MANY_INPUTS`).
    fn add_word(&self) -> &'static str;
    fn add_input(&self) -> &'static str;
    fn mix_function(&self) -> &'static str;
    fn mix_inputs(&self) -> &'static str;
    fn move_up(&self) -> &'static str;
    fn move_down(&self) -> &'static str;
    fn order_matters(&self) -> &'static str;
    fn too_few_inputs(&self) -> &'static str;
    fn too_many_inputs(&self) -> &'static str;
    /// An auto curve's loop (`TARGET_TEMPERATURE`, `DEADBAND`,
    /// `DEADBAND_WHY`, `STEP_SIZE`, `step_why`, `OUTPUT_FLOOR`,
    /// `OUTPUT_CEILING`, `AUTO_WHY`).
    fn target_temperature(&self) -> &'static str;
    fn deadband(&self) -> &'static str;
    fn deadband_why(&self) -> &'static str;
    fn step_size(&self) -> &'static str;
    fn step_why(&self, rpm: bool) -> &'static str;
    fn output_floor(&self) -> &'static str;
    fn output_ceiling(&self) -> &'static str;
    fn auto_why(&self) -> &'static str;
    /// A sync curve's output and shift (`FOLLOWS`, `SYNC_OFFSET`,
    /// `SYNC_ABSOLUTE`, `SYNC_PROPORTIONAL`, `SYNC_WHY`, `SYNC_NO_CONTROL`,
    /// `sync_offset_why`).
    fn follows(&self) -> &'static str;
    fn sync_offset(&self) -> &'static str;
    fn sync_absolute(&self) -> &'static str;
    fn sync_proportional(&self) -> &'static str;
    fn sync_why(&self) -> &'static str;
    fn sync_no_control(&self) -> &'static str;
    fn sync_offset_why(&self, absolute: bool) -> &'static str;
    /// The band of a graph and a linear curve (`BEHAVIOUR`, `HYSTERESIS`,
    /// `hysteresis_why`, `IGNORE_AT_LIMITS`, `IGNORE_AT_LIMITS_WHY`).
    fn behaviour(&self) -> &'static str;
    fn hysteresis(&self) -> &'static str;
    fn hysteresis_why(&self, kelvin: f64) -> String;
    fn ignore_at_limits(&self) -> &'static str;
    fn ignore_at_limits_why(&self) -> &'static str;
    /// The outputs' limits (`LIMITS`, `MINIMUM`, `STOP`, `MAY_STAND`,
    /// `standing_why`, `pump_never_stands`, `FALLBACK`, `FALLBACK_CHOICE`,
    /// `FALLBACK_FIXED`, `FALLBACK_WHEN`, `fallback_keeper`, `fallback_pump`,
    /// `fallback_why`, `FALLBACK_FULL`, `FALLBACK_UNREGULATED`,
    /// `refused_here`, `CONTROL_PARAMS_ELSEWHERE`, `set_at_fan`,
    /// `ramps_said`).
    fn limits(&self) -> &'static str;
    fn minimum(&self) -> &'static str;
    fn stop(&self) -> &'static str;
    fn may_stand(&self) -> &'static str;
    fn standing_why(&self, capable: bool, needs_release: bool, allowed: bool) -> &'static str;
    fn standing_processor(&self) -> &'static str;
    fn needs_manage_standing(&self) -> &'static str;
    /// Why a change only the right to manage may make did not happen, where
    /// the command line run elevated was to make it (`floor`, ADR-0263) or
    /// a session with the right stored it itself: a declined prompt, the
    /// command line's own ends, and every other refusal of a store - the
    /// warnings it brings said by `warnings`.
    fn floor_refusal(&self, code: &str, warnings: &str) -> String;
    /// What an undecided standstill comes to, said where the box is locked
    /// as not allowed although the fan stands at nought today.
    fn standing_undecided(&self) -> &'static str;
    fn pump_never_stands(&self, name: Option<&str>) -> String;
    fn fallback(&self) -> &'static str;
    fn fallback_choice(&self) -> &'static str;
    fn fallback_fixed(&self) -> &'static str;
    fn fallback_when(&self) -> &'static str;
    fn fallback_keeper(&self, control: &str) -> String;
    fn fallback_pump(&self, control: &str) -> String;
    fn fallback_why(&self, fixed: Option<f64>, floor: f64, control: &str) -> String;
    /// An output without an automatic of its own runs at full without a
    /// reading where no fixed duty is stored (ADR-0250): the choice in place
    /// of `fallback_keeper`, and the sentence in place of `fallback_why`.
    fn fallback_full(&self) -> &'static str;
    fn fallback_unregulated(&self) -> &'static str;
    fn refused_here(&self, message: &str) -> String;
    fn control_params_elsewhere(&self) -> &'static str;
    fn set_at_fan(&self, name: Option<&str>) -> String;
    fn ramps_said(&self, rise: Option<f64>, fall: Option<f64>) -> String;
    /// The source and its picker (`SOURCE`, `SENSOR`, `SENSOR_SEARCH`,
    /// `SENSOR_LIST`, `SENSOR_NONE_FOUND`, `SENSOR_GONE_GROUP`,
    /// `device_group`, `IMPLAUSIBLE`, `IMPLAUSIBLE_WHY`, `CUSTOM_TAG`,
    /// `PENDING`, `PENDING_SOURCE`, `SOURCE_STILL`, `SOURCE_STILL_MARK`,
    /// `source_gone`, `source_stale`).
    fn source(&self) -> &'static str;
    fn sensor_label(&self) -> &'static str;
    fn sensor_search(&self) -> &'static str;
    fn sensor_list(&self) -> &'static str;
    fn sensor_none_found(&self) -> &'static str;
    fn sensor_gone_group(&self) -> &'static str;
    fn device_group(&self, title: &str, detail: Option<&str>) -> String;
    fn implausible(&self) -> &'static str;
    fn implausible_why(&self) -> String;
    fn custom_tag(&self) -> &'static str;
    fn pending(&self) -> &'static str;
    fn pending_source(&self) -> &'static str;
    fn source_still(&self) -> &'static str;
    fn source_still_mark(&self) -> &'static str;
    fn source_gone(&self, sensor: &str) -> String;
    fn source_stale(&self, sensor: &str) -> String;
    /// The one line under a curve's settings (`MIXED_INTO`).
    fn mixed_into(&self) -> &'static str;
    /// The bar over a custom sensor.
    fn custom_type<'a>(&self, kind: &'a str) -> &'a str;
    fn custom_type_hint(&self, kind: &str) -> &'static str;
    /// What each kind of curve does, behind its button.
    fn curve_kind_hint(&self, kind: &str) -> &'static str;

    // The curve editor's fans and custom sensors.

    /// "Lüfter dieser Kurve" (`FANS_OF_CURVE`, `ADD_FANS`, `NO_FANS_YET`,
    /// `NO_OUTPUT_TO_CONTROL`, `fan_now`, `fan_would`, `release_fan`,
    /// `spin_mark`, `spin_why`).
    fn fans_of_curve(&self) -> &'static str;
    fn add_fans(&self) -> &'static str;
    fn no_fans_yet(&self) -> &'static str;
    fn no_output_to_control(&self) -> &'static str;
    fn fan_now(&self, percent: f64) -> String;
    fn fan_would(&self, percent: f64) -> String;
    fn release_fan(&self, fan: &str, control: &str) -> String;
    fn spin_mark(&self, spin: crate::fan_header::Spin, rpm: Option<f64>) -> String;
    fn spin_why(&self, spin: crate::fan_header::Spin) -> &'static str;
    /// The selection behind its "+" (`NOTHING_TO_ADD`, `OFFER_READ_ONLY`,
    /// `no_controls`, `offer_moves`, `offer_waits`, `mode_auto`).
    fn nothing_to_add(&self) -> &'static str;
    fn offer_read_only(&self) -> &'static str;
    fn no_controls(&self, chip: bool) -> &'static str;
    fn offer_moves(&self, curve: &str) -> String;
    fn offer_waits(&self, wait: crate::owed::Wait) -> &'static str;
    fn mode_auto(&self, control: &str) -> String;
    /// The custom sensors under the list (`CREATE`, `CUSTOM_TYPE`, `NAME`,
    /// `NAME_EXAMPLE`, `NEW_SENSOR`, `NO_CUSTOM_WHY`, `PENDING_WHY`,
    /// `SENSOR_REFUSED`, `TOO_MANY_CUSTOM`, `id_will_be`, `custom_summary`).
    fn create(&self) -> &'static str;
    fn sensor_type(&self) -> &'static str;
    fn name_label(&self) -> &'static str;
    fn name_example(&self) -> &'static str;
    fn new_sensor(&self) -> &'static str;
    fn no_custom_why(&self) -> &'static str;
    fn pending_why(&self) -> &'static str;
    fn sensor_refused(&self) -> &'static str;
    fn too_many_custom(&self) -> &'static str;
    fn id_will_be(&self, id: &str) -> String;
    fn custom_summary(
        &self,
        sensor: &hwcockpit_config::CustomSensor,
        name_of: &dyn Fn(&str) -> Option<String>,
    ) -> String;
    /// A custom sensor's workbench (`CUSTOM_NO_VALUE`,
    /// `CUSTOM_VALUE_STORED`, `DELETE_SENSOR`, `ID_LABEL`, `ID_STAYS`,
    /// `LOOPS_LEFT_OUT`, `MIX_INVALID_WHY`, `NAME_NEEDED`,
    /// `SENSORS_HARDWARE`, `SENSOR_INPUTS`, `SENSOR_TOO_FEW`, `SHIFT`,
    /// `SHIFT_FACTOR`, `SHIFT_DEGREES`, `SUBTRACT_ORDER`, `UNUSED`,
    /// `USED_BY`, `WINDOW`, `shift_why`, `still_used`, `window_why`,
    /// `with_reading`, `curve_named`, `sensor_named`).
    fn custom_no_value(&self) -> &'static str;
    fn custom_value_stored(&self) -> &'static str;
    fn delete_sensor(&self) -> &'static str;
    fn id_label(&self) -> &'static str;
    fn id_stays(&self) -> &'static str;
    fn loops_left_out(&self) -> &'static str;
    fn mix_invalid_why(&self) -> &'static str;
    fn name_needed(&self) -> &'static str;
    fn sensors_hardware(&self) -> &'static str;
    fn sensor_inputs(&self) -> &'static str;
    fn sensor_too_few(&self) -> &'static str;
    fn shift(&self) -> &'static str;
    fn shift_factor(&self) -> &'static str;
    fn shift_degrees(&self) -> &'static str;
    fn subtract_order(&self) -> &'static str;
    fn unused(&self) -> &'static str;
    fn used_by(&self) -> &'static str;
    fn time_window(&self) -> &'static str;
    fn shift_why(&self, offset: hwcockpit_config::SensorOffset) -> String;
    fn still_used(&self, users: &[&str]) -> String;
    fn window_why(&self, seconds: f64) -> String;
    fn with_reading(&self, name: &str, value: f64) -> String;
    fn curve_named(&self, name: &str) -> String;
    fn sensor_named(&self, name: &str) -> String;
    /// Why a temperature was worked out in the window (`COMPUTED_HERE_WHY`,
    /// `COMPUTED_HERE_UNAVERAGED`, ADR-0111).
    fn computed_here_why(&self) -> &'static str;
    fn computed_here_unaveraged(&self) -> &'static str;

    // --- The page "Ausgänge" -------------------------------------------------

    /// Its head and bands (`RELEASED_NOW`, `RELEASED_NOW_WHY`,
    /// `RELEASE_ALL_WHY`, `FOREIGN_WRITE`, `FOREIGN_WRITE_RECLAIM`,
    /// `FOREIGN_WRITE_WHY`, `NEEDS_OPERATE_RECLAIM`,
    /// `foreign_write_reclaim_all`, `CONSENT_GIVE`, `CONSENT_GIVEN_WHY`,
    /// `CONSENT_QUESTION`, `NEEDS_OPERATE_CONSENT`, `consent_chip`,
    /// `consent_refusal`).
    fn released_now(&self) -> &'static str;
    fn released_now_why(&self) -> &'static str;
    fn release_all_why(&self) -> &'static str;
    fn foreign_write(&self) -> &'static str;
    fn foreign_write_reclaim(&self) -> &'static str;
    fn foreign_write_why(&self) -> String;
    /// The band's sentence in place of `FOREIGN_WRITE_WHY` where `left` of
    /// the `foreign` outputs another program writes to were left with it,
    /// their hand-back refused (`foreign_unreturned`, ADR-0272): no
    /// hand-back claimed that did not happen (found on 2026-11-20).
    fn foreign_unreturned_why(&self, foreign: usize, left: usize) -> String;
    fn needs_operate_reclaim(&self) -> &'static str;
    fn foreign_write_reclaim_all(&self, count: usize) -> String;
    fn consent_give(&self) -> &'static str;
    fn consent_given_why(&self) -> &'static str;
    fn consent_question(&self) -> &'static str;
    fn needs_operate_consent(&self) -> &'static str;
    /// Said under the question where the session lacks the right to manage:
    /// a new consent is given by the command line run elevated, one prompt
    /// (`NEEDS_MANAGE_CONSENT`, ADR-0262).
    fn needs_manage_consent(&self) -> &'static str;
    fn consent_chip(&self, model: &str) -> String;
    fn consent_refusal(&self, code: &str) -> String;
    /// Why a consent the command line was run elevated for did not come
    /// (`consent`, ADR-0262): a declined prompt, the command line's own end
    /// for the right, and every other end of an elevated run.
    fn consent_elevated_refusal(&self, code: &str) -> String;
    /// The question before one output nothing can check beforehand is
    /// taken over (ADR-0252): its heading by the output's name, the
    /// question - the bracket the reason, a pump or no speed signal -, what
    /// follows a yes (`OUTPUT_CONSENT_GIVEN_WHY`), and why its consent did
    /// not come, asked of the service or of the command line run elevated.
    fn consent_output(&self, name: &str) -> String;
    fn output_consent_question(&self, pump: bool) -> String;
    fn output_consent_given_why(&self) -> &'static str;
    fn output_consent_refusal(&self, code: &str) -> String;
    fn output_consent_elevated_refusal(&self, code: &str) -> String;
    /// The picture (`FLOW`, `FLOW_LINES`, `LANE_*`, `CURVE_UNUSED`,
    /// `NO_CURVES_YET`, `READ_ONLY`, `curves_unused`, `flow_now`,
    /// `profile_assigned_said`).
    fn flow(&self) -> &'static str;
    fn flow_lines(&self) -> &'static str;
    fn lane_sensors(&self) -> &'static str;
    fn lane_sensors_what(&self) -> &'static str;
    fn lane_curves(&self) -> &'static str;
    fn lane_curves_what(&self) -> &'static str;
    fn lane_controls(&self) -> &'static str;
    fn lane_controls_what(&self) -> &'static str;
    fn curve_unused(&self) -> &'static str;
    fn no_curves_yet(&self) -> &'static str;
    fn output_read_only(&self) -> &'static str;
    fn curves_unused(&self, count: usize) -> String;
    fn flow_now(&self, said: &str) -> String;
    fn profile_assigned_said(&self, taken: usize, all: usize) -> String;
    /// The rows (`CONTROL_ROWS`, `CONTROL_OUTPUT`, `CONTROL_MODE`,
    /// `CONTROL_HOUR`, `CONTROL_NO_HOUR`, `CONTROL_NO_HOUR_WHY`, `MODE_CURVE`,
    /// `MODE_MANUAL`, `CALIBRATE_FIRST`, `CALIBRATE_FIRST_WHY`,
    /// `CONSENT_WAITING`, `CONSENT_WAITING_WHY`, `PROVE_FIRST`,
    /// `PROVE_FIRST_WHY`, `mode_itself`, `reason_why`).
    fn control_rows(&self) -> &'static str;
    fn control_output(&self) -> &'static str;
    fn control_mode(&self) -> &'static str;
    fn control_hour(&self) -> &'static str;
    fn control_no_hour(&self) -> &'static str;
    fn control_no_hour_why(&self) -> &'static str;
    fn mode_curve(&self) -> &'static str;
    fn mode_manual(&self) -> &'static str;
    fn calibrate_first(&self) -> &'static str;
    fn calibrate_first_why(&self) -> &'static str;
    fn consent_waiting(&self) -> &'static str;
    fn consent_waiting_why(&self) -> &'static str;
    /// Why an output nothing can check beforehand waits under its row, the
    /// reason in the bracket as in its question (ADR-0252).
    fn output_consent_waiting_why(&self, pump: bool) -> String;
    fn prove_first(&self) -> &'static str;
    fn prove_first_why(&self) -> &'static str;
    fn mode_itself(&self, control: &str) -> String;
    fn reason_why(&self, code: &str, duty: Option<f64>, control: &str) -> Option<String>;
    /// An opened row (`CONTROL_IDENTITY`, `CONTROL_IDENTITY_SAVE`,
    /// `CONTROL_NAME_EMPTY`, `NEEDS_OPERATE_IDENTITY`, `ROLE`, `ROLE_NONE`,
    /// `ROLE_PUMP_IN_SETUP`, `ROLE_PUMP_KEPT`, `ROLE_CPU_KEEPS_TURNING` - said
    /// in the setup's roles as well -, `CONTROL_NO_DUTY_HOUR`,
    /// `CONTROL_NO_TACHO`, `CONTROL_SET`, `ASSIGN_ON_CURVES`, `CONTROL_ALL`,
    /// `CONTROL_CURVE`, `CONTROL_ASKS`, `CONTROL_ASKS_ELSEWHERE`,
    /// `CONTROL_ROLE`, `STANDING_ALLOWED`, `STANDING_BLOCKED`, `control_floor`,
    /// `follows_in_running`, `fixed_in_running`, `board_in_running`,
    /// `card_port_why`).
    fn control_identity(&self) -> &'static str;
    fn control_identity_save(&self) -> &'static str;
    fn control_name_empty(&self) -> &'static str;
    fn needs_operate_identity(&self) -> &'static str;
    fn role_label(&self) -> &'static str;
    fn role_none(&self) -> &'static str;
    fn role_pump_in_setup(&self) -> &'static str;
    fn role_pump_kept(&self) -> &'static str;
    fn role_cpu_keeps_turning(&self) -> &'static str;
    fn control_no_duty_hour(&self) -> &'static str;
    fn control_no_tacho(&self) -> &'static str;
    fn control_set(&self) -> &'static str;
    fn assign_on_curves(&self) -> &'static str;
    fn control_all(&self) -> &'static str;
    fn control_curve(&self) -> &'static str;
    fn control_asks(&self) -> &'static str;
    fn control_asks_elsewhere(&self) -> &'static str;
    fn control_role(&self) -> &'static str;
    fn standing_allowed(&self) -> &'static str;
    fn standing_blocked(&self) -> &'static str;
    fn control_floor(&self, percent: f64, measured: bool) -> String;
    fn follows_in_running(&self, profile: Option<&str>) -> (String, String);
    fn fixed_in_running(&self, percent: f64, profile: Option<&str>) -> String;
    fn board_in_running(&self, control: &str, profile: Option<&str>) -> String;
    fn card_port_why(&self, lowest: f64) -> String;
    /// The bench (`IDENTIFY`, `IDENTIFY_STOP`, `IDENTIFY_WHY`,
    /// `IDENTIFIED_NONE`, `NEEDS_OPERATE_IDENTIFY`, `CALIBRATE`, `CALIBRATED`,
    /// `CALIBRATION_RUNNING`, `WATCH`, `NEEDS_OPERATE`, `ANOTHER_RUNNING`,
    /// `CONSENT_FIRST`, `PUMP_NOT_MEASURED`, `PROOF_HOLDS_BENCH`, `UNPROVEN`,
    /// `identifying_at`, `identified_one`, `identified_several`,
    /// `identify_problem`, `identify_refusal`, `calibration_problem`,
    /// `calibration_refusal`, `calibrated_why`).
    fn identify(&self) -> &'static str;
    fn identify_stop(&self) -> &'static str;
    fn identify_why(&self) -> &'static str;
    fn identified_none(&self) -> &'static str;
    fn needs_operate_identify(&self) -> &'static str;
    fn calibrate(&self) -> &'static str;
    fn calibrated(&self) -> &'static str;
    fn calibration_running(&self) -> &'static str;
    fn watch(&self) -> &'static str;
    fn proof_running(&self) -> &'static str;
    fn needs_operate(&self) -> &'static str;
    fn another_running(&self) -> &'static str;
    fn consent_first(&self) -> &'static str;
    fn pump_not_measured(&self) -> &'static str;
    fn proof_holds_bench(&self) -> &'static str;
    fn unproven_why(&self) -> &'static str;
    fn identifying_at(&self, duty: Option<f64>) -> String;
    fn identified_one(&self, sensor: &str, high: f64, low: f64) -> String;
    fn identified_several(&self, sensors: &[String]) -> String;
    fn identify_problem(&self, code: Option<&str>) -> String;
    fn identify_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String;
    fn calibration_problem(&self, code: Option<&str>) -> String;
    fn calibration_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String;
    fn calibrated_why(&self, start: f64, stop: f64, rpm_min: u32, rpm_max: u32) -> String;
    /// "Verhalten" (`CONTROL_BEHAVIOUR`, `CONTROL_RISE`, `CONTROL_FALL`,
    /// `CONTROL_OFFSET`, `CONTROL_MINIMUM`, `CONTROL_HOLD`, `CONTROL_START`,
    /// `CONTROL_STOP`, `NEEDS_OPERATE_BEHAVIOUR`, `RAMP_OFF`, `RAMP_LIMITED`,
    /// `RAMP_IN`, `OFFSET_WHY`, `RULE_SECONDS`, `START_STOP_WHY`,
    /// `NOT_MEASURED`, `NOT_TAKEN_OVER`, `MEASURED_TAKE`, `ramp_span`,
    /// `ramp_why`, `minimum_why`, `hold_default`, `hold_why`, `measured_duty`,
    /// `measured_offer`).
    fn control_behaviour(&self) -> &'static str;
    fn control_rise(&self) -> &'static str;
    fn control_fall(&self) -> &'static str;
    fn control_offset(&self) -> &'static str;
    fn control_minimum(&self) -> &'static str;
    fn control_hold(&self) -> &'static str;
    fn control_start(&self) -> &'static str;
    fn control_stop(&self) -> &'static str;
    fn needs_operate_behaviour(&self) -> &'static str;
    fn ramp_off(&self) -> &'static str;
    fn ramp_limited(&self) -> &'static str;
    fn ramp_in(&self) -> &'static str;
    fn offset_why(&self) -> &'static str;
    fn rule_seconds(&self) -> &'static str;
    fn start_stop_why(&self) -> &'static str;
    fn not_measured(&self) -> &'static str;
    fn not_taken_over(&self) -> &'static str;
    fn measured_take(&self) -> &'static str;
    fn ramp_span(&self, rise: bool) -> &'static str;
    fn ramp_why(&self, rise: bool, seconds: Option<f64>, low: f64, high: f64) -> String;
    fn minimum_why(&self, pump: bool, high: f64, cap: crate::outputs::MinimumCap) -> String;
    fn hold_default(&self, seconds: f64) -> String;
    fn control_hold_why(&self, seconds: f64, high: f64) -> String;
    fn measured_duty(&self, percent: f64, measured: bool) -> String;
    fn measured_offer(&self, start: f64, stop: f64) -> String;
    /// A change of the behaviour stored (`tuned_heading`, `tuned_body`,
    /// `tuned_not_in_force`, `tuned_said`).
    fn tuned_heading(&self, output: &str, change: &crate::outputs::Tuned) -> String;
    fn tuned_body(&self, change: &crate::outputs::Tuned) -> String;
    fn tuned_not_in_force(&self, released: bool) -> String;
    fn tuned_said(&self, output: &str, change: &crate::outputs::Tuned) -> String;
    /// Taking every output back, from the palette and the page
    /// (`RESUME_NOT_DONE`, `RESUME_ALL_WHY_PALETTE`, `PALETTE_BUSY`).
    fn resume_not_done(&self) -> &'static str;
    fn resume_all_why_palette(&self) -> &'static str;
    fn palette_busy(&self) -> &'static str;

    // --- The service's page -------------------------------------------------

    /// The page's sentence and the one under its cards (`SERVICE_LEDE`,
    /// `ELEVATION_WHY`).
    fn service_lede(&self) -> &'static str;
    fn elevation_why(&self) -> &'static str;
    /// The band: its name, the sentences of each state and its buttons
    /// (`SERVICE_STANDING`, `service_runs`, `service_holds`,
    /// `service_regulates`, `SERVICE_FACTS_FAILED`, `SERVICE_STOPPED`,
    /// `SERVICE_BIOS`, `SERVICE_START_DISABLED`, `SERVICE_MOVING`,
    /// `SERVICE_MOVING_WHY`, `SERVICE_MISSING`, `SERVICE_CONSOLE_MISSING`,
    /// `SERVICE_CONSOLE_STOPPED`, `SERVICE_CONSOLE_WHY`, `SERVICE_SILENT`,
    /// `SERVICE_SILENT_WHY`, `SERVICE_UNSEEN`, `SERVICE_ASKING`,
    /// `SERVICE_RESTART_BUTTON`, `SERVICE_STOP_BUTTON`).
    fn service_standing(&self) -> &'static str;
    fn service_runs(&self, since: Option<&str>) -> String;
    fn service_holds(&self, code: Option<&str>) -> String;
    fn service_regulates(&self, held: usize, of: usize) -> String;
    fn service_facts_failed(&self) -> &'static str;
    fn service_stopped(&self) -> &'static str;
    fn service_bios(&self) -> &'static str;
    fn service_start_disabled(&self) -> &'static str;
    fn service_moving(&self) -> &'static str;
    fn service_moving_why(&self) -> &'static str;
    fn service_missing(&self) -> &'static str;
    fn service_console_missing(&self) -> &'static str;
    fn service_console_stopped(&self) -> &'static str;
    fn service_console_why(&self) -> &'static str;
    fn service_silent(&self) -> &'static str;
    fn service_silent_why(&self) -> &'static str;
    fn service_unseen(&self) -> &'static str;
    fn service_asking(&self) -> &'static str;
    fn service_restart_button(&self) -> &'static str;
    fn service_stop_button(&self) -> &'static str;
    /// The card "Betrieb": its rows, the start type and its sentences, the
    /// build and how it compares (`SERVICE_OPERATION`, `START_TYPE`,
    /// `START_TYPE_HINT`, `START_TYPE_FAULT`, `START_TYPE_REINSTALL`,
    /// `START_TYPE_NO_SERVICE`, `START_TYPE_NOT_CHANGED`, `start_type_name`,
    /// `start_type_changed`, `start_type_refusal`, `SERVICE_ACCOUNT`,
    /// `SERVICE_PROCESS`, `service_pid`, `SERVICE_INSTALLED`,
    /// `SERVICE_INSTALLED_WHY`, `SERVICE_PROGRAM`, `SERVICE_BUILD`,
    /// `SERVICE_BUILD_UNHEARD`, `SERVICE_BUILD_UNSAID`,
    /// `SERVICE_BUILD_ANSWERS`, `build_named`, `build_compared`,
    /// `calendar_day`).
    fn service_operation(&self) -> &'static str;
    fn start_type(&self) -> &'static str;
    fn start_type_hint(&self) -> &'static str;
    fn start_type_fault(&self) -> &'static str;
    fn start_type_reinstall(&self) -> &'static str;
    fn start_type_no_service(&self) -> &'static str;
    fn start_type_not_changed(&self) -> &'static str;
    fn start_type_name(&self, start_type: &str) -> String;
    fn start_type_changed(&self, start_type: &str) -> String;
    fn start_type_refusal(&self, code: &str) -> String;
    fn service_account(&self) -> &'static str;
    fn service_process(&self) -> &'static str;
    fn service_pid(&self, pid: u32) -> String;
    fn service_installed(&self) -> &'static str;
    fn service_installed_why(&self) -> &'static str;
    fn service_program(&self) -> &'static str;
    fn service_build(&self) -> &'static str;
    fn service_build_unheard(&self) -> &'static str;
    fn service_build_unsaid(&self) -> &'static str;
    fn service_build_answers(&self) -> &'static str;
    fn build_named(&self, version: &str, commit: &str, day: Option<&str>) -> String;
    fn build_compared(&self, compared: crate::builds::Compared, mine: &str) -> String;
    fn calendar_day(&self, unix_ms: u64) -> String;
    /// A commit's day, `2026-10-11` read as that day on this machine's
    /// calendar.
    fn calendar_date(&self, year: u16, month: u16, day: u16) -> String;
    /// The card "Regelung": `SERVICE_OUTPUTS`, `service_outputs`,
    /// `service_no_outputs`, `service_rule`, `SERVICE_REGULATION_GONE`.
    fn service_outputs(&self) -> &'static str;
    fn service_outputs_held(&self, held: usize, of: usize) -> String;
    fn service_no_outputs(&self, holding: Option<&str>) -> &'static str;
    fn service_rule(&self, state: &str, handover: Option<&str>, emergency: bool) -> String;
    fn service_regulation_gone(&self) -> &'static str;
    /// The card "Logs": its two settings and its foot (`SERVICE_LOGGING`,
    /// `LOG_LEVEL`, `LOG_LEVEL_DEFAULT`, `LOG_LEVEL_HINT`,
    /// `LOG_LEVEL_KEEPS_EVENTS`, `LOG_LEVEL_OVERRIDDEN`,
    /// `LOG_LEVEL_NOT_CHANGED`, `LOG_NO_FILE`, `log_level_changed`,
    /// `log_level_refusal`, `EVENT_LOG`, `EVENT_LOG_DEFAULT`,
    /// `EVENT_LOG_HINT`, `EVENT_LOG_NOT_CHANGED`, `event_log_name`,
    /// `event_log_changed`, `event_log_refusal`, `DEFAULT_SUFFIX`,
    /// `APPLY_ELEVATED`, `SETTING_NOT_READ`, `log_files_in`).
    fn service_logging(&self) -> &'static str;
    fn log_level(&self) -> &'static str;
    fn log_level_default(&self) -> String;
    fn log_level_hint(&self) -> &'static str;
    fn log_level_keeps_events(&self) -> &'static str;
    fn log_level_overridden(&self) -> &'static str;
    fn log_level_not_changed(&self) -> &'static str;
    fn log_no_file(&self) -> &'static str;
    fn log_level_changed(&self, level: hwcockpit_config::LogLevel) -> String;
    fn log_level_refusal(&self, code: &str) -> String;
    fn event_log(&self) -> &'static str;
    fn event_log_default(&self) -> &'static str;
    fn event_log_hint(&self) -> &'static str;
    fn event_log_not_changed(&self) -> &'static str;
    fn event_log_name(&self, on: bool) -> &'static str;
    fn event_log_changed(&self, on: bool) -> &'static str;
    fn event_log_refusal(&self, code: &str) -> String;
    fn default_suffix(&self) -> &'static str;
    fn apply_elevated(&self) -> &'static str;
    fn setting_not_read(&self) -> &'static str;
    fn log_files_in(&self, directory: &str) -> String;
    /// The card "Zuletzt": `SERVICE_RECENT`,
    /// `SERVICE_RECENT_NONE`, `SERVICE_RECENT_OFFLINE`, `service_recent_shown`.
    fn service_recent(&self) -> &'static str;
    fn service_recent_none(&self) -> &'static str;
    fn service_recent_offline(&self) -> &'static str;
    fn service_recent_shown(&self, shown: usize, of: usize) -> String;

    // The log page (ADR-0094), and the sentence the strip's "Folgen" says.

    /// What the buffer is, as the card's first badge (`LOG_BUFFER`).
    fn log_buffer(&self) -> &'static str;
    /// How many of the lines in hand are listed.
    fn log_lines_of(&self, shown: usize, held: usize) -> String;
    /// The service's own level, named in the card's head (`LOG_RECORDING`),
    /// and what turning it up costs (`LOG_RECORDING_WHY`).
    fn log_recording(&self) -> &'static str;
    fn log_recording_why(&self) -> &'static str;
    /// The field that narrows the lines in hand (`LOG_SEARCH`), and what it
    /// reaches (`LOG_SEARCH_SCOPE`).
    fn log_search(&self) -> &'static str;
    fn log_search_scope(&self) -> &'static str;
    /// The part of the service a line came from (`LOG_TARGET`), and every
    /// part (`LOG_TARGET_ALL`).
    fn log_target(&self) -> &'static str;
    fn log_target_all(&self) -> &'static str;
    /// What "Folgen" does on the page (`LOG_FOLLOW_WHY`), and in the strip
    /// (`LOG_STRIP_FOLLOW_WHY`).
    fn log_follow_why(&self) -> &'static str;
    fn log_strip_follow_why(&self) -> &'static str;
    /// The listed lines to the clipboard (`LOG_COPY`), and the picked one
    /// (`LOG_COPY_LINE`).
    fn log_copy(&self) -> &'static str;
    fn log_copy_line(&self) -> &'static str;
    /// The column beside the list while nothing is picked (`LOG_PICK`).
    fn log_pick(&self) -> &'static str;
    /// Where the search and the filter leave nothing (`LOG_NONE_MATCH`).
    fn log_none_match(&self) -> &'static str;
    /// The picked line's particulars (`LOG_TIME`, `LOG_LEVEL_COLUMN`,
    /// `LOG_CODE`, `LOG_MESSAGE`, `LOG_FIELD_VALUES`).
    fn log_time(&self) -> &'static str;
    fn log_level_column(&self) -> &'static str;
    fn log_code(&self) -> &'static str;
    fn log_message(&self) -> &'static str;
    fn log_field_values(&self) -> &'static str;
    /// Said under a line that is also an event (`LOG_ALSO_EVENT`).
    fn log_also_event(&self) -> &'static str;
    /// What the buffer is, under the list (`LOG_BUFFER_SAYS`).
    fn log_buffer_says(&self) -> &'static str;

    // --- The settings page --------------------------------------------------

    /// The page's sentence (`SETTINGS_LEDE`), and the line where the
    /// service's card stood (`SETTINGS_SERVICE_MOVED`).
    fn settings_lede(&self) -> &'static str;
    fn settings_service_moved(&self) -> &'static str;
    /// The window's card: its name, the theme and its three choices, the
    /// language and each by its own name, the unit and its two symbols, the
    /// zoom's sentence, and what a refused store of the language or the unit
    /// says (`APPEARANCE_*`, `theme_name`, `language_name`,
    /// `temperature_unit_name`, `DISPLAY_NOT_CHANGED*`).
    fn appearance_section(&self) -> &'static str;
    fn appearance_theme(&self) -> &'static str;
    fn theme_name(&self, choice: &str) -> &'static str;
    fn appearance_theme_why(&self) -> &'static str;
    fn appearance_language(&self) -> &'static str;
    fn language_name(&self, language: &str) -> String;
    fn appearance_language_why(&self) -> &'static str;
    fn appearance_unit(&self) -> &'static str;
    fn temperature_unit_name(&self, unit: locale::Unit) -> &'static str;
    fn appearance_unit_why(&self) -> &'static str;
    fn appearance_zoom_why(&self) -> &'static str;
    fn display_not_changed(&self) -> &'static str;
    fn display_not_changed_hint(&self) -> &'static str;
    /// Starting with Windows (`AUTOSTART`, `AUTOSTART_HINT`,
    /// `AUTOSTART_NOT_READ`, `AUTOSTART_NOT_CHANGED`, `autostart_problem`).
    fn autostart(&self) -> &'static str;
    fn autostart_hint(&self) -> &'static str;
    fn autostart_not_read(&self) -> &'static str;
    /// Under the box, where Windows' list of startup apps switched the
    /// entry off (`control::Autostart::SwitchedOffInWindows`).
    fn autostart_switched_off(&self) -> &'static str;
    fn autostart_not_changed(&self) -> &'static str;
    fn autostart_problem(&self, code: &str) -> &'static str;
    /// The card of the two notifications (`NOTIFY_*`).
    fn notify_section(&self) -> &'static str;
    fn notify_windows(&self) -> &'static str;
    fn notify_emergency(&self) -> &'static str;
    fn notify_emergency_hint(&self) -> &'static str;
    fn notify_service_lost(&self) -> &'static str;
    fn notify_service_lost_hint(&self) -> &'static str;
    fn notify_not_read(&self) -> &'static str;
    fn notify_not_changed(&self) -> &'static str;
    fn notify_not_changed_hint(&self) -> &'static str;
    /// The card "Notfallregel" (ADR-0142): what the rule is, the choice
    /// and its two ways, what it does by itself and what runs, the third
    /// field, the fields' sentences, the button, the receipts and the
    /// refusals (`RULE_*`, `rule*`, `NEEDS_MANAGE_RULE`, `SAVING`). Its name
    /// and the first two fields are `rule`, `rule_enter` and `rule_exit`, the
    /// hold's unit `rule_seconds`.
    fn rule_what(&self) -> &'static str;
    fn rule_thresholds(&self) -> &'static str;
    fn rule_automatic(&self) -> &'static str;
    fn rule_own(&self) -> &'static str;
    fn rule_by_itself(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String;
    fn rule_by_itself_in_force(&self) -> &'static str;
    fn rule_own_in_force(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64)
    -> String;
    fn rule_in_force(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String;
    fn rule_older_service(&self) -> &'static str;
    fn rule_nothing_to_set(&self) -> &'static str;
    fn rule_hold(&self) -> &'static str;
    fn rule_enter_hint(&self, min_celsius: f64, max_celsius: f64) -> String;
    fn rule_exit_hint(&self, min_kelvin: f64, max_kelvin: f64) -> String;
    fn rule_hold_hint(&self, max_seconds: f64) -> String;
    fn rule_below_enter(&self) -> &'static str;
    fn rule_exits_below(&self, exit_celsius: f64) -> String;
    fn rule_save(&self) -> &'static str;
    fn rule_stored(&self, own: bool) -> &'static str;
    fn rule_not_changed(&self) -> &'static str;
    fn needs_manage_rule(&self) -> &'static str;
    fn rule_incomplete(&self) -> &'static str;
    fn rule_refusal(&self, code: &str) -> String;
    fn rule_set_refused(&self, min_celsius: f64, max_celsius: f64) -> String;
    fn rule_stored_not_reported(&self) -> &'static str;
    fn saving(&self) -> &'static str;
    /// What to do about a configuration the service cannot read
    /// (`CONFIG_SEALED_WHY`).
    fn config_sealed_why(&self) -> &'static str;
    /// The band over every page while it cannot (`CONFIG_SEALED`), and its
    /// way into the saved copies (`BACKUPS_OPEN`, ADR-0062, ADR-0069).
    fn config_sealed(&self) -> &'static str;
    /// The band's name while the configuration was written by a newer
    /// version (`config_sealed: too_new`, ADR-0231) - not damaged, and not
    /// to be repaired.
    fn config_too_new(&self) -> &'static str;
    /// Its sentence: the format of the file, the one this version knows,
    /// and the copy kept before the newer version moved the format on, by
    /// when it was kept (ADR-0231); without a copy, the way back
    /// that is left.
    fn config_too_new_why(&self, found: u32, known: u32, kept: Option<u64>) -> String;
    /// Beside a saved copy that is the one kept before a newer version
    /// moved the format on (ADR-0231): which format it is.
    fn backup_format(&self, format: u32) -> String;
    fn backups_open(&self) -> &'static str;
    /// The band over every page while the service's saved hardware state
    /// could not be read (`STATE_UNREADABLE`, `STATE_UNREADABLE_WHY`,
    /// ADR-0223), its way out (`ALL_FULL_DO`) behind the right to manage
    /// (`NEEDS_MANAGE_ALL_FULL`), and what it says once that was taken
    /// (`ALL_FULL_DONE`).
    fn state_unreadable(&self) -> &'static str;
    fn state_unreadable_why(&self) -> &'static str;
    fn all_full_do(&self) -> &'static str;
    fn all_full_done(&self) -> &'static str;
    fn needs_manage_all_full(&self) -> &'static str;
    /// The button refused, said without a question before or after - it is
    /// an emergency's button (ADR-0223): the toast's title
    /// (`ALL_FULL_NOT_DONE`) and why (`all_full_refusal`), by the refusal's
    /// code and the reason in its data.
    fn all_full_not_done(&self) -> &'static str;
    fn all_full_refusal(&self, code: &str, reason: Option<&str>) -> String;
    /// The card "Freigegebene Konten" (ADR-0006): `OPERATORS*`, `OPERATOR_*`,
    /// `operator*` and `NEEDS_MANAGE_OPERATORS`. `operator_remove_named` is
    /// `operator_remove`, the button's name for a screen reader.
    fn operators(&self) -> &'static str;
    fn operators_what(&self) -> &'static str;
    fn operators_when(&self) -> &'static str;
    fn operators_none(&self) -> &'static str;
    fn operators_withheld(&self) -> &'static str;
    fn operator_unknown(&self) -> &'static str;
    fn operator_everyone(&self) -> &'static str;
    fn operator_remove(&self) -> &'static str;
    fn operator_remove_named(&self, name: &str) -> String;
    fn operator_field(&self) -> &'static str;
    fn operator_field_hint(&self) -> &'static str;
    fn operator_add(&self) -> &'static str;
    fn operator_looking(&self) -> &'static str;
    fn operator_not_found(&self, name: &str) -> String;
    fn operator_already(&self, name: &str) -> String;
    fn operator_lookup_failed(&self) -> &'static str;
    fn operator_added(&self, name: &str) -> String;
    fn operator_removed(&self, name: &str) -> String;
    fn operators_not_changed(&self) -> &'static str;
    fn needs_manage_operators(&self) -> &'static str;
    fn operators_refusal(&self, code: &str) -> String;
    /// A row of plain commands: what its button says while a system's dialog
    /// asks (`WAITING_FOR_CHOICE`), and why it is refused while another file
    /// operation runs (`TRANSFER_BUSY`).
    fn waiting_for_choice(&self) -> &'static str;
    fn transfer_busy(&self) -> &'static str;
    /// The card "Programme mit eigenen Sensoren" (ADR-0214): `PROGRAMS*`,
    /// `PROGRAM_*`, `program*`, `EXTERNAL_PROGRAMS_NONE` and
    /// `NEEDS_OPERATE_PROGRAMS`. The three `*_named` are `program_allow`,
    /// `program_decline` and `program_revoke`, the buttons' names for a
    /// screen reader.
    fn programs(&self) -> &'static str;
    fn programs_what(&self) -> &'static str;
    fn external_programs_none(&self) -> &'static str;
    fn program_waiting(&self) -> &'static str;
    fn program_account(&self, name: &str) -> String;
    fn another_account(&self) -> &'static str;
    fn program_validity(&self, seconds: u32) -> String;
    fn program_asks_more(&self) -> &'static str;
    fn program_sensor(&self, name: &str, kind: &str) -> String;
    fn program_allow(&self) -> &'static str;
    fn program_decline(&self) -> &'static str;
    fn program_revoke(&self) -> &'static str;
    fn program_allow_named(&self, name: &str) -> String;
    fn program_decline_named(&self, name: &str) -> String;
    fn program_revoke_named(&self, name: &str) -> String;
    fn program_allowed(&self, name: &str) -> String;
    fn program_declined(&self, name: &str) -> String;
    fn program_revoked(&self, name: &str) -> String;
    /// The question answered after its request left (ADR-0270): the program no
    /// longer asks, and nothing was changed.
    fn program_no_longer_asks(&self, name: &str) -> String;
    fn programs_not_changed(&self) -> &'static str;
    fn needs_operate_programs(&self) -> &'static str;
    fn programs_refusal(&self, code: &str) -> String;
    /// The card of the board's embedded controller (ADR-0181; its name is
    /// `embedded_controller`): `EC_*`, `ec_state`, `ec_changed`,
    /// `NEEDS_MANAGE_EC`.
    fn ec_switch(&self) -> &'static str;
    fn ec_what(&self) -> &'static str;
    fn ec_risk(&self) -> &'static str;
    fn needs_manage_ec(&self) -> &'static str;
    fn ec_state(&self, state: &str, reason: Option<&str>) -> String;
    fn ec_changed(&self, on: bool) -> &'static str;
    /// The card of an ASUS notebook's fans (ADR-0185): `AF_*`, `af_state`,
    /// `af_changed`, `NEEDS_MANAGE_AF`.
    fn af_heading(&self) -> &'static str;
    fn af_switch(&self) -> &'static str;
    fn af_what(&self) -> &'static str;
    fn af_risk(&self) -> &'static str;
    fn needs_manage_af(&self) -> &'static str;
    fn af_state(&self, state: &str, reason: Option<&str>, listed: bool) -> String;
    fn af_changed(&self, on: bool) -> &'static str;
    /// A notebook fan's name, by the end of its identifier
    /// (`acpi/asus/fan/<key>`, `notebook_fan_name`, ADR-0185); nothing for a
    /// key this build does not know, which keeps the service's name.
    fn notebook_fan_name(&self, key: &str) -> Option<&'static str>;
    /// The card of the SMU table (ADR-0183): `SMU_*`,
    /// `smu_state`, `smu_version`, `smu_changed`, `NEEDS_MANAGE_SMU`;
    /// `smu_memory_clock_check` is `smu_memory_clock`, the name
    /// `smu_memory_clock` being the processor page's `SMU_MEMORY_CLOCK`.
    fn smu_heading(&self) -> &'static str;
    fn smu_switch(&self) -> &'static str;
    fn smu_what(&self) -> &'static str;
    fn smu_risk(&self) -> &'static str;
    fn needs_manage_smu(&self) -> &'static str;
    fn smu_state(&self, state: &str, reason: Option<&str>) -> String;
    fn smu_version(&self, version: u32) -> String;
    fn smu_memory_clock_check(&self, found: &str, expected: &str) -> String;
    fn smu_changed(&self, on: bool) -> &'static str;
    /// The card "Konfiguration sichern" (F-041, ADR-0023, ADR-0069):
    /// `BACKUP_SECTION`, `EXPORT_*`, `IMPORT_*`,
    /// `BACKUPS_EARLIER*`, `BACKUPS_NEEDS_SERVICE`, `NEEDS_MANAGE_BACKUPS`.
    fn backup_section(&self) -> &'static str;
    fn export_label(&self) -> &'static str;
    fn export_why(&self) -> &'static str;
    fn export_button(&self) -> &'static str;
    fn import_label(&self) -> &'static str;
    fn import_why(&self) -> &'static str;
    fn import_button(&self) -> &'static str;
    fn backups_earlier(&self) -> &'static str;
    fn backups_earlier_why(&self) -> &'static str;
    fn backups_earlier_button(&self) -> &'static str;
    fn backups_needs_service(&self) -> &'static str;
    fn export_needs_service(&self) -> &'static str;
    fn import_needs_service(&self) -> &'static str;
    fn import_needs_operate(&self) -> &'static str;
    fn needs_manage_backups(&self) -> &'static str;
    /// The saved copies and putting one back (ADR-0069): `BACKUPS`,
    /// `BACKUPS_WHY`, `BACKUPS_NONE`, `BACKUP_DAMAGED`, `BACKUP_RESTORE`,
    /// `backup_holds`, `backup_taken`, `restore_problem`, `BACKUP_KEPT`,
    /// `backup_kept_body`, `backup_restored_hint`, `BACKUP_TAKEN_BACK*`,
    /// `BACKUP_NOT_TAKEN_BACK`, `backup_revert_problem`, `BACKUP_RESTORED`,
    /// `backup_set_aside`.
    fn backups_title(&self) -> &'static str;
    fn backups_why(&self) -> &'static str;
    fn backups_none(&self) -> &'static str;
    fn backup_damaged(&self) -> &'static str;
    fn backup_restore(&self) -> &'static str;
    fn backup_holds(&self, curves: usize, profiles: usize) -> String;
    /// When a copy was taken, with its year, from its seconds.
    fn backup_taken(&self, seconds: u64) -> String;
    fn restore_problem(&self, code: &str, data: Option<&serde_json::Value>) -> String;
    fn backup_kept(&self) -> &'static str;
    fn backup_kept_body(
        &self,
        taken: u64,
        now: Option<&crate::contents::Counted>,
        before: &crate::contents::Counted,
    ) -> String;
    fn backup_restored_hint(
        &self,
        now: Option<&crate::contents::Counted>,
        set_aside: Option<&str>,
    ) -> Option<String>;
    fn backup_taken_back(&self) -> &'static str;
    fn backup_taken_back_why(&self) -> &'static str;
    fn backup_not_taken_back(&self) -> &'static str;
    fn backup_revert_problem(&self, code: &str, set_aside: Option<&str>) -> String;
    fn backup_restored(&self) -> &'static str;
    fn backup_set_aside(&self, name: &str, unreadable: bool) -> String;
    /// The palette's three commands of the card (`BACKUPS_EARLIER_PALETTE`,
    /// `EXPORT_CONFIG`, `IMPORT_CONFIG` and their lines), and the right a
    /// locked one lacks.
    fn backups_earlier_palette(&self) -> String;
    fn backups_earlier_why_palette(&self) -> &'static str;
    fn export_config(&self) -> &'static str;
    fn export_config_why(&self) -> &'static str;
    fn import_config(&self) -> &'static str;
    fn import_config_why(&self) -> &'static str;
    fn needs_manage_right(&self) -> &'static str;
    /// The import's dialog and its receipts (F-041, ADR-0023): `IMPORT_*`,
    /// `NONE_OF_THEM`, `NO_ACTIVE_PROFILE`, `controls_held`,
    /// `absent_controls`, `absent_why`, `log_level_stays`, `unreadable_why`,
    /// `NOT_IMPORTED`, `import_refusal`, `import_kept_body`, `IMPORTED`,
    /// `imported_kept`, `import_revert_problem`.
    fn import_title(&self) -> &'static str;
    fn import_file(&self) -> &'static str;
    fn import_lede(&self) -> &'static str;
    fn import_profiles(&self) -> &'static str;
    fn import_active(&self) -> &'static str;
    fn import_controls(&self) -> &'static str;
    fn none_of_them(&self) -> &'static str;
    fn no_active_profile(&self) -> &'static str;
    fn controls_held(&self, configured: usize, calibrated: usize) -> String;
    fn import_replaces(&self) -> &'static str;
    fn absent_controls(&self, count: usize) -> String;
    fn absent_why(&self, count: usize) -> &'static str;
    fn log_level_stays(
        &self,
        file: hwcockpit_config::LogLevel,
        current: hwcockpit_config::LogLevel,
    ) -> String;
    fn import_confirm(&self) -> &'static str;
    fn importing(&self) -> &'static str;
    fn import_unreadable(&self) -> &'static str;
    fn unreadable_why(&self, code: &str, data: Option<&serde_json::Value>) -> String;
    fn not_imported(&self) -> &'static str;
    fn import_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String;
    fn import_kept(&self) -> &'static str;
    fn import_kept_body(
        &self,
        profiles: usize,
        curves: usize,
        custom: usize,
        active: Option<&str>,
    ) -> String;
    fn imported(&self) -> &'static str;
    fn imported_kept(&self, kept: &[String]) -> String;
    fn import_taken_back(&self) -> &'static str;
    fn import_taken_back_why(&self) -> &'static str;
    fn import_not_taken_back(&self) -> &'static str;
    fn import_revert_problem(&self, code: &str) -> String;
    /// The export's receipts (`EXPORTED`, `NOT_EXPORTED`, `export_problem`;
    /// `exported_to` stands with the report's words).
    fn exported(&self) -> &'static str;
    fn not_exported(&self) -> &'static str;
    fn export_problem(&self, code: &str) -> String;
    /// What the export's receipt offers, and the receipt when Explorer did
    /// not open there (`EXPORT_REVEAL`, `NOT_REVEALED`, `reveal_problem`).
    fn export_reveal(&self) -> &'static str;
    fn not_revealed(&self) -> &'static str;
    fn reveal_problem(&self, code: &str) -> String;
    /// The card "Hardware-Bericht" and its dialog (ADR-0043, ADR-0017,
    /// ADR-0187): `REPORT_*`, `report_problem`, `exported_to`, `BUNDLE_*`,
    /// `bundle_problem`, `DETAILED_*`, `detailed_expect`,
    /// `detailed_progress`, `detailed_problem`.
    fn report_section(&self) -> &'static str;
    fn report_label(&self) -> &'static str;
    fn report_why(&self) -> &'static str;
    fn report_button(&self) -> &'static str;
    fn report_harmless(&self) -> &'static str;
    fn report_running(&self) -> &'static str;
    fn report_heading(&self) -> &'static str;
    fn report_privacy(&self) -> &'static str;
    fn report_save(&self) -> &'static str;
    fn report_close(&self) -> &'static str;
    fn report_saved(&self) -> &'static str;
    fn report_needs_service(&self) -> &'static str;
    fn report_needs_operate(&self) -> &'static str;
    fn report_failed(&self) -> &'static str;
    fn report_problem(&self, code: &str) -> String;
    fn exported_to(&self, path: &str) -> String;
    fn bundle_label(&self) -> &'static str;
    fn bundle_why(&self) -> &'static str;
    fn bundle_button(&self) -> &'static str;
    fn bundle_running(&self) -> &'static str;
    fn bundle_heading(&self) -> &'static str;
    fn bundle_privacy(&self) -> &'static str;
    fn bundle_saved(&self) -> &'static str;
    fn bundle_failed(&self) -> &'static str;
    fn bundle_not_saved(&self) -> &'static str;
    fn bundle_problem(&self, code: &str) -> String;
    fn detailed_label(&self) -> &'static str;
    fn detailed_why(&self) -> &'static str;
    fn detailed_ticks(&self) -> &'static str;
    fn detailed_load(&self) -> &'static str;
    fn detailed_load_risk(&self) -> &'static str;
    fn detailed_firmware(&self) -> &'static str;
    fn detailed_firmware_risk(&self) -> &'static str;
    fn detailed_registers(&self) -> &'static str;
    fn detailed_registers_risk(&self) -> &'static str;
    fn detailed_button(&self) -> &'static str;
    fn detailed_running(&self) -> &'static str;
    fn detailed_expect(&self, seconds: u32) -> &'static str;
    fn detailed_progress(&self, elapsed: f64, seconds: u32) -> String;
    fn detailed_heading(&self) -> &'static str;
    fn detailed_privacy(&self) -> &'static str;
    fn detailed_saved(&self) -> &'static str;
    fn detailed_not_saved(&self) -> &'static str;
    fn detailed_failed(&self) -> &'static str;
    fn detailed_ready(&self) -> &'static str;
    fn detailed_ready_hint(&self) -> &'static str;
    fn detailed_show(&self) -> &'static str;
    fn detailed_problem(&self, code: &str, exit_code: Option<i64>, no_file: bool) -> String;

    // --- The info page ------------------------------------------------------

    /// The head band: what HardwareCockpit is, what it sends, the verdict on its
    /// builds and the button that copies them (`INFO_LEDE`, `INFO_PRIVACY`,
    /// `INFO_VERDICT_*`, `INFO_REPORT_COPY`).
    fn info_lede(&self) -> &'static str;
    fn info_privacy(&self) -> &'static str;
    fn info_verdict_good(&self) -> &'static str;
    fn info_verdict_good_why(&self) -> &'static str;
    fn info_verdict_apart(&self) -> &'static str;
    fn info_verdict_unknown(&self) -> &'static str;
    fn info_report_copy(&self) -> &'static str;
    /// The card "Verbindung zum Dienst" (ADR-0110): `INFO_API*`;
    /// `info_right_note` is the `note` of `INFO_API_RIGHTS`, the right's name
    /// being `right`.
    fn info_api(&self) -> &'static str;
    fn info_api_lede(&self) -> &'static str;
    fn info_api_pipe(&self) -> &'static str;
    fn info_api_protocol(&self) -> &'static str;
    fn info_api_docs(&self) -> &'static str;
    fn info_api_held(&self) -> &'static str;
    fn info_api_not_held(&self) -> &'static str;
    fn info_api_on_request(&self) -> &'static str;
    fn info_api_others_topic(&self) -> &'static str;
    fn info_right_note(&self, right: Right) -> &'static str;
    fn info_api_others(&self) -> &'static str;
    /// The card "Komponenten" (ADR-0128): its rows' names, its column heads,
    /// what a row says and the sentences under the list (`INFO_WINDOW`,
    /// `INFO_SERVICE`, `INFO_PROTOCOL`, `INFO_APART`, `INFO_COMMIT`,
    /// `INFO_DIRTY`, `INFO_NO_COMMIT`, `INFO_PARTS`, `INFO_PART`,
    /// `INFO_VERSION`, `INFO_COMMITTED`, `INFO_CHECK`, `INFO_CLI`,
    /// `INFO_NOT_CONNECTED`, `info_compared`, `INFO_BUILD_UNSAID`,
    /// `INFO_CLI_UNSAID_WHY`, `INFO_WINDOW_DIRTY`, `INFO_WINDOW_UNNAMED`,
    /// `INFO_PROTOCOL_SAME`, `INFO_PROTOCOL_APART`, `INFO_DRIVER_*`,
    /// `INFO_LIBRARY`, `info_module`, `INFO_ENGINE`, `INFO_ENGINE_SOURCE`,
    /// `INFO_SCHEMA`, `INFO_EMBEDDED`, `INFO_REPLACED`, `INFO_REPLACED_WHY`).
    fn info_window(&self) -> &'static str;
    fn info_service(&self) -> &'static str;
    fn info_protocol(&self) -> &'static str;
    fn info_apart(&self) -> &'static str;
    fn info_commit(&self) -> &'static str;
    fn info_dirty(&self) -> &'static str;
    fn info_no_commit(&self) -> &'static str;
    fn info_parts(&self) -> &'static str;
    fn info_part(&self) -> &'static str;
    fn info_version(&self) -> &'static str;
    fn info_committed(&self) -> &'static str;
    fn info_check(&self) -> &'static str;
    fn info_cli(&self) -> &'static str;
    fn info_not_connected(&self) -> &'static str;
    fn info_compared(&self, compared: crate::builds::Compared) -> &'static str;
    fn info_build_unsaid(&self) -> &'static str;
    fn info_cli_unsaid_why(&self) -> &'static str;
    fn info_window_dirty(&self) -> &'static str;
    fn info_window_unnamed(&self) -> &'static str;
    fn info_protocol_same(&self) -> &'static str;
    fn info_protocol_apart(&self) -> &'static str;
    fn info_driver_row(&self) -> &'static str;
    fn info_driver_usable(&self) -> &'static str;
    fn info_driver_unusable(&self) -> &'static str;
    fn info_driver_lede(&self) -> &'static str;
    fn info_driver_none(&self) -> &'static str;
    fn info_library(&self) -> &'static str;
    fn info_module(&self, name: &str) -> String;
    fn info_schema(&self) -> &'static str;
    fn info_embedded(&self) -> &'static str;
    fn info_replaced(&self) -> &'static str;
    fn info_replaced_why(&self) -> &'static str;
    /// The memory each program holds (ADR-0137): `INFO_MEMORY*`,
    /// `info_memory_why`.
    fn info_memory(&self) -> &'static str;
    fn info_memory_lede(&self) -> &'static str;
    fn info_memory_cli(&self) -> &'static str;
    fn info_memory_driver(&self) -> &'static str;
    fn info_memory_service_unsaid(&self) -> &'static str;
    fn info_memory_why(&self, code: Option<&str>) -> &'static str;
    /// The card "Dateien": `INFO_PLACES`, `INFO_PLACES_WHY`,
    /// `INFO_CONFIG_FILE`, `INFO_LOG_FOLDER`, `INFO_UI_FILE`, `INFO_DOCS`,
    /// `INFO_DOCS_WHERE`.
    fn info_places(&self) -> &'static str;
    fn info_places_why(&self) -> &'static str;
    fn info_config_file(&self) -> &'static str;
    fn info_log_folder(&self) -> &'static str;
    fn info_ui_file(&self) -> &'static str;
    fn info_docs(&self) -> &'static str;
    fn info_docs_where(&self) -> &'static str;
    /// Under the documentation's address (ADR-0297): `INFO_DOCS_ONLINE`.
    fn info_docs_online(&self) -> &'static str;
    /// The card "Windows" (ADR-0210): `INFO_WINDOWS*`,
    /// `windows_switch`, `windows_firmware`, `windows_up`.
    fn info_windows(&self) -> &'static str;
    fn info_windows_version(&self) -> &'static str;
    fn info_windows_firmware(&self) -> &'static str;
    fn info_windows_secure_boot(&self) -> &'static str;
    fn info_windows_integrity(&self) -> &'static str;
    fn info_windows_blocklist(&self) -> &'static str;
    fn info_windows_up(&self) -> &'static str;
    fn info_windows_copy(&self) -> &'static str;
    fn info_windows_none(&self) -> &'static str;
    fn windows_switch(&self, on: Option<bool>) -> &'static str;
    fn windows_firmware(&self, code: &str) -> &'static str;
    fn windows_up(&self, seconds: u64) -> String;
    /// The card "Lizenzen" (ADR-0095): `INFO_LICENCES`, `INFO_OWN_LICENCE`,
    /// `INFO_NOTICES_LEDE`, `INFO_PACKAGES`, `INFO_TEXTS_LOCAL`, and the
    /// posts of `THIRD-PARTY-NOTICES` (`INFO_NOTICES`).
    fn info_licences(&self) -> &'static str;
    /// The card with the notice of ADR-0286, to be read again: its heading;
    /// its paragraphs are `notice_paragraphs`.
    fn info_notice(&self) -> &'static str;
    fn info_own_licence(&self) -> &'static str;
    fn info_notices_lede(&self) -> &'static str;
    fn info_packages(&self) -> &'static str;
    fn info_texts_local(&self) -> &'static str;
    fn info_notices(&self) -> &'static [Notice];
    /// What the emergency rules watch on this machine and what they do not
    /// (NF-014, ADR-0253; `watched.rs`), on the info page and in the
    /// setup's first step: the heading, the sentence under it, a part
    /// watched with its rule's entry, the graphics in a processor, a part
    /// whose temperature is not read, the processor without a rule, what
    /// the processor is called where it says no name, and the sentence of
    /// what no rule watches.
    fn watched_title(&self) -> &'static str;
    fn watched_lede(&self) -> &'static str;
    fn watched_entry(&self, at: &str) -> String;
    fn watched_with_processor(&self) -> &'static str;
    fn watched_no_reading(&self) -> &'static str;
    fn watched_no_rule(&self) -> &'static str;
    fn watched_processor(&self) -> &'static str;
    fn watched_foot(&self) -> &'static str;

    // The first-run setup.
    fn setup_title(&self) -> &'static str;
    fn setup_steps(&self) -> [&'static str; 4];
    fn step_done(&self) -> &'static str;
    fn step_current(&self) -> &'static str;
    fn step_todo(&self) -> &'static str;
    fn setup_step_of(&self, step: u8, total: u8) -> String;
    fn run_setup(&self) -> &'static str;
    fn run_setup_why(&self) -> &'static str;
    fn back(&self) -> &'static str;
    fn next(&self) -> &'static str;
    fn setup_later(&self) -> &'static str;
    // The notice before the setup's first step (ADR-0286): its heading, its
    // four paragraphs - the setup package's page says the same four
    // (`windows/lang`, noticeOne to noticeFour) - and the button that says
    // they were read. A change of a paragraph raises `setup::NOTICE`.
    fn notice_title(&self) -> &'static str;
    fn notice_paragraphs(&self) -> [&'static str; 4];
    fn notice_understood(&self) -> &'static str;
    fn hardware_title(&self) -> &'static str;
    fn hardware_lede(&self) -> &'static str;
    fn hardware_foot(&self) -> &'static str;
    fn setup_blocked(&self) -> &'static str;
    fn found(&self) -> &'static str;
    fn found_read_only(&self) -> &'static str;
    fn not_found(&self) -> &'static str;
    fn nothing_missing(&self) -> &'static str;
    fn driver_why(&self) -> &'static str;
    fn chip_read_write(&self) -> &'static str;
    fn chip_read_only(&self) -> &'static str;
    fn simulator_why(&self) -> &'static str;
    fn read_only_port_why(&self) -> &'static str;
    fn device_offers(&self, sensors: usize, controls: usize) -> String;
    fn found_totals(&self, sensors: usize, controls: usize) -> String;
    fn setup_calibrate_lede(&self) -> &'static str;
    fn setup_loud(&self) -> &'static str;
    fn calibrate_safe(&self) -> &'static str;
    fn port_of(&self, index: usize, total: usize) -> String;
    fn stop_measuring(&self) -> &'static str;
    fn no_tachometer(&self) -> &'static str;
    fn port(&self) -> &'static str;
    fn role(&self) -> &'static str;
    fn measured_by(&self) -> &'static str;
    fn starts_from(&self) -> &'static str;
    fn stops_from(&self) -> &'static str;
    fn characteristic(&self) -> &'static str;
    fn port_waiting(&self) -> &'static str;
    fn port_measuring(&self) -> &'static str;
    fn port_measured(&self) -> &'static str;
    fn port_skipped(&self) -> &'static str;
    fn port_failed(&self) -> &'static str;
    fn port_pump(&self) -> &'static str;
    fn port_card(&self) -> &'static str;
    fn choose_tachometer(&self) -> &'static str;
    fn paired(&self) -> &'static str;
    fn suggested(&self) -> &'static str;
    fn suggested_by_device(&self) -> &'static str;
    /// Why a port's sensor is offered first: the chip's at a chip's output,
    /// the device's at a USB device's or a card's.
    fn suggested_by(&self, control: &str) -> &'static str {
        if shared::of_a_device(Some(control)) {
            self.suggested_by_device()
        } else {
            self.suggested()
        }
    }
    fn identified(&self) -> &'static str;
    fn measure_again(&self) -> &'static str;
    fn include(&self) -> &'static str;
    fn include_pump(&self) -> &'static str;
    fn skip(&self) -> &'static str;
    fn calibration_starting(&self) -> &'static str;
    fn measuring_at(&self, duty: f64, rpm: Option<f64>) -> String;
    fn failed_why(&self) -> &'static str;
    fn no_tachometer_chosen(&self) -> &'static str;
    fn pump_ruled_out_why(&self) -> &'static str;
    fn pump_ruled_out_confirm(&self) -> &'static str;
    fn needs_manage_no_pump(&self) -> &'static str;
    fn role_why(&self) -> &'static str;
    fn needs_manage_pump_role(&self) -> &'static str;
    fn which_fan(&self) -> &'static str;
    fn which_fan_why(&self, port: &str, turning: bool) -> String;
    fn fan_name(&self) -> &'static str;
    /// The names offered under the field (`FAN_NAME_SUGGESTIONS`, its
    /// `datalist`).
    fn fan_name_suggestions(&self) -> [&'static str; 6];
    fn names_later(&self) -> &'static str;
    fn spin_again(&self) -> &'static str;
    fn spin_again_why(&self) -> &'static str;
    fn calibration_plot(&self) -> &'static str;
    fn measure_all(&self) -> &'static str;
    fn step2_hint(&self) -> &'static str;
    fn skipped_why(&self) -> &'static str;
    fn preset_title(&self) -> &'static str;
    fn preset_lede(&self) -> &'static str;
    fn recommended_tag(&self) -> &'static str;
    fn preset_character(&self, preset: &str) -> &'static str;
    fn preset_facts(
        &self,
        low: [f64; 2],
        highest: f64,
        hysteresis: f64,
        fall: Option<f64>,
    ) -> [String; 4];
    fn preset_cards_show(&self, shown: &str, others: &[&str]) -> String;
    fn no_temperature(&self) -> &'static str;
    fn preset_follows(&self) -> &'static str;
    fn preset_follows_beside_case(&self, roles: &[&str]) -> String;
    fn preset_follows_why(&self) -> &'static str;
    fn case_follows(&self) -> &'static str;
    fn case_follows_why(&self) -> &'static str;
    fn pump_curve(&self) -> &'static str;
    fn pump_curve_why(&self) -> &'static str;
    fn preset_floor(&self) -> &'static str;
    fn preset_profiles(&self) -> &'static str;
    fn preset_fall_shared(&self) -> &'static str;
    fn without_preset(&self) -> &'static str;
    fn without_preset_why(&self) -> &'static str;
    fn preset_apply(&self) -> &'static str;
    fn done_title(&self) -> &'static str;
    fn done_title_held(&self) -> &'static str;
    fn done_title_waiting(&self) -> &'static str;
    fn done_lede(&self) -> &'static str;
    fn done_lede_held(&self) -> &'static str;
    fn done_lede_waiting(&self) -> &'static str;
    fn done_holding(&self, said: &str) -> String;
    fn set_up(&self) -> &'static str;
    fn regulated_ports(&self, regulated: usize, total: usize) -> String;
    fn card_port_kept(&self) -> &'static str;
    fn curves_created(&self, roles: &[&str], leading: &str, case_sensor: &str) -> String;
    fn pumps_run(&self, count: usize, curve: bool) -> String;
    fn pumps_run_why(&self) -> &'static str;
    fn profile_active(&self, name: &str) -> String;
    fn calibrated_fans(&self, count: usize) -> String;
    fn calibrated_fans_why(&self) -> &'static str;
    fn handback_title(&self) -> &'static str;
    fn handback_why(&self) -> &'static str;
    fn keep_it(&self) -> &'static str;
    fn autostart_where(&self) -> &'static str;
    fn setup_again(&self) -> &'static str;
    fn next_stop(&self) -> &'static str;
    fn finish(&self) -> &'static str;
    fn pass_down(&self) -> &'static str;
    fn pass_up(&self) -> &'static str;
    fn measured_table(&self) -> &'static str;
    fn output_duty(&self) -> &'static str;

    // --- Every output to the BIOS -------------------------------------------

    /// Every output handed to the BIOS, which asks nothing first (ADR-0244):
    /// the palette's line, the receipt and what it means under it, and the
    /// failure (`RELEASE_ALL_WHY_PALETTE`, `RELEASED_ALL`,
    /// `RELEASED_ALL_WHY`, `RELEASE_NOT_DONE`).
    fn release_all_why_palette(&self) -> &'static str;
    fn released_all(&self) -> &'static str;
    fn released_all_why(&self) -> &'static str;
    fn release_not_done(&self) -> &'static str;

    // --- The dialogs of the frame ------------------------------------------

    /// The three questions about the service (`SERVICE_STOP_*`,
    /// `SERVICE_RESTART_*`, `SERVICE_DISABLE_*`), the palette's line, the
    /// button's words while the answer is carried out, and what is said
    /// where it did not come to what was asked (`service_stop_refusal`,
    /// `service_restart_refusal`, `SERVICE_STOP_STILL_CONNECTED`).
    fn service_stop_why_palette(&self) -> &'static str;
    fn service_stop_title(&self) -> &'static str;
    fn service_stop_what(&self) -> &'static str;
    fn service_stop_what_measuring(&self) -> &'static str;
    fn service_stop_until(&self) -> String;
    fn service_stop_not_release(&self) -> String;
    fn service_stop_do(&self) -> &'static str;
    fn service_stop_parting(&self) -> &'static str;
    fn service_stop_refusal(&self, code: &str) -> String;
    fn service_stop_still_connected(&self) -> &'static str;
    fn service_restart_title(&self) -> &'static str;
    fn service_restart_what(&self) -> &'static str;
    fn service_restart_what_measuring(&self) -> &'static str;
    fn service_restart_after(&self) -> &'static str;
    fn service_restart_after_measuring(&self) -> &'static str;
    fn service_restart_do(&self) -> &'static str;
    fn service_restart_refusal(&self, code: &str) -> String;
    fn service_disable_title(&self) -> &'static str;
    fn service_disable_what(&self) -> &'static str;
    fn service_disable_runs_on(&self) -> &'static str;
    fn service_disable_back(&self) -> &'static str;
    fn service_disable_do(&self) -> &'static str;
    /// The question when a program asks to deliver sensors (ADR-0214):
    /// `PROGRAM_ASKS_TITLE`, `program_asks`, `PROGRAM_ASKS_WHAT`,
    /// `PROGRAM_ASKS_LATER`.
    fn program_asks_title(&self) -> &'static str;
    fn program_asks(&self, name: &str, account: &str, sensors: &[String]) -> String;
    fn program_asks_what(&self) -> &'static str;
    fn program_asks_later(&self) -> &'static str;

    // --- The bench's dialogs ----------------------------------------------

    /// The calibration's dialog: its heading, what a run does and costs, how
    /// it ended, its foot and its result (`CALIBRATE_TITLE` …
    /// `TACHOMETER_WHY`, `previous_calibration`).
    fn calibrate_title(&self) -> &'static str;
    fn calibrate_what(&self) -> &'static str;
    fn calibrate_loud(&self) -> &'static str;
    fn calibration_done(&self) -> &'static str;
    fn calibration_done_why(&self) -> &'static str;
    fn calibration_handed_back(&self) -> &'static str;
    fn calibration_lost_elsewhere(&self) -> &'static str;
    fn calibration_lost_mine(&self) -> &'static str;
    fn cancel_measuring(&self) -> &'static str;
    fn result_start(&self) -> &'static str;
    fn result_stop(&self) -> &'static str;
    fn result_speeds(&self) -> &'static str;
    fn result_points(&self) -> &'static str;
    fn running_elsewhere(&self) -> &'static str;
    fn start_measuring(&self) -> &'static str;
    fn tachometer_why(&self) -> &'static str;
    fn previous_calibration(&self, start: f64, stop: f64, rpm_min: u32, rpm_max: u32) -> String;
    /// The plot's own words: how many points, the table's heads, the
    /// thresholds' names (`measured_points`, `PASS`, `SPEED`, `STARTS_AT`,
    /// `STOPS_AT`).
    fn measured_points(&self, count: usize) -> String;
    fn pass_head(&self) -> &'static str;
    fn speed_head(&self) -> &'static str;
    fn starts_at(&self) -> &'static str;
    fn stops_at(&self) -> &'static str;
    /// The proof's dialog (ADR-0173): `PROOF_*`,
    /// `START_PROOF` and the functions that say a run, its parts, its end
    /// and a refusal - for a chip's output, or a device's where `id` is
    /// one.
    fn proof_what(&self) -> &'static str;
    fn proof_what_device(&self) -> &'static str;
    fn proof_loud(&self) -> &'static str;
    fn proof_tachometer_why(&self) -> &'static str;
    fn start_proof(&self) -> &'static str;
    fn proof_elsewhere(&self) -> &'static str;
    fn proof_failed(&self) -> &'static str;
    fn proof_handed_back(&self) -> &'static str;
    fn proof_handed_back_device(&self) -> &'static str;
    fn proof_lost_elsewhere(&self) -> &'static str;
    fn proof_lost_mine(&self) -> &'static str;
    fn proof_lost_mine_device(&self) -> &'static str;
    fn proof_passed(&self) -> &'static str;
    fn proof_passed_everybody(&self) -> &'static str;
    fn proof_passed_this_device(&self) -> &'static str;
    fn proof_passed_this_model(&self) -> &'static str;
    fn proof_passed_why(&self) -> &'static str;
    fn proof_passed_why_device(&self) -> &'static str;
    fn proof_save(&self) -> &'static str;
    fn proof_saved(&self) -> &'static str;
    fn proof_save_failed(&self) -> &'static str;
    fn proof_chip(&self, model: &str) -> String;
    fn proof_device(&self, name: &str) -> String;
    fn proof_now(&self, duty: Option<f64>, rpm: Option<f64>) -> String;
    fn proof_part(&self, part: &str, id: Option<&str>) -> String;
    /// `proof_passed`: the figures of a run that passed.
    fn proof_passed_figures(
        &self,
        before: f64,
        driven: f64,
        after: f64,
        id: Option<&str>,
    ) -> String;
    fn proof_problem(&self, code: Option<&str>, id: Option<&str>) -> String;
    fn proof_refused(
        &self,
        code: &str,
        data: Option<&serde_json::Value>,
        id: Option<&str>,
    ) -> String;
    /// Said beside "Nachweis starten" where the session lacks the right to
    /// manage and the run is the first of what it proves here: started by
    /// the command line run elevated, one prompt (`NEEDS_MANAGE_PROOF`,
    /// ADR-0262).
    fn needs_manage_proof(&self) -> &'static str;
    /// Why a proof run the command line was run elevated for did not start,
    /// where no word of it came (`prove`, ADR-0262): a declined
    /// prompt, the command line's own end for the right, and every other end
    /// of an elevated run.
    fn proof_elevated_refusal(&self, code: &str, id: Option<&str>) -> String;
    /// The palette's line for calibrating an output (`calibrate_control`,
    /// `CALIBRATE_WHY_PALETTE`, `PALETTE_PUMP`).
    fn calibrate_control(&self, name: &str) -> String;
    fn calibrate_why_palette(&self) -> &'static str;
    fn palette_pump(&self) -> &'static str;

    // The curve editor's menus and dialogues.

    /// A tab's menu (`ACTIVATE`, `ALREADY_RUNNING`, `ACTIVATE_AFTER_APPLY`,
    /// `PROFILE_RENAME`, `PROFILE_COPY_AS_NEW`, `PROFILE_DELETE_ASK`,
    /// `DELETE_RUNNING`, `DELETE_LAST`, `PROFILES_FULL`).
    fn activate(&self) -> &'static str;
    fn already_running(&self) -> &'static str;
    fn activate_after_apply(&self) -> &'static str;
    fn profile_rename(&self) -> &'static str;
    fn profile_copy_as_new(&self) -> &'static str;
    fn profile_delete_ask(&self) -> &'static str;
    fn delete_running(&self) -> &'static str;
    fn delete_last(&self) -> &'static str;
    fn profiles_full(&self) -> &'static str;
    /// Why a name is not a profile's: `empty`, `too_long`, `taken`.
    fn profile_name_refused(&self, code: &str) -> &'static str;
    /// "Neues Profil" (`NEW_PROFILE`, `PROFILE_STARTS_AS`, `PROFILE_COPY_OF`,
    /// `PROFILE_EMPTY`, `CREATE_PROFILE`), and a profile in a choice of
    /// profiles, the running one marked.
    fn new_profile(&self) -> &'static str;
    fn profile_starts_as(&self) -> &'static str;
    fn profile_copy_of(&self) -> &'static str;
    fn profile_empty(&self) -> &'static str;
    fn create_profile(&self) -> &'static str;
    fn profile_offered(&self, name: &str, running: bool) -> String;
    /// The question before a profile goes (`delete_profile_question`,
    /// `profile_delete_body`, `PROFILE_DELETE`).
    fn delete_profile_question(&self, profile: &str) -> String;
    fn profile_delete_body(&self, curves: &[&str]) -> String;
    fn profile_delete(&self) -> &'static str;
    /// "+" over the list (`NEW_CURVE`, `template_name`, `template_hint`,
    /// `OTHER_KINDS`, `COPY_FROM_PROFILE`).
    fn new_curve(&self) -> &'static str;
    fn template_name<'a>(&self, template: &'a str) -> &'a str;
    fn template_hint(&self, template: &str, kelvin: f64) -> String;
    fn other_kinds(&self) -> &'static str;
    fn copy_from_profile(&self) -> &'static str;
    /// A curve's menu (`CURVE_RENAME`, `DUPLICATE_CURVE`, `COPY_TO_PROFILE`,
    /// `CURVE_DELETE_ASK`, `curve_in_mix`, `NO_OTHER_PROFILE`), and what a
    /// duplicate is called.
    fn curve_rename(&self) -> &'static str;
    fn duplicate_curve(&self) -> &'static str;
    fn copy_to_profile(&self) -> &'static str;
    fn curve_delete_ask(&self) -> &'static str;
    fn curve_in_mix(&self, mixes: &[&str]) -> String;
    fn no_other_profile(&self) -> &'static str;
    fn copy_of(&self, name: &str) -> String;
    /// The question before a curve goes (`delete_curve_question`,
    /// `delete_curve_body`).
    fn delete_curve_question(&self, curve: &str) -> String;
    fn delete_curve_body(&self, fans: &[&str], keeper: &str) -> String;
    /// The offers of an empty profile (`new_of_kind`,
    /// `COPY_CURVE_FROM_PROFILE`), and why the copy is switched off where
    /// the other profiles have no curve (`NO_OTHER_PROFILE_CURVE`; where
    /// there is none, `NO_OTHER_PROFILE`).
    fn new_of_kind(&self, kind: &str) -> String;
    fn copy_curve_from_profile(&self) -> &'static str;
    fn no_other_profile_curve(&self) -> &'static str;
    /// What an empty profile says of the outputs beside its offers
    /// (`CONTROLLABLE_HERE`, `NO_OUTPUTS_HERE`, `output_left`): its
    /// head, what it says on a machine that reports none, and where an
    /// output is that nothing drives - with the BIOS, or its device.
    fn controllable_here(&self) -> &'static str;
    fn no_outputs_here(&self) -> &'static str;
    fn output_left(&self, control: &str) -> String;
    /// The dialogue that copies a curve between profiles (`COPY_FROM_TITLE`,
    /// `copy_to_title`, `FROM_PROFILE`, `INTO_PROFILE`, `CURVE_TO_COPY`,
    /// `COPY`, `copy_takes`, `copy_brings_inputs`, `PROFILE_HAS_NO_CURVE`).
    fn copy_from_title(&self) -> &'static str;
    fn copy_to_title(&self, curve: &str) -> String;
    fn copy_from_label(&self) -> &'static str;
    fn copy_into_label(&self) -> &'static str;
    fn curve_to_copy(&self) -> &'static str;
    fn copy(&self) -> &'static str;
    fn copy_takes(&self, profile: &str) -> String;
    fn copy_brings_inputs(&self, inputs: &[&str]) -> String;
    fn profile_without_curve(&self) -> &'static str;
}

/// A post of `THIRD-PARTY-NOTICES` as the info page lists it: what it is
/// about, what it is - shipped, required, ported or facts -, under which
/// licence, and one sentence about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Notice {
    pub(crate) name: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) licence: &'static str,
    pub(crate) note: &'static str,
}

/// How a card's coolers stand with HardwareCockpit: read only, waiting for their
/// proof, or writable once it has passed on the card's model (ADR-0188).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CoolersStand {
    #[default]
    Read,
    Unproven,
    Writable,
}

/// The two shapes the groups of the cores can be drawn in: one row per core
/// with a horizontal bar, or one column per core side by side. Stored in
/// `ui.json` by name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum GroupShape {
    #[default]
    Rows,
    Bands,
}

/// The two, in the order the switch offers them (`GROUP_SHAPES`).
pub(crate) const GROUP_SHAPES: [GroupShape; 2] = [GroupShape::Rows, GroupShape::Bands];

impl GroupShape {
    /// The name it is stored under in `ui.json`.
    pub(crate) fn stored(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::Bands => "bands",
        }
    }

    /// The shape a stored name stands for: what is not one of the two - a
    /// name a newer build wrote, or nothing - is the rows.
    pub(crate) fn of_stored(stored: Option<&str>) -> Self {
        if stored == Some("bands") {
            Self::Bands
        } else {
            Self::Rows
        }
    }
}

/// From which level down the events page shows the occasions: a floor, as a
/// level is to the service.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum EventTier {
    #[default]
    All,
    Warn,
    Error,
}

impl EventTier {
    /// The three, in the order the choice offers them.
    pub(crate) const ALL: [Self; 3] = [Self::All, Self::Warn, Self::Error];
}

/// The lists of words the palette finds an entry by besides its name, one
/// for each entry that has any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Finds {
    Overview,
    Sensors,
    Events,
    Processor,
    Graphics,
    GraphicsIntegrated,
    GraphicsSensor,
    Memory,
    Drives,
    Network,
    Wireless,
    Battery,
    Curves,
    Control,
    Custom,
    Settings,
    Service,
    Controls,
    LogLevel,
    Info,
    Sidebar,
    Theme,
    ThemeSystem,
    ThemeLight,
    ThemeDark,
    Zoom,
    /// Switching a profile (`profile`).
    Profile,
    /// Taking every output back from the BIOS.
    ResumeAll,
    /// Handing every output to the BIOS.
    ReleaseAll,
    /// Stopping the service.
    StopService,
    /// Ending the program, window and tray.
    Quit,
    /// The first-run setup (`setup`).
    Setup,
    /// Calibrating an output (`calibrate`).
    Calibrate,
    /// The saved copies, the export and the import (`restore_backup`,
    /// `export_config`, `import_config`).
    RestoreBackup,
    ExportConfig,
    ImportConfig,
}

/// Everything the tray, the file dialogs and the notifications say in one
/// language, said while no window exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Host {
    /// The tray menu's entry that opens the window.
    pub(crate) open: &'static str,
    /// The tray's profile submenu, and the front of its title when a profile
    /// is in force ("Profil: Leise").
    pub(crate) profile: &'static str,
    /// The tray entry that hands every output to the BIOS (ADR-0037).
    pub(crate) release: &'static str,
    /// The tray entry that takes them back.
    pub(crate) resume: &'static str,
    /// The tray's tick for starting with Windows (F-053).
    pub(crate) autostart: &'static str,
    /// The tray entry that ends the program.
    pub(crate) quit: &'static str,
    /// The tooltip without a connection, after "HardwareCockpit – ".
    pub(crate) not_connected: &'static str,
    /// The line the tooltip leads with in a window against the made-up
    /// service (`--mock`, `tray::marked`), whose icon is the installed one's.
    pub(crate) made_up: &'static str,
    /// The tooltip's word before the busiest fan's duty.
    pub(crate) fan: &'static str,
    /// The tooltip where a frame has neither a temperature nor a duty.
    pub(crate) no_readings: &'static str,
    /// The state "limited" in words, ahead of the readings (ADR-0106): the
    /// light's word.
    pub(crate) limited: &'static str,
    /// The state "every output handed to the BIOS" in words: the light's.
    pub(crate) released: &'static str,
    /// The state "emergency" in words: the light's.
    pub(crate) emergency: &'static str,
    /// Title of the dialog that asks where to export the configuration to.
    pub(crate) export_title: &'static str,
    /// Title of the dialog that asks which configuration to import.
    pub(crate) import_title: &'static str,
    /// What the configuration dialogs offer to show.
    pub(crate) config_filter: &'static str,
    /// The front of the name an export is offered under; the date follows.
    pub(crate) export_stem: &'static str,
    /// Title of the dialog that asks where to put the hardware report.
    pub(crate) report_title: &'static str,
    /// What that dialog offers to show.
    pub(crate) report_filter: &'static str,
    /// Title of the dialog that asks where to put a proof run's record
    /// (ADR-0173).
    pub(crate) record_title: &'static str,
    /// Title of the dialog that asks where to put the diagnostic bundle
    /// (ADR-0017).
    pub(crate) bundle_title: &'static str,
    /// Title of the emergency's notification (ADR-0106): the rule has every
    /// regulated output at 100 %, or back with its device's own automatic -
    /// an NVIDIA card's cooler (ADR-0041; ADR-0175). The one title
    /// there is, since ADR-0139: a notification is sent only where the rule
    /// holds outputs. Worded as the window's list of alarms titles the same
    /// alarm (`alarm_title`; a test below holds the two together).
    pub(crate) emergency_title: &'static str,
    /// The emergency's notification where its source is not known: the rule
    /// has taken over - true of every notification that is sent (ADR-0139).
    pub(crate) emergency_no_source: &'static str,
    /// The word in front of the source that set the emergency off.
    pub(crate) trigger: &'static str,
    /// Title of the lost service's notification - the first half of the
    /// sentence ADR-0106 gives.
    pub(crate) lost_title: &'static str,
    /// And its second half.
    pub(crate) lost_body: &'static str,
    /// A pump that stands still although it is driven (ADR-0105,
    /// `pump_stopped`).
    pub(crate) pump_stopped: AlarmWords,
    /// A fan with the role CPU that stands still although it is driven -
    /// `fan_stopped` is high for that role alone, so a high one is this.
    pub(crate) cpu_fan_stopped: AlarmWords,
    /// The emergency rule without a reading it can trust
    /// (`emergency_source_lost`).
    pub(crate) source_lost: AlarmWords,
    /// Another program holds the bus of a source with outputs taken over,
    /// which stay at their last duty (`bus_held`, ADR-0220).
    pub(crate) bus_held: AlarmWords,
    /// An output whose writes kept failing, given up on
    /// (`control_undriveable`, ADR-0223).
    pub(crate) undriveable: AlarmWords,
    /// The same, where the alarm carries `unreached`: neither the hand-back
    /// nor full speed has reached the output (decided on 2026-11-18). Its
    /// title is the one above; what to do says no hand-back.
    pub(crate) unreached: AlarmWords,
    /// The saved hardware state could not be read, so the run writes nothing
    /// (`state_unreadable`, ADR-0223).
    pub(crate) state_unreadable: AlarmWords,
    /// A high alarm this build has no words for - one a later service
    /// raises (ADR-0086).
    pub(crate) urgent: AlarmWords,
    /// The tray's word for an emergency that is over and nobody has
    /// acknowledged. While it holds, the word is [`Host::emergency`]; its
    /// notification is the emergency's own (ADR-0106).
    pub(crate) emergency_past: &'static str,
    /// Title of the hint shown once, the first time a person closes the
    /// window: the program has not ended.
    pub(crate) close_hint_title: &'static str,
    /// And what it says under the title: where the window comes back from,
    /// and where the program really ends - the menu entry [`Host::quit`],
    /// named by its own words.
    pub(crate) close_hint_body: &'static str,
    /// Title of the notice at a start after the window panicked (decided on
    /// 2026-11-11, `last_run.rs`).
    pub(crate) panicked_title: &'static str,
    /// And what it says under the title: where the log lies.
    pub(crate) panicked_body: &'static str,
    /// Title of the notice at a start after a run in which no renderer drew
    /// the window (`last_run.rs`).
    pub(crate) undrawn_title: &'static str,
    /// And what it says under the title.
    pub(crate) undrawn_body: &'static str,
    /// Title of what a press on the tray says while no renderer can draw
    /// the window in this run (`App::open` in `app.rs`): it is not tried
    /// again until the program starts anew.
    pub(crate) undrawable_title: &'static str,
    /// And what it says under the title.
    pub(crate) undrawable_body: &'static str,
    /// What the notifications say after the tray's menu handed every output
    /// to the BIOS or took them back (ADR-0244).
    pub(crate) handed: HandedWords,
}

/// What a notification says after a hand-over asked from the tray's menu
/// (ADR-0244): the receipt of either direction, or a failure and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HandedWords {
    /// Every output with the BIOS: the title, and under it what that means
    /// and the way back - the menu entry [`Host::resume`], named by its own
    /// words.
    pub(crate) released: &'static str,
    pub(crate) released_body: &'static str,
    /// Every output taken back: the title, and what that means.
    pub(crate) resumed: &'static str,
    pub(crate) resumed_body: &'static str,
    /// The title where the hand-over, or the taking back, did not come
    /// about.
    pub(crate) not_released: &'static str,
    pub(crate) not_resumed: &'static str,
    /// Why, under that title: the right "Bedienen" missing, no service, no
    /// answer in time, and anything else: the log keeps its code, and the
    /// sentence says where the log lies.
    pub(crate) unauthorized: &'static str,
    pub(crate) unreachable: &'static str,
    pub(crate) timeout: &'static str,
    pub(crate) refused: &'static str,
}

/// What the tray and the notifications say about one high alarm (ADR-0114).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AlarmWords {
    /// The alarm while its condition holds: the tray's word, and the title of
    /// its notification.
    pub(crate) now: &'static str,
    /// The alarm once its condition is over and nobody has acknowledged it:
    /// the tray's word. "Steht still" would be untrue by then.
    pub(crate) past: &'static str,
    /// What to do, under the notification's title (ADR-0105, the column
    /// "Recommended action shown").
    pub(crate) action: &'static str,
}

/// A catalogue with its locale: how the window, or the host, speaks.
///
/// Read as the catalogue itself (`Deref` to [`Words`]): `speech.overview()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Speech {
    German(German),
    English(English),
}

impl Speech {
    /// The catalogue of the locale's language, writing by that locale.
    pub(crate) fn new(locale: Locale) -> Self {
        match locale.language {
            locale::Language::German => Self::German(German { locale }),
            locale::Language::English => Self::English(English { locale }),
        }
    }

    /// What these preferences ask for, on this Windows.
    pub(crate) fn of(preferences: &Preferences) -> Self {
        Self::new(Locale::of(preferences))
    }
}

impl Default for Speech {
    /// German in °C for `de-DE`, until something was read.
    fn default() -> Self {
        Self::German(German {
            locale: Locale::GERMAN,
        })
    }
}

impl Deref for Speech {
    type Target = dyn Words;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::German(words) => words,
            Self::English(words) => words,
        }
    }
}

/// How the process speaks: German and °C until [`adopt`] says otherwise.
static CURRENT: RwLock<Speech> = RwLock::new(Speech::German(German {
    locale: Locale::GERMAN,
}));

/// How the process speaks right now.
pub(crate) fn current() -> Speech {
    *CURRENT.read().unwrap_or_else(PoisonError::into_inner)
}

/// Speaks as these preferences ask from now on: with what `ui.json` holds
/// when the program starts.
pub(crate) fn adopt(preferences: &Preferences) {
    speak(Speech::of(preferences));
}

/// Speaks so from now on: after the window's choice of a language or a
/// unit. What is already on the tray is retitled by its owner (`app.rs`).
pub(crate) fn speak(speech: Speech) {
    *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = speech;
}

#[cfg(test)]
mod tests {
    use super::locale::{Language, Unit};
    use super::*;

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn english() -> Speech {
        Speech::new(Locale::restore(Some("en"), None, "de-DE"))
    }

    /// A finding about a curve, as the service sends one.
    fn curve_issue(
        code: Option<&str>,
        message: &str,
        params: &serde_json::Value,
    ) -> hwcockpit_config::Issue {
        serde_json::from_value(serde_json::json!({
            "path": "curves[0]", "message": message, "code": code, "params": params,
        }))
        .expect("an issue")
    }

    /// The charts' words, as they are written: the head of a
    /// chart, its windows, its sentences, the small hour's time, and the
    /// memory's ring.
    #[test]
    fn the_charts_say_what_is_written() {
        use crate::charts::text::{Summary, Trend};
        let (de, en) = (german(), english());
        assert_eq!(de.history_title("temperature"), "Temperaturverlauf");
        assert_eq!(en.history_title("speed"), "Speed history");
        assert_eq!(
            de.with_unit(&de.history_title("speed"), "rpm"),
            "Drehzahlverlauf (rpm)"
        );
        assert_eq!(de.with_unit("Verlauf", ""), "Verlauf");
        assert_eq!(de.charted(4, 15), "4 von 15 Sensoren");
        assert_eq!(de.charted(1, 1), "1 von 1 Sensor");
        assert_eq!(en.charted(1, 1), "1 of 1 sensor");
        assert_eq!(de.picked(2, 4), "2 von 4 gewählt");
        assert_eq!(de.range_label(5), "5 min");
        assert_eq!(en.range_label(180), "3 h");
        assert_eq!(de.chart_window(5), "letzte 5 Minuten");
        assert_eq!(de.chart_window(1), "letzte Minute");
        assert_eq!(de.chart_window(60), "letzte Stunde");
        assert_eq!(en.chart_window(1440), "last 24 hours");
        assert_eq!(de.hour_began(40.0), "vor 40 s");
        assert_eq!(de.hour_began(3600.0), "vor 60 min");
        assert_eq!(en.hour_began(180.0), "3 min ago");
        assert_eq!(de.chart_minutes(), "davor: je Minute");
        assert_eq!(
            en.chart_moment("09:00", "Best performance"),
            "Marked at 09:00: Best performance."
        );
        assert_eq!(
            de.chart_at_said(
                "09:04:46",
                &[
                    ("SYSTIN", Some(32.5), "temperature"),
                    ("Fan 1", None, "speed")
                ]
            ),
            "09:04:46: SYSTIN 32,5 °C, Fan 1 keine Messung"
        );
        let summary = Summary {
            current: Some(32.0),
            min: Some(31.5),
            max: Some(33.0),
            mean: Some(32.2),
            trend: Some(Trend::Steady),
        };
        assert_eq!(
            de.chart_line_summary("SYSTIN", &summary, "temperature"),
            "SYSTIN: jetzt 32,0 °C, niedrigster Wert 31,5 °C, höchster 33,0 °C, Mittel 32,2 °C, gleichbleibend."
        );
        assert_eq!(
            en.chart_line_summary("Fan 1", &Summary::default(), "speed"),
            "Fan 1: no readings in the period shown."
        );
        assert_eq!(
            de.hour_summary("CPU", "40,0 °C", "60,0 °C", "50,0 °C"),
            "CPU im Verlauf: niedrigster Wert 40,0 °C, höchster 60,0 °C, jetzt 50,0 °C."
        );
        assert_eq!(
            de.data_like(
                4.1 * 1024.0 * 1024.0 * 1024.0,
                16.0 * 1024.0 * 1024.0 * 1024.0
            ),
            "4,1 GiB"
        );
        for speech in [&de, &en] {
            for text in [
                speech.why_four(),
                speech.pick_lines(),
                speech.pick_open(),
                speech.pick_full(),
                speech.pick_all(),
                speech.span_small(),
                speech.chart_band(),
                speech.chart_band_why(),
                speech.chart_at(),
                speech.no_history(),
                speech.chart_read(),
                speech.chart_keys(),
                speech.chart_read_none(),
                speech.chart_summary(),
                speech.hour_now(),
                speech.memory_in_use(),
                speech.memory_standby(),
                speech.memory_standby_why(),
                speech.memory_free(),
                speech.memory_available(),
            ] {
                assert_ne!(text.len(), 0);
            }
            assert!(speech.chart_minutes_said("09:00").contains("09:00"));
        }
    }

    /// Every field of [`Host`], so that the checks below cannot skip
    /// one.
    fn fields(host: &Host) -> [&'static str; 68] {
        [
            host.open,
            host.profile,
            host.release,
            host.resume,
            host.autostart,
            host.quit,
            host.not_connected,
            host.fan,
            host.no_readings,
            host.limited,
            host.released,
            host.emergency,
            host.export_title,
            host.import_title,
            host.config_filter,
            host.export_stem,
            host.report_title,
            host.report_filter,
            host.record_title,
            host.bundle_title,
            host.emergency_title,
            host.emergency_no_source,
            host.trigger,
            host.lost_title,
            host.lost_body,
            host.pump_stopped.now,
            host.pump_stopped.past,
            host.pump_stopped.action,
            host.cpu_fan_stopped.now,
            host.cpu_fan_stopped.past,
            host.cpu_fan_stopped.action,
            host.source_lost.now,
            host.source_lost.past,
            host.source_lost.action,
            host.bus_held.now,
            host.bus_held.past,
            host.bus_held.action,
            host.undriveable.now,
            host.undriveable.past,
            host.undriveable.action,
            host.unreached.now,
            host.unreached.past,
            host.unreached.action,
            host.state_unreadable.now,
            host.state_unreadable.past,
            host.state_unreadable.action,
            host.urgent.now,
            host.urgent.past,
            host.urgent.action,
            host.emergency_past,
            host.close_hint_title,
            host.close_hint_body,
            host.panicked_title,
            host.panicked_body,
            host.undrawn_title,
            host.undrawn_body,
            host.undrawable_title,
            host.undrawable_body,
            host.handed.released,
            host.handed.released_body,
            host.handed.resumed,
            host.handed.resumed_body,
            host.handed.not_released,
            host.handed.not_resumed,
            host.handed.unauthorized,
            host.handed.unreachable,
            host.handed.timeout,
            host.handed.refused,
        ]
    }

    /// The frame's constant texts, in the order of the trait.
    #[expect(
        clippy::too_many_lines,
        reason = "one text a line, in the order of the trait"
    )]
    fn texts(words: &dyn Words) -> Vec<&'static str> {
        let [ctrl, k] = words.palette_keys();
        vec![
            words.palette_open(),
            ctrl,
            k,
            words.link_up(),
            words.link_down(),
            words.fact_rights(),
            words.right(Right::Read),
            words.right(Right::Operate),
            words.right(Right::Manage),
            words.nav_monitor(),
            words.nav_hardware(),
            words.nav_rules(),
            words.nav_system(),
            words.nav_unreadable(),
            words.overview(),
            words.sensors_page(),
            words.events(),
            words.processor(),
            words.graphics(),
            words.main_memory(),
            words.drives(),
            words.network(),
            words.battery(),
            words.profiles_and_curves(),
            words.control(),
            words.service_page(),
            words.logs_page(),
            words.settings(),
            words.info_page(),
            words.state_disconnected(),
            words.state_emergency(),
            words.state_released(),
            words.state_limited(),
            words.state_readings_only(),
            words.loading(),
            words.regulation(),
            words.regulating(),
            words.not_known(),
            words.profile(),
            words.status_safeguards(),
            words.safeguards_word(Safeguards::Active),
            words.safeguards_word(Safeguards::Missing),
            words.safeguards_word(Safeguards::Unknown),
            words.status_uptime(),
            words.status_cycles(),
            words.status_sampling(),
            words.log_strip_button(),
            words.log_strip_to_page(),
            words.log_reload(),
            words.log_follow(),
            words.close(),
            words.log_empty(),
            words.log_failed(),
            words.log_offline(),
            words.skip_to_content(),
            words.start_connected(),
            words.start_described(),
            words.start_sensors(),
            words.start_configured(),
            words.start_hour(),
            words.connection_consequence(),
            words.stale(),
            words.copy_command(),
            words.info_copy_path(),
            words.connection_log(),
            words.connection_log_default(),
            words.service_start(),
            words.service_start_asks(),
            words.service_start_connecting(),
            words.waiting_for_windows(),
            words.service_runs_silent(),
            words.events_lede(),
            words.messages_none(),
            words.events_card(),
            words.events_none(),
            words.events_none_at_tier(),
            words.log_no_folder(),
            words.refresh(),
            words.event_ongoing("emergency_on"),
            words.event_ongoing("fan_stopped"),
            words.event_end_unknown(),
            words.event_count_none("error"),
            words.event_count_none("warn"),
            words.event_count_none("info"),
            words.events_kept_unknown(),
            words.events_count_why(),
            words.events_tier(),
            words.event_tier_label(EventTier::All),
            words.event_tier_label(EventTier::Warn),
            words.event_tier_label(EventTier::Error),
            words.log_strip_key(),
            words.log_strip_show(),
            words.log_strip_hide(),
            words.palette_placeholder(),
            words.palette_recent(),
            words.palette_pages(),
            words.palette_sensors(),
            words.palette_controls(),
            words.palette_actions(),
            words.palette_select(),
            words.palette_enter(),
            words.palette_only_actions(),
            words.palette_only_sensors(),
            words.palette_safety(),
            words.palette_offline(),
            words.palette_current(),
            words.key_enter(),
            words.key_esc(),
            words.sidebar_fold(),
            words.sidebar_unfold(),
            words.sidebar_fold_key(),
            words.sidebar_fold_why(),
            words.sidebar_fold_fixed(),
            words.trouble_foreign(),
            words.trouble_full(),
            words.change_log_level(),
            words.change_log_level_why(),
            words.theme_why_palette(),
            words.theme_in_force(),
            words.zoom(),
            words.zoom_change(),
            words.zoom_in(),
            words.zoom_out(),
            words.zoom_reset(),
            words.zoom_in_key(),
            words.zoom_out_key(),
            words.zoom_reset_key(),
            words.zoom_largest(),
            words.zoom_smallest(),
            words.zoom_at_100(),
            words.log_copied(),
            words.safeguards_why(Safeguards::Active),
            words.safeguards_why(Safeguards::Missing),
            words.safeguards_why(Safeguards::Unknown),
        ]
    }

    /// The sentences, each with what it is about.
    fn sentences(words: &dyn Words) -> Vec<String> {
        let mut said = vec![
            words.problem(None),
            words.problem(Some("unreachable")),
            words.problem(Some("server_untrusted")),
            words.problem(Some("protocol_mismatch")),
            words.problem(Some("timeout")),
            words.problem(Some("from_later")),
            words.connection_lost_at("09:06:04", "3 s"),
            words.last_readings_at("09:06:04"),
            words.connection_retries(2),
            words.connection_start("HardwareCockpit"),
            words.connection_start_by_hand("HardwareCockpit"),
            words.regulated_of(2, 3),
            words.regulating_of(2, 3),
            words.alarms_unacknowledged(1),
            words.alarms_unacknowledged(2),
            words.alarms_open(1),
            words.alarms_open(2),
            words.holding(None),
            words.unknown_word("from_later"),
            words.log_back(words.log_reload()),
            words.tick(1_791_788_760_042),
            words.connected_as("Bediener", "0.1.0", "7"),
            words.sampling_why(1000),
            words.palette_empty("temp"),
            words.palette_target("Sensoren"),
            words.theme_command("dark"),
            words.zoom_percent(150),
            words.zoom_step_to(110),
            words.zoom_now(150),
            words.with_key("Zoom", "Strg+0"),
            words.reason("blind", Some(100.0), "lpc/nct6779d/pwm/1"),
            words.reason("hardware", None, "gpu/nvidia/0/cooler/0"),
        ];
        for level in ["error", "warn", "info", "debug"] {
            said.push(words.level_name(level));
        }
        // The events page: every code either catalogue words, with the
        // fields its sentence reads and without them.
        said.extend([
            words.log_folder(r"C:\ProgramData\HardwareCockpit\logs"),
            words.log_folder_default(r"%ProgramData%\HardwareCockpit\logs"),
            words.lasted_for(125),
            words.events_reach(1_791_788_760_000, false, 500),
            words.events_reach(1_791_788_760_000, true, 500),
        ]);
        for level in ["error", "warn", "info"] {
            for many in [0, 1, 2] {
                said.push(words.event_count(level, many));
            }
        }
        for level in [
            hwcockpit_config::LogLevel::Error,
            hwcockpit_config::LogLevel::Warn,
            hwcockpit_config::LogLevel::Info,
            hwcockpit_config::LogLevel::Debug,
        ] {
            said.push(words.events_below_kept(level));
        }
        for (code, fields) in EVENT_CODES {
            said.push(words.event_code(code, None));
            said.push(words.event_code(code, Some(fields)));
        }
        for code in [
            "starting",
            "no_writable_control",
            "no_control",
            "nothing_assigned",
            "emergency_unarmed",
            "unguarded",
            "data_directory_unsafe",
            "state_unreadable",
            "emergency_source_lost",
            "released",
        ] {
            said.push(words.holding(Some(code)));
        }
        for code in [
            "declined",
            "timeout",
            "cli_missing",
            "elevated_failed",
            "internal_error",
            "service_held",
            "from_later",
        ] {
            said.push(words.service_start_refusal(code, true));
        }
        said
    }

    /// Nothing either catalogue says is empty or begins or ends in a space.
    #[test]
    fn every_catalogue_says_something_in_every_place() {
        for speech in [german(), english()] {
            let constant = texts(&*speech).into_iter().map(str::to_owned);
            let host = fields(speech.host()).into_iter().map(str::to_owned);
            for text in constant.chain(sentences(&*speech)).chain(host) {
                assert!(!text.trim().is_empty(), "an empty text");
                assert_eq!(text.trim(), text, "a space at an end: {text}");
            }
        }
    }

    /// The English catalogue says everything in English: no umlaut, and none
    /// of the German catalogue's common words left standing in it. A
    /// heuristic.
    #[test]
    fn the_english_catalogue_is_english() {
        let english = english();
        let constant = texts(&*english).into_iter().map(str::to_owned);
        let host = fields(english.host()).into_iter().map(str::to_owned);
        for text in constant.chain(sentences(&*english)).chain(host) {
            assert!(
                !text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß']),
                "{text}"
            );
            for word in [" der ", " die ", " das ", " und ", " nicht ", " ist "] {
                assert!(!format!(" {text} ").contains(word), "{text}");
            }
        }
    }

    /// The frame's words, in German and English, are what the table of texts
    /// holds: a few of them, as the test of [`Host`] below holds its title.
    #[test]
    fn the_catalogues_say_what_the_table_holds() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("OVERVIEW", speech.overview()),
                ("LINK_UP", speech.link_up()),
                ("STATE_RELEASED", speech.state_released()),
                ("SKIP_TO_CONTENT", speech.skip_to_content()),
                ("START_HOUR", speech.start_hour()),
                (
                    "SERVICE_START_CONNECTING",
                    speech.service_start_connecting(),
                ),
                ("LOG_STRIP_TO_PAGE", speech.log_strip_to_page()),
                ("LOG_RELOAD", speech.log_reload()),
                ("LOG_FOLLOW", speech.log_follow()),
                ("CLOSE", speech.close()),
                ("LOG_EMPTY", speech.log_empty()),
                ("LOG_FAILED", speech.log_failed()),
                ("PALETTE_PLACEHOLDER", speech.palette_placeholder()),
                ("PALETTE_SEARCH", speech.palette_search()),
                ("PALETTE_SAFETY", speech.palette_safety()),
                ("PALETTE_CURRENT", speech.palette_current()),
                ("SIDEBAR_FOLD_WHY", speech.sidebar_fold_why()),
                ("THEME_WHY_PALETTE", speech.theme_why_palette()),
                ("CHANGE_LOG_LEVEL", speech.change_log_level()),
                ("QUIT_APP", speech.quit_app()),
                ("QUIT_APP_WHY", speech.quit_app_why()),
                ("ZOOM_IN", speech.zoom_in()),
                ("ZOOM_RESET", speech.zoom_reset()),
                ("ZOOM_RESET_KEY", speech.zoom_reset_key()),
                ("ZOOM_CHANGE", speech.zoom_change()),
                ("LOG_STRIP_SHOW", speech.log_strip_show()),
                ("LOG_COPIED", speech.log_copied()),
            ] {
                table.holds(name, text);
            }
        }
    }

    /// A line of the log at its millisecond and in its level's word, as
    /// `tick` and `level_name` of the two catalogues write them.
    #[test]
    fn a_line_of_the_log_is_written_in_each_language() {
        let (german, english) = (german(), english());
        let at = 1_791_788_760_042;
        let time = german.moment(at);
        assert_eq!(german.tick(at), format!("{time},042"));
        assert_eq!(english.tick(at), format!("{}.042", english.moment(at)));
        assert_eq!(german.level_name("debug"), "Ausführlich");
        assert_eq!(english.level_name("warn"), "Warning");
        assert_eq!(german.level_name("trace"), "trace");
        assert_eq!(
            german.log_back(german.log_reload()),
            "Die Verbindung zum Dienst steht wieder – „Neu laden“ holt die Zeilen."
        );
    }

    #[test]
    fn the_languages_say_their_sentences_with_what_they_are_about() {
        let german = german();
        let english = english();
        assert_eq!(german.regulated_of(2, 3), "2 von 3 geregelt");
        assert_eq!(english.regulated_of(2, 3), "2 of 3 controlled");
        assert_eq!(german.alarms_unacknowledged(1), "1 Alarm");
        assert_eq!(english.alarms_unacknowledged(1), "1 alarm");
        assert_eq!(english.alarms_unacknowledged(2), "2 alarms");
        assert_eq!(english.alarms_open(2), "2 alarms open");
        assert_eq!(german.graphics_label(1, 2), "Grafik 2");
        assert_eq!(english.graphics_label(0, 1), "Graphics");
        assert_eq!(
            german
                .problem(Some("from_later"))
                .matches("„from_later“")
                .count(),
            1
        );
        assert_eq!(
            english
                .problem(Some("from_later"))
                .matches("“from_later”")
                .count(),
            1
        );
        assert_eq!(
            german.holding(Some("from_later")),
            "unbekannt („from_later“)"
        );
        assert_eq!(
            english.holding(Some("from_later")),
            "unknown (“from_later”)"
        );
        assert_eq!(german.right(Right::Unknown), german.not_known());
        assert_eq!(german.nav_temperature(44.4), "44 °C");
        assert_eq!(german.nav_load(41.6), "42 %");
        assert_eq!(german.sampling_rate(300), "3,33 Hz");
        assert_eq!(english.sampling_rate(300), "3.33 Hz");
        assert_eq!(german.preset_name("leise"), "Leise");
        assert_eq!(english.preset_name("leise"), "Quiet");
        assert_eq!(english.preset_name("later"), "later", "a code as it came");
        assert_eq!(german.role_name("case"), "Gehäuse");
        assert_eq!(english.role_name("pump"), "Pump");
    }

    /// A reading and its unit in °F together.
    #[test]
    fn a_catalogue_in_fahrenheit_says_a_reading_and_its_unit_in_fahrenheit() {
        let speech = Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"));
        assert_eq!(speech.reading(Some(100.0), "temperature"), "212,0");
        assert_eq!(speech.unit("temperature", None), "°F");
        assert_eq!(speech.nav_temperature(68.0), "154 °F");
    }

    #[test]
    fn the_preferences_choose_the_catalogue_and_the_unit() {
        let preferences = Preferences {
            language: Some("en".to_owned()),
            temperature_unit: Some("fahrenheit".to_owned()),
            ..Preferences::default()
        };
        let speech = Speech::of(&preferences);
        assert!(matches!(speech, Speech::English(_)));
        assert_eq!(speech.locale().language, Language::English);
        assert_eq!(speech.locale().unit, Unit::Fahrenheit);
        assert_eq!(speech.overview(), "Overview");
        let german = Speech::of(&Preferences {
            language: Some("de".to_owned()),
            ..Preferences::default()
        });
        assert_eq!(german.overview(), "Übersicht");
        assert_eq!(german.locale().unit, Unit::Celsius);
        assert_eq!(Speech::default(), german_in_germany());
    }

    fn german_in_germany() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// Which column of the table of texts ([`said::SAID`]) a text is held
    /// against: the German or the English one.
    #[derive(Debug, Clone, Copy)]
    enum Table {
        German,
        English,
    }

    impl Table {
        /// What the table holds under `key` in this language.
        #[track_caller]
        fn said(self, key: &str) -> &'static str {
            let Some((_, german, english)) = said::SAID.iter().find(|(held, ..)| *held == key)
            else {
                panic!("{key} is not in words/said.rs");
            };
            match self {
                Self::German => german,
                Self::English => english,
            }
        }

        /// Fails unless `text` is what the table holds under `key`.
        #[track_caller]
        fn holds(self, key: &str, text: &str) {
            assert_eq!(text, self.said(key), "{key}, {self:?}");
        }
    }

    /// Every entry of [`said::SAID`] once, in order, so that a lookup finds
    /// the one meant; and none of the tests below asks for a text the table
    /// does not hold, which [`Table::said`] fails on.
    #[test]
    fn the_table_holds_each_text_once() {
        assert!(said::SAID.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    /// Every occasion's code, with the fields the service writes it with
    /// (`say` in `hwcockpitd/src/alarms.rs`, `Event` in
    /// `hwcockpitd/src/eventlog.rs` and the notices).
    const EVENT_CODES: [(&str, &str); 52] = [
        ("service_failed", ""),
        ("emergency_on", "controls=4"),
        ("emergency_off", ""),
        (
            "device_emergency_on",
            r#"sensor="gpu/nvidia/0/temp/core" controls=4"#,
        ),
        ("device_emergency_off", r#"sensor="gpu/nvidia/0/temp/core""#),
        ("hand_back_failed", r#"control="lpc/x/pwm/0""#),
        ("restore_rescued", ""),
        ("restore_incomplete", ""),
        ("configuration_unreadable", ""),
        ("not_elevated", ""),
        ("loop_stalled", ""),
        ("start_stalled", "controls=2 failed=0 grace_cycles=3"),
        ("panicked", ""),
        (
            "panic_report",
            "at=crates/hwcockpitd/src/control.rs:120:9 backtrace=<unknown>",
        ),
        (
            "request_panicked",
            "at=crates/hwcockpitd/src/ipc.rs:88:5 backtrace=<unknown>",
        ),
        (
            "source_panicked",
            r#"thread="sample lpc/nct6798d" at=crates/hwcockpit-hw/src/lpc.rs:40:9 backtrace=<unknown>"#,
        ),
        ("ipc_unreachable", "problem=the pipe name is taken"),
        (
            "unguarded",
            "suspend_notification=true watchdog=false start_watch=true",
        ),
        ("state_recaptured", "controls=2"),
        ("controls_released", "controls=6 failed=0"),
        ("controls_resumed", ""),
        ("configuration_warned", r#"issue="curve_falls""#),
        ("backup_restored", ""),
        (
            "emergency_thresholds_changed",
            r#"user="PC\\ada" from="auto" to="98/12/20""#,
        ),
        (
            "emergency_thresholds_refused",
            "enter_celsius=105.0 exit_celsius=95.0 hold_s=10.0",
        ),
        (
            "throttle_point_changed",
            "from_celsius=110.0 to_celsius=92.0 tj_max_celsius=110.0 offset_kelvin=18.0",
        ),
        (
            "power_plan_changed",
            r#"plan="Ausbalanciert" mode="balanced""#,
        ),
        (
            "curve_source_frozen",
            r#"sensor="lpc/nct6779d/temp/1" name="SYSTIN" celsius=31.5"#,
        ),
        (
            "curve_source_moving",
            r#"sensor="lpc/nct6779d/temp/1" name="SYSTIN""#,
        ),
        (
            "external_requested",
            r#"program="wasser-bruecke" name="Wasser-Bruecke" sensors=3"#,
        ),
        (
            "external_granted",
            r#"program="licht" name="Licht" sensors=1"#,
        ),
        ("external_declined", r#"program="licht" name="Licht""#),
        ("external_revoked", r#"program="licht""#),
        ("fan_stopped", r#"control="lpc/x/pwm/1""#),
        ("fan_turns_again", r#"control="lpc/x/pwm/1""#),
        ("pump_stopped", r#"control="lpc/x/pwm/2""#),
        ("pump_turns_again", r#"control="lpc/x/pwm/2""#),
        ("emergency_source_lost", r#"sensor="cpu/0/temp/package""#),
        ("emergency_source_back", r#"sensor="cpu/0/temp/package""#),
        ("sensor_failed", r#"control="lpc/x/pwm/1""#),
        ("sensor_back", r#"control="lpc/x/pwm/1""#),
        ("foreign_write", r#"control="lpc/x/pwm/3""#),
        ("foreign_writer_gone", r#"control="lpc/x/pwm/3""#),
        ("bus_held", r#"backend="lpc/nct6798d""#),
        ("bus_free", r#"backend="lpc/nct6798d""#),
        ("data_directory_unsafe", ""),
        (
            "control_undriveable",
            r#"control="lpc/x/pwm/1" problem="refused" stands="handed_back""#,
        ),
        ("control_driven_again", r#"control="lpc/x/pwm/1""#),
        ("lost_source_handback", r#"sensor="cpu/0/temp/package""#),
        ("lost_source_takeover", r#"sensor="cpu/0/temp/package""#),
        ("state_unreadable", r#"problem="malformed""#),
        ("controls_full", "controls=3 failed=0"),
    ];

    /// The catalogue words every occasion the service writes, in both
    /// languages - the notices of the throttling point, the power plan and a
    /// curve's still source among them - and no code is shown bare.
    /// [`EVENT_CODES`] is the list of the codes `event_code` words.
    #[test]
    fn every_occasion_the_window_words_is_worded() {
        for speech in [german(), english()] {
            for (code, _) in EVENT_CODES {
                assert_ne!(speech.event_code(code, None), code, "{code}");
            }
        }
        let mut codes: Vec<&str> = EVENT_CODES.iter().map(|(code, _)| *code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), EVENT_CODES.len(), "a code listed twice");
    }

    /// A start that took over what a dead run left driven and did not reach
    /// its control loop in time (ADR-0256), word for word in both languages
    /// - with the fields the service writes and without them.
    #[test]
    fn a_stalled_start_is_said_as_written() {
        let fields = Some("controls=2 failed=0 grace_cycles=3");
        for given in [fields, None] {
            assert_eq!(
                german().event_code("start_stalled", given),
                "Der Start des Dienstes kam nicht rechtzeitig bis zur Regelschleife – die Ausgänge, die ein früherer Lauf übernommen hatte, gingen ans BIOS zurück, bis die Schleife lief."
            );
            assert_eq!(
                english().event_code("start_stalled", given),
                "The service's start did not reach the control loop in time – the outputs an earlier run had taken over went back to the BIOS until the loop ran."
            );
        }
    }

    /// The six other occasions the service writes and the events page
    /// showed by their bare code (`Event` in `hwcockpitd/src/eventlog.rs`),
    /// word for word in both languages - with the fields the service writes
    /// and without them.
    #[test]
    fn the_service_s_other_occasions_are_said_as_written() {
        let said = [
            (
                "panic_report",
                "Der Dienst ist abgestürzt – wo und mit welcher Meldung, steht im Protokoll des Dienstes.",
                "The service crashed – the service's log says where and with what message.",
            ),
            (
                "request_panicked",
                "Eine Anfrage an den Dienst ist abgestürzt – nur ihre Verbindung wurde geschlossen, der Dienst läuft weiter.",
                "A request to the service crashed – only its connection was closed, and the service keeps running.",
            ),
            (
                "source_panicked",
                "Eine Quelle von Messwerten ist abgestürzt – sie liefert bis zum Neustart des Dienstes nichts mehr, die Regelung der Lüfter läuft weiter.",
                "A source of readings crashed – it delivers nothing until the service restarts, and fan control carries on.",
            ),
            (
                "ipc_unreachable",
                "Der Dienst konnte keine Verbindungen annehmen – Fenster und Kommandozeile erreichten ihn nicht.",
                "The service could not accept connections – the window and the command line could not reach it.",
            ),
            (
                "unguarded",
                "Eine Schutzfunktion des Dienstes ist beim Start nicht angelaufen – in diesem Lauf übernimmt HardwareCockpit keinen Lüfter.",
                "A safeguard of the service did not start at start-up – HardwareCockpit takes over no fan in this run.",
            ),
            (
                "state_recaptured",
                "Die Firmware hat Ausgänge im Ruhezustand neu eingestellt – HardwareCockpit hat diesen Stand als ihren ursprünglichen neu gesichert.",
                "The firmware set outputs anew while the computer was asleep – HardwareCockpit saved that state afresh as their original.",
            ),
        ];
        for (code, de, en) in said {
            let (_, fields) = EVENT_CODES
                .iter()
                .find(|(each, _)| *each == code)
                .unwrap_or_else(|| panic!("{code} in the list of occasions"));
            for given in [Some(*fields), None] {
                assert_eq!(german().event_code(code, given), de, "{code}");
                assert_eq!(english().event_code(code, given), en, "{code}");
            }
        }
    }

    /// The occasions' sentences, word for word.
    #[test]
    fn the_occasions_are_said_as_written() {
        let de = german();
        let said = |code: &str, fields: &str| de.event_code(code, Some(fields));
        assert_eq!(
            said(
                "configuration_warned",
                r#"issue="out_of_range" path="controls[lpc/nct6798d/pwm/0].params.step_down" on="reload""#
            ),
            "Ein Ausgang der geltenden Konfiguration ändert seine Leistung langsamer als 0,5 % je Sekunde – HardwareCockpit fährt ihn mit 0,5 % je Sekunde."
        );
        assert!(
            said("configuration_warned", r#"issue="curve_standstill""#)
                .contains("hält einen Lüfter")
        );
        assert!(
            said("configuration_warned", r#"issue="curve_too_low_hot""#)
                .contains("zu wenig Leistung")
        );
        assert_eq!(
            said(
                "configuration_warned",
                r#"issue="out_of_range" path="curves[0]""#
            ),
            "Die geltende Konfiguration trägt eine Warnung – HardwareCockpit folgt ihr trotzdem."
        );
        assert_eq!(
            de.event_code("backup_restored", None),
            "Ein gespeicherter Stand der Konfiguration wurde wiederhergestellt."
        );
        assert_eq!(
            said(
                "external_requested",
                r#"program="wasser-bruecke" name="Wasser-Brücke" sensors=3"#
            ),
            "Das Programm „Wasser-Brücke“ fragt an, ob es 3 Sensoren liefern darf."
        );
        assert_eq!(
            said(
                "external_granted",
                r#"program="licht" name="Licht" sensors=1"#
            ),
            "Das Programm „Licht“ darf einen Sensor liefern."
        );
        assert_eq!(
            said(
                "external_declined",
                r#"program="wasser-bruecke" name="Wasser-Brücke""#
            ),
            "Das Programm „Wasser-Brücke“ wurde abgelehnt."
        );
        assert_eq!(
            said("external_revoked", r#"program="wasser-bruecke""#),
            "Das Programm „wasser-bruecke“ ist nicht mehr zugelassen – seine Sensoren sind entfernt."
        );
        assert_eq!(
            de.event_code("external_requested", None),
            "Ein Programm fragt an, ob es eigene Sensoren liefern darf."
        );
        assert_eq!(
            said(
                "emergency_thresholds_changed",
                r#"user="PC\\ada" from="auto" to="98/12/20""#
            ),
            r"PC\ada hat die Schwellen der Notfallregel geändert: vorher automatisch, jetzt Eintritt 98 °C, Austritt 12 K darunter, Haltezeit 20 s."
        );
        assert_eq!(
            said(
                "emergency_thresholds_changed",
                r#"user="PC\\ada" from="97.77778/10/0" to="auto""#
            ),
            r"PC\ada hat die Schwellen der Notfallregel geändert: vorher Eintritt 97,8 °C, Austritt 10 K darunter, Haltezeit 0 s, jetzt automatisch."
        );
        assert_eq!(
            said(
                "emergency_thresholds_changed",
                r#"user="PC\\Ada Lovelace" from="auto" to="98/12/20""#
            ),
            "Die Schwellen der Notfallregel wurden geändert: vorher automatisch, jetzt Eintritt 98 °C, Austritt 12 K darunter, Haltezeit 20 s."
        );
        assert_eq!(
            said(
                "emergency_thresholds_changed",
                r#"user="PC\\ada" from="auto" to="98/12""#
            ),
            r"PC\ada hat die Schwellen der Notfallregel geändert."
        );
        assert_eq!(
            de.event_code("emergency_thresholds_changed", None),
            "Die Schwellen der Notfallregel wurden geändert."
        );
        assert_eq!(
            said(
                "emergency_thresholds_refused",
                r#"enter_celsius=105.0 exit_celsius=95.0 hold_s=10.0 basis="near_limit""#
            ),
            "Die eingestellten Schwellen der Notfallregel passen nicht zu diesem Rechner – sie läuft von selbst: Übernahme ab 105 °C nach 10 s, zurück unter 95 °C."
        );
        assert_eq!(
            de.event_code("emergency_thresholds_refused", None),
            "Die eingestellten Schwellen der Notfallregel passen nicht zu diesem Rechner – sie läuft von selbst."
        );
    }

    /// The held bus and its end (ADR-0220) and the data directory
    /// the service could not secure (ADR-0221), in both languages - the
    /// first two the same with the backend they name and without.
    #[test]
    fn the_held_bus_and_the_unsafe_data_directory_are_said_as_written() {
        let (de, en) = (german(), english());
        let backend = r#"backend="lpc/nct6798d""#;
        for fields in [Some(backend), None] {
            assert_eq!(
                de.event_code("bus_held", fields),
                "Ein anderes Programm hielt einen Hardwarezugang fest – die übernommenen Lüfter daran blieben bei ihrer letzten Ansteuerung."
            );
            assert_eq!(
                de.event_code("bus_free", fields),
                "Der Hardwarezugang ist wieder frei, oder an ihm ist nichts mehr übernommen."
            );
            assert_eq!(
                en.event_code("bus_held", fields),
                "Another program held hardware access – the fans taken over there stayed at their last duty."
            );
            assert_eq!(
                en.event_code("bus_free", fields),
                "The hardware access is free again, or nothing on it is taken over any more."
            );
        }
        assert_eq!(
            de.event_code("data_directory_unsafe", None),
            "Der Datenordner ließ sich nicht absichern – der Dienst liest nur und regelt nichts."
        );
        assert_eq!(
            en.event_code("data_directory_unsafe", None),
            "The data folder could not be secured – the service only reads and controls nothing."
        );
        for (speech, table) in [(de, Table::German), (en, Table::English)] {
            table.holds(
                "holding(data_directory_unsafe)",
                &speech.holding(Some("data_directory_unsafe")),
            );
            table.holds(
                "warning(data_directory_unsafe)",
                &speech.warning("data_directory_unsafe"),
            );
            table.holds(
                "warning_why(data_directory_unsafe)",
                speech
                    .warning_why("data_directory_unsafe")
                    .unwrap_or_default(),
            );
        }
        assert_eq!(
            german().calibration_refusal(
                "unsupported",
                Some(&serde_json::json!({ "reason": "data_directory_unsafe" }))
            ),
            "Ohne abgesicherten Datenordner steuert HardwareCockpit keinen Lüfter an – der Zustand vor der Übernahme ließe sich nicht sicher speichern."
        );
        assert_eq!(
            english().calibration_refusal(
                "unsupported",
                Some(&serde_json::json!({ "reason": "data_directory_unsafe" }))
            ),
            "Without a secured data folder HardwareCockpit drives no fan – the state before the takeover could not be saved safely."
        );
    }

    /// ADR-0269: a refused PawnIOLib is said in one of three warnings by
    /// what helps, in both languages as the table holds them - each with a
    /// line and a reason of its own, none of them the words for a file that
    /// is not PawnIO's publisher's, which stay ADR-0234's.
    #[test]
    fn a_refused_library_is_said_by_what_helps() {
        const NEW: [&str; 2] = ["driver_certificate_new", "driver_library_outdated"];
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for code in NEW {
                table.holds(&format!("warning({code})"), &speech.warning(code));
                table.holds(
                    &format!("warning_why({code})"),
                    speech.warning_why(code).unwrap_or_default(),
                );
            }
            let lines: Vec<String> = ["driver_untrusted", NEW[0], NEW[1]]
                .iter()
                .map(|code| speech.warning(code))
                .collect();
            let reasons: Vec<&str> = ["driver_untrusted", NEW[0], NEW[1]]
                .iter()
                .map(|code| speech.warning_why(code).unwrap_or_default())
                .collect();
            for (at, line) in lines.iter().enumerate() {
                assert!(!lines[at + 1..].contains(line), "{line}");
            }
            for (at, reason) in reasons.iter().enumerate() {
                assert!(!reasons[at + 1..].contains(reason), "{reason}");
            }
        }
        // The certificate's reason sends to an update of HardwareCockpit and away
        // from installing PawnIO again; the older library's to the PawnIO
        // HardwareCockpit came with.
        let english = english();
        let renewed = english
            .warning_why("driver_certificate_new")
            .unwrap_or_default();
        assert!(renewed.contains("An update of HardwareCockpit uses PawnIO again"));
        assert!(renewed.contains("installing PawnIO again changes nothing"));
        let older = english
            .warning_why("driver_library_outdated")
            .unwrap_or_default();
        assert!(older.contains("the version of PawnIO that came with HardwareCockpit"));
    }

    /// The notices of the throttling point, a still source and the power
    /// plan, in German.
    #[test]
    fn the_notices_are_said_as_written() {
        let de = german();
        let said = |code: &str, fields: &str| de.event_code(code, Some(fields));
        let moved = "from_celsius=110.0 to_celsius=92.0 tj_max_celsius=110.0 offset_kelvin=18.0";
        assert_eq!(
            said("throttle_point_changed", moved),
            "Der Drosselpunkt des Prozessors hat sich von 110 °C auf 92 °C verschoben (TCC-Offset 18 K) – die Notfallregel und die Anzeige folgen ihm."
        );
        assert_eq!(
            said(
                "throttle_point_changed",
                "from_celsius=110.0 to_celsius=92.0"
            ),
            "Der Drosselpunkt des Prozessors hat sich von 110 °C auf 92 °C verschoben – die Notfallregel und die Anzeige folgen ihm."
        );
        for fields in [Some("to_celsius=92.0"), None] {
            assert_eq!(
                de.event_code("throttle_point_changed", fields),
                "Der Drosselpunkt des Prozessors hat sich verschoben – die Notfallregel und die Anzeige folgen ihm."
            );
        }
        let fahrenheit = Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"));
        assert_eq!(
            fahrenheit.event_code("throttle_point_changed", Some(moved)),
            "Der Drosselpunkt des Prozessors hat sich von 230 °F auf 197,6 °F verschoben (TCC-Offset 32,4 °F) – die Notfallregel und die Anzeige folgen ihm."
        );
        assert_eq!(
            said(
                "curve_source_frozen",
                r#"sensor="lpc/nct6779d/temp/1" name="SYSTIN" celsius=31.5"#
            ),
            "„SYSTIN“ steht seit 10 min auf 31,5 °C, obwohl die Last schwankte – die Kurve folgt dem Wert weiter."
        );
        assert_eq!(
            said(
                "curve_source_moving",
                r#"sensor="lpc/nct6779d/temp/1" name="SYSTIN""#
            ),
            "„SYSTIN“ bewegt sich wieder."
        );
        assert_eq!(
            said(
                "curve_source_moving",
                r#"sensor="lpc/nct6779d/temp/1" name="""#
            ),
            "„lpc/nct6779d/temp/1“ bewegt sich wieder."
        );
        assert_eq!(
            de.event_code("curve_source_frozen", None),
            "Eine Temperatur, der eine Kurve folgt, steht seit 10 min, obwohl die Last schwankte – die Kurve folgt dem Wert weiter."
        );
        assert_eq!(de.power_mode("balanced"), "Ausbalanciert");
        assert_eq!(de.power_mode("max_performance"), "Beste Leistung");
        assert_eq!(de.power_mode("better_battery"), "Beste Energieeffizienz");
        assert_eq!(de.power_mode("battery_saver"), "Energiesparmodus");
        assert_eq!(de.power_mode("later"), "anderer Modus");
        assert_eq!(
            said(
                "power_plan_changed",
                r#"plan="Ultimative Leistung" mode="max_performance""#
            ),
            "Windows hat seinen Energiemodus gewechselt: jetzt Beste Leistung im Plan „Ultimative Leistung“."
        );
        assert_eq!(
            said("power_plan_changed", r#"plan="Ausbalanciert" mode="""#),
            "Windows hat seinen Energieplan gewechselt im Plan „Ausbalanciert“."
        );
        // An emergency that moved an output says the cooler may be back with
        // its device (ADR-0175).
        assert!(said("emergency_on", "controls=1").contains("Gerät"));
    }

    /// The same in English.
    #[test]
    fn the_occasions_are_said_in_english_as_written() {
        let moved = "from_celsius=110.0 to_celsius=92.0 tj_max_celsius=110.0 offset_kelvin=18.0";
        let en = english();
        let said = |code: &str, fields: &str| en.event_code(code, Some(fields));
        assert!(
            said(
                "configuration_warned",
                r#"issue="out_of_range" path="controls[lpc/nct6798d/pwm/0].params.step_up" on="start""#
            )
            .contains("0.5 % per second")
        );
        assert!(said("configuration_warned", r#"issue="curve_falls""#).contains("falls"));
        assert!(
            en.event_code("configuration_warned", None)
                .contains("warning")
        );
        assert!(en.event_code("backup_restored", None).contains("restored"));
        assert_eq!(
            said(
                "external_requested",
                r#"program="wasser-bruecke" name="Water bridge" sensors=3"#
            ),
            "The program “Water bridge” asks to deliver 3 sensors."
        );
        assert_eq!(
            said(
                "external_granted",
                r#"program="light" name="Light" sensors=1"#
            ),
            "The program “Light” may deliver one sensor."
        );
        assert_eq!(
            en.event_code("external_requested", None),
            "A program asks to deliver sensors of its own."
        );
        assert_eq!(
            said(
                "emergency_thresholds_changed",
                r#"user="PC\\ada" from="auto" to="98/12/20""#
            ),
            r"PC\ada changed the emergency rule's thresholds: before automatic, now enter 98 °C, exit 12 K below it, hold time 20 s."
        );
        assert_eq!(
            said(
                "emergency_thresholds_refused",
                r#"enter_celsius=105.0 exit_celsius=95.0 hold_s=10.0 basis="near_limit""#
            ),
            "The thresholds set for the emergency rule do not fit this computer – it runs by itself: takes over at 105 °C after 10 s, hands back below 95 °C."
        );
        assert_eq!(
            said("throttle_point_changed", moved),
            "The processor's throttle point moved from 110 °C to 92 °C (TCC offset 18 K) – the emergency rule and the display follow it."
        );
        assert_eq!(
            en.event_code("throttle_point_changed", None),
            "The processor's throttle point moved – the emergency rule and the display follow it."
        );
        assert_eq!(
            said(
                "curve_source_frozen",
                r#"sensor="lpc/x/temp/1" name="SYSTIN" celsius=31.5"#
            ),
            "\"SYSTIN\" has stood at 31.5 °C for 10 min although the load swung – the curve still follows it."
        );
        assert_eq!(
            said(
                "curve_source_moving",
                r#"sensor="lpc/x/temp/1" name="SYSTIN""#
            ),
            "\"SYSTIN\" moves again."
        );
        assert_eq!(
            said(
                "power_plan_changed",
                r#"plan="Balanced" mode="better_battery""#
            ),
            "Windows changed its power mode: now Best power efficiency in the plan \"Balanced\"."
        );
        assert!(said("emergency_on", "controls=1").contains("device"));
    }

    /// The events page's constant words, as the table of texts holds them.
    #[test]
    fn the_events_page_s_words_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("MESSAGES_NONE", speech.messages_none()),
                ("EVENTS_NONE", speech.events_none()),
                ("EVENTS_NONE_AT_TIER", speech.events_none_at_tier()),
                ("REFRESH", speech.refresh()),
                ("EVENT_END_UNKNOWN", speech.event_end_unknown()),
                ("EVENTS_CARD", speech.events_card()),
                ("EVENTS_TIER", speech.events_tier()),
                ("EVENT_STILL", speech.event_ongoing("fan_stopped")),
                ("EVENT_RUNNING", speech.event_ongoing("emergency_on")),
            ] {
                table.holds(name, text);
            }
            for (key, text) in [
                ("events_lede()", speech.events_lede()),
                ("log_no_folder()", speech.log_no_folder()),
                ("events_kept_unknown()", speech.events_kept_unknown()),
                ("events_count_why()", speech.events_count_why()),
            ] {
                table.holds(key, text);
            }
        }
    }

    /// What the emergency does is said in the window's own words, in both
    /// languages (ADR-0028, ADR-0138, ADR-0139).
    #[test]
    fn the_emergency_title_says_what_the_window_says() {
        assert_eq!(
            german().host().emergency_title,
            "Notfall: alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät"
        );
        assert_eq!(
            english().host().emergency_title,
            "Emergency: all controlled fans at 100 % or back with their device"
        );
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            let host = speech.host();
            // The state's word, a colon, and what the window's title of the
            // same alarm says behind its dash.
            let said = host
                .emergency_title
                .strip_prefix(host.emergency)
                .and_then(|rest| rest.strip_prefix(": "))
                .expect("the state's word and a colon lead the title");
            table.holds(
                "alarm_title(emergency)",
                &format!("{} – {said}", host.emergency),
            );
            // And the tray's states are the light's words.
            assert_eq!(host.emergency, speech.state_emergency());
            assert_eq!(host.limited, speech.state_limited());
            assert_eq!(host.released, speech.state_released());
        }
    }

    /// The tray's words for the high alarms are told apart by their words
    /// alone, and the past of one is never its present; so are its entries.
    #[test]
    fn the_tray_s_words_are_all_different() {
        for speech in [german(), english()] {
            let host = speech.host();
            let alarms = [
                host.emergency,
                host.emergency_past,
                host.pump_stopped.now,
                host.pump_stopped.past,
                host.cpu_fan_stopped.now,
                host.cpu_fan_stopped.past,
                host.source_lost.now,
                host.source_lost.past,
                host.bus_held.now,
                host.bus_held.past,
                host.undriveable.now,
                host.undriveable.past,
                host.state_unreadable.now,
                host.state_unreadable.past,
                host.urgent.now,
                host.urgent.past,
            ];
            let entries = [
                host.open,
                host.profile,
                host.release,
                host.resume,
                host.autostart,
                host.quit,
            ];
            for words in [&alarms[..], &entries[..]] {
                for (index, word) in words.iter().enumerate() {
                    assert!(!words[index + 1..].contains(word), "{word} twice");
                }
            }
        }
    }

    /// The hint on the first close points at the tray menu's entry by the
    /// words that entry has, quotation marks and all.
    #[test]
    fn the_close_hint_names_the_quit_entry_as_the_menu_shows_it() {
        let (german, english) = (german(), english());
        let quoted = |host: &Host, open: &str, close: &str| {
            host.close_hint_body
                .contains(&format!("{open}{}{close}", host.quit))
        };
        assert!(quoted(german.host(), "„", "“"));
        assert!(quoted(english.host(), "“", "”"));
        for speech in [german, english] {
            assert!(speech.host().close_hint_title.contains("HardwareCockpit"));
        }
    }

    /// ADR-0244: the tray's receipt of a hand-over points at the way back by
    /// the words of the menu's entry, quotation marks and all, as the hint
    /// on the first close points at "Beenden".
    #[test]
    fn the_tray_s_receipt_names_the_way_back_as_the_menu_shows_it() {
        let (german, english) = (german(), english());
        let quoted = |host: &Host, open: &str, close: &str| {
            host.handed
                .released_body
                .contains(&format!("{open}{}{close}", host.resume))
        };
        assert!(quoted(german.host(), "„", "“"));
        assert!(quoted(english.host(), "“", "”"));
    }

    /// ADR-0244: the palette's foot names "Alles ans BIOS" by its title as
    /// the command that acts at once, and the stop of the service by its
    /// button's words as the one that asks first.
    #[test]
    fn the_palette_s_foot_names_what_acts_at_once_and_what_asks_first() {
        for (speech, open, close) in [(german(), "„", "“"), (english(), "“", "”")] {
            let foot = speech.palette_safety();
            let quoted = |name: &str| foot.contains(&format!("{open}{name}{close}"));
            assert!(quoted(speech.release_all()), "{foot}");
            assert!(quoted(speech.service_stop_do()), "{foot}");
        }
    }

    /// The name an export is offered under is a file name, on every disk.
    #[test]
    fn the_export_stem_is_a_plain_file_name() {
        for speech in [german(), english()] {
            let stem = speech.host().export_stem;
            assert!(
                stem.chars()
                    .all(|letter| letter.is_ascii_lowercase() || letter == '-'),
                "no umlaut, no space, no capital: {stem}"
            );
        }
    }

    /// The process speaks as it was last told, for every thread.
    #[test]
    fn the_process_speaks_as_it_was_told() {
        let before = current();
        speak(english());
        assert_eq!(current().host().open, "Open");
        speak(before);
    }

    /// The processor page's constant texts, each under its name in the table
    /// of texts.
    fn processor_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("AT_EMERGENCY_THRESHOLD", words.at_emergency_threshold()),
            ("BUSY_HEAD", words.busy_head()),
            ("BUSY_MEASURING", words.busy_measuring()),
            ("BUSY_SCALE", words.busy_scale()),
            ("BUSY_SCALE_WHY", words.busy_scale_why()),
            ("CHIPLET_TDIE", words.chiplet_tdie()),
            ("CORE_CLASS_FAST", words.core_class_fast()),
            ("CORE_CLASS_MIDDLE", words.core_class_middle()),
            ("CORE_CLASS_RUN_SEPARATOR", words.core_class_run_separator()),
            ("CORE_CLASS_THRIFTY", words.core_class_thrifty()),
            ("CPU_CHIPLETS", words.cpu_chiplets()),
            ("CPU_CLOCK", words.cpu_clock()),
            ("CPU_CLOCK_MEAN_WHY", words.cpu_clock_mean_why()),
            ("CPU_CLOCK_WHY", words.cpu_clock_why()),
            ("CPU_CORE_POWER", words.cpu_core_power()),
            ("CPU_CORE_POWER_WHY", words.cpu_core_power_why()),
            ("CPU_HISTORY", words.cpu_history()),
            ("CPU_LOAD", words.cpu_load()),
            ("CPU_NO_READING", words.cpu_no_reading()),
            ("CPU_NPU", words.cpu_npu()),
            ("CPU_NPU_WHY", words.cpu_npu_why()),
            ("CPU_PARTS_ORDER", words.cpu_parts_order()),
            ("CPU_VOLTAGE", words.cpu_voltage()),
            ("CPU_VOLTAGE_REQUESTED", words.cpu_voltage_requested()),
            (
                "CPU_VOLTAGE_REQUESTED_WHY",
                words.cpu_voltage_requested_why(),
            ),
            ("DESIGN_POWER", words.design_power()),
            ("GROUP_SHAPE_CHOICE", words.group_shape_choice()),
            ("LIMIT_WHY_AMD", words.limit_why_amd()),
            ("LIMIT_WHY_INTEL", words.limit_why_intel()),
            ("LIMIT_WHY_UNREPORTED", words.limit_why_unreported()),
            ("NOT_REPORTED", words.not_reported()),
            ("OVER_THE_HOUR", words.over_the_hour()),
            ("PARTICULARS", words.particulars()),
            ("PARTICULARS_BUILD", words.particulars_build()),
            ("PARTICULARS_CACHE", words.particulars_cache()),
            ("PARTICULARS_CODE_NAME", words.particulars_code_name()),
            ("PARTICULARS_FAMILY", words.particulars_family()),
            ("PARTICULARS_INSTRUCTIONS", words.particulars_instructions()),
            ("PARTICULARS_MODEL", words.particulars_model()),
            ("PARTICULARS_OPEN", words.particulars_open()),
            ("PARTICULARS_PROCESSOR", words.particulars_processor()),
            ("PARTICULARS_SOCKET", words.particulars_socket()),
            ("PARTICULARS_STEPPING", words.particulars_stepping()),
            ("PARTICULARS_THREADS", words.particulars_threads()),
            ("POWER_LIMITED", words.power_limited()),
            ("POWER_LIMITED_WHY", words.power_limited_why()),
            ("POWER_LIMIT_PL1", words.power_limit_pl1()),
            ("POWER_LIMIT_PL2", words.power_limit_pl2()),
            ("POWER_PLAN", words.power_plan()),
            ("PROCESSOR_UNREADABLE", words.processor_unreadable()),
            ("READ_ONLY_TAG", words.read_only_tag()),
            ("READ_ONLY_WHY", words.read_only_why()),
            ("REGULATOR_CORE", words.regulator_core()),
            ("REGULATOR_SOC", words.regulator_soc()),
            ("REGULATOR_WHY", words.regulator_why()),
            ("RULE", words.rule()),
            ("RULE_ACTIVE", words.rule_active()),
            ("RULE_ARMED", words.rule_armed()),
            ("RULE_ENTER", words.rule_enter()),
            ("RULE_EXIT", words.rule_exit()),
            ("RULE_NOTHING_TO_MOVE", words.rule_nothing_to_move()),
            ("SAME_SOURCE", words.same_source()),
            ("SI_GIGAHERTZ", words.si_gigahertz()),
            ("SMU_CURRENTS_WHY", words.smu_currents_why()),
            ("SMU_EDC", words.smu_edc()),
            ("SMU_FABRIC_CLOCK", words.smu_fabric_clock()),
            ("SMU_MEMORY_CLOCK", words.smu_memory_clock()),
            ("SMU_SOC_TEMPERATURE", words.smu_soc_temperature()),
            ("SMU_TABLE", words.smu_table()),
            ("SMU_TDC", words.smu_tdc()),
            ("SMU_UNCORE_CLOCK", words.smu_uncore_clock()),
            ("SOURCE_MODULE", words.source_module()),
            ("SOURCE_SENSOR", words.source_sensor()),
            ("SPAN_HIGHEST", words.span_highest()),
            ("SPAN_LEGEND", words.span_legend()),
            ("SPAN_LOWEST", words.span_lowest()),
            ("SPAN_MEAN", words.span_mean()),
            ("TCC_OFFSET", words.tcc_offset()),
            ("TELEMETRY_HEADING", words.telemetry_heading()),
            ("TELEMETRY_UNPROVEN", words.telemetry_unproven()),
            ("TELEMETRY_WHAT", words.telemetry_what()),
            ("TJ_MAX", words.tj_max()),
            ("TURBO_CLOCK", words.turbo_clock()),
        ]
    }

    /// The processor page's sentences, each with what it is about.
    fn processor_sentences(words: &dyn Words) -> Vec<String> {
        let mut said = vec![
            words.celsius(92.0),
            words.kelvin(18.0),
            words.below_the_rule(12.0),
            words.below_the_rule(0.0),
            words.core_count(1),
            words.core_count(16),
            words.chiplet_count(1),
            words.chiplet_count(2),
            words.power_source("intel", "IntelMSR"),
            words.power_source("amd", "AMDFamily17"),
            words.rule_handover(92.0, 3.0, 82.0),
            words.rule_with_nothing_to_move(92.0),
            words.watts_figure(28.0),
            words.limit_window(0.5),
            words.power_limit(28.0, 28.0, true),
            words.power_limit(64.0, 1.0, false),
            words.power_limits_why(false),
            words.power_limits_why(true),
            words.turbo_up_to(4800.0),
            words.turbo_steps_why(&[4800.0, 4500.0]),
            words.module_origin("0.2.3", None),
            words.module_origin("0.2.3", Some("IntelMSR.bin")),
            words.group_scale_marked(30.0, 110.0, 92.0),
            words.gigahertz_figure(4200.0),
            words.core_label(0),
            words.core_class_rank_word(3, 5),
            words.core_class_vendor_why("Intel", "P-Core"),
            words.core_class_run("#1", "#6", "schnell"),
            words.power_plan_said(Some("Ausbalanciert"), Some("balanced")),
            words.busy_why(None),
            words.busy_why(Some("unsupported")),
            words.telemetry_region(None),
            words.telemetry_region(Some("brand_new")),
            words.telemetry_guid(0x1306_70b2),
        ];
        for basis in [
            "throttle",
            "near_limit",
            "assumed",
            "stated",
            "set",
            "simulator",
        ] {
            said.push(words.rule_basis(basis, None));
            said.push(words.rule_basis(basis, Some(105.0)));
        }
        for measurement in ["temperature", "clock", "load", "voltage", "power"] {
            said.push(words.group_scale(measurement, 30.0, None));
            said.push(words.group_scale(measurement, 30.0, Some(110.0)));
            said.push(words.group_range(measurement, 30.0, 50.0));
            said.push(words.group_mark(measurement, 60.0, 20.0));
        }
        for rank in 0..3 {
            said.push(words.core_class_why(rank, 3));
        }
        for shape in GROUP_SHAPES {
            said.push(words.group_shape_label(shape).to_owned());
        }
        for (state, reason) in [
            ("reading", None),
            ("unknown", None),
            ("not_walked", Some("no_telemetry")),
            ("not_walked", Some("past_window")),
            ("not_walked", Some("entry_size")),
            ("failed", Some("lock")),
            ("failed", Some("module")),
        ] {
            said.push(words.telemetry_state(state, reason));
        }
        for reason in [
            "unknown_guid",
            "past_window",
            "access_type",
            "other_bar",
            "unpaired",
            "duplicate",
        ] {
            said.push(words.telemetry_region(Some(reason)));
        }
        for field in TELEMETRY_FIELDS {
            said.push(words.telemetry_label(field).to_owned());
        }
        said
    }

    /// The fields of `TelemetrySensors`, in the order the protocol lists
    /// them.
    const TELEMETRY_FIELDS: [&str; 16] = [
        "pch",
        "system_agent",
        "ipu",
        "display",
        "vpu",
        "media",
        "dram",
        "graphics_min",
        "graphics_max",
        "package_power",
        "ia_power",
        "gt_power",
        "memory_read",
        "memory_write",
        "io_read",
        "io_write",
    ];

    /// Every constant text of the processor's page is the one the table of
    /// texts holds under its name; and each, with the sentences, says
    /// something, and the English in English.
    #[test]
    fn the_processor_page_s_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in processor_texts(&*speech) {
                table.holds(name, text);
            }
            let constant = processor_texts(&*speech)
                .into_iter()
                .map(|(_, text)| text.to_owned());
            for text in constant.chain(processor_sentences(&*speech)) {
                assert!(!text.trim().is_empty(), "an empty text");
                if text != speech.core_class_run_separator() {
                    assert_eq!(text.trim(), text, "a space at an end: {text}");
                }
            }
        }
        let english = english();
        let constant = processor_texts(&*english)
            .into_iter()
            .map(|(_, text)| text.to_owned());
        for text in constant.chain(processor_sentences(&*english)) {
            assert!(
                !text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß']),
                "{text}"
            );
            for word in [" der ", " die ", " das ", " und ", " nicht ", " ist "] {
                assert!(!format!(" {text} ").contains(word), "{text}");
            }
        }
    }

    /// A graphics unit's page's constant texts, each under its name in the
    /// table of texts.
    fn graphics_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("CARD_READ_SO_FAR", words.card_read_so_far()),
            ("CONTROL_MIN", words.control_min()),
            ("COOLER_DUTY_WHY", words.cooler_duty_why()),
            ("COOLER_FLOOR_REPORTED", words.cooler_floor_reported()),
            ("COOLER_NO_TACHO", words.cooler_no_tacho()),
            ("COOLER_NO_TACHO_WHY", words.cooler_no_tacho_why()),
            ("COOLER_TACHO", words.cooler_tacho()),
            ("COOLER_TACHO_WHY", words.cooler_tacho_why()),
            ("COOLER_UNMEASURED", words.cooler_unmeasured()),
            ("D3DKMT", words.d3dkmt()),
            ("D3DKMT_ORIGIN", words.d3dkmt_origin()),
            ("ENGINE_SCALE", words.engine_scale()),
            ("FANS", words.fans()),
            ("GRAPHICS_CHART_CHOICE", words.graphics_chart_choice()),
            (
                "GRAPHICS_FANS_WRITTEN_TAG",
                words.graphics_fans_written_tag(),
            ),
            (
                "GRAPHICS_FANS_WRITTEN_WHY",
                words.graphics_fans_written_why(),
            ),
            ("GRAPHICS_HISTORY", words.graphics_history()),
            ("GRAPHICS_IDS_WHY", words.graphics_ids_why()),
            ("GRAPHICS_MORE_SENSORS", words.graphics_more_sensors()),
            ("GRAPHICS_READ_ONLY_WHY", words.graphics_read_only_why()),
            ("GRAPHICS_REST", words.graphics_rest()),
            ("GRAPHICS_THROTTLES", words.graphics_throttles()),
            ("GRAPHICS_UNREPORTED", words.graphics_unreported()),
            ("LIBRARY_ORIGIN", words.library_origin()),
            ("LOAD_NO_READING", words.load_no_reading()),
            ("LOAD_TOTAL", words.load_total()),
            ("LOAD_TOTAL_WHY", words.load_total_why()),
            ("MEMORY", words.memory()),
            ("NOT_LOADED", words.not_loaded()),
            ("NOT_READ", words.not_read()),
            ("NO_FAN_INTEGRATED", words.no_fan_integrated()),
            ("OF", words.of()),
            ("PCI_ID", words.pci_id()),
            ("POWER_NEEDS_PAWNIO", words.power_needs_pawnio()),
            ("PROVE", words.prove()),
            ("SHARED_MEMORY_WHY", words.shared_memory_why()),
            ("SOURCE_LOAD_MEMORY", words.source_load_memory()),
            ("SOURCE_TELEMETRY", words.source_telemetry()),
            ("STANDING", words.standing()),
            ("VENDOR", words.vendor()),
        ]
    }

    /// A graphics unit's page's sentences, each with what it is about.
    fn graphics_sentences(words: &dyn Words) -> Vec<String> {
        let mut said = vec![
            words.graphics_missing(0, 0),
            words.graphics_missing(1, 1),
            words.graphics_missing(3, 2),
            words.engine_count(1),
            words.engine_count(8),
            words.engines_rested(1, false),
            words.engines_rested(8, false),
            words.engines_rested(4, true),
            words.memory_share(25.0),
            words.memory_scale("8,0 GiB"),
            words.own_memory_scale("6,0 GiB"),
            words.library_missing(&["Takt"]),
            words.library_missing(&["Takt", "Temperatur", "Spannung"]),
            words.temperature_shown("Core"),
            words.graphics_throttles_why(None),
            words.graphics_throttles_why(Some(92.0)),
            words.source_from(&["Takt", "Temperatur"]),
            words.cooler_floor_why(30.0),
            words.needs_operate_proof().to_owned(),
            words
                .writing_mark(Some("unproven"), Some("gpu/nvidia/0/cooler/0"))
                .to_owned(),
            words.writing_mark(Some("unproven"), None).to_owned(),
            words
                .writing_why(Some("unproven"), Some("hid/kraken-x/0"))
                .to_owned(),
            words
                .writing_why(Some("unproven"), Some("lpc/nct6779d"))
                .to_owned(),
        ];
        for stand in [
            CoolersStand::Read,
            CoolersStand::Unproven,
            CoolersStand::Writable,
        ] {
            said.push(words.card_fans_foot(1, stand));
        }
        said.push(words.card_fans_foot(0, CoolersStand::Read));
        for zero in [false, true] {
            for release in [false, true] {
                for measured in [false, true] {
                    let (word, why) = words.cooler_standing(zero, release, measured);
                    said.push(word.to_owned());
                    said.push(why.to_owned());
                }
            }
        }
        said
    }

    /// Every constant text of a graphics unit's page is the one the table of
    /// texts holds under its name; the sentences say something, the
    /// English in English; the marks of writing say nothing but for an
    /// unproven chip or device, which they tell apart by the identifier.
    #[test]
    fn the_graphics_page_s_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in graphics_texts(&*speech) {
                table.holds(name, text);
            }
            for text in graphics_sentences(&*speech) {
                assert!(!text.trim().is_empty(), "an empty text");
                assert_eq!(text.trim(), text, "a space at an end: {text}");
            }
            assert_eq!(speech.writing_mark(Some("proven"), None), "");
            assert_eq!(speech.writing_why(None, Some("gpu/x")), "");
        }
        let de = german();
        assert_eq!(
            de.writing_mark(Some("unproven"), Some("gpu/nvidia/0/cooler/0")),
            "Gerät ungeprüft"
        );
        assert_eq!(
            de.writing_mark(Some("unproven"), Some("lpc/nct6779d/pwm/0")),
            "Chip ungeprüft"
        );
        assert_eq!(de.memory_share(25.0), "25 % belegt");
        assert_eq!(
            de.engines_rested(4, true),
            "4 weitere ohne Last in der letzten Stunde"
        );
        assert_eq!(
            de.library_missing(&["Takt", "Temperatur", "Spannung"])
                .split(':')
                .next(),
            Some("Takt, Temperatur und Spannung")
        );
        assert!(
            de.needs_operate_proof()
                .starts_with("Zum Nachweisen fehlt das Recht „Bedienen“.")
        );
        let english = english();
        assert_eq!(english.engine_count(1), "1 engine");
        assert_eq!(english.engine_count(6), "6 engines");
        assert!(english.library_missing(&["Clock"]).contains(": it comes"));
        assert!(
            english
                .library_missing(&["Clock", "Voltage"])
                .contains("Clock and Voltage: they come")
        );
        for text in graphics_texts(&*english)
            .into_iter()
            .map(|(_, text)| text.to_owned())
            .chain(graphics_sentences(&*english))
        {
            assert!(
                !text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß']),
                "{text}"
            );
            for word in [" der ", " die ", " das ", " und ", " nicht ", " ist "] {
                assert!(!format!(" {text} ").contains(word), "{text}");
            }
        }
    }

    /// The drives' page's constant texts, each under its name in the table of
    /// texts.
    fn drives_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("DRIVES_NONE", words.drives_none()),
            ("DRIVE_REMOVABLE", words.drive_removable()),
            ("DRIVE_SERIAL", words.drive_serial()),
            ("DRIVE_FIRMWARE", words.drive_firmware()),
            ("DRIVE_FIRMWARE_WHY", words.drive_firmware_why()),
            ("DRIVE_PARTITIONS", words.drive_partitions()),
            ("DRIVE_PARTITIONS_WHY", words.drive_partitions_why()),
            ("DRIVE_PARTITIONS_NONE", words.drive_partitions_none()),
            ("DRIVE_ACTIVITY", words.drive_activity()),
            ("DRIVE_ACTIVITY_WHY", words.drive_activity_why()),
            ("DRIVE_READ_RATE", words.drive_read_rate()),
            ("DRIVE_WRITE_RATE", words.drive_write_rate()),
            ("DRIVE_SPARE", words.drive_spare()),
            ("DRIVE_SPARE_WHY", words.drive_spare_why()),
            ("DRIVE_WRITTEN", words.drive_written()),
            ("DRIVE_READ", words.drive_read()),
            ("DRIVE_POWER_ON", words.drive_power_on()),
            ("DRIVE_ERRORS", words.drive_errors()),
            ("DRIVE_ERRORS_WHY", words.drive_errors_why()),
            ("DRIVE_TEMP_NO_SCALE", words.drive_temp_no_scale()),
            ("DRIVE_SENSORS", words.drive_sensors()),
            ("DRIVE_TABLE", words.drive_table()),
            ("DRIVE_TABLE_WHY", words.drive_table_why()),
            ("DRIVE_TABLE_NAME", words.drive_table_name()),
            ("DRIVE_TABLE_VALUE", words.drive_table_value()),
            ("DRIVE_TABLE_CURRENT", words.drive_table_current()),
            ("DRIVE_TABLE_WORST", words.drive_table_worst()),
            ("DRIVE_TABLE_THRESHOLD", words.drive_table_threshold()),
            ("DRIVE_READ_AT_WHY", words.drive_read_at_why()),
            ("DRIVE_USED", words.drive_used()),
            ("DRIVE_USED_OF", words.drive_used_of()),
            ("DRIVE_USED_STEP", words.drive_used_step()),
            ("DRIVE_MOVED", words.drive_moved()),
            ("DRIVE_MOVED_WHY", words.drive_moved_why()),
            ("DRIVE_BAR_NEW", words.drive_bar_new()),
            ("DRIVE_BAR_MID", words.drive_bar_mid()),
            ("DRIVE_BAR_END", words.drive_bar_end()),
            ("DRIVE_NO_WEAR", words.drive_no_wear()),
            ("DRIVE_PROJECTION", words.drive_projection()),
            // The page says a missing reading with the window's one
            // sentence for it; `DRIVE_NO_READING` is that sentence.
            ("DRIVE_NO_READING", words.no_reading()),
        ]
    }

    /// Every constant text of the drives' page is the one the table of texts
    /// holds under its name; the sentences built from a value say what they
    /// are written to, and the English in English.
    #[test]
    fn the_drives_page_s_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in drives_texts(&*speech) {
                table.holds(name, text);
            }
        }
        let de = german();
        assert_eq!(de.drive_partition_table("gpt", 4), "GPT · 4 Partitionen");
        assert_eq!(de.drive_partition_table("mbr", 1), "MBR · 1 Partition");
        assert_eq!(de.drive_partition_table("raw", 0), "ohne Partitionstabelle");
        assert_eq!(de.drive_partition_table("other", 2), "2 Partitionen");
        assert_eq!(de.drive_partition_kind("something-newer"), "Anderer Typ");
        assert_eq!(de.drive_row_count(17), "17 Merkmale");
        assert_eq!(de.drive_read_at(1_000, 80_000), "gerade gelesen");
        assert_eq!(de.drive_read_at(1_000, 301_000), "gelesen vor 5 min");
        assert_eq!(de.drive_value(0.0, "flags"), "0x00");
        assert_eq!(de.drive_value(10.0, "flags"), "0x0A");
        assert_eq!(de.drive_value(310.0, "kelvin"), "37 °C");
        assert_eq!(de.drive_value(512_874_331.0, "count"), "512.874.331");
        assert_eq!(de.drive_value(1_284.0, "minutes"), "1.284 min");
        assert_eq!(de.drive_value(41.9e12, "bytes"), "41,9 TB");
        assert_eq!(de.drive_critical_warning(0.0), "keine");
        assert_eq!(de.drive_size(500.1e9), "500 GB");
        assert_eq!(de.drive_size(3.0e9), "3,0 GB");
        assert_eq!(de.drive_size(512.0), "512 B");
        assert_eq!(de.drive_session(17_772.0), "Ø 4 h 56 min je Sitzung");
        assert_eq!(de.drive_session(2_880.0), "Ø 48 min je Sitzung");
        assert_eq!(de.drive_ratio(41.9 / 28.4), "1,5 × so viel wie geschrieben");
        assert_eq!(de.drive_ratio(0.8), "1,3 × so viel geschrieben wie gelesen");
        assert_eq!(de.drive_errors_since(1_906.0), "seit 1.906 Sitzungen");
        assert_eq!(de.drive_used_percent(3.0), "3 %");
        assert_eq!(
            de.drive_projected(304_321.3),
            "noch rund 300.000 Betriebsstunden"
        );
        assert_eq!(
            de.drive_projection_why(9_412.0, 3.0, true),
            "Aus 9.412 Betriebsstunden für 3 % verbrauchte Lebensdauer. Sehr grob: Der Datenträger meldet den Verbrauch nur in ganzen Prozent."
        );
        assert_eq!(
            de.drive_spare_threshold(10.0),
            "Ersatzblöcke. Der Datenträger meldet 10 % als seine Schwelle."
        );
        assert_eq!(
            de.drive_thresholds(Some(85.0), Some(86.0)).as_deref(),
            Some("Warnung ab 85,0 °C, kritisch ab 86,0 °C")
        );
        assert_eq!(de.drive_thresholds(None, None), None);
        assert_eq!(
            de.drive_profile_source("samsung", &[177]),
            "laut Samsung-Profil · Attribut 177"
        );
        assert_eq!(
            de.drive_profile_source("samsung", &[241, 242]),
            "laut Samsung-Profil · Attribute 241 und 242"
        );
        assert_eq!(
            de.drive_profile_names("samsung"),
            "Namen laut Samsung-Profil"
        );
        assert_eq!(de.drive_physical(0), "PhysicalDrive0");
        assert!(
            de.drive_why("gone: 21")
                .starts_with("Der Datenträger ist nicht")
        );
        assert!(de.drive_why("later").contains("„later“"));
        let en = english();
        assert_eq!(en.drive_partition_table("gpt", 1), "GPT · 1 partition");
        assert_eq!(en.drive_row_count(14), "14 attributes");
        assert_eq!(en.drive_errors_since(1.0), "over 1 session");
        assert_eq!(en.drive_read_at(1_000, 301_000), "read 5 min ago");
        assert_eq!(
            en.drive_profile_source("samsung", &[241, 242]),
            "per the Samsung profile · attributes 241 and 242"
        );
        let english_texts = drives_texts(&*en)
            .into_iter()
            .map(|(_, text)| text.to_owned())
            .chain([
                en.drive_projection_why(9_412.0, 3.0, true),
                en.drive_why("asleep_protected"),
                en.drive_session(17_772.0),
            ]);
        for text in english_texts {
            assert!(
                !text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß']),
                "{text}"
            );
            for word in [" der ", " die ", " das ", " und ", " nicht ", " ist "] {
                assert!(!format!(" {text} ").contains(word), "{text}");
            }
        }
    }

    /// The network page's and the battery's page's constant texts, each
    /// under its name in the table of texts.
    fn network_and_battery_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("NETWORK_ON", words.network_on()),
            ("NETWORK_NONE", words.network_none()),
            ("NETWORK_LINK", words.network_link()),
            ("NETWORK_LOAD", words.network_load()),
            ("NETWORK_TRANSFERRED", words.network_transferred()),
            ("NETWORK_MEDIUM", words.network_medium()),
            ("NETWORK_THROUGHPUT", words.network_throughput()),
            ("NETWORK_ALL", words.network_all()),
            ("NETWORK_HISTORY", words.network_history()),
            ("NETWORK_QUIET", words.network_quiet()),
            ("NETWORK_LOAD_WHY", words.network_load_why()),
            ("NETWORK_NUMBER_WHY", words.network_number_why()),
            ("NETWORK_NO_SCALE", words.network_no_scale()),
            ("NETWORK_NO_SCALE_WAY", words.network_no_scale_way()),
            ("NETWORK_SIGNAL", words.network_signal()),
            ("NETWORK_CHANNEL", words.network_channel()),
            ("NETWORK_STANDARD", words.network_standard()),
            ("NETWORK_CHANNEL_WHY", words.network_channel_why()),
            ("BATTERY_RATE", words.battery_rate()),
            ("BATTERY_VOLTAGE", words.battery_voltage()),
            ("BATTERY_TEMPERATURE", words.battery_temperature()),
            ("BATTERY_CAPACITY", words.battery_capacity()),
            ("BATTERY_CYCLES", words.battery_cycles()),
            ("BATTERY_NAME", words.battery_name()),
            ("BATTERY_MAKER", words.battery_maker()),
            ("BATTERY_CHEMISTRY", words.battery_chemistry()),
            ("BATTERY_SAVER", words.battery_saver()),
            ("BATTERY_CAPACITY_WHY", words.battery_capacity_why()),
            ("BATTERY_RELATIVE", words.battery_relative()),
            ("BATTERY_NOT_REPORTED", words.battery_not_reported()),
            ("BATTERY_HISTORY_LEVEL", words.battery_history_level()),
            ("BATTERY_HISTORY_RATE", words.battery_history_rate()),
            ("BATTERY_SCALE", words.battery_scale()),
            ("BATTERY_NONE", words.battery_none()),
            ("BATTERY_FOOT", words.battery_foot()),
        ]
    }

    #[test]
    fn the_network_and_battery_pages_texts_are_as_written() {
        for (speech, table, since) in [
            (german(), Table::German, "seit dem Start der Schnittstelle"),
            (english(), Table::English, "since the interface started"),
        ] {
            for (name, text) in network_and_battery_texts(&*speech) {
                table.holds(name, text);
            }
            // The two feet carry the words of `NETWORK_SINCE` in them.
            table.holds("NETWORK_SINCE", speech.network_since());
            assert_eq!(speech.network_since(), since);
            for (name, text) in [
                ("NETWORK_FOOT", speech.network_foot()),
                ("NETWORK_FOOT_WIRELESS", speech.network_foot_wireless()),
            ] {
                assert!(text.contains(since), "{name}: {text}");
                table.holds(name, text);
            }
            // And so does every amount an interface has carried, on the page
            // and on the overview's card (asked for on 2026-11-22).
            let gib = 3.6 * 1024.0 * 1024.0 * 1024.0;
            let mib = 591.0 * 1024.0 * 1024.0;
            let carried = speech.network_carried(Some(gib)).unwrap_or_default();
            table.holds("network_carried(3.6 GiB)", &carried);
            let both = speech.network_carried_both(Some(gib), Some(mib));
            table.holds("network_carried_both(3.6 GiB, 591 MiB)", &both);
            for text in [&carried, &both] {
                assert!(text.ends_with(since), "{text}");
            }
            table.holds("network_channel_tag(116)", &speech.network_channel_tag(116));
            table.holds(
                "network_signal_tag(-53)",
                &speech.network_signal_tag(Some(-53.0)),
            );
            table.holds(
                "network_off_named(WLAN, Ethernet 3)",
                &speech.network_off_named(&["WLAN", "Ethernet 3"]),
            );
        }
        let de = german();
        assert_eq!(de.medium_name("wireless"), "WLAN");
        assert_eq!(de.medium_name("token-ring"), "Sonstige");
        assert_eq!(
            de.network_link_of(Some(1_000_000_000), Some(1_000_000_000))
                .as_deref(),
            Some("Verbindung 1.000 Mbit/s")
        );
        assert_eq!(
            de.network_link_of(Some(573_500_000), None).as_deref(),
            Some("Verbindung 574 Mbit/s empfangen, – gesendet")
        );
        assert_eq!(de.network_link_of(None, Some(0)), None);
        assert_eq!(
            de.network_link_tag(Some(573_500_000), Some(480_400_000))
                .as_deref(),
            Some("574 / 480 Mbit/s")
        );
        assert_eq!(
            de.network_link_tag(Some(1_000_000_000), Some(1_000_000_000))
                .as_deref(),
            Some("1.000 Mbit/s")
        );
        assert_eq!(de.network_speed(None), "–");
        assert_eq!(de.network_scale(1_000_000_000), "von 1.000 Mbit/s");
        assert_eq!(de.network_number(3), "Schnittstelle 3");
        assert_eq!(
            de.network_carried(Some(3.6 * 1024.0 * 1024.0 * 1024.0))
                .as_deref(),
            Some("3,6 GiB übertragen seit dem Start der Schnittstelle")
        );
        assert_eq!(de.network_carried(None), None);
        // A direction without a reading is a dash, and the line stays
        // (ADR-0026); a signal without one the same.
        assert_eq!(
            de.network_carried_both(None, Some(812.0)),
            "– empfangen · 812 B gesendet, seit dem Start der Schnittstelle"
        );
        assert_eq!(de.network_signal_tag(None), "Signal –");
        assert_eq!(de.network_off_named(&["WLAN"]), "Nicht verbunden: WLAN");
        // A channel is a name that happens to be a number: never grouped.
        assert_eq!(de.network_channel_of(1024), "1024");
        assert_eq!(de.wifi_standard("wifi6"), "Wi-Fi 6 oder 6E");
        assert_eq!(de.wifi_standard("wifi9"), "unbekannt");
        assert_eq!(de.wifi_standard_missing("airplane"), None);
        assert_eq!(de.battery_saver_of(true), "an");
        let en = english();
        assert_eq!(
            en.network_link_of(Some(573_500_000), Some(480_400_000))
                .as_deref(),
            Some("Link 574 Mbit/s received, 480 Mbit/s sent")
        );
        assert_eq!(en.battery_rate_of(-9.12), "discharging at 9.1 W");
        assert_eq!(
            en.battery_capacity_of(Some(75.034), Some(75.002), Some(100.04)),
            "full charge 75.0 Wh of 75.0 Wh as delivered (100 %)"
        );
        assert_eq!(
            en.wifi_standard_missing("location"),
            Some("not available – location is off in Windows")
        );
    }

    /// The memory page's constant texts, each under its name in the table of
    /// texts.
    fn memory_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("MEMORY_PHYSICAL_WHY", words.memory_physical_why()),
            ("MEMORY_AVAILABLE_WHY", words.memory_available_why()),
            ("MEMORY_AVAILABLE_DIFF", words.memory_available_diff()),
            ("MEMORY_FREE_DIFF", words.memory_free_diff()),
            ("MEMORY_COMMIT", words.memory_commit()),
            ("MEMORY_COMMIT_WHY", words.memory_commit_why()),
            ("MEMORY_COMMIT_SCALE_WHY", words.memory_commit_scale_why()),
            ("MEMORY_BREAKDOWN", words.memory_breakdown()),
            ("MEMORY_SOURCE", words.memory_source()),
            ("MEMORY_PARTS", words.memory_parts()),
            ("MEMORY_PROMISE", words.memory_promise()),
            ("MEMORY_LIMIT", words.memory_limit()),
            ("MEMORY_TOTAL", words.memory_total()),
            ("MEMORY_HISTORY", words.memory_history()),
            ("MEMORY_HISTORY_WHY", words.memory_history_why()),
            ("MEMORY_IDS_WHY", words.memory_ids_why()),
            ("MEMORY_READ_ONLY_WHY", words.memory_read_only_why()),
            ("MEMORY_UNREADABLE", words.memory_unreadable()),
            ("MEMORY_NO_READING", words.memory_no_reading()),
            ("MEMORY_NO_SHARE", words.memory_no_share()),
            ("MODULES_HEAD", words.modules_head()),
            ("MODULES_SOURCE", words.modules_source()),
            ("MODULES_SOURCE_WHY", words.modules_source_why()),
            ("MODULE_SIZE_UNKNOWN", words.module_size_unknown()),
            ("MODULE_TEMPS_HEAD", words.module_temps_head()),
            ("MODULE_TEMPS_SOURCE", words.module_temps_source()),
            ("MODULE_TEMPS_SOURCE_WHY", words.module_temps_source_why()),
            ("MODULE_TEMP_UNREADABLE", words.module_temp_unreadable()),
        ]
    }

    /// Every constant text of the memory page is the one the table of texts
    /// holds under its name; the sentences built from a value say what they
    /// are written to, and the English in English.
    #[test]
    fn the_memory_page_s_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in memory_texts(&*speech) {
                table.holds(name, text);
            }
        }
        let de = german();
        assert_eq!(de.module_speed(Some(7467), Some(7467)), "7467 MT/s");
        assert_eq!(
            de.module_speed(Some(4800), Some(4000)),
            "4800 MT/s, eingestellt 4000"
        );
        assert_eq!(de.module_speed(None, Some(3200)), "eingestellt 3200 MT/s");
        assert_eq!(de.module_speed(None, None), "");
        assert_eq!(
            de.module_place(Some("DIMM_A1"), Some("BANK0")),
            "DIMM_A1 (BANK0)"
        );
        assert_eq!(de.module_place(None, None), "ohne Bezeichnung");
        assert_eq!(de.modules_free(2), "2 Steckplätze frei");
        assert_eq!(de.module_on_bus(0), "Modul auf Platz 0");
        assert!(de.module_on_bus_why(2).contains("SPD-Adresse 52h"));
        assert!(
            de.memory_commit_mark_why("15,9 GiB")
                .starts_with("Die Marke steht bei der Größe des Arbeitsspeichers (15,9 GiB).")
        );
        assert_eq!(de.module_form("row_of_chips"), "Chipreihe auf der Platine");
        assert_eq!(de.module_form("gizmo"), "gizmo");
        let en = english();
        assert_eq!(en.modules_free(1), "1 socket free");
        assert_eq!(en.modules_free(3), "3 sockets free");
        assert_eq!(en.module_form("die"), "bare-die chip");
        assert_eq!(en.module_on_bus(7), "Module at place 7");
        assert!(en.module_on_bus_why(7).contains("SPD address 57h"));
        assert_eq!(
            en.module_places(&["DIMM_A1".to_owned(), "DIMM_B1".to_owned()]),
            "As the firmware names them: DIMM_A1, DIMM_B1"
        );
        let english_texts = memory_texts(&*en)
            .into_iter()
            .map(|(_, text)| text.to_owned())
            .chain([
                en.memory_commit_mark_why("16 GiB"),
                en.module_speed(Some(4800), Some(4000)),
                en.module_place(None, None),
            ]);
        for text in english_texts {
            assert!(
                !text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß']),
                "{text}"
            );
            for word in [" der ", " die ", " das ", " und ", " nicht ", " ist "] {
                assert!(!format!(" {text} ").contains(word), "{text}");
            }
        }
    }

    /// An AMD processor's cores and regulator: the voltage a core
    /// asks for is a request, and the regulator's two voltages are named
    /// with the interface they come over (ADR-0183).
    #[test]
    fn an_amd_processor_s_cores_and_regulator_are_named_as_written() {
        let de = german();
        assert_eq!(de.cpu_voltage_requested(), "Angeforderte Spannung");
        assert_ne!(de.cpu_voltage_requested(), de.cpu_voltage());
        assert!(de.cpu_voltage_requested_why().contains("anfordert (VID)"));
        assert!(de.cpu_voltage_requested_why().contains("keine Messung"));
        assert_eq!(de.cpu_core_power(), "Leistung");
        assert!(de.cpu_core_power_why().contains("Energiezähler"));
        assert!(de.cpu_core_power_why().contains("für jeden Kern"));
        assert_eq!(de.regulator_core(), "Kernspannung (SVI2)");
        assert_eq!(de.regulator_soc(), "SoC-Spannung (SVI2)");
        assert!(de.regulator_why().contains("Spannungsregler des Boards"));

        let en = english();
        assert_eq!(en.cpu_voltage_requested(), "Requested voltage");
        assert_ne!(en.cpu_voltage_requested(), en.cpu_voltage());
        assert!(
            en.cpu_voltage_requested_why()
                .contains("asks the board's voltage regulator for (VID)")
        );
        assert!(en.cpu_voltage_requested_why().contains("not a measurement"));
        assert_eq!(en.cpu_core_power(), "Power");
        assert!(en.cpu_core_power_why().contains("energy counter"));
        assert_eq!(en.regulator_core(), "Core voltage (SVI2)");
        assert_eq!(en.regulator_soc(), "SoC voltage (SVI2)");
        assert!(en.regulator_why().contains("board's voltage regulator"));
    }

    /// The power limits, the design power and the turbo steps the processor
    /// states, and the reading of the time a limit held it back.
    #[test]
    fn the_processor_s_power_limits_are_said_as_written() {
        let de = german();
        assert_eq!(de.power_limit_pl1(), "Dauerleistung (PL1)");
        assert_eq!(de.power_limit_pl2(), "Kurzzeitleistung (PL2)");
        assert_eq!(de.design_power(), "TDP");
        assert_eq!(de.turbo_clock(), "Turbo-Takt");
        assert_eq!(de.power_limited(), "Von Leistungsgrenze gebremst");
        assert_eq!(de.power_limit(28.0, 28.0, true), "28 W über 28 s");
        assert_eq!(
            de.power_limit(96.25, 0.002_441_406_25, true),
            "96,3 W über 2,4 ms"
        );
        assert_eq!(
            de.power_limit(64.0, 0.002_441_406_25, false),
            "64 W, nicht aktiv"
        );
        assert_eq!(de.limit_window(1.0), "1 s");
        assert_eq!(de.limit_window(0.5), "500 ms");
        assert_eq!(de.limit_window(1.75), "1,8 s");
        assert_eq!(de.watts_figure(77.0), "77 W");
        assert!(
            de.power_limits_why(false)
                .contains("HardwareCockpit ändert die Grenzen nie.")
        );
        assert!(!de.power_limits_why(false).contains("gesperrt"));
        assert!(
            de.power_limits_why(true)
                .contains("bis zum nächsten Neustart gesperrt")
        );
        assert_eq!(de.turbo_up_to(4800.0), "bis 4,80 GHz");
        assert!(
            de.turbo_steps_why(&[3900.0, 3900.0, 3800.0, 3700.0])
                .contains("3,90 · 3,90 · 3,80 · 3,70 GHz")
        );

        let en = english();
        assert_eq!(en.power_limit_pl1(), "Sustained power (PL1)");
        assert_eq!(en.power_limit_pl2(), "Short-term power (PL2)");
        assert_eq!(en.turbo_clock(), "Turbo clock");
        assert_eq!(en.power_limited(), "Held back by power limit");
        assert_eq!(en.power_limit(28.0, 28.0, true), "28 W over 28 s");
        assert_eq!(
            en.power_limit(96.25, 0.002_441_406_25, true),
            "96.3 W over 2.4 ms"
        );
        assert_eq!(en.power_limit(64.0, 1.0, false), "64 W, not enabled");
        assert!(
            en.power_limits_why(true)
                .contains("HardwareCockpit never changes the limits.")
        );
        assert!(
            en.power_limits_why(true)
                .contains("locked them until the next restart")
        );
        assert_eq!(en.turbo_up_to(4800.0), "up to 4.80 GHz");
        assert!(
            en.turbo_steps_why(&[4800.0, 4500.0])
                .contains("4.80 · 4.50 GHz")
        );
    }

    /// The processor page's names of the SMU table's six values, as far as
    /// the page names them.
    #[test]
    fn the_smu_table_s_values_are_named_as_written() {
        let de = german();
        assert_eq!(de.smu_table(), "Aus der SMU-Tabelle");
        assert_eq!(
            [
                de.smu_tdc(),
                de.smu_edc(),
                de.smu_fabric_clock(),
                de.smu_uncore_clock(),
                de.smu_memory_clock(),
                de.smu_soc_temperature(),
            ],
            [
                "TDC",
                "EDC",
                "Fabric-Takt (FCLK)",
                "Speichercontroller-Takt (UCLK)",
                "Speichertakt (MCLK)",
                "SoC-Temperatur",
            ]
        );
        assert!(de.smu_currents_why().contains("nicht belegt"));

        let en = english();
        assert_eq!(en.smu_table(), "From the SMU table");
        assert_eq!(en.smu_memory_clock(), "Memory clock (MCLK)");
        assert!(en.smu_currents_why().contains("not established"));
    }

    /// The processor's telemetry: the heading, each state, each region's
    /// verdict and GUID, and the sixteen names (ADR-0184).
    #[test]
    fn the_processor_s_telemetry_is_said_as_written() {
        let de = german();
        assert_eq!(de.telemetry_heading(), "Telemetrie des Prozessors");
        assert!(de.telemetry_what().contains("nur liest"));
        assert!(de.telemetry_what().contains("Notfallregel"));
        assert!(
            de.telemetry_unproven()
                .contains("an keiner Messung geprüft")
        );
        let said = [
            de.telemetry_state("reading", None),
            de.telemetry_state("unknown", None),
            de.telemetry_state("not_walked", Some("no_telemetry")),
            de.telemetry_state("not_walked", Some("past_window")),
            de.telemetry_state("not_walked", Some("entry_size")),
            de.telemetry_state("failed", Some("lock")),
            de.telemetry_state("failed", Some("module")),
        ];
        let distinct: std::collections::HashSet<&String> = said.iter().collect();
        assert_eq!(distinct.len(), said.len());
        assert_eq!(de.telemetry_state("reading", None), "Wird gelesen.");
        assert!(
            de.telemetry_state("unknown", None)
                .contains("Bericht zur Fehlersuche")
        );
        assert!(
            de.telemetry_state("failed", Some("lock"))
                .contains("Sperre")
        );
        assert_eq!(de.telemetry_state("brand_new", None), "brand_new");
        assert_eq!(de.telemetry_region(None), "gelesen");
        assert_eq!(
            de.telemetry_region(Some("unknown_guid")),
            "nicht gelesen – Aufbau unbekannt"
        );
        assert!(
            de.telemetry_region(Some("past_window"))
                .contains("außerhalb")
        );
        assert!(
            de.telemetry_region(Some("unpaired"))
                .contains("zweite Bereich")
        );
        assert_eq!(
            de.telemetry_region(Some("brand_new")),
            "nicht gelesen (brand_new)"
        );
        assert_eq!(de.telemetry_guid(0x1306_70b2), "GUID 0x130670B2");
        assert_eq!(de.telemetry_guid(0x0307_2005), "GUID 0x03072005");
        let names: Vec<&str> = TELEMETRY_FIELDS
            .iter()
            .map(|field| de.telemetry_label(field))
            .collect();
        let distinct: std::collections::HashSet<&&str> = names.iter().collect();
        assert_eq!(distinct.len(), TELEMETRY_FIELDS.len());
        for (field, name) in TELEMETRY_FIELDS.iter().zip(&names) {
            assert_ne!(field, name);
        }
        assert_eq!(de.telemetry_label("dram"), "Arbeitsspeicher (DRAM)");
        assert_eq!(de.telemetry_label("brand_new"), "brand_new");

        let en = english();
        assert_eq!(en.telemetry_heading(), "Processor telemetry");
        assert!(en.telemetry_what().contains("only reads"));
        assert!(en.telemetry_what().contains("emergency rule"));
        assert!(
            en.telemetry_unproven()
                .contains("checked against no measurement")
        );
        assert_eq!(en.telemetry_state("reading", None), "Being read.");
        assert!(
            en.telemetry_state("unknown", None)
                .contains("diagnostic report")
        );
        assert!(
            en.telemetry_state("not_walked", Some("no_telemetry"))
                .contains("reports no telemetry")
        );
        assert!(
            en.telemetry_state("failed", Some("lock"))
                .contains("shared lock")
        );
        assert_eq!(en.telemetry_region(None), "read");
        assert!(
            en.telemetry_region(Some("past_window"))
                .contains("outside the range")
        );
        assert_eq!(en.telemetry_guid(0x1306_71b2), "GUID 0x130671B2");
        assert_eq!(en.telemetry_label("dram"), "Memory (DRAM)");
        assert_eq!(
            en.telemetry_label("graphics_max"),
            "Graphics silicon, hottest point"
        );
    }

    /// The clock's sheets: each core's clock is the one it runs at while it
    /// works, the processor's the mean of those, and the lowest rank's
    /// ceiling is spoken of under load.
    #[test]
    fn the_clock_s_sheets_say_what_is_written() {
        let de = german();
        assert_eq!(de.cpu_clock(), "Takt");
        for part in [
            "mit dem jeder Kern läuft, während er arbeitet",
            "Im Leerlauf schläft ein Kern die meiste Zeit",
            "die Auslastung und die Leistung",
        ] {
            assert!(de.cpu_clock_why().contains(part), "{part}");
        }
        assert!(!de.cpu_clock_why().contains("gemittelt"));
        for part in [
            "Mittelwert über alle Kerne",
            "während er arbeitet",
            "Im Leerlauf schläft ein Kern die meiste Zeit",
            "die Auslastung und die Leistung",
        ] {
            assert!(de.cpu_clock_mean_why().contains(part), "{part}");
        }
        assert!(de.core_class_why(2, 3).contains("unter Last"));
        assert!(de.core_class_why(2, 3).contains("kein Leerlauf"));

        let en = english();
        assert_eq!(en.cpu_clock(), "Clock");
        for part in [
            "The clock each core runs at while it works",
            "At idle a core sleeps most of the time",
            "the load and the power",
        ] {
            assert!(en.cpu_clock_why().contains(part), "{part}");
        }
        assert!(!en.cpu_clock_why().contains("averaged"));
        for part in [
            "The mean over all cores",
            "while it works",
            "At idle a core sleeps most of the time",
            "the load and the power",
        ] {
            assert!(en.cpu_clock_mean_why().contains(part), "{part}");
        }
        assert!(en.core_class_why(2, 3).contains("under load"));
        assert!(en.core_class_why(2, 3).contains("not idleness"));
    }

    /// The chip beside the processor's clock says the plan and the mode
    /// once where they say the same, and each after its name otherwise, or
    /// either alone (ADR-0210).
    #[test]
    fn the_power_plan_and_mode_are_said_once_where_they_agree_and_named_where_not() {
        let de = german();
        assert_eq!(
            de.power_plan_said(Some("Ausbalanciert"), Some("balanced")),
            "Ausbalanciert"
        );
        assert_eq!(
            de.power_plan_said(Some("ausbalanciert "), Some("balanced")),
            "ausbalanciert"
        );
        assert_eq!(
            de.power_plan_said(Some("Ausbalanciert"), Some("max_performance")),
            "Plan: Ausbalanciert · Modus: Beste Leistung"
        );
        assert_eq!(
            de.power_plan_said(Some("Höchstleistung"), None),
            "Plan: Höchstleistung"
        );
        assert_eq!(
            de.power_plan_said(None, Some("balanced")),
            "Modus: Ausbalanciert"
        );
        assert_eq!(
            de.power_plan_said(Some("Ausbalanciert"), Some("")),
            "Plan: Ausbalanciert"
        );
        assert_eq!(de.power_plan_said(Some(""), None), "");
        let en = english();
        assert_eq!(
            en.power_plan_said(Some("Balanced"), Some("game_mode")),
            "Plan: Balanced · Mode: Game mode"
        );
        assert_eq!(
            en.power_plan_said(Some("Balanced"), Some("balanced")),
            "Balanced"
        );
        // Windows names the plan in its own language, which need not be
        // the window's.
        assert_eq!(
            en.power_plan_said(Some("Ausbalanciert"), Some("balanced")),
            "Plan: Ausbalanciert · Mode: Balanced"
        );
    }

    /// The rule's sentences on the processor's page, word for word: where the
    /// thresholds come from (ADR-0142, ADR-0172), the rule at its threshold
    /// with nothing to move (ADR-0139, ADR-0143), the handover without "nach
    /// sofort", and the scale of the cores' temperature with its limit and
    /// mark (ADR-0150).
    #[test]
    fn the_rule_and_the_scale_are_said_as_written() {
        let de = german();
        assert_eq!(
            de.rule_basis("near_limit", None),
            "Eintritt 5 K unter der Grenze, die der Prozessor meldet – seine Firmware lässt ihn schon früher drosseln."
        );
        assert_eq!(
            de.rule_basis("set", Some(105.0)),
            "Eintritt eingestellt, unter Einstellungen › Notfallregel. Von selbst läge er bei 105 °C."
        );
        assert_eq!(
            de.rule_basis("set", None),
            "Eintritt eingestellt, unter Einstellungen › Notfallregel."
        );
        assert_eq!(
            de.rule_basis("throttle", None),
            "Eintritt am Drosselpunkt, den der Prozessor selbst meldet."
        );
        assert_eq!(
            de.rule_basis("assumed", None),
            "Der Prozessor meldet keine Grenze; angenommen sind 95 °C Tctl. Liegt die Grenze deines Modells niedriger, greift die Regel erst, wenn du den Eintritt unter Einstellungen › Notfallregel senkst."
        );
        assert_eq!(de.rule_basis("later", None), "later");
        assert_eq!(
            de.rule_basis("stated", None),
            "Der Prozessor meldet keine Grenze; Eintritt an der höchsten Betriebstemperatur, die AMD für dieses Modell angibt, umgerechnet auf Tctl."
        );
        assert_eq!(
            de.at_emergency_threshold(),
            "Prozessor an der Notfallschwelle"
        );
        assert_eq!(
            de.rule_nothing_to_move(),
            "auf diesem Rechner nichts zu bewegen"
        );
        assert_eq!(
            de.rule_nothing_to_move_why(),
            "Der Prozessor steht an der Notfallschwelle. Die Notfallregel ist bereit und hat auf diesem Rechner nichts zu bewegen: HardwareCockpit regelt keinen Ausgang, die Lüfter regelt das BIOS. Ein Notfall ist das nicht."
        );
        for said in [de.at_emergency_threshold(), de.rule_nothing_to_move()] {
            assert!(
                !said.replace("Notfallschwelle", "").contains("Notfall"),
                "{said}"
            );
        }
        assert!(!de.at_emergency_threshold().contains("Drosselpunkt"));
        assert!(!de.rule_nothing_to_move_why().contains("Drosselpunkt"));
        assert_eq!(
            de.rule_with_nothing_to_move(92.0),
            "Notfallschwelle 92 °C, auf diesem Rechner nichts zu bewegen"
        );
        assert_eq!(
            de.rule_handover(92.0, 0.0, 82.0),
            "Übernahme ab 92 °C sofort, zurück unter 82 °C"
        );
        assert!(!de.rule_handover(92.0, 0.0, 82.0).contains("nach"));
        assert_eq!(
            de.rule_handover(92.0, 3.0, 82.0),
            "Übernahme ab 92 °C nach 3 s, zurück unter 82 °C"
        );
        assert_eq!(
            de.rule_handover(105.0, 10.0, 95.0),
            "Übernahme ab 105 °C nach 10 s, zurück unter 95 °C"
        );
        assert_eq!(
            de.rule_handover(92.0, 2.5, 82.0),
            "Übernahme ab 92 °C nach 2,5 s, zurück unter 82 °C"
        );
        assert_eq!(
            de.group_scale_marked(30.0, 110.0, 92.0),
            "30 bis 110 °C, der Grenze des Prozessors · Marke: Drosselpunkt 92 °C"
        );
        assert_eq!(
            de.group_scale("temperature", 30.0, Some(100.0)),
            "30 bis 100 °C, dem Drosselpunkt"
        );
        assert_eq!(
            de.group_scale("temperature", 30.0, None),
            "Maßstab offen – dieser Prozessor meldet keine Grenze"
        );
    }

    /// The same in English.
    #[test]
    fn the_rule_and_the_scale_are_said_in_english_as_written() {
        let en = english();
        assert_eq!(
            en.rule_basis("near_limit", None),
            "Enter 5 K below the limit the processor reports – its firmware has it throttle earlier than that."
        );
        assert_eq!(
            en.rule_basis("set", Some(105.0)),
            "Enter set, under Settings › Emergency rule. By itself it would be at 105 °C."
        );
        assert_eq!(
            en.rule_basis("set", None),
            "Enter set, under Settings › Emergency rule."
        );
        assert!(
            en.rule_basis("assumed", None)
                .contains("lower the entry under Settings › Emergency rule")
        );
        assert_eq!(
            en.rule_basis("stated", None),
            "The processor reports no limit; enter at the maximum operating temperature AMD states for this model, converted to Tctl."
        );
        assert_eq!(
            en.at_emergency_threshold(),
            "Processor at the emergency threshold"
        );
        assert_eq!(
            en.rule_nothing_to_move(),
            "nothing to move on this computer"
        );
        assert_eq!(
            en.rule_nothing_to_move_why(),
            "The processor is at the emergency threshold. The emergency rule is ready and has nothing to move on this computer: HardwareCockpit controls no output; the BIOS controls the fans. That is not an emergency."
        );
        for said in [en.at_emergency_threshold(), en.rule_nothing_to_move()] {
            assert!(
                !said
                    .to_lowercase()
                    .replace("emergency threshold", "")
                    .contains("emergency"),
                "{said}"
            );
        }
        assert_eq!(
            en.rule_handover(92.0, 0.0, 82.0),
            "Takes over at 92 °C immediately, hands back below 82 °C"
        );
        assert!(!en.rule_handover(92.0, 0.0, 82.0).contains("after"));
        assert_eq!(
            en.rule_handover(92.0, 3.0, 82.0),
            "Takes over at 92 °C after 3 s, hands back below 82 °C"
        );
        assert_eq!(
            en.rule_handover(92.0, 2.5, 82.0),
            "Takes over at 92 °C after 2.5 s, hands back below 82 °C"
        );
        assert_eq!(
            en.group_scale_marked(30.0, 110.0, 92.0),
            "30 to 110 °C, the processor's limit · mark: throttle point 92 °C"
        );
        assert_eq!(
            en.group_scale("temperature", 30.0, Some(100.0)),
            "30 to 100 °C, the throttle point"
        );
        assert_eq!(
            format!("{} {}", en.rule_enter(), en.celsius(105.0)),
            "Enter 105 °C"
        );
        assert_eq!(
            format!("{} {}", en.rule_exit(), en.celsius(95.0)),
            "Exit 95 °C"
        );
        assert_eq!(
            format!("{} {}", en.throttle_point(), en.celsius(92.0)),
            "Throttle point 92 °C"
        );
    }

    /// The figures of the groups of the cores: a clock in gigahertz, the
    /// ends of what a group measured, the lines of a band's rule - each as
    /// it is written (`gigahertz_figure`, `group_range`, `group_mark`), a
    /// temperature's in the unit chosen.
    #[test]
    fn the_groups_figures_are_written_as_written() {
        let de = german();
        assert_eq!(de.gigahertz_figure(4235.0), "4,24");
        assert_eq!(de.core_label(0), "#1");
        assert_eq!(de.core_class_run("#1", "#6", "schnell"), "#1–#6 schnell");
        assert_eq!(de.core_class_run("#15", "#15", "sparsam"), "#15 sparsam");
        assert_eq!(de.core_class_rank_word(3, 5), "Rang 4 von 5");
        assert_eq!(de.core_count(1), "1 Kern");
        assert_eq!(de.core_count(16), "16 Kerne");
        assert_eq!(english().core_count(16), "16 cores");
        assert_eq!(english().chiplet_count(1), "1 chiplet");
        assert_eq!(de.group_range("clock", 800.0, 4235.0), "0,80 – 4,24");
        assert_eq!(de.group_range("voltage", 0.69, 0.8), "0,690 – 0,800");
        assert_eq!(de.group_range("temperature", 31.4, 58.6), "31 – 59");
        assert_eq!(de.group_range("load", 2.5, 97.4), "3 – 97");
        assert_eq!(de.group_range("power", 0.42, 12.0), "0,4 – 12,0");
        assert_eq!(de.group_mark("temperature", 60.0, 20.0), "60");
        assert_eq!(de.group_mark("voltage", 0.8, 0.2), "0,8");
        assert_eq!(de.group_mark("voltage", 0.8, 0.1), "0,8");
        assert_eq!(de.group_mark("voltage", 0.75, 0.05), "0,75");
        assert_eq!(de.group_mark("voltage", 0.75, 0.01), "0,75");
        assert_eq!(de.group_mark("clock", 4000.0, 1000.0), "4");
        assert_eq!(de.group_mark("clock", 4500.0, 500.0), "4,5");
        assert_eq!(de.group_mark("clock", 4500.0, 100.0), "4,5");
        assert_eq!(de.group_mark("load", 0.5, 0.0001), "0,500");
        let fahrenheit = Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"));
        assert_eq!(fahrenheit.group_mark("temperature", 40.0, 20.0), "104");
        assert_eq!(fahrenheit.celsius(92.0), "197,6 °F");
        assert_eq!(
            fahrenheit.below_the_rule(5.0),
            "9 °F unter der Notfallschwelle"
        );
        assert_eq!(
            de.group_scale("clock", 0.0, Some(4800.0)),
            "0 bis 4,80 GHz, dem höchsten gemessenen"
        );
        assert_eq!(
            de.group_scale("voltage", 0.0, Some(1.25)),
            "0 bis 1,250 V, der höchsten gemessenen"
        );
        assert_eq!(
            de.group_scale("power", 0.0, Some(12.0)),
            "0 bis 12,0 W, der höchsten gemessenen"
        );
        assert_eq!(de.group_scale("load", 0.0, None), "0 bis 100 %");
        assert_eq!(de.below_the_rule(12.0), "12 K unter der Notfallschwelle");
        assert_eq!(de.below_the_rule(0.0), "an der Notfallschwelle");
        assert_eq!(GroupShape::of_stored(Some("bands")), GroupShape::Bands);
        assert_eq!(GroupShape::of_stored(Some("columns")), GroupShape::Rows);
        assert_eq!(GroupShape::of_stored(None), GroupShape::Rows);
        for shape in GROUP_SHAPES {
            assert_eq!(GroupShape::of_stored(Some(shape.stored())), shape);
        }
        assert_eq!(de.group_shape_label(GroupShape::Bands), "Säulen");
        assert_eq!(english().group_shape_label(GroupShape::Bands), "Columns");
    }

    /// The window's sources write no °C or °F and no tag of their own, but go
    /// through the locale. The modules in the build are read -
    /// those `window.rs` names, and every file in their folders -, without
    /// their comments and their tests.
    #[test]
    fn no_source_writes_a_unit_or_a_tag_of_its_own() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let window = std::fs::read_to_string(root.join("window.rs")).expect("window.rs");
        let modules: Vec<String> = window
            .lines()
            .filter_map(|line| line.trim().strip_prefix("mod "))
            .filter_map(|rest| rest.strip_suffix(';'))
            .map(str::to_owned)
            .collect();
        assert!(modules.contains(&"words".to_owned()), "{modules:?}");
        assert!(modules.contains(&"shell".to_owned()), "{modules:?}");
        let mut files = vec![root.join("window.rs")];
        for module in &modules {
            files.push(root.join(format!("{module}.rs")));
            let folder = root.join(module);
            let mut stack = vec![folder];
            while let Some(folder) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&folder) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if path.extension().is_some_and(|ending| ending == "rs") {
                        files.push(path);
                    }
                }
            }
        }
        // The locale's own table, and the pictures and the tests' window,
        // which choose the display language Windows would report - German
        // for `de-DE` -, and the user guide's pictures, drawn in the display
        // language of a British Windows. And the catalogue's cases, a module
        // of tests that holds what the catalogues say in °F.
        let allowed = [
            root.join("words").join("cases.rs"),
            root.join("words").join("locale.rs"),
            root.join("pictures.rs"),
            root.join("pictures").join("guide.rs"),
            root.join("testing.rs"),
        ];
        let mut offenders = Vec::new();
        for file in files.iter().filter(|file| !allowed.contains(file)) {
            let Ok(text) = std::fs::read_to_string(file) else {
                continue;
            };
            let code = without_comments(&text);
            let code = crate::sources::without_tests(&code);
            if code.contains("°C")
                || code.contains("°F")
                || code.contains("\"de-DE\"")
                || code.contains("\"en-GB\"")
            {
                let named = file.strip_prefix(&root).unwrap_or(file);
                offenders.push(named.display().to_string());
            }
        }
        assert!(files.len() > 30, "the files were found: {}", files.len());
        assert_eq!(offenders, Vec::<String>::new());
    }

    /// Rust source without its comments, its strings kept.
    fn without_comments(text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut kept = String::with_capacity(text.len());
        let mut at = 0;
        let mut string = false;
        while at < chars.len() {
            let here = chars[at];
            let next = chars.get(at + 1).copied();
            if string {
                kept.push(here);
                if here == '\\' {
                    if let Some(next) = next {
                        kept.push(next);
                    }
                    at += 2;
                    continue;
                }
                string = here != '"';
                at += 1;
                continue;
            }
            match (here, next) {
                ('/', Some('/')) => {
                    while at < chars.len() && chars[at] != '\n' {
                        at += 1;
                    }
                }
                ('/', Some('*')) => {
                    while at + 1 < chars.len() && !(chars[at] == '*' && chars[at + 1] == '/') {
                        at += 1;
                    }
                    at += 2;
                }
                ('\'', _) if chars.get(at + 2) == Some(&'\'') => {
                    kept.extend(&chars[at..at + 3]);
                    at += 3;
                }
                ('\'', Some('\\')) => {
                    let end = chars[at + 2..]
                        .iter()
                        .position(|c| *c == '\'')
                        .map_or(chars.len(), |found| at + 3 + found);
                    kept.extend(&chars[at..end.min(chars.len())]);
                    at = end;
                }
                _ => {
                    string = here == '"';
                    kept.push(here);
                    at += 1;
                }
            }
        }
        kept
    }

    /// The curve editor's frame and plot: every constant text as the table
    /// of texts holds it, and the sentences of its functions held against
    /// what they write.
    fn curve_editor_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("CURVES", words.curves_heading()),
            ("NO_CURVES", words.no_curves()),
            ("NO_FAN", words.no_fan()),
            ("CARD_NO_SHAPE", words.card_no_shape()),
            ("CURVE_DANGEROUS", words.curve_dangerous()),
            ("RENAME_CURVE", words.rename_curve()),
            ("UNDO", words.undo()),
            ("REDO", words.redo()),
            ("APPLY", words.apply()),
            ("APPLY_TIP", words.apply_tip()),
            ("DISCARD", words.discard()),
            ("PLOT_TITLE", words.plot_title()),
            ("PLOT_TITLE_RPM", words.plot_title_rpm()),
            ("PREVIEW_AGAINST", words.preview_against()),
            ("PREVIEW_NONE", words.preview_none()),
            ("PREVIEW_WHY", words.preview_why()),
            ("RISING", words.rising()),
            ("FALLING", words.falling()),
            ("THIS_CURVE", words.this_curve()),
            ("SAVED_CURVE", words.saved_curve()),
            ("PLOT_TARGET", words.plot_target()),
            ("PLOT_TARGET_HELD", words.plot_target_held()),
            ("PLOT_ACTUAL", words.plot_actual()),
            ("PLOT_HYSTERESIS_BAND", words.plot_hysteresis_band()),
            ("COMPUTED_HERE", words.computed_here()),
            ("HOW_TO_EDIT", words.how_to_edit()),
            ("HOLDS_STILL", words.holds_still()),
            ("POINTS", words.points_heading()),
            ("TEMPERATURE", words.temperature_column()),
            ("OUTPUT", words.output_column()),
            ("EFFECTIVE", words.effective_column()),
            ("EFFECTIVE_WHY", words.effective_why()),
            ("NO_CONVERSION", words.no_conversion()),
            ("REMOVE", words.remove()),
            ("ADD_POINT", words.add_point()),
            ("NO_ROOM_FOR_POINT", words.no_room_for_point()),
            ("CURVE_WARNING_LEAD", words.curve_warning_lead()),
            ("CURVE_WARNING_TITLE", words.curve_warning_title()),
            ("CURVE_WARNING_BODY", words.curve_warning_body()),
            ("CURVE_WARNING_KEEP", words.curve_warning_keep()),
            ("CANCEL", words.cancel()),
            ("NEVER_RUNS", words.never_runs()),
            ("CONFIRM_TITLE", words.confirm_title()),
            ("KEEP", words.keep()),
            ("TAKE_BACK", words.take_back()),
            ("NO_SERVICE_EDIT", words.no_service_edit()),
            ("ACTUAL_HELD_AND_RAMPS", words.actual_held_and_ramps()),
            ("ACTUAL_LAGS", words.actual_lags()),
            ("ACTUAL_OTHER_CURVE", words.actual_other_curve()),
            ("ACTUAL_UNAPPLIED", words.actual_unapplied()),
            ("ADD_PROFILE", words.add_profile()),
            ("CHANGED_ELSEWHERE", words.changed_elsewhere()),
            ("RELOAD", words.reload()),
            ("REVERT_FAILED", words.revert_failed()),
            ("RELOAD_QUESTION", words.reload_question()),
            ("RELOAD_BODY", words.reload_body()),
            ("KEEP_MINE", words.keep_mine()),
            ("TAKE_STORED", words.take_stored()),
            ("NO_CONFIG_OFFLINE", words.no_config_offline()),
            ("NO_POINTS", words.no_points()),
            ("RIGHT_NOW", words.right_now_heading()),
            ("NO_CURVES_WHY", words.no_curves_why()),
            ("NO_OTHER_PROFILE_CURVE", words.no_other_profile_curve()),
        ]
    }

    /// A part changed here and elsewhere, by its kind, the reason
    /// "Übernehmen" waits, and the step "Neu laden" leaves (ADR-0243).
    #[test]
    fn the_texts_of_a_conflict_are_as_written() {
        let de = german();
        assert_eq!(
            de.conflict_said("curve", "CPU"),
            "Die Kurve „CPU“ wurde hier und an anderer Stelle geändert – welche Fassung soll gelten?"
        );
        assert_eq!(
            de.conflict_said("output", "Lüfter 1"),
            "Der Ausgang „Lüfter 1“ wurde hier und an anderer Stelle geändert – welche Fassung soll gelten?"
        );
        assert_eq!(
            de.conflict_said("sensor", "Mittel"),
            "Der Sensor „Mittel“ wurde hier und an anderer Stelle geändert – welche Fassung soll gelten?"
        );
        assert_eq!(
            de.conflict_said("profile", "Leise"),
            "Das Profil „Leise“ wurde hier und an anderer Stelle geändert – welche Fassung soll gelten?"
        );
        assert_eq!(
            de.conflicts_first(&["CPU", "Lüfter 1"]),
            "Erst entscheiden, welche Fassung gilt – bei „CPU“ und „Lüfter 1“."
        );
        assert_eq!(
            de.undo_tip(Some(&de.step_said("reloaded", None))),
            "Rückgängig: Neu laden (Strg+Z)"
        );
        let en = english();
        assert_eq!(
            en.conflict_said("curve", "CPU"),
            "The curve “CPU” was changed here and elsewhere – which version should hold?"
        );
        assert_eq!(
            en.conflict_said("output", "Fan 1"),
            "The output “Fan 1” was changed here and elsewhere – which version should hold?"
        );
        assert_eq!(
            en.conflict_said("sensor", "Mean"),
            "The sensor “Mean” was changed here and elsewhere – which version should hold?"
        );
        assert_eq!(
            en.conflict_said("profile", "Quiet"),
            "The profile “Quiet” was changed here and elsewhere – which version should hold?"
        );
        assert_eq!(
            en.conflicts_first(&["CPU", "Fan 1"]),
            "First decide which version holds – for “CPU” and “Fan 1”."
        );
        assert_eq!(
            en.undo_tip(Some(&en.step_said("reloaded", None))),
            "Undo: Reload (Ctrl+Z)"
        );
    }

    #[test]
    fn the_curve_editor_s_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in curve_editor_texts(&*speech) {
                table.holds(name, text);
            }
        }
        let de = german();
        assert_eq!(de.changes_open(1), "1 Änderung nicht übernommen");
        assert_eq!(de.changes_open(3), "3 Änderungen nicht übernommen");
        assert_eq!(english().changes_open(1), "1 change not applied");
        assert_eq!(de.right_now(45.0, 30.4, "%"), "jetzt 45 °C → 30 %");
        assert_eq!(
            de.right_now_apart(45.0, 30.0, Some(47.0), "Hysterese, Rampe oder Anlauf", "%"),
            "jetzt 45 °C → Soll 30 %, Ist 47 % (Hysterese, Rampe oder Anlauf)"
        );
        assert_eq!(
            de.hysteresis_holds(3.0),
            "Hysterese, noch 3 K bis zur Reaktion"
        );
        assert_eq!(
            de.unreachable(30.0, true, "%"),
            "nicht erreichbar · zwischen 1 % und 29 % regelt HardwareCockpit auf 30 %; 0 % bedeutet Stillstand"
        );
        assert_eq!(de.undo_tip(None), "Rückgängig (Strg+Z)");
        assert_eq!(
            de.undo_tip(Some(&de.step_said("point_moved", Some("CPU")))),
            "Rückgängig: Punkt verschoben in „CPU“ (Strg+Z)"
        );
        assert_eq!(de.curve_kept("CPU"), "Kurve „CPU“ ist aktiv – behalten?");
        assert_eq!(
            de.curve_not_in_force(true),
            "Gespeichert – wirkt, sobald die Regelung wieder aufgenommen ist."
        );
        assert_eq!(
            de.curve_not_in_force(false),
            "Gespeichert – kein Ausgang des laufenden Profils folgt dieser Änderung."
        );
        let en = english();
        assert_eq!(
            en.curve_not_in_force(true),
            "Saved – takes effect as soon as control is resumed."
        );
        assert_eq!(
            en.curve_not_in_force(false),
            "Saved – no output of the running profile follows this change."
        );
        assert!(
            de.confirm_body()
                .starts_with("Die Änderung ist sofort wirksam. Lass dir Zeit")
        );
        assert_eq!(de.plot_temperature_axis(), "Temperatur in °C");
        assert_eq!(
            de.curve_warning(&curve_issue(
                Some("curve_falls"),
                "x",
                &serde_json::json!({})
            )),
            "Sie fällt, während es wärmer wird – der Lüfter dreht langsamer, je heißer es ist."
        );
        assert_eq!(
            de.curve_warning(&curve_issue(
                Some("other"),
                "as sent",
                &serde_json::json!({})
            )),
            "as sent"
        );
        // ADR-0109: the constant sentence where the service sent
        // no parameters - in both languages, and saying what the emergency
        // rules watch since ADR-0253 -, the one with its numbers where it
        // did.
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            table.holds(
                "curve_warning(curve_too_low_hot)",
                &speech.curve_warning(&curve_issue(
                    Some("curve_too_low_hot"),
                    "x",
                    &serde_json::json!({}),
                )),
            );
        }
        assert_eq!(
            de.curve_warning(&curve_issue(
                Some("curve_too_low_hot"),
                "x",
                &serde_json::json!({ "celsius": 70, "found": 20, "minimum": 40, "limit": "assumed", "what": "drive" })
            )),
            "Sie gibt bei 70 °C nur 20 % – für einen Datenträger sind dort mindestens 40 % vorgesehen."
        );
        assert_eq!(
            de.warns_stops_hot(75.0),
            "Diese Kurve hält den Lüfter über 75 °C an. Prüfe, ob das so gemeint ist – eine Notfallregel bleibt davon unberührt."
        );
        assert_eq!(
            de.start_why(30.0, "%"),
            "Läuft der Lüfter aus dem Stillstand an, bekommt er zuerst kurz 30 %, danach den wirksamen Wert."
        );
        assert_eq!(
            de.preview_option("Pumpe", false, false),
            "Pumpe (nur Lesen)"
        );
    }

    /// Decided on 2026-11-21: the question before storing says what keeps a
    /// fan at nought in the window's language, as its list of findings says
    /// it (`issues::issue_said`), and not the service's English sentence -
    /// the curve by the name the service sends.
    #[test]
    fn the_question_before_storing_says_what_keeps_a_fan_at_nought_in_the_window_s_language() {
        let sent = [
            ("manual_zero", serde_json::json!({})),
            ("curve_flat_zero", serde_json::json!({})),
            (
                "offset_zero_hot",
                serde_json::json!({ "asked": 60, "celsius": 95, "curve": "Leise", "limit": "rule", "offset": -60 }),
            ),
            (
                "offset_zero_flat",
                serde_json::json!({ "curve": "Fest 20 %", "offset": -20 }),
            ),
            (
                "offset_zero_manual",
                serde_json::json!({ "offset": -20, "percent": 20 }),
            ),
        ];
        for speech in [german(), english()] {
            for (code, params) in &sent {
                let issue = curve_issue(Some(code), "the English sentence", params);
                let asked = speech.curve_warning(&issue);
                assert_ne!(asked, "the English sentence", "{code}");
                assert_eq!(asked, issues::issue_said(&issue, speech.locale()), "{code}");
            }
        }
        let asked = |speech: &Speech, code: &str| {
            let (_, params) = sent
                .iter()
                .find(|(each, _)| *each == code)
                .expect("a code sent");
            speech.curve_warning(&curve_issue(Some(code), "the English sentence", params))
        };
        assert_eq!(
            asked(&german(), "offset_zero_flat"),
            "Der Versatz von -20 Punkten nimmt die feste Kurve „Fest 20 %“ auf 0 % – der Lüfter steht immer still."
        );
        assert_eq!(
            asked(&german(), "manual_zero"),
            "Von Hand auf 0 % gesetzt: Der Lüfter steht still, wie warm es auch wird – nur eine Notfallregel nimmt ihn dann noch hoch."
        );
        assert_eq!(
            asked(&english(), "offset_zero_hot"),
            "The offset of -60 points takes the curve “Leise” from 60 % to 0 % at 95 °C (where the processor’s emergency rule steps in) – the fan stands still in the heat."
        );
    }

    /// A file sensor a curve reads (ADR-0224) reaches the curve editor - at
    /// the curve, from the running check, and in the question before
    /// storing for a curve copied from one that reads it - and is said
    /// there as the window's list of findings says it, not in the service's
    /// English: word for word in both languages.
    #[test]
    fn the_curve_editor_says_a_file_sensor_in_the_window_s_language() {
        let issue = curve_issue(
            Some("file_sensor_gone"),
            "file/wasser is a file sensor, and file sensors are no longer read",
            &serde_json::json!({ "id": "file/wasser" }),
        );
        for speech in [german(), english()] {
            assert_eq!(
                speech.curve_warning(&issue),
                issues::issue_said(&issue, speech.locale())
            );
        }
        assert_eq!(
            german().curve_warning(&issue),
            "„file/wasser“ ist ein Datei-Sensor, und Datei-Sensoren liest HardwareCockpit nicht mehr – er hat keinen Wert. Ein Programm liefert seine Werte jetzt über den Dienst, nachdem es zugelassen wurde."
        );
        assert_eq!(
            english().curve_warning(&issue),
            "“file/wasser” is a file sensor, and HardwareCockpit no longer reads file sensors – it has no reading. A program now delivers its readings through the service, once it has been allowed."
        );
    }

    /// The texts of the curve editor's right column, by the constants' names
    /// in the table of texts.
    fn curve_parameters_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("UNIT", words.unit_heading()),
            ("PERCENT_MODE", words.percent_mode()),
            ("RPM_MODE", words.rpm_mode()),
            ("SI_PERCENT", words.si_percent()),
            ("SI_RPM", words.si_rpm()),
            ("NOT_CALIBRATED", words.not_calibrated()),
            ("NO_OPERATING_POINT", words.no_operating_point()),
            ("NO_OPERATING_POINT_KIND", words.no_operating_point_kind()),
            (
                "NO_OPERATING_POINT_CONTROL",
                words.no_operating_point_control(),
            ),
            ("POINT_FROM_CONTROL", words.point_from_control()),
            ("MIN_TEMPERATURE", words.min_temperature()),
            ("MAX_TEMPERATURE", words.max_temperature()),
            ("MIN_OUTPUT", words.min_output()),
            ("MAX_OUTPUT", words.max_output()),
            ("IDLE_TEMPERATURE", words.idle_temperature()),
            ("LOAD_TEMPERATURE", words.load_temperature()),
            ("IDLE_OUTPUT", words.idle_output()),
            ("LOAD_OUTPUT", words.load_output()),
            ("HOLD_TIME", words.hold_time()),
            ("HOLD_WHY", words.hold_why()),
            ("TRIGGER_WHY", words.trigger_why()),
            ("ADD", words.add_word()),
            ("ADD_INPUT", words.add_input()),
            ("MIX_FUNCTION", words.mix_function()),
            ("MIX_INPUTS", words.mix_inputs()),
            ("MOVE_UP", words.move_up()),
            ("MOVE_DOWN", words.move_down()),
            ("ORDER_MATTERS", words.order_matters()),
            ("TOO_FEW_INPUTS", words.too_few_inputs()),
            ("TOO_MANY_INPUTS", words.too_many_inputs()),
            ("TARGET_TEMPERATURE", words.target_temperature()),
            ("DEADBAND", words.deadband()),
            ("DEADBAND_WHY", words.deadband_why()),
            ("STEP_SIZE", words.step_size()),
            ("OUTPUT_FLOOR", words.output_floor()),
            ("OUTPUT_CEILING", words.output_ceiling()),
            ("AUTO_WHY", words.auto_why()),
            ("FOLLOWS", words.follows()),
            ("SYNC_OFFSET", words.sync_offset()),
            ("SYNC_ABSOLUTE", words.sync_absolute()),
            ("SYNC_PROPORTIONAL", words.sync_proportional()),
            ("SYNC_WHY", words.sync_why()),
            ("SYNC_NO_CONTROL", words.sync_no_control()),
            ("BEHAVIOUR", words.behaviour()),
            ("HYSTERESIS", words.hysteresis()),
            ("IGNORE_AT_LIMITS", words.ignore_at_limits()),
            ("IGNORE_AT_LIMITS_WHY", words.ignore_at_limits_why()),
            ("LIMITS", words.limits()),
            ("MINIMUM", words.minimum()),
            ("STOP", words.stop()),
            ("STANDING", words.standing()),
            ("MAY_STAND", words.may_stand()),
            ("STANDING_PROCESSOR", words.standing_processor()),
            ("NEEDS_MANAGE_STANDING", words.needs_manage_standing()),
            ("FALLBACK", words.fallback()),
            ("FALLBACK_CHOICE", words.fallback_choice()),
            ("FALLBACK_FIXED", words.fallback_fixed()),
            ("FALLBACK_WHEN", words.fallback_when()),
            ("FALLBACK_FULL", words.fallback_full()),
            ("FALLBACK_UNREGULATED", words.fallback_unregulated()),
            ("CONTROL_PARAMS_ELSEWHERE", words.control_params_elsewhere()),
            ("SOURCE", words.source()),
            ("SENSOR", words.sensor_label()),
            ("SENSOR_SEARCH", words.sensor_search()),
            ("SENSOR_LIST", words.sensor_list()),
            ("SENSOR_NONE_FOUND", words.sensor_none_found()),
            ("SENSOR_GONE_GROUP", words.sensor_gone_group()),
            ("IMPLAUSIBLE", words.implausible()),
            ("CUSTOM_TAG", words.custom_tag()),
            ("PENDING", words.pending()),
            ("PENDING_SOURCE", words.pending_source()),
            ("SOURCE_STILL", words.source_still()),
            ("SOURCE_STILL_MARK", words.source_still_mark()),
            ("MIXED_INTO", words.mixed_into()),
        ]
    }

    #[test]
    fn the_curve_parameters_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in curve_parameters_texts(&*speech) {
                table.holds(name, text);
            }
            // Each kind of curve and of custom sensor says what it does.
            for kind in ["graph", "linear", "flat", "mix", "trigger", "sync", "auto"] {
                table.holds(
                    &format!("curve_kind_hint({kind})"),
                    speech.curve_kind_hint(kind),
                );
            }
            for kind in ["time_average", "mix", "offset"] {
                table.holds(
                    &format!("custom_type_hint({kind})"),
                    speech.custom_type_hint(kind),
                );
            }
        }
        let de = german();
        assert_eq!(
            de.hysteresis_why(4.0),
            "Erst nach 4 K Änderung wird neu geregelt – das verhindert Pumpen der Drehzahl."
        );
        assert_eq!(
            de.hysteresis_why(0.0),
            "Die Leistung folgt jeder Temperaturänderung sofort."
        );
        assert_eq!(
            de.fallback_keeper("lpc/nct6798d/fan/2"),
            "BIOS regelt selbst"
        );
        assert_eq!(
            de.fallback_keeper("gpu/nvidia/0/cooler/0"),
            "Gerät regelt selbst"
        );
        assert_eq!(
            de.fallback_why(None, 20.0, "lpc/nct6798d/fan/2"),
            "Der Ausgang geht ans BIOS zurück; das BIOS regelt ihn selbst."
        );
        assert_eq!(
            de.fallback_why(Some(60.0), 20.5, "lpc/nct6798d/fan/2"),
            "Der Ausgang läuft auf diesem Wert, mindestens auf 20,5 % – ohne Messwert steht er nie still."
        );
        assert_eq!(
            de.pump_never_stands(Some("Pumpe")),
            "Pumpe ist eine Pumpe und steht nie still – fordert die Kurve 0 %, läuft sie auf ihrem Minimum."
        );
        assert_eq!(de.set_at_fan(Some("Heck")), "Eingestellt am Ausgang „Heck“");
        assert_eq!(
            de.ramps_said(None, Some(30.0)),
            "Anstieg aus · Abfall in 30 s"
        );
        assert_eq!(
            de.standing_why(true, false, true),
            "0 % bedeutet: Der Lüfter steht."
        );
        assert!(
            de.implausible_why()
                .starts_with("Ein Eingang des Mainboard-Chips, der 100 °C oder mehr meldet")
        );
        assert_eq!(
            de.device_group("Datenträger", Some("storage/0")),
            "Datenträger (storage/0)"
        );
        assert_eq!(english().refused_here("x"), "Refused by the service: x");
        assert_eq!(english().set_at_fan(None), "Set at the output");
    }

    /// The constants of the fans and the custom sensors under their names in
    /// the table of texts. The constants of the page "Ausgänge", by their
    /// names in the catalogues.
    fn outputs_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("RELEASED_NOW", words.released_now()),
            ("RELEASED_NOW_WHY", words.released_now_why()),
            ("RELEASE_ALL_WHY", words.release_all_why()),
            ("FOREIGN_WRITE", words.foreign_write()),
            ("FOREIGN_WRITE_RECLAIM", words.foreign_write_reclaim()),
            ("CONSENT_GIVE", words.consent_give()),
            ("CONSENT_GIVEN_WHY", words.consent_given_why()),
            ("CONSENT_QUESTION", words.consent_question()),
            ("OUTPUT_CONSENT_GIVEN_WHY", words.output_consent_given_why()),
            ("FLOW", words.flow()),
            ("FLOW_LINES", words.flow_lines()),
            ("LANE_SENSORS", words.lane_sensors()),
            ("LANE_SENSORS_WHAT", words.lane_sensors_what()),
            ("LANE_CURVES", words.lane_curves()),
            ("LANE_CURVES_WHAT", words.lane_curves_what()),
            ("LANE_CONTROLS", words.lane_controls()),
            ("LANE_CONTROLS_WHAT", words.lane_controls_what()),
            ("CURVE_UNUSED", words.curve_unused()),
            ("NO_CURVES_YET", words.no_curves_yet()),
            ("READ_ONLY", words.output_read_only()),
            ("CONTROL_ROWS", words.control_rows()),
            ("CONTROL_OUTPUT", words.control_output()),
            ("CONTROL_MODE", words.control_mode()),
            ("CONTROL_HOUR", words.control_hour()),
            ("CONTROL_NO_HOUR", words.control_no_hour()),
            ("CONTROL_NO_HOUR_WHY", words.control_no_hour_why()),
            ("MODE_CURVE", words.mode_curve()),
            ("MODE_MANUAL", words.mode_manual()),
            ("CALIBRATE_FIRST", words.calibrate_first()),
            ("CALIBRATE_FIRST_WHY", words.calibrate_first_why()),
            ("CONSENT_WAITING", words.consent_waiting()),
            ("CONSENT_WAITING_WHY", words.consent_waiting_why()),
            ("PROVE_FIRST", words.prove_first()),
            ("PROVE_FIRST_WHY", words.prove_first_why()),
            ("CONTROL_IDENTITY", words.control_identity()),
            ("CONTROL_IDENTITY_SAVE", words.control_identity_save()),
            ("CONTROL_NAME_EMPTY", words.control_name_empty()),
            ("ROLE", words.role_label()),
            ("ROLE_NONE", words.role_none()),
            ("ROLE_PUMP_IN_SETUP", words.role_pump_in_setup()),
            ("ROLE_PUMP_KEPT", words.role_pump_kept()),
            ("ROLE_CPU_KEEPS_TURNING", words.role_cpu_keeps_turning()),
            ("CONTROL_NO_DUTY_HOUR", words.control_no_duty_hour()),
            ("CONTROL_NO_TACHO", words.control_no_tacho()),
            ("CONTROL_SET", words.control_set()),
            ("ASSIGN_ON_CURVES", words.assign_on_curves()),
            ("CONTROL_ALL", words.control_all()),
            ("CONTROL_CURVE", words.control_curve()),
            ("CONTROL_ASKS", words.control_asks()),
            ("CONTROL_ASKS_ELSEWHERE", words.control_asks_elsewhere()),
            ("CONTROL_ROLE", words.control_role()),
            ("STANDING_ALLOWED", words.standing_allowed()),
            ("STANDING_BLOCKED", words.standing_blocked()),
            ("IDENTIFY", words.identify()),
            ("IDENTIFY_STOP", words.identify_stop()),
            ("IDENTIFY_WHY", words.identify_why()),
            ("IDENTIFIED_NONE", words.identified_none()),
            ("CALIBRATE", words.calibrate()),
            ("CALIBRATED", words.calibrated()),
            ("CALIBRATION_RUNNING", words.calibration_running()),
            ("WATCH", words.watch()),
            ("PROOF_RUNNING", words.proof_running()),
            ("ANOTHER_RUNNING", words.another_running()),
            ("CONSENT_FIRST", words.consent_first()),
            ("PUMP_NOT_MEASURED", words.pump_not_measured()),
            ("PROOF_HOLDS_BENCH", words.proof_holds_bench()),
            ("UNPROVEN", words.unproven_why()),
            ("CONTROL_BEHAVIOUR", words.control_behaviour()),
            ("CONTROL_RISE", words.control_rise()),
            ("CONTROL_FALL", words.control_fall()),
            ("CONTROL_OFFSET", words.control_offset()),
            ("CONTROL_MINIMUM", words.control_minimum()),
            ("CONTROL_HOLD", words.control_hold()),
            ("CONTROL_START", words.control_start()),
            ("CONTROL_STOP", words.control_stop()),
            ("RAMP_OFF", words.ramp_off()),
            ("RAMP_LIMITED", words.ramp_limited()),
            ("RAMP_IN", words.ramp_in()),
            ("OFFSET_WHY", words.offset_why()),
            ("RULE_SECONDS", words.rule_seconds()),
            ("START_STOP_WHY", words.start_stop_why()),
            ("NOT_MEASURED", words.not_measured()),
            ("NOT_TAKEN_OVER", words.not_taken_over()),
            ("MEASURED_TAKE", words.measured_take()),
            ("RESUME_NOT_DONE", words.resume_not_done()),
            ("RESUME_ALL_WHY_PALETTE", words.resume_all_why_palette()),
            ("PALETTE_BUSY", words.palette_busy()),
        ]
    }

    /// ADR-0252: the question before an output nothing can check
    /// beforehand is taken over, in German as decided on 2026-11-18 and in
    /// English to match, the bracket the reason - a pump, or no speed signal
    /// -; the same reason under its row, its heading, and why its consent
    /// did not come, said of the output and not of a chip.
    #[test]
    fn the_question_before_an_output_nothing_can_check_is_as_decided() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (key, said) in [
                ("consent_output(P)", speech.consent_output("P")),
                (
                    "output_consent_question(pump)",
                    speech.output_consent_question(true),
                ),
                (
                    "output_consent_question(signal)",
                    speech.output_consent_question(false),
                ),
                (
                    "output_consent_waiting_why(pump)",
                    speech.output_consent_waiting_why(true),
                ),
                (
                    "output_consent_waiting_why(signal)",
                    speech.output_consent_waiting_why(false),
                ),
                (
                    "output_consent_refusal(not_found)",
                    speech.output_consent_refusal("not_found"),
                ),
                (
                    "output_consent_refusal(not_stored)",
                    speech.output_consent_refusal("not_stored"),
                ),
                (
                    "output_consent_elevated_refusal(declined)",
                    speech.output_consent_elevated_refusal("declined"),
                ),
                (
                    "output_consent_elevated_refusal(unauthorized)",
                    speech.output_consent_elevated_refusal("unauthorized"),
                ),
            ] {
                table.holds(key, &said);
            }
        }
        let de = german();
        assert_eq!(
            de.output_consent_question(true),
            "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang lässt sich vorher nicht prüfen (Pumpe). Übernehmen?"
        );
        assert_eq!(
            de.output_consent_question(false),
            "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang lässt sich vorher nicht prüfen (kein Drehzahlsignal). Übernehmen?"
        );
        // The other codes as a chip's consent says them.
        assert_eq!(
            de.output_consent_refusal("timeout"),
            de.consent_refusal("timeout")
        );
        assert_eq!(
            de.output_consent_elevated_refusal("timeout"),
            de.consent_elevated_refusal("timeout")
        );
    }

    /// The page "Ausgänge"'s texts as they are written: every constant as
    /// the table of texts holds it - those built round `OPERATE_HOW` by the
    /// sentence they come to -, and the sentences of the functions.
    #[test]
    fn the_outputs_page_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in outputs_texts(&*speech) {
                table.holds(name, text);
            }
        }
        let de = german();
        assert_eq!(
            de.needs_operate(),
            format!(
                "Zum Kalibrieren fehlt das Recht „Bedienen“. {}",
                "Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
            )
        );
        assert_eq!(de.foreign_write_reclaim_all(3), "Alle 3 wieder übernehmen");
        assert_eq!(de.curves_unused(1), "1 Kurve ohne Ausgang");
        assert_eq!(
            de.profile_assigned_said(4, 6),
            "4 von 6 Ausgängen zugeordnet"
        );
        assert_eq!(de.flow_now("Kurve"), "jetzt: Kurve");
        assert_eq!(
            de.mode_itself("gpu/nvidia/0/cooler/0"),
            "Gerät regelt selbst"
        );
        assert_eq!(de.consent_chip("NCT6779D"), "Chip NCT6779D");
        assert_eq!(
            de.follows_in_running(Some("Leise")),
            (
                "folgt Kurve „".to_owned(),
                "“ im laufenden Profil „Leise“".to_owned()
            )
        );
        assert_eq!(
            de.board_in_running("lpc/nct6779d/control/4", Some("Leise")),
            "BIOS – im laufenden Profil „Leise“ folgt dieser Ausgang keiner Kurve"
        );
        assert_eq!(
            de.control_floor(30.0, true),
            "Unter 30 % läuft dieser Lüfter nicht an – so hat es die Kalibrierung gemessen."
        );
        assert_eq!(de.hold_default(30.0), "Vorgabe 30 s");
        assert_eq!(
            de.tuned_heading("CPU-Lüfter", &crate::outputs::Tuned::Hold(None)),
            "CPU-Lüfter: Haltezeit Vorgabe 30 s – behalten?"
        );
        assert_eq!(
            de.tuned_said("CPU-Lüfter", &crate::outputs::Tuned::Offset(-5.0)),
            "CPU-Lüfter: Offset -5 %"
        );
        assert_eq!(de.identifying_at(Some(100.0)), "Erkennt – läuft auf 100 %");
        assert_eq!(
            de.identify_refusal(
                "unsupported",
                Some(&serde_json::json!({ "reason": "no_consent" }))
            ),
            "Der Chip dieses Ausgangs wird über seinen Embedded Controller angesteuert, und seiner Übernahme hat noch niemand zugestimmt."
        );
        assert_eq!(
            de.calibrated_why(30.0, 20.0, 400, 1600),
            "Läuft an ab 30 %, bleibt stehen bei 20 %, 400–1600 rpm"
        );
        assert_eq!(
            de.reason_why("hardware", None, "lpc/nct6779d/control/4")
                .as_deref(),
            Some("Kein Profil regelt diesen Ausgang; das BIOS regelt ihn selbst.")
        );
        let en = english();
        assert_eq!(en.curves_unused(3), "3 curves without an output");
        assert_eq!(en.profile_assigned_said(1, 1), "1 of 1 output assigned");
        assert_eq!(
            en.ramp_why(true, Some(10.0), 1.0, 120.0),
            "A short jump in load is cushioned. The emergency rule bypasses it and goes to 100 %. Possible: 1 to 120 s."
        );
    }

    fn fans_and_custom_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("FANS_OF_CURVE", words.fans_of_curve()),
            ("ADD_FANS", words.add_fans()),
            ("NO_FANS_YET", words.no_fans_yet()),
            ("NO_OUTPUT_TO_CONTROL", words.no_output_to_control()),
            ("NOTHING_TO_ADD", words.nothing_to_add()),
            ("OFFER_READ_ONLY", words.offer_read_only()),
            ("CREATE", words.create()),
            ("CUSTOM_TYPE", words.sensor_type()),
            ("NAME", words.name_label()),
            ("NAME_EXAMPLE", words.name_example()),
            ("NEW_SENSOR", words.new_sensor()),
            ("NO_CUSTOM_WHY", words.no_custom_why()),
            ("PENDING_WHY", words.pending_why()),
            ("SENSOR_REFUSED", words.sensor_refused()),
            ("TOO_MANY_CUSTOM", words.too_many_custom()),
            ("CUSTOM_NO_VALUE", words.custom_no_value()),
            ("CUSTOM_VALUE_STORED", words.custom_value_stored()),
            ("DELETE_SENSOR", words.delete_sensor()),
            ("ID_LABEL", words.id_label()),
            ("ID_STAYS", words.id_stays()),
            ("LOOPS_LEFT_OUT", words.loops_left_out()),
            ("MIX_INVALID_WHY", words.mix_invalid_why()),
            ("NAME_NEEDED", words.name_needed()),
            ("SENSORS_HARDWARE", words.sensors_hardware()),
            ("SENSORS_FAVOURITE", words.sensors_favourite()),
            ("SENSORS_HIDING", words.sensors_hiding()),
            ("SENSORS_KIND", words.sensors_kind()),
            ("SENSOR_INPUTS", words.sensor_inputs()),
            ("SENSOR_TOO_FEW", words.sensor_too_few()),
            ("SHIFT", words.shift()),
            ("SHIFT_FACTOR", words.shift_factor()),
            ("SUBTRACT_ORDER", words.subtract_order()),
            ("UNUSED", words.unused()),
            ("USED_BY", words.used_by()),
            ("WINDOW", words.time_window()),
            ("COMPUTED_HERE_WHY", words.computed_here_why()),
            ("COMPUTED_HERE_UNAVERAGED", words.computed_here_unaveraged()),
        ]
    }

    #[test]
    fn the_fans_and_custom_sensors_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in fans_and_custom_texts(&*speech) {
                table.holds(name, text);
            }
            // The words of every wait and every spin, and both shift
            // degrees, stand in the catalogue.
            for wait in [
                crate::owed::Wait::Consent,
                crate::owed::Wait::Proof,
                crate::owed::Wait::Calibration,
            ] {
                table.holds(&format!("offer_waits({wait:?})"), speech.offer_waits(wait));
            }
            for spin in [
                crate::fan_header::Spin::Turns,
                crate::fan_header::Spin::Stands,
                crate::fan_header::Spin::Unread,
            ] {
                table.holds(&format!("spin_why({spin:?})"), speech.spin_why(spin));
            }
            table.holds("shift_degrees()", speech.shift_degrees());
            table.holds("no_controls(true)", speech.no_controls(true));
            table.holds("no_controls(false)", speech.no_controls(false));
        }
        let de = german();
        assert_eq!(de.fan_now(32.4), "jetzt 32 %");
        assert_eq!(de.fan_would(24.0), "in diesem Profil wären es jetzt 24 %");
        assert_eq!(
            de.release_fan("CPU-Lüfter", "lpc/nct6798d/pwm/0"),
            "CPU-Lüfter abnehmen – geht in diesem Profil ans BIOS zurück"
        );
        assert_eq!(
            de.spin_mark(crate::fan_header::Spin::Turns, Some(877.0)),
            "dreht · 877 rpm"
        );
        assert_eq!(de.offer_moves("Leise"), "folgt „Leise“ – wird umgehängt");
        assert_eq!(de.mode_auto("gpu/nvidia/0/cooler/0"), "Gerät");
        assert_eq!(de.id_will_be("custom/x"), "Kennung: custom/x");
        let named = |id: &str| (id == "cpu/0/temp/package").then(|| "CPU Package".to_owned());
        let average: hwcockpit_config::CustomSensor = serde_json::from_value(serde_json::json!({
            "type": "time_average", "id": "custom/a", "name": "A",
            "sensor": "cpu/0/temp/package", "window_s": 10
        }))
        .expect("a sensor");
        assert_eq!(
            de.custom_summary(&average, &named),
            "Mittel über 10 s von CPU Package"
        );
        let mix: hwcockpit_config::CustomSensor = serde_json::from_value(serde_json::json!({
            "type": "mix", "id": "custom/m", "name": "M", "operation": "max",
            "sensors": ["cpu/0/temp/package"]
        }))
        .expect("a sensor");
        assert_eq!(de.custom_summary(&mix, &named), "Maximum aus 1 Sensor");
        assert_eq!(
            english().custom_summary(&mix, &named),
            "Maximum of 1 sensor"
        );
        let offset: hwcockpit_config::CustomSensor = serde_json::from_value(serde_json::json!({
            "type": "offset", "id": "custom/o", "name": "O", "sensor": "",
            "offset": { "kind": "absolute", "celsius": -2.5 }
        }))
        .expect("a sensor");
        assert_eq!(
            de.custom_summary(&offset, &named),
            "noch ohne Sensor − 2,5 K"
        );
        assert_eq!(
            de.shift_why(hwcockpit_config::SensorOffset::Absolute { celsius: 0.0 }),
            "Mit 0 K folgt der Sensor seinem Eingang unverändert. Erlaubt sind bis zu 50 K in jede Richtung."
        );
        assert_eq!(
            de.still_used(&["Kurve „CPU“", "Sensor „B“"]),
            "Wird noch verwendet von Kurve „CPU“ und Sensor „B“. Dort zuerst einen anderen Sensor wählen, dann lässt er sich löschen."
        );
        assert_eq!(
            de.with_reading("CPU Package", 45.0),
            "CPU Package · 45,0 °C"
        );
        assert!(de.window_why(10.0).contains("der letzten 10 s"));
        let fahrenheit = Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"));
        assert_eq!(fahrenheit.shift_degrees(), "Grad Fahrenheit");
    }

    /// The service's page's constants, by their names in the window's
    /// catalogues.
    fn service_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("SERVICE_LEDE", words.service_lede()),
            ("ELEVATION_WHY", words.elevation_why()),
            ("SERVICE_STANDING", words.service_standing()),
            ("SERVICE_FACTS_FAILED", words.service_facts_failed()),
            ("SERVICE_STOPPED", words.service_stopped()),
            ("SERVICE_BIOS", words.service_bios()),
            ("SERVICE_START_DISABLED", words.service_start_disabled()),
            ("SERVICE_MOVING", words.service_moving()),
            ("SERVICE_MOVING_WHY", words.service_moving_why()),
            ("SERVICE_MISSING", words.service_missing()),
            ("SERVICE_CONSOLE_MISSING", words.service_console_missing()),
            ("SERVICE_CONSOLE_STOPPED", words.service_console_stopped()),
            ("SERVICE_CONSOLE_WHY", words.service_console_why()),
            ("SERVICE_SILENT", words.service_silent()),
            ("SERVICE_SILENT_WHY", words.service_silent_why()),
            ("SERVICE_UNSEEN", words.service_unseen()),
            ("SERVICE_ASKING", words.service_asking()),
            ("SERVICE_RESTART_BUTTON", words.service_restart_button()),
            ("SERVICE_STOP_BUTTON", words.service_stop_button()),
            ("SERVICE_OPERATION", words.service_operation()),
            ("START_TYPE", words.start_type()),
            ("START_TYPE_HINT", words.start_type_hint()),
            ("START_TYPE_FAULT", words.start_type_fault()),
            ("START_TYPE_REINSTALL", words.start_type_reinstall()),
            ("START_TYPE_NO_SERVICE", words.start_type_no_service()),
            ("START_TYPE_NOT_CHANGED", words.start_type_not_changed()),
            ("SERVICE_ACCOUNT", words.service_account()),
            ("SERVICE_PROCESS", words.service_process()),
            ("SERVICE_INSTALLED", words.service_installed()),
            ("SERVICE_INSTALLED_WHY", words.service_installed_why()),
            ("SERVICE_PROGRAM", words.service_program()),
            ("SERVICE_BUILD", words.service_build()),
            ("SERVICE_BUILD_UNHEARD", words.service_build_unheard()),
            ("SERVICE_BUILD_UNSAID", words.service_build_unsaid()),
            ("SERVICE_BUILD_ANSWERS", words.service_build_answers()),
            ("SERVICE_OUTPUTS", words.service_outputs()),
            ("SERVICE_REGULATION_GONE", words.service_regulation_gone()),
            ("SERVICE_LOGGING", words.service_logging()),
            ("LOG_LEVEL", words.log_level()),
            ("LOG_LEVEL_HINT", words.log_level_hint()),
            ("LOG_LEVEL_KEEPS_EVENTS", words.log_level_keeps_events()),
            ("LOG_LEVEL_OVERRIDDEN", words.log_level_overridden()),
            ("LOG_LEVEL_NOT_CHANGED", words.log_level_not_changed()),
            ("LOG_NO_FILE", words.log_no_file()),
            ("EVENT_LOG", words.event_log()),
            ("EVENT_LOG_DEFAULT", words.event_log_default()),
            ("EVENT_LOG_HINT", words.event_log_hint()),
            ("EVENT_LOG_NOT_CHANGED", words.event_log_not_changed()),
            ("DEFAULT_SUFFIX", words.default_suffix()),
            ("APPLY_ELEVATED", words.apply_elevated()),
            ("SETTING_NOT_READ", words.setting_not_read()),
            ("SERVICE_RECENT", words.service_recent()),
            ("SERVICE_RECENT_NONE", words.service_recent_none()),
            ("SERVICE_RECENT_OFFLINE", words.service_recent_offline()),
        ]
    }

    /// The service's page: its constants word for word as the table of texts
    /// holds them, and the sentences of its functions.
    #[test]
    fn the_service_page_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in service_texts(&*speech) {
                table.holds(name, text);
            }
        }
        let de = german();
        assert_eq!(de.log_level_default(), "Standard: Warnung");
        assert_eq!(
            de.service_runs(Some("05:54:00")),
            "Der Dienst läuft seit 05:54:00."
        );
        assert_eq!(de.service_regulates(4, 5), "Er regelt 4 von 5 Ausgängen.");
        assert_eq!(
            de.service_outputs_held(4, 5),
            "4 von 5 geregelt, 1 beim BIOS"
        );
        assert_eq!(de.service_outputs_held(5, 5), "5 von 5 geregelt");
        assert_eq!(de.service_no_outputs(Some("no_control")), "keine gemeldet");
        assert_eq!(de.service_pid(4812), "PID 4812");
        assert_eq!(de.start_type_name("manual"), "Manuell");
        assert_eq!(
            de.start_type_changed("disabled"),
            "Starttyp „Deaktiviert“ gilt ab sofort."
        );
        assert_eq!(
            de.log_level_refusal("elevated_failed"),
            "Die Änderung ist auch mit Administratorrechten gescheitert. Den Grund nennt „hwcockpit log-level“ in einer Eingabeaufforderung, die als Administrator läuft."
        );
        assert_eq!(
            de.build_named("0.1.0", "abc1234", Some("11.10.2026")),
            "0.1.0, Commit abc1234 vom 11.10.2026"
        );
        assert_eq!(de.calendar_date(2026, 10, 11), "11.10.2026");
        assert_eq!(
            de.build_compared(
                crate::builds::Compared::Older,
                "0.1.0, Commit abc1234 vom 11.10.2026"
            ),
            "Älter als dieses Fenster (0.1.0, Commit abc1234 vom 11.10.2026)."
        );
        assert_eq!(
            de.log_files_in(r"C:\ProgramData\HardwareCockpit\logs"),
            r"Protokolle liegen in C:\ProgramData\HardwareCockpit\logs und werden nach 7 Tagen gelöscht."
        );
        assert_eq!(
            de.service_recent_shown(6, 9),
            "die letzten 6 von 9 im Puffer"
        );
        assert_eq!(
            de.service_rule(
                "armed",
                Some("Übernahme ab 105 °C nach 10 s, zurück unter 95 °C"),
                false
            ),
            "bereit – Übernahme ab 105 °C nach 10 s, zurück unter 95 °C"
        );
        let en = english();
        assert_eq!(en.log_level_default(), "Default: Warning");
        assert_eq!(
            en.service_regulates(1, 1),
            "It is controlling 1 of 1 output."
        );
        assert_eq!(
            en.service_rule("active", None, false),
            "ready – processor at the emergency threshold, nothing to move on this computer"
        );
    }

    /// The log page's texts, and the strip's sentence for "Folgen", as the
    /// table of texts holds them.
    fn log_page_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("LOG_BUFFER", words.log_buffer()),
            ("LOG_RECORDING", words.log_recording()),
            ("LOG_RECORDING_WHY", words.log_recording_why()),
            ("LOG_SEARCH", words.log_search()),
            ("LOG_SEARCH_SCOPE", words.log_search_scope()),
            ("LOG_TARGET", words.log_target()),
            ("LOG_TARGET_ALL", words.log_target_all()),
            ("LOG_FOLLOW_WHY", words.log_follow_why()),
            ("LOG_STRIP_FOLLOW_WHY", words.log_strip_follow_why()),
            ("LOG_COPY", words.log_copy()),
            ("LOG_COPY_LINE", words.log_copy_line()),
            ("LOG_PICK", words.log_pick()),
            ("LOG_NONE_MATCH", words.log_none_match()),
            ("LOG_TIME", words.log_time()),
            ("LOG_LEVEL_COLUMN", words.log_level_column()),
            ("LOG_CODE", words.log_code()),
            ("LOG_MESSAGE", words.log_message()),
            ("LOG_FIELD_VALUES", words.log_field_values()),
            ("LOG_ALSO_EVENT", words.log_also_event()),
            ("LOG_BUFFER_SAYS", words.log_buffer_says()),
        ]
    }

    #[test]
    fn the_log_page_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in log_page_texts(&*speech) {
                table.holds(name, text);
            }
        }
        // `log_lines_of`: held alone where everything is listed.
        let de = german();
        assert_eq!(de.log_lines_of(11, 11), "11 Zeilen");
        assert_eq!(de.log_lines_of(1, 11), "1 von 11 Zeilen");
        assert_eq!(de.log_lines_of(1, 1), "1 Zeile");
        assert_eq!(de.log_lines_of(0, 1), "0 von 1 Zeile");
        let en = english();
        assert_eq!(en.log_lines_of(1, 1), "1 line");
        assert_eq!(en.log_lines_of(3, 11), "3 of 11 lines");
        assert_eq!(en.log_lines_of(0, 1), "0 of 1 line");
    }

    /// The constants of the settings page's first part.
    fn settings_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("SETTINGS_LEDE", words.settings_lede()),
            ("SETTINGS_SERVICE_MOVED", words.settings_service_moved()),
            ("APPEARANCE_SECTION", words.appearance_section()),
            ("APPEARANCE_THEME", words.appearance_theme()),
            ("APPEARANCE_THEME_WHY", words.appearance_theme_why()),
            ("APPEARANCE_LANGUAGE", words.appearance_language()),
            ("APPEARANCE_LANGUAGE_WHY", words.appearance_language_why()),
            ("APPEARANCE_UNIT", words.appearance_unit()),
            ("APPEARANCE_UNIT_WHY", words.appearance_unit_why()),
            ("APPEARANCE_ZOOM_WHY", words.appearance_zoom_why()),
            ("DISPLAY_NOT_CHANGED", words.display_not_changed()),
            ("DISPLAY_NOT_CHANGED_HINT", words.display_not_changed_hint()),
            ("AUTOSTART", words.autostart()),
            ("AUTOSTART_HINT", words.autostart_hint()),
            ("AUTOSTART_NOT_READ", words.autostart_not_read()),
            ("AUTOSTART_NOT_CHANGED", words.autostart_not_changed()),
            ("NOTIFY_SECTION", words.notify_section()),
            ("NOTIFY_WINDOWS", words.notify_windows()),
            ("NOTIFY_EMERGENCY", words.notify_emergency()),
            ("NOTIFY_EMERGENCY_HINT", words.notify_emergency_hint()),
            ("NOTIFY_SERVICE_LOST", words.notify_service_lost()),
            ("NOTIFY_SERVICE_LOST_HINT", words.notify_service_lost_hint()),
            ("NOTIFY_NOT_READ", words.notify_not_read()),
            ("NOTIFY_NOT_CHANGED", words.notify_not_changed()),
            ("NOTIFY_NOT_CHANGED_HINT", words.notify_not_changed_hint()),
            ("RULE_WHAT", words.rule_what()),
            ("RULE_THRESHOLDS", words.rule_thresholds()),
            ("RULE_AUTOMATIC", words.rule_automatic()),
            ("RULE_OWN", words.rule_own()),
            ("RULE_BY_ITSELF_IN_FORCE", words.rule_by_itself_in_force()),
            ("RULE_OLDER_SERVICE", words.rule_older_service()),
            ("RULE_NOTHING_TO_SET", words.rule_nothing_to_set()),
            ("RULE_HOLD", words.rule_hold()),
            ("RULE_BELOW_ENTER", words.rule_below_enter()),
            ("RULE_SAVE", words.rule_save()),
            ("RULE_NOT_CHANGED", words.rule_not_changed()),
            ("RULE_INCOMPLETE", words.rule_incomplete()),
            ("RULE_STORED_NOT_REPORTED", words.rule_stored_not_reported()),
            ("SAVING", words.saving()),
            ("OPERATORS", words.operators()),
            ("OPERATORS_WHAT", words.operators_what()),
            ("OPERATORS_WHEN", words.operators_when()),
            ("OPERATORS_NONE", words.operators_none()),
            ("OPERATORS_WITHHELD", words.operators_withheld()),
            ("OPERATOR_UNKNOWN", words.operator_unknown()),
            ("OPERATOR_EVERYONE", words.operator_everyone()),
            ("OPERATOR_REMOVE", words.operator_remove()),
            ("OPERATOR_FIELD", words.operator_field()),
            ("OPERATOR_FIELD_HINT", words.operator_field_hint()),
            ("OPERATOR_ADD", words.operator_add()),
            ("OPERATOR_LOOKING", words.operator_looking()),
            ("OPERATOR_LOOKUP_FAILED", words.operator_lookup_failed()),
            ("OPERATORS_NOT_CHANGED", words.operators_not_changed()),
            ("WAITING_FOR_CHOICE", words.waiting_for_choice()),
            ("TRANSFER_BUSY", words.transfer_busy()),
        ]
    }

    /// The settings page's texts as they are written: every constant as the
    /// table of texts holds it - those built round `MANAGE_HOW` by the
    /// sentence they come to -, and the sentences of the functions.
    #[test]
    fn the_settings_page_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in settings_texts(&*speech) {
                table.holds(name, text);
            }
            table.holds("CONFIG_SEALED_WHY", speech.config_sealed_why());
            assert_eq!(
                speech.rule_refusal("config_sealed"),
                speech.config_sealed_why()
            );
        }
        let de = german();
        let manage_how = "Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu.";
        assert_eq!(
            de.needs_manage_rule(),
            format!("Zum Ändern der Notfallregel fehlt das Recht „Verwalten“. {manage_how}")
        );
        assert_eq!(
            de.needs_manage_operators(),
            format!(
                "Zum Ändern der freigegebenen Konten fehlt das Recht „Verwalten“. {manage_how}"
            )
        );
        assert_eq!(de.theme_name("system"), "System");
        assert_eq!(de.theme_name("dark"), "Dunkel");
        assert_eq!(de.language_name("en"), "English");
        assert_eq!(de.language_name("fr"), "fr");
        assert_eq!(de.temperature_unit_name(Unit::Fahrenheit), "°F");
        assert_eq!(
            de.autostart_problem("timeout"),
            "Der Eintrag ließ sich nicht ändern. Der Schalter zeigt, was in der Registrierung steht."
        );
        assert_eq!(
            de.rule_by_itself(105.0, 10.0, 95.0),
            "Von selbst übernimmt die Regel auf diesem Rechner ab 105 °C nach 10 s und lässt unter 95 °C wieder los."
        );
        assert_eq!(
            de.rule_by_itself(105.0, 0.0, 95.0),
            "Von selbst übernimmt die Regel auf diesem Rechner ab 105 °C sofort und lässt unter 95 °C wieder los."
        );
        assert_eq!(
            de.rule_own_in_force(98.0, 20.0, 86.0),
            "Zurzeit gelten stattdessen eigene Werte: Übernahme ab 98 °C nach 20 s, zurück unter 86 °C."
        );
        assert_eq!(
            de.rule_in_force(92.0, 10.0, 82.0),
            "Es gilt: Übernahme ab 92 °C nach 10 s, zurück unter 82 °C."
        );
        assert_eq!(
            de.rule_hold_hint(60.0),
            "So lange muss der Prozessor den Eintritt halten, bevor die Regel übernimmt. Erlaubt sind 0 bis 60 s."
        );
        assert_eq!(
            de.rule_exits_below(95.0),
            "unter dem Eintritt, also unter 95 °C"
        );
        assert_eq!(
            de.rule_stored(true),
            "Eigene Werte für die Notfallregel gespeichert."
        );
        assert_eq!(de.rule_refusal("unauthorized"), de.needs_manage_rule());
        assert_eq!(de.rule_refusal("timeout"), de.save_problem("timeout"));
        assert_eq!(
            de.operator_remove_named(r"PC\Bediener"),
            r"PC\Bediener entfernen"
        );
        assert_eq!(de.operator_removed("X"), "„X“ nicht mehr freigegeben.");
        assert_eq!(
            de.operators_refusal("validation_failed"),
            "Der Dienst hat die Liste abgelehnt."
        );
        let en = english();
        assert_eq!(
            en.rule_own_in_force(98.0, 20.0, 86.0),
            "At the moment own values apply instead: takes over at 98 °C after 20 s, hands back below 86 °C."
        );
        assert_eq!(
            en.rule_in_force(92.0, 0.0, 82.0),
            "In force: takes over at 92 °C immediately, hands back below 82 °C."
        );
        assert_eq!(
            en.rule_set_refused(60.0, 110.0),
            "The configuration holds own values this computer cannot follow: the entry is not between 60 and 110 °C. So the rule runs by itself."
        );
        assert_eq!(en.operator_remove_named("X"), "Remove X");
        assert_eq!(en.operator_already("X"), "“X” is approved already.");
        assert_eq!(
            en.rule_stored(false),
            "The emergency rule decides automatically again."
        );
    }

    /// The texts of the settings page's second part as constants, by the
    /// name each catalogue declares them under.
    fn settings_second_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("PROGRAMS", words.programs()),
            ("PROGRAMS_WHAT", words.programs_what()),
            ("EXTERNAL_PROGRAMS_NONE", words.external_programs_none()),
            ("PROGRAM_WAITING", words.program_waiting()),
            ("ANOTHER_ACCOUNT", words.another_account()),
            ("PROGRAM_ASKS_MORE", words.program_asks_more()),
            ("PROGRAM_ALLOW", words.program_allow()),
            ("PROGRAM_DECLINE", words.program_decline()),
            ("PROGRAM_REVOKE", words.program_revoke()),
            ("PROGRAMS_NOT_CHANGED", words.programs_not_changed()),
            ("EMBEDDED_CONTROLLER", words.embedded_controller()),
            ("EC_SWITCH", words.ec_switch()),
            ("EC_WHAT", words.ec_what()),
            ("EC_RISK", words.ec_risk()),
            ("AF_HEADING", words.af_heading()),
            ("AF_SWITCH", words.af_switch()),
            ("AF_WHAT", words.af_what()),
            ("AF_RISK", words.af_risk()),
            ("SMU_HEADING", words.smu_heading()),
            ("SMU_SWITCH", words.smu_switch()),
            ("SMU_WHAT", words.smu_what()),
            ("SMU_RISK", words.smu_risk()),
            ("BACKUP_SECTION", words.backup_section()),
            ("EXPORT_LABEL", words.export_label()),
            ("EXPORT_WHY", words.export_why()),
            ("EXPORT_BUTTON", words.export_button()),
            ("IMPORT_LABEL", words.import_label()),
            ("IMPORT_WHY", words.import_why()),
            ("IMPORT_BUTTON", words.import_button()),
            ("BACKUPS_EARLIER", words.backups_earlier()),
            ("BACKUPS_EARLIER_WHY", words.backups_earlier_why()),
            ("BACKUPS_EARLIER_BUTTON", words.backups_earlier_button()),
            ("BACKUPS_NEEDS_SERVICE", words.backups_needs_service()),
            ("EXPORT_NEEDS_SERVICE", words.export_needs_service()),
            ("IMPORT_NEEDS_SERVICE", words.import_needs_service()),
            ("REPORT_SECTION", words.report_section()),
            ("REPORT_LABEL", words.report_label()),
            ("REPORT_WHY", words.report_why()),
            ("REPORT_BUTTON", words.report_button()),
            ("REPORT_HARMLESS", words.report_harmless()),
            ("REPORT_RUNNING", words.report_running()),
            ("REPORT_HEADING", words.report_heading()),
            ("REPORT_PRIVACY", words.report_privacy()),
            ("REPORT_SAVE", words.report_save()),
            ("REPORT_CLOSE", words.report_close()),
            ("REPORT_SAVED", words.report_saved()),
            ("REPORT_NEEDS_SERVICE", words.report_needs_service()),
            ("REPORT_FAILED", words.report_failed()),
            ("BUNDLE_LABEL", words.bundle_label()),
            ("BUNDLE_WHY", words.bundle_why()),
            ("BUNDLE_BUTTON", words.bundle_button()),
            ("BUNDLE_RUNNING", words.bundle_running()),
            ("BUNDLE_HEADING", words.bundle_heading()),
            ("BUNDLE_PRIVACY", words.bundle_privacy()),
            ("BUNDLE_SAVED", words.bundle_saved()),
            ("BUNDLE_FAILED", words.bundle_failed()),
            ("BUNDLE_NOT_SAVED", words.bundle_not_saved()),
            ("DETAILED_LABEL", words.detailed_label()),
            ("DETAILED_WHY", words.detailed_why()),
            ("DETAILED_TICKS", words.detailed_ticks()),
            ("DETAILED_LOAD", words.detailed_load()),
            ("DETAILED_LOAD_RISK", words.detailed_load_risk()),
            ("DETAILED_FIRMWARE", words.detailed_firmware()),
            ("DETAILED_FIRMWARE_RISK", words.detailed_firmware_risk()),
            ("DETAILED_REGISTERS", words.detailed_registers()),
            ("DETAILED_REGISTERS_RISK", words.detailed_registers_risk()),
            ("DETAILED_BUTTON", words.detailed_button()),
            ("DETAILED_RUNNING", words.detailed_running()),
            ("DETAILED_HEADING", words.detailed_heading()),
            ("DETAILED_PRIVACY", words.detailed_privacy()),
            ("DETAILED_SAVED", words.detailed_saved()),
            ("DETAILED_NOT_SAVED", words.detailed_not_saved()),
            ("DETAILED_FAILED", words.detailed_failed()),
            ("DETAILED_READY", words.detailed_ready()),
            ("DETAILED_READY_HINT", words.detailed_ready_hint()),
            ("DETAILED_SHOW", words.detailed_show()),
        ]
    }

    /// The settings page's second part as it is written: every constant as
    /// the table of texts holds it, the sentences built round `MANAGE_HOW`
    /// and `OPERATE_HOW` held whole, and the sentences of the functions.
    #[test]
    fn the_settings_second_part_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in settings_second_texts(&*speech) {
                table.holds(name, text);
            }
            // The sentences round the way to "Verwalten", and the one round
            // the way to "Bedienen".
            for (name, said) in [
                ("NEEDS_MANAGE_EC", speech.needs_manage_ec()),
                ("NEEDS_MANAGE_SMU", speech.needs_manage_smu()),
                ("NEEDS_MANAGE_AF", speech.needs_manage_af()),
                ("NEEDS_MANAGE_BACKUPS", speech.needs_manage_backups()),
                ("NEEDS_OPERATE_PROGRAMS", speech.needs_operate_programs()),
            ] {
                table.holds(name, said);
            }
        }
        let de = german();
        let en = english();
        assert_eq!(de.program_sensor("Pumpe", "speed"), "Pumpe (Drehzahl)");
        assert_eq!(en.program_sensor("Pump", "speed"), "Pump (speed)");
        assert_eq!(de.program_allow_named("X"), "„X“ zulassen");
        assert_eq!(de.program_decline_named("X"), "„X“ ablehnen");
        assert_eq!(de.program_revoke_named("X"), "„X“ zurücknehmen");
        assert_eq!(en.program_revoke_named("X"), "Take back “X”");
        assert_eq!(
            de.program_validity(30),
            "Ein Wert gilt 30 s, danach zeigt der Sensor keinen."
        );
        assert_eq!(de.program_declined("X"), "„X“ abgelehnt.");
        assert_eq!(
            de.program_no_longer_asks("X"),
            "„X“ fragt nicht mehr an – geändert wurde nichts."
        );
        assert_eq!(
            en.program_no_longer_asks("X"),
            "“X” no longer asks – nothing was changed."
        );
        assert_eq!(
            de.programs_refusal("unauthorized"),
            de.needs_operate_programs()
        );
        assert_eq!(
            de.ec_changed(false),
            "HardwareCockpit spricht den Embedded Controller nicht mehr an."
        );
        assert_eq!(de.ec_state("frozen", None), "frozen");
        assert_eq!(
            de.af_state("no_interface", Some("access_denied"), false),
            "Die Schnittstelle der Firmware ließ sich nicht öffnen: Windows hat den Zugriff verweigert."
        );
        assert_eq!(
            de.smu_version(0x0038_0805),
            "Version der Tabelle: 0x00380805"
        );
        assert_eq!(en.smu_version(0x0038_0805), "Table version: 0x00380805");
        assert_eq!(de.exported_to(r"C:\a.txt"), r"Gespeichert unter C:\a.txt");
        assert_eq!(de.report_problem("forbidden"), de.report_needs_operate());
        assert_eq!(
            de.bundle_problem("write_failed"),
            de.report_problem("write_failed")
        );
        assert_eq!(en.detailed_progress(65.0, 120), "1:05 of about 2:00");
        assert_eq!(
            en.detailed_problem("failed", Some(0), false),
            "The run ended with code 0 and without a report."
        );
        // A report whose folder leads elsewhere through a link has words of
        // its own in both languages, naming the way out.
        let misplaced = Some(i64::from(hwcockpit_ipc::report_exit::MISPLACED));
        for words in [&de, &en] {
            let said = words.detailed_problem("failed", misplaced, false);
            assert!(said.contains("hwcockpit-cli report --detailed"), "{said}");
            assert_ne!(said, words.detailed_problem("failed", Some(1), false));
        }
        assert!(
            de.detailed_problem("failed", misplaced, false)
                .contains("Verknüpfung")
        );
        assert!(
            en.detailed_problem("failed", misplaced, false)
                .contains("link")
        );
    }

    /// The info page's texts as constants, by the name each catalogue
    /// declares them under.
    fn info_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("INFO_LEDE", words.info_lede()),
            ("INFO_NOTICE", words.info_notice()),
            ("INFO_PRIVACY", words.info_privacy()),
            ("INFO_VERDICT_GOOD", words.info_verdict_good()),
            ("INFO_VERDICT_GOOD_WHY", words.info_verdict_good_why()),
            ("INFO_VERDICT_APART", words.info_verdict_apart()),
            ("INFO_VERDICT_UNKNOWN", words.info_verdict_unknown()),
            ("INFO_REPORT_COPY", words.info_report_copy()),
            ("INFO_API", words.info_api()),
            ("INFO_API_LEDE", words.info_api_lede()),
            ("INFO_API_PIPE", words.info_api_pipe()),
            ("INFO_API_PROTOCOL", words.info_api_protocol()),
            ("INFO_API_DOCS", words.info_api_docs()),
            ("INFO_API_HELD", words.info_api_held()),
            ("INFO_API_NOT_HELD", words.info_api_not_held()),
            ("INFO_API_ON_REQUEST", words.info_api_on_request()),
            ("INFO_API_OTHERS_TOPIC", words.info_api_others_topic()),
            ("INFO_API_OTHERS", words.info_api_others()),
            ("INFO_WINDOW", words.info_window()),
            ("INFO_SERVICE", words.info_service()),
            ("INFO_PROTOCOL", words.info_protocol()),
            ("INFO_APART", words.info_apart()),
            ("INFO_COMMIT", words.info_commit()),
            ("INFO_DIRTY", words.info_dirty()),
            ("INFO_NO_COMMIT", words.info_no_commit()),
            ("INFO_PARTS", words.info_parts()),
            ("INFO_PART", words.info_part()),
            ("INFO_VERSION", words.info_version()),
            ("INFO_COMMITTED", words.info_committed()),
            ("INFO_CHECK", words.info_check()),
            ("INFO_CLI", words.info_cli()),
            ("INFO_NOT_CONNECTED", words.info_not_connected()),
            ("INFO_BUILD_UNSAID", words.info_build_unsaid()),
            ("INFO_CLI_UNSAID_WHY", words.info_cli_unsaid_why()),
            ("INFO_WINDOW_DIRTY", words.info_window_dirty()),
            ("INFO_WINDOW_UNNAMED", words.info_window_unnamed()),
            ("INFO_PROTOCOL_SAME", words.info_protocol_same()),
            ("INFO_PROTOCOL_APART", words.info_protocol_apart()),
            ("INFO_DRIVER_ROW", words.info_driver_row()),
            ("INFO_DRIVER_USABLE", words.info_driver_usable()),
            ("INFO_DRIVER_UNUSABLE", words.info_driver_unusable()),
            ("INFO_DRIVER_LEDE", words.info_driver_lede()),
            ("INFO_DRIVER_NONE", words.info_driver_none()),
            ("INFO_LIBRARY", words.info_library()),
            ("INFO_SCHEMA", words.info_schema()),
            ("INFO_EMBEDDED", words.info_embedded()),
            ("INFO_REPLACED", words.info_replaced()),
            ("INFO_REPLACED_WHY", words.info_replaced_why()),
            ("INFO_MEMORY", words.info_memory()),
            ("INFO_MEMORY_LEDE", words.info_memory_lede()),
            ("INFO_MEMORY_CLI", words.info_memory_cli()),
            ("INFO_MEMORY_DRIVER", words.info_memory_driver()),
            (
                "INFO_MEMORY_SERVICE_UNSAID",
                words.info_memory_service_unsaid(),
            ),
            ("INFO_PLACES", words.info_places()),
            ("INFO_PLACES_WHY", words.info_places_why()),
            ("INFO_CONFIG_FILE", words.info_config_file()),
            ("INFO_LOG_FOLDER", words.info_log_folder()),
            ("INFO_UI_FILE", words.info_ui_file()),
            ("INFO_DOCS", words.info_docs()),
            ("INFO_DOCS_WHERE", words.info_docs_where()),
            ("INFO_DOCS_ONLINE", words.info_docs_online()),
            ("INFO_WINDOWS", words.info_windows()),
            ("INFO_WINDOWS_VERSION", words.info_windows_version()),
            ("INFO_WINDOWS_FIRMWARE", words.info_windows_firmware()),
            ("INFO_WINDOWS_SECURE_BOOT", words.info_windows_secure_boot()),
            ("INFO_WINDOWS_INTEGRITY", words.info_windows_integrity()),
            ("INFO_WINDOWS_BLOCKLIST", words.info_windows_blocklist()),
            ("INFO_WINDOWS_UP", words.info_windows_up()),
            ("INFO_WINDOWS_COPY", words.info_windows_copy()),
            ("INFO_WINDOWS_NONE", words.info_windows_none()),
            ("INFO_LICENCES", words.info_licences()),
            ("INFO_OWN_LICENCE", words.info_own_licence()),
            ("INFO_NOTICES_LEDE", words.info_notices_lede()),
            ("INFO_PACKAGES", words.info_packages()),
            ("INFO_TEXTS_LOCAL", words.info_texts_local()),
        ]
    }

    /// The info page's texts as they are written: every constant as the
    /// table of texts holds it, the rights' sentences and the posts of the
    /// licences, and the sentences of the functions.
    #[test]
    fn the_info_page_texts_are_as_written() {
        use crate::builds::{Compared, Why};

        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in info_texts(&*speech) {
                table.holds(name, text);
            }
            for right in [Right::Read, Right::Operate, Right::Manage] {
                table.holds(
                    &format!("info_right_note({right:?})"),
                    speech.info_right_note(right),
                );
            }
            let notices = speech.info_notices();
            table.holds("info_notices().len()", &notices.len().to_string());
            for (index, notice) in notices.iter().enumerate() {
                for (key, value) in [
                    ("name", notice.name),
                    ("kind", notice.kind),
                    ("licence", notice.licence),
                    ("note", notice.note),
                ] {
                    table.holds(&format!("info_notices()[{index}].{key}"), value);
                }
            }
        }
        let de = german();
        let en = english();
        assert_eq!(
            de.info_compared(Compared::Same),
            "derselbe Build wie das Fenster"
        );
        assert_eq!(
            de.info_compared(Compared::Unknown(Why::SameDay)),
            "anderer Build als das Fenster"
        );
        assert_eq!(
            de.info_compared(Compared::Unknown(Why::Dirty)),
            "nicht vergleichbar"
        );
        assert_eq!(
            en.info_compared(Compared::Unknown(Why::Undated)),
            "a different build from the window"
        );
        assert_eq!(de.info_module("IntelMSR"), "Modul IntelMSR");
        assert_eq!(en.info_module("IntelMSR"), "Module IntelMSR");
        assert_eq!(
            de.info_memory_why(Some("gone")),
            "Der Prozess war beendet, bevor er gefragt werden konnte."
        );
        assert_eq!(
            de.info_memory_why(Some("not_found")),
            de.info_memory_why(None)
        );
        assert_eq!(de.windows_switch(None), "keine Angabe");
        assert_eq!(en.windows_switch(Some(true)), "on");
        assert_eq!(de.windows_firmware("bios"), "BIOS");
        assert_eq!(en.windows_firmware("x"), "unknown");
        assert_eq!(de.windows_up(3 * 86_400 + 4 * 3600), "3 T 4 h");
        assert_eq!(en.windows_up(3 * 86_400 + 4 * 3600), "3 d 4 h");
        assert_eq!(de.windows_up(3600), de.duration(3600));
        assert_eq!(de.value_missing(), "fehlt");
    }

    /// The setup's texts.
    #[expect(clippy::too_many_lines, reason = "one line for each text")]
    fn setup_texts(words: &dyn Words) -> Vec<(&'static str, &'static str)> {
        vec![
            ("SETUP_TITLE", words.setup_title()),
            ("NOTICE_TITLE", words.notice_title()),
            ("NOTICE_UNDERSTOOD", words.notice_understood()),
            ("STEP_DONE", words.step_done()),
            ("STEP_CURRENT", words.step_current()),
            ("STEP_TODO", words.step_todo()),
            ("RUN_SETUP", words.run_setup()),
            ("RUN_SETUP_WHY", words.run_setup_why()),
            ("BACK", words.back()),
            ("NEXT", words.next()),
            ("SETUP_LATER", words.setup_later()),
            ("HARDWARE_TITLE", words.hardware_title()),
            ("HARDWARE_LEDE", words.hardware_lede()),
            ("HARDWARE_FOOT", words.hardware_foot()),
            ("SETUP_BLOCKED", words.setup_blocked()),
            ("FOUND", words.found()),
            ("FOUND_READ_ONLY", words.found_read_only()),
            ("NOT_FOUND", words.not_found()),
            ("NOTHING_MISSING", words.nothing_missing()),
            ("DRIVER_WHY", words.driver_why()),
            ("CHIP_READ_WRITE", words.chip_read_write()),
            ("CHIP_READ_ONLY", words.chip_read_only()),
            ("SIMULATOR_WHY", words.simulator_why()),
            ("READ_ONLY_PORT_WHY", words.read_only_port_why()),
            ("SETUP_CALIBRATE_LEDE", words.setup_calibrate_lede()),
            ("SETUP_LOUD", words.setup_loud()),
            ("CALIBRATE_SAFE", words.calibrate_safe()),
            ("STOP_MEASURING", words.stop_measuring()),
            ("NO_TACHOMETER", words.no_tachometer()),
            ("PORT", words.port()),
            ("ROLE", words.role()),
            ("MEASURED_BY", words.measured_by()),
            ("STARTS_FROM", words.starts_from()),
            ("STOPS_FROM", words.stops_from()),
            ("CHARACTERISTIC", words.characteristic()),
            ("PORT_WAITING", words.port_waiting()),
            ("PORT_MEASURING", words.port_measuring()),
            ("PORT_MEASURED", words.port_measured()),
            ("PORT_SKIPPED", words.port_skipped()),
            ("PORT_FAILED", words.port_failed()),
            ("PORT_PUMP", words.port_pump()),
            ("PORT_CARD", words.port_card()),
            ("CHOOSE_TACHOMETER", words.choose_tachometer()),
            ("PAIRED", words.paired()),
            ("SUGGESTED", words.suggested()),
            ("SUGGESTED_BY_DEVICE", words.suggested_by_device()),
            ("IDENTIFIED", words.identified()),
            ("MEASURE_AGAIN", words.measure_again()),
            ("INCLUDE", words.include()),
            ("INCLUDE_PUMP", words.include_pump()),
            ("SKIP", words.skip()),
            ("CALIBRATION_STARTING", words.calibration_starting()),
            ("FAILED_WHY", words.failed_why()),
            ("NO_TACHOMETER_CHOSEN", words.no_tachometer_chosen()),
            ("PUMP_RULED_OUT_WHY", words.pump_ruled_out_why()),
            ("PUMP_RULED_OUT_CONFIRM", words.pump_ruled_out_confirm()),
            ("NEEDS_MANAGE_NO_PUMP", words.needs_manage_no_pump()),
            ("NEEDS_MANAGE_CONSENT", words.needs_manage_consent()),
            ("NEEDS_MANAGE_PROOF", words.needs_manage_proof()),
            ("ROLE_WHY", words.role_why()),
            ("NEEDS_MANAGE_PUMP_ROLE", words.needs_manage_pump_role()),
            ("WHICH_FAN", words.which_fan()),
            ("FAN_NAME", words.fan_name()),
            ("NAMES_LATER", words.names_later()),
            ("SPIN_AGAIN", words.spin_again()),
            ("SPIN_AGAIN_WHY", words.spin_again_why()),
            ("CALIBRATION_PLOT", words.calibration_plot()),
            ("MEASURE_ALL", words.measure_all()),
            ("STEP2_HINT", words.step2_hint()),
            ("SKIPPED_WHY", words.skipped_why()),
            ("PRESET_TITLE", words.preset_title()),
            ("PRESET_LEDE", words.preset_lede()),
            ("RECOMMENDED_TAG", words.recommended_tag()),
            ("NO_TEMPERATURE", words.no_temperature()),
            ("PRESET_FOLLOWS", words.preset_follows()),
            ("PRESET_FOLLOWS_WHY", words.preset_follows_why()),
            ("CASE_FOLLOWS", words.case_follows()),
            ("CASE_FOLLOWS_WHY", words.case_follows_why()),
            ("PUMP_CURVE", words.pump_curve()),
            ("PUMP_CURVE_WHY", words.pump_curve_why()),
            ("PRESET_FLOOR", words.preset_floor()),
            ("PRESET_PROFILES", words.preset_profiles()),
            ("PRESET_FALL_SHARED", words.preset_fall_shared()),
            ("WITHOUT_PRESET", words.without_preset()),
            ("WITHOUT_PRESET_WHY", words.without_preset_why()),
            ("PRESET_APPLY", words.preset_apply()),
            ("DONE_TITLE", words.done_title()),
            ("DONE_TITLE_HELD", words.done_title_held()),
            ("DONE_TITLE_WAITING", words.done_title_waiting()),
            ("DONE_LEDE", words.done_lede()),
            ("DONE_LEDE_HELD", words.done_lede_held()),
            ("DONE_LEDE_WAITING", words.done_lede_waiting()),
            ("SET_UP", words.set_up()),
            ("CARD_PORT_KEPT", words.card_port_kept()),
            ("PUMPS_RUN_WHY", words.pumps_run_why()),
            ("CALIBRATED_FANS_WHY", words.calibrated_fans_why()),
            ("HANDBACK_TITLE", words.handback_title()),
            ("HANDBACK_WHY", words.handback_why()),
            ("KEEP_IT", words.keep_it()),
            ("AUTOSTART_WHERE", words.autostart_where()),
            ("SETUP_AGAIN", words.setup_again()),
            ("NEXT_STOP", words.next_stop()),
            ("FINISH", words.finish()),
            ("PASS_DOWN", words.pass_down()),
            ("PASS_UP", words.pass_up()),
            ("MEASURED_TABLE", words.measured_table()),
            ("OUTPUT", words.output_duty()),
        ]
    }

    /// Every text of the setup is the catalogue's, in both languages, and
    /// the sentences of the functions say what the table of texts holds.
    #[test]
    fn the_setup_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in setup_texts(&*speech) {
                table.holds(name, text);
            }
            table.holds("setup_steps()", &speech.setup_steps().join(" | "));
            table.holds(
                "notice_paragraphs()",
                &speech.notice_paragraphs().join(" | "),
            );
        }
        let de = german();
        let en = english();
        assert_eq!(de.setup_step_of(2, 4), "Ersteinrichtung, Schritt 2 von 4");
        assert_eq!(en.setup_step_of(2, 4), "First-run setup, step 2 of 4");
        assert_eq!(
            de.found_totals(1, 2),
            "Gefunden wurden 1 Sensor, 2 Ausgänge."
        );
        assert_eq!(en.found_totals(5, 1), "Found: 5 sensors, 1 output.");
        assert_eq!(de.port_of(1, 3), "Ausgang 1 von 3");
        assert_eq!(
            de.measuring_at(40.0, Some(712.4)),
            "Misst gerade bei 40 % · 712 rpm"
        );
        assert_eq!(en.measuring_at(40.0, None), "Measuring at 40 % · –");
        assert!(
            de.which_fan_why("Fan 1", true)
                .starts_with("Gerade läuft Fan 1.")
        );
        assert!(
            en.which_fan_why("Fan 1", false)
                .starts_with("Fan 1 was running just now.")
        );
        assert_eq!(
            de.preset_cards_show("cpu", &["case"]),
            "Die Karten zeigen die Kurve für CPU. Gehäuse bekommt eine eigene, nach derselben Voreinstellung."
        );
        assert_eq!(
            de.preset_follows_beside_case(&["cpu", "case", "pump"]),
            "CPU und Pumpe richten sich nach"
        );
        assert_eq!(
            en.preset_follows_beside_case(&["cpu", "case"]),
            "CPU follows"
        );
        assert_eq!(
            de.regulated_ports(2, 5),
            "2 von 5 Ausgängen werden geregelt"
        );
        assert_eq!(de.regulated_ports(1, 5), "1 von 5 Ausgängen wird geregelt");
        assert_eq!(de.regulated_ports(1, 1), "1 von 1 Ausgang wird geregelt");
        assert_eq!(de.regulated_ports(0, 1), "0 von 1 Ausgang werden geregelt");
        assert_eq!(en.regulated_ports(1, 1), "1 of 1 output controlled");
        assert_eq!(
            de.curves_created(&["cpu", "case"], "Package", "SYSTIN"),
            "6 Kurven angelegt, je Voreinstellung eine für CPU und Gehäuse. Die für CPU richten sich nach Package, die für Gehäuse nach SYSTIN."
        );
        assert_eq!(
            en.curves_created(&["cpu"], "Package", "SYSTIN"),
            "Three curves created, one each for “Quiet”, “Balanced” and “Performance”. All of them follow Package."
        );
        assert_eq!(de.pumps_run(2, false), "2 Pumpen laufen fest auf 100 %");
        assert_eq!(
            en.pumps_run(1, true),
            "The pump follows the temperature, never below 60 %"
        );
        assert_eq!(de.profile_active("Leise"), "Profil „Leise“ ist aktiv");
        assert_eq!(en.calibrated_fans(1), "1 fan calibrated");
        assert_eq!(de.done_holding("x"), "Der Dienst meldet: x.");
        assert_eq!(de.device_offers(1, 1), "1 Sensor, 1 Ausgang");
        assert_eq!(
            (de.step_done(), de.step_current(), de.step_todo()),
            ("abgeschlossen", "aktueller Schritt", "noch offen")
        );
        assert!(
            de.preset_character("leise")
                .starts_with("Lüfter laufen träge an")
        );
        assert_eq!(en.preset_character("other"), "");
    }

    /// The words of the frame's dialogs, held against the table of texts:
    /// the constants as they stand there, the sentences built round other
    /// words by what they say.
    #[test]
    fn the_dialogs_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("RELEASE_ALL_WHY_PALETTE", speech.release_all_why_palette()),
                ("RELEASED_ALL", speech.released_all()),
                ("RELEASED_ALL_WHY", speech.released_all_why()),
                ("RELEASE_NOT_DONE", speech.release_not_done()),
                (
                    "SERVICE_STOP_WHY_PALETTE",
                    speech.service_stop_why_palette(),
                ),
                ("SERVICE_STOP_TITLE", speech.service_stop_title()),
                ("SERVICE_STOP_WHAT", speech.service_stop_what()),
                (
                    "SERVICE_STOP_WHAT_MEASURING",
                    speech.service_stop_what_measuring(),
                ),
                ("SERVICE_STOP_DO", speech.service_stop_do()),
                ("SERVICE_STOP_PARTING", speech.service_stop_parting()),
                (
                    "SERVICE_STOP_STILL_CONNECTED",
                    speech.service_stop_still_connected(),
                ),
                ("SERVICE_RESTART_TITLE", speech.service_restart_title()),
                ("SERVICE_RESTART_WHAT", speech.service_restart_what()),
                (
                    "SERVICE_RESTART_WHAT_MEASURING",
                    speech.service_restart_what_measuring(),
                ),
                ("SERVICE_RESTART_AFTER", speech.service_restart_after()),
                (
                    "SERVICE_RESTART_AFTER_MEASURING",
                    speech.service_restart_after_measuring(),
                ),
                ("SERVICE_RESTART_DO", speech.service_restart_do()),
                ("SERVICE_DISABLE_TITLE", speech.service_disable_title()),
                ("SERVICE_DISABLE_WHAT", speech.service_disable_what()),
                ("SERVICE_DISABLE_RUNS_ON", speech.service_disable_runs_on()),
                ("SERVICE_DISABLE_BACK", speech.service_disable_back()),
                ("SERVICE_DISABLE_DO", speech.service_disable_do()),
                ("PROGRAM_ASKS_TITLE", speech.program_asks_title()),
                ("PROGRAM_ASKS_WHAT", speech.program_asks_what()),
                ("PROGRAM_ASKS_LATER", speech.program_asks_later()),
            ] {
                table.holds(name, text);
            }
            // The refusals, each code its sentence as the functions return it.
            for code in ["timeout", "elevated_failed", "internal_error"] {
                table.holds(
                    &format!("service_stop_refusal({code})"),
                    &speech.service_stop_refusal(code),
                );
                table.holds(
                    &format!("service_restart_refusal({code})"),
                    &speech.service_restart_refusal(code),
                );
            }
        }
        let de = german();
        let en = english();
        assert_eq!(
            de.service_stop_until(),
            "Das bleibt so, bis der Dienst wieder gestartet wird. Dieses Fenster bietet dafür dann „Dienst starten“ an."
        );
        assert_eq!(
            en.service_stop_not_release(),
            "If only the fans are to go to the BIOS, use “Everything to the BIOS” on the “Outputs” page instead: the service keeps running and keeps measuring."
        );
        assert_eq!(
            de.service_stop_refusal("declined"),
            "Die Nachfrage von Windows wurde abgelehnt. Beendet wurde nichts."
        );
        assert_eq!(
            en.service_restart_refusal("cli_missing"),
            "The service was not restarted. The command line hwcockpit-cli.exe is missing beside the program – the installation is incomplete."
        );
        assert_eq!(
            de.program_asks(
                "Wasser-Brücke",
                r"PC\Wasser",
                &["Pumpe (Drehzahl)".to_owned()]
            ),
            r"Das Programm „Wasser-Brücke“ (Konto PC\Wasser) möchte einen Sensor liefern: Pumpe (Drehzahl). Zulassen?"
        );
        assert_eq!(
            en.program_asks("Water", r"PC\Water", &["a".to_owned(), "b".to_owned()]),
            r"The program “Water” (account PC\Water) wants to deliver 2 sensors: a, b. Allow it?"
        );
        assert_eq!(de.palette_words(Finds::StopService)[0], "stoppen");
        assert_eq!(en.palette_words(Finds::ReleaseAll)[0], "Firmware");
    }

    /// A start, or the one in a restart, turned away by another run of the
    /// service (ADR-0248, decided on 2026-11-15): one reason, said after
    /// each in the words of the command line, against the table of texts -
    /// and with or without the folder of the log alike, which is no help
    /// where the run that ended wrote none.
    #[test]
    fn a_start_turned_away_by_another_run_says_the_command_line_s_words() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            table.holds(
                "service_restart_refusal(service_held)",
                &speech.service_restart_refusal("service_held"),
            );
            table.holds(
                "service_start_refusal(service_held)",
                &speech.service_start_refusal("service_held", true),
            );
            assert_eq!(
                speech.service_start_refusal("service_held", false),
                speech.service_start_refusal("service_held", true),
            );
        }
    }

    /// The texts of the bench's dialogs against the table of texts: the
    /// constants as they stand there, the sentences built round other words
    /// by what they say.
    #[test]
    #[expect(clippy::too_many_lines, reason = "every text of the two dialogs")]
    fn the_bench_dialogs_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("CALIBRATE_TITLE", speech.calibrate_title()),
                ("CALIBRATE_WHAT", speech.calibrate_what()),
                ("CALIBRATE_LOUD", speech.calibrate_loud()),
                ("CALIBRATION_DONE", speech.calibration_done()),
                ("CALIBRATION_DONE_WHY", speech.calibration_done_why()),
                ("CALIBRATION_HANDED_BACK", speech.calibration_handed_back()),
                (
                    "CALIBRATION_LOST_ELSEWHERE",
                    speech.calibration_lost_elsewhere(),
                ),
                ("CALIBRATION_LOST_MINE", speech.calibration_lost_mine()),
                ("CANCEL_MEASURING", speech.cancel_measuring()),
                ("RESULT_START", speech.result_start()),
                ("RESULT_STOP", speech.result_stop()),
                ("RESULT_SPEEDS", speech.result_speeds()),
                ("RESULT_POINTS", speech.result_points()),
                ("RUNNING_ELSEWHERE", speech.running_elsewhere()),
                ("START_MEASURING", speech.start_measuring()),
                ("TACHOMETER_WHY", speech.tachometer_why()),
                ("PASS", speech.pass_head()),
                ("SPEED", speech.speed_head()),
                ("STARTS_AT", speech.starts_at()),
                ("STOPS_AT", speech.stops_at()),
                ("PROOF_WHAT", speech.proof_what()),
                ("PROOF_WHAT_DEVICE", speech.proof_what_device()),
                ("PROOF_LOUD", speech.proof_loud()),
                ("PROOF_TACHOMETER_WHY", speech.proof_tachometer_why()),
                ("START_PROOF", speech.start_proof()),
                ("PROOF_ELSEWHERE", speech.proof_elsewhere()),
                ("PROOF_FAILED", speech.proof_failed()),
                ("PROOF_HANDED_BACK", speech.proof_handed_back()),
                (
                    "PROOF_HANDED_BACK_DEVICE",
                    speech.proof_handed_back_device(),
                ),
                ("PROOF_LOST_ELSEWHERE", speech.proof_lost_elsewhere()),
                ("PROOF_LOST_MINE", speech.proof_lost_mine()),
                ("PROOF_LOST_MINE_DEVICE", speech.proof_lost_mine_device()),
                ("PROOF_PASSED", speech.proof_passed()),
                ("PROOF_PASSED_EVERYBODY", speech.proof_passed_everybody()),
                (
                    "PROOF_PASSED_THIS_DEVICE",
                    speech.proof_passed_this_device(),
                ),
                ("PROOF_PASSED_THIS_MODEL", speech.proof_passed_this_model()),
                ("PROOF_PASSED_WHY", speech.proof_passed_why()),
                ("PROOF_PASSED_WHY_DEVICE", speech.proof_passed_why_device()),
                ("PROOF_SAVE", speech.proof_save()),
                ("PROOF_SAVED", speech.proof_saved()),
                ("PROOF_SAVE_FAILED", speech.proof_save_failed()),
                ("CALIBRATE_WHY_PALETTE", speech.calibrate_why_palette()),
                ("PALETTE_PUMP", speech.palette_pump()),
            ] {
                table.holds(name, text);
            }
            // The parts, the problems and the refusals, each as the
            // function returns it, for a chip's output and a device's.
            for (at, id) in [
                ("chip", Some("lpc/nct6779d/control/0")),
                ("device", Some("hid/kraken-x/0/control/0")),
            ] {
                for part in ["before", "driven", "handing_back", "returning"] {
                    table.holds(
                        &format!("proof_part({part}, {at})"),
                        &speech.proof_part(part, id),
                    );
                }
                for problem in ["did_not_move", "not_as_found", "did_not_return"] {
                    table.holds(
                        &format!("proof_problem({problem}, {at})"),
                        &speech.proof_problem(Some(problem), id),
                    );
                }
                for reason in ["pump_runs_high", "no_chip", "foreign", "not_ready"] {
                    let data = serde_json::json!({ "reason": reason });
                    table.holds(
                        &format!("proof_refused({reason}, {at})"),
                        &speech.proof_refused("unsupported", Some(&data), id),
                    );
                }
            }
        }
        let de = german();
        let en = english();
        assert_eq!(
            de.previous_calibration(30.0, 20.0, 480, 1700),
            "Zuletzt kalibriert: läuft an ab 30 %, bleibt stehen bei 20 %, 480–1700 rpm. Eine neue Messung ersetzt das."
        );
        assert_eq!(en.measured_points(1), "1 measured point");
        assert_eq!(de.measured_points(12), "12 Messpunkte");
        assert_eq!(de.proof_chip("NCT6779D"), "Chip NCT6779D");
        assert_eq!(en.proof_device("NZXT Kraken X"), "Device NZXT Kraken X");
        assert_eq!(
            de.calibrate_control("Gehäuse hinten"),
            "Gehäuse hinten kalibrieren …"
        );
        assert_eq!(en.calibrate_control("Rear"), "Calibrate Rear…");
        assert_eq!(
            de.proof_passed_figures(900.0, 1500.0, 905.0, Some("lpc/x/control/0")),
            "900 → 1.500 U/min, jedes Byte zurück, wieder bei 905 U/min."
        );
        assert_eq!(de.palette_words(Finds::Calibrate)[0], "Kalibrierung");
    }

    /// The button that installs the driver and the band over a configuration
    /// that cannot be read, held against the table of texts as the test
    /// below holds its own.
    #[test]
    fn a_cooler_that_cannot_be_proved_says_so_in_both_languages() {
        let id = Some("gpu/nvidia/0/cooler/0");
        assert_eq!(
            german().writing_mark(Some("unmeasured"), id),
            "Nicht prüfbar"
        );
        assert!(
            german()
                .writing_why(Some("unmeasured"), id)
                .ends_with("HardwareCockpit liest ihn deshalb nur; die Karte regelt ihn selbst.")
        );
        assert_eq!(
            english().writing_mark(Some("unmeasured"), id),
            "Not provable"
        );
        assert!(
            english().writing_why(Some("unmeasured"), id).ends_with(
                "HardwareCockpit therefore only reads it; the card regulates it itself."
            )
        );
    }

    /// ADR-0288: a Kraken X of another firmware than the one the write is
    /// known for, or of none it would say.
    #[test]
    fn a_cooler_of_another_firmware_says_so_in_both_languages() {
        let id = Some("hid/kraken-x/0/control/pump");
        assert_eq!(
            german().writing_mark(Some("firmware"), id),
            "Andere Firmware"
        );
        let why = german().writing_why(Some("firmware"), id);
        assert!(why.contains("Firmware 6.2.0"));
        assert!(why.ends_with("Pumpe und Lüfter regelt der Kühler selbst."));
        assert_eq!(
            english().writing_mark(Some("firmware"), id),
            "Other firmware"
        );
        let why = english().writing_why(Some("firmware"), id);
        assert!(why.contains("firmware 6.2.0"));
        assert!(why.ends_with("the cooler regulates its pump and fans itself."));
        // Not the words of a device that only waits for its proof.
        assert_ne!(why, english().writing_why(Some("unproven"), id));
    }

    /// ADR-0288: where the window knows the cooler, the sentence names the
    /// version it reported, or says that it reported none.
    #[test]
    fn a_cooler_of_another_firmware_names_the_version_it_reported() {
        assert_eq!(
            german().writing_why_firmware(Some("4.0.2")),
            "HardwareCockpit stellt diesen Kühler nur mit der Firmware 6.2.0 – nur für sie ist bekannt, dass der Befehl wirkt. Dieser Kühler meldet die Version 4.0.2. HardwareCockpit liest ihn deshalb nur; Pumpe und Lüfter regelt der Kühler selbst."
        );
        assert_eq!(
            german().writing_why_firmware(None),
            "HardwareCockpit stellt diesen Kühler nur mit der Firmware 6.2.0 – nur für sie ist bekannt, dass der Befehl wirkt. Dieser Kühler hat keine Version gemeldet. HardwareCockpit liest ihn deshalb nur; Pumpe und Lüfter regelt der Kühler selbst."
        );
        assert_eq!(
            english().writing_why_firmware(Some("4.0.2")),
            "HardwareCockpit sets this cooler only at firmware 6.2.0 – the only one the command is known to work on. This cooler reports version 4.0.2. HardwareCockpit therefore only reads it; the cooler regulates its pump and fans itself."
        );
        assert_eq!(
            english().writing_why_firmware(None),
            "HardwareCockpit sets this cooler only at firmware 6.2.0 – the only one the command is known to work on. This cooler reported no version. HardwareCockpit therefore only reads it; the cooler regulates its pump and fans itself."
        );
    }

    #[test]
    fn an_output_that_cannot_be_assigned_says_so_in_both_languages() {
        let id = Some("gpu/nvidia/0/cooler/0");
        assert_eq!(
            german().writing_mark(Some("unassigned"), id),
            "Nicht zuzuordnen"
        );
        assert!(
            german()
                .writing_why(Some("unassigned"), id)
                .starts_with("Zwei gleiche Grafikkarten – welche ist welche?")
        );
        assert_eq!(
            english().writing_mark(Some("unassigned"), id),
            "Not assignable"
        );
        assert!(
            english()
                .writing_why(Some("unassigned"), id)
                .starts_with("Two identical graphics cards – which is which?")
        );
        // The mark of a chip not yet proven is what it was.
        assert_eq!(
            german().writing_mark(Some("unproven"), id),
            "Gerät ungeprüft"
        );
    }

    #[test]
    fn the_driver_s_button_and_the_sealed_band_say_their_words() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("DRIVER_INSTALL", speech.driver_install()),
                ("DRIVER_RENEW", speech.driver_renew()),
                ("DRIVER_INSTALLING", speech.driver_installing()),
                ("DRIVER_INSTALLED", speech.driver_installed()),
                ("DRIVER_REBOOT", speech.driver_reboot()),
                ("CONFIG_SEALED", speech.config_sealed()),
                ("BACKUPS_OPEN", speech.backups_open()),
                ("STATE_UNREADABLE", speech.state_unreadable()),
                ("STATE_UNREADABLE_WHY", speech.state_unreadable_why()),
                ("ALL_FULL_DO", speech.all_full_do()),
                ("ALL_FULL_DONE", speech.all_full_done()),
                ("NEEDS_MANAGE_ALL_FULL", speech.needs_manage_all_full()),
            ] {
                table.holds(name, text);
            }
            // `DRIVER_INSTALL_ASKS = SERVICE_START_ASKS`.
            assert_eq!(speech.driver_install_asks(), speech.service_start_asks());
            // The five of their own, and the four put together from the
            // window's shared sentences, as they were put together there.
            for code in [
                "timeout",
                "elevated_failed",
                "unreachable",
                "internal_error",
                "setup_altered",
                "service_held",
                "declined",
                "cli_missing",
                "teapot",
            ] {
                table.holds(
                    &format!("driver_install_refusal({code})"),
                    &speech.driver_install_refusal(code),
                );
            }
            let other = speech.driver_install_refusal("teapot");
            assert!(other.ends_with(&speech.unknown_reason("teapot")), "{other}");
        }
        let de = german();
        assert_eq!(
            de.driver_install_refusal("declined"),
            "Die Nachfrage von Windows wurde abgelehnt. Installiert wurde nichts."
        );
        assert!(
            de.driver_install_refusal("cli_missing")
                .starts_with("Der Treiber wurde nicht installiert. Neben dem Programm")
        );
        let en = english();
        assert_eq!(
            en.driver_install_refusal("declined"),
            "The Windows prompt was declined. Nothing was installed."
        );
        assert!(
            en.driver_install_refusal("cli_missing")
                .starts_with("The driver was not installed. The command line")
        );
    }

    /// The held bus (ADR-0220) in the list under the light, in the
    /// band of the busy bus, and on the tray and in the notification, which
    /// say it as the list does - held against the table of texts.
    #[test]
    fn the_held_bus_is_said_as_written_wherever_it_is_said() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            table.holds(
                "alarm_title(bus_held)",
                &speech.alarm_title("bus_held", None),
            );
            table.holds(
                "alarm_consequence(bus_held)",
                &speech.alarm_consequence("bus_held", "high", None, None),
            );
            let host = speech.host();
            table.holds("alarm_title(bus_held)", host.bus_held.now);
            table.holds("alarm_consequence(bus_held)", host.bus_held.action);
            table.holds(
                "bus_held_why([lpc/nct6798d, smbus/0], [lpc/nct6798d])",
                &speech.bus_held_why(
                    &["lpc/nct6798d".to_owned(), "smbus/0".to_owned()],
                    &["lpc/nct6798d".to_owned()],
                ),
            );
        }
    }

    /// The three cases of ADR-0223 wherever the window says them: the
    /// frame's reasons, the alarms' titles and sentences, the tray and the
    /// notification, and the holding line - held against the table of texts.
    #[test]
    fn what_cannot_be_driven_is_said_as_written_wherever_it_is_said() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            let host = speech.host();
            for code in ["control_undriveable", "state_unreadable"] {
                table.holds(
                    &format!("alarm_title({code})"),
                    &speech.alarm_title(code, None),
                );
                table.holds(
                    &format!("alarm_consequence({code})"),
                    &speech.alarm_consequence(code, "high", None, None),
                );
            }
            table.holds("alarm_title(control_undriveable)", host.undriveable.now);
            table.holds(
                "alarm_consequence(control_undriveable)",
                host.undriveable.action,
            );
            table.holds("alarm_title(state_unreadable)", host.state_unreadable.now);
            table.holds(
                "alarm_consequence(state_unreadable)",
                host.state_unreadable.action,
            );
            table.holds(
                "alarm_title(control_undriveable, CPU)",
                &speech.alarm_title("control_undriveable", Some("CPU")),
            );
            for (code, duty) in [
                ("undriveable", None),
                ("undriveable", Some(100.0)),
                // Reached by neither the hand-back nor full speed (found on
                // 2026-11-20).
                ("undriveable_unreached", None),
                ("source_lost", None),
                ("source_lost", Some(100.0)),
                ("all_full", Some(100.0)),
                // ADR-0255.
                ("stall_full", None),
                ("stall_full", Some(100.0)),
            ] {
                let key = format!(
                    "reason({code}, {})",
                    duty.map_or("-".to_owned(), |duty: f64| duty.to_string())
                );
                table.holds(&key, &speech.reason(code, duty, "lpc/nct6798d/control/2"));
            }
            // A graphics card's cooler, the one whose hand-back is confirmed
            // after the call that asked for it.
            table.holds(
                "reason_why(undriveable_unreached)",
                &speech
                    .reason_why("undriveable_unreached", None, "gpu/nvidia/0/cooler/0")
                    .unwrap_or_default(),
            );
            for code in ["state_unreadable", "emergency_source_lost"] {
                table.holds(&format!("holding({code})"), &speech.holding(Some(code)));
            }
        }
    }

    /// ADR-0272: another program's output whose hand-back failed, wherever
    /// the window says it (the frame's reason, its sentence and the alarm's),
    /// held against the table of texts; and the alarm's sentence chosen by
    /// what the alarm carries, so that the window claims no hand-back that
    /// did not happen.
    #[test]
    fn an_output_left_with_another_program_is_said_as_written() {
        let board = "lpc/nct6798d/control/2";
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            table.holds(
                "FOREIGN_UNRETURNED_ACTION",
                speech.foreign_unreturned_action(),
            );
            table.holds(
                "reason(foreign_unreturned, -)",
                &speech.reason("foreign_unreturned", None, board),
            );
            table.holds(
                "reason_why(foreign_unreturned)",
                &speech
                    .reason_why("foreign_unreturned", None, board)
                    .unwrap_or_default(),
            );
            let mut alarm = crate::alarms::tests::an_alarm(
                1,
                "foreign_writer",
                "medium",
                "active_unacknowledged",
                0,
            );
            table.holds(
                "alarm_consequence(foreign_writer)",
                &crate::alarms::consequence_of(&alarm, &*speech),
            );
            alarm.unreturned = true;
            table.holds(
                "FOREIGN_UNRETURNED_ACTION",
                &crate::alarms::consequence_of(&alarm, &*speech),
            );
            // Only `foreign_writer` has words for it.
            let mut other = crate::alarms::tests::an_alarm(
                2,
                "control_undriveable",
                "high",
                "active_unacknowledged",
                0,
            );
            other.unreturned = true;
            table.holds(
                "alarm_consequence(control_undriveable)",
                &crate::alarms::consequence_of(&other, &*speech),
            );
        }
    }

    /// Decided on 2026-11-18, the alarm's words: where `control_undriveable`
    /// carries `unreached`, the sentence under it - in the header's list, on
    /// the overview's card, in the tray and in the notification - says that
    /// the hand-back is not confirmed and full speed does not reach the
    /// output, and claims no hand-back; its title is the same. Held against
    /// the table of texts, in both languages.
    #[test]
    fn an_output_nothing_reached_is_said_so_under_its_alarm() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            let host = speech.host();
            table.holds(
                "UNDRIVEABLE_UNREACHED_ACTION",
                speech.undriveable_unreached_action(),
            );
            table.holds("UNDRIVEABLE_UNREACHED_ACTION", host.unreached.action);
            assert_eq!(host.unreached.now, host.undriveable.now);
            assert_eq!(host.unreached.past, host.undriveable.past);
            let mut alarm = crate::alarms::tests::an_alarm(
                1,
                "control_undriveable",
                "high",
                "active_unacknowledged",
                0,
            );
            table.holds(
                "alarm_consequence(control_undriveable)",
                &crate::alarms::consequence_of(&alarm, &*speech),
            );
            alarm.unreached = true;
            table.holds(
                "UNDRIVEABLE_UNREACHED_ACTION",
                &crate::alarms::consequence_of(&alarm, &*speech),
            );
            assert_eq!(
                crate::standing::Urgent::of(&alarm),
                Some(crate::standing::Urgent::Unreached)
            );
            // Only `control_undriveable` has words for it.
            let mut other = crate::alarms::tests::an_alarm(
                2,
                "foreign_writer",
                "medium",
                "active_unacknowledged",
                0,
            );
            other.unreached = true;
            table.holds(
                "alarm_consequence(foreign_writer)",
                &crate::alarms::consequence_of(&other, &*speech),
            );
        }
        assert!(
            !german()
                .undriveable_unreached_action()
                .contains("zurückgegeben")
        );
        assert!(
            !english()
                .undriveable_unreached_action()
                .contains("handed it back")
        );
    }

    /// The list under the header's light, the bands over every page and
    /// the side bar's unsaved changes, held against the table of texts as
    /// the test below holds its own.
    #[test]
    fn the_header_list_and_the_bands_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("EMERGENCY_SOURCE_LOST", speech.emergency_source_lost()),
                (
                    "EMERGENCY_SOURCE_LOST_WHY",
                    speech.emergency_source_lost_why(),
                ),
                ("BUS_BUSY", speech.bus_busy()),
                ("STATE_OVERDUE", speech.state_overdue()),
                ("MESSAGES_DISCONNECTED", speech.messages_disconnected()),
                ("ALARMS", speech.alarms_heading()),
                ("ALARMS_NONE", speech.alarms_none()),
                ("ALARM_ACKNOWLEDGE", speech.alarm_acknowledge()),
                ("ALARMS_ACKNOWLEDGE_ALL", speech.alarms_acknowledge_all()),
                (
                    "ALARMS_ACKNOWLEDGE_FAILED",
                    speech.alarms_acknowledge_failed(),
                ),
                ("ALARMS_LOCKED", speech.alarms_locked()),
                ("ALARM_ACKNOWLEDGED", speech.alarm_acknowledged()),
                ("ALARM_TO_CONTROL", speech.alarm_to_control()),
                ("ALARM_TO_CURVES", speech.alarm_to_curves()),
                ("ALARM_TO_DRIVES", speech.alarm_to_drives()),
                ("ALARM_TO_PROCESSOR", speech.alarm_to_processor()),
                ("ALARM_RECLAIM", speech.alarm_reclaim()),
                ("UNSAVED_CHANGES", speech.unsaved_changes()),
            ] {
                table.holds(name, text);
            }
            // The way to a card's page, by the side bar's name for it (decided
            // on 2026-11-21).
            table.holds("alarm_to_graphics(0, 1)", &speech.alarm_to_graphics(0, 1));
            table.holds("alarm_to_graphics(1, 2)", &speech.alarm_to_graphics(1, 2));
            // The sentences the functions return whole, each as the window's
            // catalogue writes it.
            for (key, said) in [
                ("alarm_rank(high, false)", speech.alarm_rank("high", false)),
                (
                    "alarm_rank(medium, false)",
                    speech.alarm_rank("medium", false),
                ),
                ("alarm_rank(high, true)", speech.alarm_rank("high", true)),
                (
                    "alarm_title(emergency)",
                    speech.alarm_title("emergency", None),
                ),
                (
                    "alarm_title(emergency_source_lost)",
                    speech.alarm_title("emergency_source_lost", None),
                ),
                (
                    "alarm_consequence(emergency_source_lost)",
                    speech.alarm_consequence("emergency_source_lost", "high", None, None),
                ),
                (
                    "alarm_consequence(foreign_writer)",
                    speech.alarm_consequence("foreign_writer", "medium", None, None),
                ),
            ] {
                table.holds(key, &said);
            }
            // Those built from parts, each part as the catalogue has it.
            let prefixes = ["lpc/nct6798d".to_owned()];
            table.holds(
                "bus_busy_why([lpc/nct6798d])",
                &speech.bus_busy_why(&prefixes),
            );
            table.holds(
                "readings_overdue(12:00:01)",
                &speech.readings_overdue("12:00:01"),
            );
        }
        let (de, en) = (german(), english());
        assert_eq!(
            de.alarm_title("fan_stopped", Some("CPU")),
            "Lüfter „CPU“ steht still"
        );
        assert_eq!(
            en.alarm_title("foreign_writer", Some("Rear")),
            "Another program is controlling “Rear”"
        );
        assert_eq!(
            de.alarm_title("something_new", None),
            "Alarm: unbekannt („something_new“)"
        );
        assert_eq!(
            de.alarm_consequence("fan_stopped", "medium", Some(42.5), Some(20.0)),
            "Ansteuerung 43 %, Drehzahl 0 über 20 s. Prüfe das Kabel und identifiziere den Lüfter."
        );
        assert_eq!(
            en.alarm_consequence("sensor_failed", "medium", None, Some(10.0)),
            "The curve has had no reading for over 10 s; the output is in its failure behaviour. Open the curve."
        );
        assert_eq!(
            de.alarm_consequence("emergency", "high", None, None),
            "Alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät. Prüfe, warum der Prozessor so heiß wird."
        );
        assert_eq!(de.alarm_since("12:00"), "seit 12:00");
        assert_eq!(en.alarm_cleared("12:00"), "cleared 12:00");
    }

    /// The saved copies, the import and the export, held against the table
    /// of texts: the constants as they stand there, the sentences of the
    /// functions as they return them.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "each constant and each sentence of the two dialogs, in turn"
    )]
    fn the_backups_and_import_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("BACKUPS", speech.backups_title()),
                ("BACKUPS_WHY", speech.backups_why()),
                ("BACKUPS_NONE", speech.backups_none()),
                ("BACKUP_DAMAGED", speech.backup_damaged()),
                ("BACKUP_RESTORE", speech.backup_restore()),
                ("BACKUP_KEPT", speech.backup_kept()),
                ("BACKUP_TAKEN_BACK", speech.backup_taken_back()),
                ("BACKUP_TAKEN_BACK_WHY", speech.backup_taken_back_why()),
                ("BACKUP_NOT_TAKEN_BACK", speech.backup_not_taken_back()),
                ("BACKUP_RESTORED", speech.backup_restored()),
                (
                    "BACKUPS_EARLIER_WHY_PALETTE",
                    speech.backups_earlier_why_palette(),
                ),
                ("EXPORT_CONFIG", speech.export_config()),
                ("EXPORT_CONFIG_WHY", speech.export_config_why()),
                ("IMPORT_CONFIG", speech.import_config()),
                ("IMPORT_CONFIG_WHY", speech.import_config_why()),
                ("IMPORT_TITLE", speech.import_title()),
                ("IMPORT_FILE", speech.import_file()),
                ("IMPORT_LEDE", speech.import_lede()),
                ("IMPORT_PROFILES", speech.import_profiles()),
                ("IMPORT_ACTIVE", speech.import_active()),
                ("IMPORT_CONTROLS", speech.import_controls()),
                ("NONE_OF_THEM", speech.none_of_them()),
                ("NO_ACTIVE_PROFILE", speech.no_active_profile()),
                ("IMPORT_REPLACES", speech.import_replaces()),
                ("IMPORT_CONFIRM", speech.import_confirm()),
                ("IMPORTING", speech.importing()),
                ("IMPORT_UNREADABLE", speech.import_unreadable()),
                ("NOT_IMPORTED", speech.not_imported()),
                ("IMPORT_KEPT", speech.import_kept()),
                ("IMPORTED", speech.imported()),
                ("IMPORT_TAKEN_BACK", speech.import_taken_back()),
                ("IMPORT_TAKEN_BACK_WHY", speech.import_taken_back_why()),
                ("IMPORT_NOT_TAKEN_BACK", speech.import_not_taken_back()),
                ("EXPORTED", speech.exported()),
                ("NOT_EXPORTED", speech.not_exported()),
            ] {
                table.holds(name, text);
            }
            for code in [
                "validation_failed",
                "not_found",
                "timeout",
                "internal_error",
            ] {
                table.holds(
                    &format!("restore_problem({code})"),
                    &speech.restore_problem(code, None),
                );
            }
            for code in ["read_failed", "validation_failed"] {
                table.holds(
                    &format!("unreadable_why({code})"),
                    &speech.unreadable_why(code, None),
                );
            }
            for code in ["validation_failed", "conflict", "timeout", "internal_error"] {
                table.holds(
                    &format!("import_refusal({code})"),
                    &speech.import_refusal(code, None),
                );
            }
            for code in ["conflict", "other"] {
                table.holds(
                    &format!("import_revert_problem({code})"),
                    &speech.import_revert_problem(code),
                );
            }
            table.holds("export_problem(timeout)", &speech.export_problem("timeout"));
            // What the export's receipt offers, and Explorer that did not
            // open.
            for (name, text) in [
                ("EXPORT_REVEAL", speech.export_reveal()),
                ("NOT_REVEALED", speech.not_revealed()),
            ] {
                table.holds(name, text);
            }
            for code in ["reveal_failed", "not_exported"] {
                table.holds(
                    &format!("reveal_problem({code})"),
                    &speech.reveal_problem(code),
                );
            }
            // How the service is started again, as the window's constant
            // says it, at the end of every sentence about a service away.
            let how = table.said("START_SERVICE_HOW");
            for said in [
                speech.import_refusal("unreachable", None),
                speech.restore_problem("unreachable", None),
                speech.export_problem("unreachable"),
                speech.import_revert_problem("unreachable"),
                speech.backup_revert_problem("unreachable", None),
            ] {
                assert!(said.ends_with(how), "{said}");
            }
        }
        let de = german();
        let en = english();
        let counted =
            |profiles, curves, configured, custom, active: Option<&str>| crate::contents::Counted {
                profiles,
                curves,
                custom,
                configured,
                active: active.map(str::to_owned),
            };
        let now = counted(2, 1, 2, 0, Some("Leise"));
        let before = counted(3, 0, 2, 0, Some("Laut"));
        let body = de.backup_kept_body(1_700_000_200, Some(&now), &before);
        assert!(
            body.contains(": 2 Profile (vorher 3), 1 Kurve (vorher 0), 2 eingestellte Ausgänge, 0 eigene Sensoren. Es läuft das Profil „Leise“ (vorher „Laut“). Lass dir Zeit"),
            "{body}"
        );
        let body = en.backup_kept_body(1_700_000_200, None, &before);
        assert!(
            body.starts_with("The version from ")
                && body.contains(" is now in effect. Take your time"),
            "{body}"
        );
        assert_eq!(
            de.backup_restored_hint(None, Some("config.json.broken-1")),
            Some("Die Datei, die nicht lesbar war, liegt weiter im selben Ordner – unter dem Namen config.json.broken-1.".to_owned())
        );
        assert_eq!(de.backup_restored_hint(None, None), None);
        assert_eq!(de.backup_holds(1, 2), "1 Kurve, 2 Profile");
        assert_eq!(en.backup_holds(15, 1), "15 curves, 1 profile");
        assert_eq!(
            de.backups_earlier_palette(),
            "Frühere Stände wiederherstellen …"
        );
        assert_eq!(en.backups_earlier_palette(), "Restore earlier versions…");
        assert_eq!(de.controls_held(4, 2), "4 eingestellt, davon 2 kalibriert");
        assert_eq!(en.controls_held(0, 0), "none");
        assert_eq!(
            de.absent_controls(1),
            "Einen Ausgang aus der Datei hat dieser Rechner nicht:"
        );
        assert_eq!(
            en.absent_controls(3),
            "This computer does not have 3 outputs from the file:"
        );
        assert_eq!(
            de.log_level_stays(
                hwcockpit_config::LogLevel::Debug,
                hwcockpit_config::LogLevel::Warn
            ),
            "Die Datei setzt die Protokollstufe „Ausführlich“. Die zu ändern braucht das Recht „Verwalten“, deshalb bleibt es bei „Warnung“; alles andere wird übernommen."
        );
        assert_eq!(
            de.import_kept_body(1, 15, 1, Some("Leise")),
            "Die Konfiguration aus der Datei gilt jetzt: 1 Profil, 15 Kurven, 1 eigener Sensor. Es läuft das Profil „Leise“. Lass dir Zeit – HardwareCockpit wartet und nimmt nichts von selbst zurück: „Beibehalten“ lässt sie stehen, „Zurücknehmen“ stellt die vorherige Konfiguration wieder her."
        );
        assert_eq!(
            en.imported_kept(&["general.log_level".to_owned(), "safety".to_owned()]),
            "Stayed as they were, because the “Manage” right is missing: the log level, the emergency rule's thresholds."
        );
        assert_eq!(
            de.imported_kept(&["general.brand_new".to_owned()]),
            "Bis auf general.brand_new: geblieben, wie es war – das zu ändern braucht das Recht „Verwalten“."
        );
        let newer = serde_json::json!({ "found": 3, "supported": 2 });
        assert_eq!(
            de.restore_problem("unsupported_version", Some(&newer)),
            "Die Datei stammt aus einer neueren HardwareCockpit-Version (Format 3, dieser Stand kennt bis 2). Aktualisiere HardwareCockpit, um sie zu importieren."
        );
        let large = serde_json::json!({ "size": 5_242_880, "largest": 3_145_728 });
        assert_eq!(
            de.unreadable_why("file_too_large", Some(&large)),
            "Die Datei ist 5 MB groß, angenommen werden höchstens 3 MB. Eine Konfiguration hat selten mehr als einige Kilobyte – ist es die richtige Datei?"
        );
        assert!(
            de.backup_revert_problem("other", Some("config.json.1"))
                .ends_with("unter dem Namen config.json.1.")
        );
        assert_eq!(de.palette_words(Finds::RestoreBackup)[1], "Sicherung");
        assert_eq!(en.palette_words(Finds::ImportConfig)[3], "Open");
    }

    /// The curve editor's menus and dialogues, held against the table of
    /// texts: the constants as they stand there, the sentences of the
    /// functions as they return them.
    #[test]
    fn the_curve_editor_s_menus_texts_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("ACTIVATE", speech.activate()),
                ("ALREADY_RUNNING", speech.already_running()),
                ("ACTIVATE_AFTER_APPLY", speech.activate_after_apply()),
                ("PROFILE_RENAME", speech.profile_rename()),
                ("PROFILE_COPY_AS_NEW", speech.profile_copy_as_new()),
                ("PROFILE_DELETE_ASK", speech.profile_delete_ask()),
                ("DELETE_RUNNING", speech.delete_running()),
                ("DELETE_LAST", speech.delete_last()),
                ("PROFILES_FULL", speech.profiles_full()),
                ("NEW_PROFILE", speech.new_profile()),
                ("PROFILE_STARTS_AS", speech.profile_starts_as()),
                ("PROFILE_COPY_OF", speech.profile_copy_of()),
                ("PROFILE_EMPTY", speech.profile_empty()),
                ("CREATE_PROFILE", speech.create_profile()),
                ("PROFILE_DELETE", speech.profile_delete()),
                ("NEW_CURVE", speech.new_curve()),
                ("OTHER_KINDS", speech.other_kinds()),
                ("COPY_FROM_PROFILE", speech.copy_from_profile()),
                ("CURVE_RENAME", speech.curve_rename()),
                ("DUPLICATE_CURVE", speech.duplicate_curve()),
                ("COPY_TO_PROFILE", speech.copy_to_profile()),
                ("CURVE_DELETE_ASK", speech.curve_delete_ask()),
                ("NO_OTHER_PROFILE", speech.no_other_profile()),
                ("COPY_CURVE_FROM_PROFILE", speech.copy_curve_from_profile()),
                ("COPY_FROM_TITLE", speech.copy_from_title()),
                ("FROM_PROFILE", speech.copy_from_label()),
                ("INTO_PROFILE", speech.copy_into_label()),
                ("CURVE_TO_COPY", speech.curve_to_copy()),
                ("COPY", speech.copy()),
                ("PROFILE_HAS_NO_CURVE", speech.profile_without_curve()),
                ("NAME", speech.name_label()),
                ("CANCEL", speech.cancel()),
            ] {
                table.holds(name, text);
            }
            for code in ["empty", "too_long"] {
                table.holds(
                    &format!("profile_name_refused({code})"),
                    speech.profile_name_refused(code),
                );
            }
        }
        let de = german();
        let en = english();
        assert_eq!(de.profile_offered("Leise", true), "Leise (läuft)");
        assert_eq!(en.profile_offered("Quiet", true), "Quiet (running)");
        assert_eq!(
            de.delete_profile_question("Nacht"),
            "Profil „Nacht“ löschen?"
        );
        assert_eq!(
            de.profile_delete_body(&["Stille"]),
            "Seine Kurve „Stille“ wird mitgelöscht. Strg+Z oder „Verwerfen“ holen alles zurück; gespeichert wird erst mit „Übernehmen“."
        );
        assert_eq!(
            en.profile_delete_body(&["A", "B"]),
            "Its 2 curves are deleted with it: “A” and “B”. Ctrl+Z or “Discard” bring everything back; nothing is stored before “Apply”."
        );
        assert_eq!(
            de.profile_delete_body(&[]),
            "Es hat keine eigene Kurve. Strg+Z oder „Verwerfen“ holen alles zurück; gespeichert wird erst mit „Übernehmen“."
        );
        assert_eq!(de.delete_curve_question("CPU"), "Kurve „CPU“ löschen?");
        assert_eq!(
            de.delete_curve_body(&["Frontlüfter"], "BIOS"),
            "Frontlüfter folgt ihr und geht ans BIOS zurück. Strg+Z holt sie zurück; gespeichert wird erst mit „Übernehmen“."
        );
        assert_eq!(
            en.delete_curve_body(&[], "BIOS"),
            "No fan follows it. Ctrl+Z brings it back; nothing is stored before “Apply”."
        );
        assert_eq!(
            de.curve_in_mix(&["Beides"]),
            "Erst aus der Kombination „Beides“ nehmen"
        );
        assert_eq!(de.copy_of("Leise"), "Kopie von Leise");
        assert_eq!(en.copy_of("Quiet"), "Copy of Quiet");
        assert_eq!(de.new_of_kind("flat"), "Fest anlegen");
        assert_eq!(en.new_of_kind("flat"), "Create fixed curve");
        assert_eq!(de.template_name("empty"), "Leer");
        assert_eq!(de.template_name("leise"), "Leise");
        assert_eq!(
            de.template_hint("leise", 4.0),
            "Dreht spät und sanft hoch – 4 K Hysterese."
        );
        assert_eq!(
            en.template_hint("empty", 3.0),
            "Three points to shape yourself – 3 K hysteresis."
        );
        assert_eq!(de.copy_to_title("CPU"), "„CPU“ in anderes Profil kopieren");
        assert_eq!(
            de.copy_takes("Leise"),
            "Nur die Kurve kommt nach „Leise“, ohne ihre Lüfter – die werden dort danach gewählt. Ist der Name dort vergeben, wird „(2)“ angehängt."
        );
        assert_eq!(
            en.copy_brings_inputs(&["CPU", "Case"]),
            "The curves it combines come along as copies: “CPU” and “Case”."
        );
    }

    /// What a screen reader is told and nothing shows (`shell/access.rs`):
    /// the frame's names, the start screen's states, the menus' and the
    /// curve plot's words; and the question on closing over an unsaved draft,
    /// the names offered under the setup's name field, and a
    /// notebook's fans by their key (ADR-0185) - each as the table of texts
    /// holds it.
    #[test]
    fn what_a_screen_reader_is_told_is_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("MESSAGES_OPEN", speech.messages_open()),
                ("MESSAGES", speech.messages()),
                ("WINDOW_BUTTONS", speech.window_buttons()),
                ("WINDOW_MINIMISE", speech.window_minimise()),
                ("WINDOW_MAXIMISE", speech.window_maximise()),
                ("WINDOW_RESTORE", speech.window_restore()),
                ("WINDOW_CLOSE", speech.window_close()),
                ("NAVIGATION", speech.navigation()),
                ("STATUS_BAR", speech.status_bar()),
                ("LOG_STRIP", speech.log_strip()),
                ("LOG_STRIP_HEIGHT", speech.log_strip_height()),
                ("LOG_STRIP_PRESS", speech.log_strip_press()),
                ("LOG_STRIP_LINES", speech.log_strip_lines()),
                ("START_STEPS", speech.start_steps()),
                ("START_WAITING", speech.start_step_state("waiting")),
                ("START_RUNNING", speech.start_step_state("running")),
                ("START_DONE", speech.start_step_state("done")),
                ("START_FAILED", speech.start_step_state("failed")),
                ("DISMISS", speech.dismiss()),
                ("PALETTE", speech.palette()),
                ("PROFILE_TABS", speech.profile_tabs()),
                ("NEW_FROM_TEMPLATE", speech.new_from_template()),
                ("ADD_CURVE", speech.add_curve()),
                ("EXPLANATION_OPEN", speech.explanation_open()),
                ("EXPLANATION", speech.explanation()),
                ("CURVE_NAME", speech.curve_name()),
                ("CURVE_POINT_ROLE", speech.curve_point_role()),
            ] {
                table.holds(name, text);
            }
            // The sentences with what they are about, as their templates
            // build them.
            for (key, said) in [
                ("profile_menu(P)", speech.profile_menu("P")),
                ("curve_menu(P)", speech.curve_menu("P")),
                ("fans_listed()", speech.fans_listed(&[])),
                ("fans_listed(P, Q)", speech.fans_listed(&["P", "Q"])),
                ("profile_name_for(P)", speech.profile_name_for("P")),
                ("zoom_name(100)", speech.zoom_name(100)),
                ("explanation_of(P)", speech.explanation_of("P")),
                ("plot_point_label(1, 5)", speech.plot_point_label(1, 5)),
            ] {
                table.holds(key, &said);
            }
        }
    }

    #[test]
    fn the_close_question_and_the_offered_names_are_as_written() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            for (name, text) in [
                ("CLOSE_UNSAVED_BODY", speech.close_unsaved_body()),
                ("CLOSE_DISCARD", speech.close_discard()),
                ("CLOSE_KEEP_EDITING", speech.close_keep_editing()),
                ("CLOSE_APPLY", speech.close_apply()),
                ("QUIT_DISCARD", speech.quit_discard()),
                ("QUIT_APPLY", speech.quit_apply()),
            ] {
                table.holds(name, text);
            }
            table.holds(
                "FAN_NAME_SUGGESTIONS",
                &speech.fan_name_suggestions().join(" | "),
            );
            for key in ["cpu", "gpu", "mid"] {
                let name = speech.notebook_fan_name(key).expect("a known fan");
                table.holds(&format!("notebook_fan_name({key})"), name);
            }
            assert_eq!(speech.notebook_fan_name("rear"), None);
            // The question's heading, each of its four forms as the
            // catalogue builds it, before a close and before the program's
            // end.
            let names =
                |list: &[&str]| list.iter().map(|&each| each.to_owned()).collect::<Vec<_>>();
            for (key, said) in [
                ("close_unsaved([])", speech.close_unsaved(&[])),
                ("close_unsaved([A])", speech.close_unsaved(&names(&["A"]))),
                (
                    "close_unsaved([A, B])",
                    speech.close_unsaved(&names(&["A", "B"])),
                ),
                (
                    "close_unsaved([A, B, C])",
                    speech.close_unsaved(&names(&["A", "B", "C"])),
                ),
                ("quit_unsaved([])", speech.quit_unsaved(&[])),
                ("quit_unsaved([A])", speech.quit_unsaved(&names(&["A"]))),
                (
                    "quit_unsaved([A, B])",
                    speech.quit_unsaved(&names(&["A", "B"])),
                ),
                (
                    "quit_unsaved([A, B, C])",
                    speech.quit_unsaved(&names(&["A", "B", "C"])),
                ),
            ] {
                table.holds(key, &said);
            }
        }
    }

    /// The sentence under the overview's alarms, which says where an alarm
    /// is acknowledged: in English about one alarm, as true where one is
    /// open as where several are (decided on 2026-11-14).
    #[test]
    fn the_overview_s_alarms_say_where_one_is_acknowledged() {
        for (speech, table) in [(german(), Table::German), (english(), Table::English)] {
            table.holds("OVERVIEW_ALARMS_WHERE", speech.overview_alarms_where());
        }
    }
}
