// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! English, the window's second language (NF-012, ADR-0107): the texts of
//! the window and the host. Why each is worded as it is stands beside the
//! German text.

use hwcockpit_ipc::Right;

use super::locale::{Digits, Locale, Moment, Places, Unit};
use super::shared::{self, Safeguards};
use super::{AlarmWords, CoolersStand, EventTier, Finds, GroupShape, HandedWords, Host, Words};

/// The English catalogue, writing by its locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct English {
    pub(super) locale: Locale,
}

/// A list in words (`listed`): "A", "A and B", "A, B and C".
fn listed(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

const GRAPHICS: &str = "Graphics";
const REGULATING: &str = "controlling";
const NOT_KNOWN: &str = "unknown";
const STATE_EMERGENCY: &str = "Emergency";
const STATE_RELEASED: &str = "BIOS controls all outputs";
const STATE_LIMITED: &str = "Limited";
const BUS_HELD: &str = "Hardware access blocked";
const BUS_HELD_ACTION: &str = "Another program is holding access. The fans taken over there stay at their last duty until it is free – neither full speed nor the handback reaches them. Close the other program.";
const UNDRIVEABLE: &str = "not controllable";
const UNREACHED: &str = "not reached";
const UNDRIVEABLE_TITLE: &str = "Output not controllable";
const UNDRIVEABLE_ACTION: &str = "The writes to the output kept failing. HardwareCockpit has handed it back to the BIOS – where that did not work, it runs at full speed – and controls it again only once it is reclaimed. Reclaim it once the cause is fixed.";
const UNREACHED_ACTION: &str = "The writes to the output kept failing. HardwareCockpit has given the output up; its hand-back to the BIOS is not confirmed, and full speed does not reach it – it stands at whatever it was last given. HardwareCockpit controls it again only once it is reclaimed. Reclaim it once the cause is fixed.";
/// Why a calibration or an identification is refused for an output that
/// waits for a consent of its own (`uncheckable`, ADR-0252), as the German
/// says it.
const UNCHECKABLE_REFUSED: &str = "This chip has not been checked on any device, and this output cannot be checked beforehand (pump or no speed signal) – until somebody agrees to its takeover, it is neither calibrated nor identified. “Prove writing” on a fan output of the chip lifts that as well.";
const STATE_UNREADABLE: &str = "Saved hardware state unreadable";
const STATE_UNREADABLE_WHY: &str = "The saved hardware state is unreadable – HardwareCockpit controls nothing in this run. Restarting the computer gives the fans back to the firmware.";
/// The sentence ADR-0223 adds to the rule's lost source.
const SOURCE_LOST_AFTER: &str = "If that lasts 30 seconds, HardwareCockpit hands every fan back to the BIOS – a USB output to full speed – until the reading has been back for 30 seconds.";
// A stopped pump and a stopped CPU fan, under the alarm and in the notification
// alike (ADR-0255), as the German says them.
const PUMP_STOPPED_ACTION: &str = "Until the pump turns again, every controlled fan runs at 100 % so that the others carry away as much heat as they can. Check the pump's power supply and cables – without the pump, the heat is not carried away.";
const CPU_FAN_STOPPED_ACTION: &str = "Until the fan turns again, every controlled fan runs at 100 % so that the others carry the processor's heat away. Check the cables and identify the fan.";
const REINSTALL: &str = "Reinstall HardwareCockpit – the installer always brings the service and the window in the same version.";
const ELEVATION_DECLINED: &str = "The Windows prompt was declined.";
const CLI_MISSING: &str = "The command line hwcockpit-cli.exe is missing beside the program – the installation is incomplete.";
/// Why a started service ended again at once where another run of it holds
/// the hardware (`service_held`, ADR-0248), as the command line says it;
/// always after a colon, hence the small letter.
const SERVICE_HELD: &str = "another run of the service already controls the fans, such as one with “--console” in a console window. End that one first, then start the service. The entry is in the Windows event log under “Application”, source HardwareCockpit, event 32.";

/// What the question after a store says of waiting (`CONFIRM_WAITS`): the
/// window takes nothing back by itself (ADR-0038).
const CONFIRM_WAITS: &str = "Take your time – HardwareCockpit waits and takes nothing back by itself: “Keep” leaves the change in place, “Take back” restores the previous version.";

/// How the service is started again, and who holds the right to operate
/// (`START_SERVICE_HOW`, `OPERATE_HOW`).
const START_SERVICE_HOW: &str = "Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.";
const OPERATE_HOW: &str =
    "Accounts in the Administrators group have it – sign in to Windows with such an account.";

/// The two halves do not understand each other (`NOT_UNDERSTOOD`).
fn not_understood() -> String {
    format!(
        "The service and the window do not understand each other – they probably come from different versions; which ones is shown under Info › Components. {REINSTALL}"
    )
}

/// A file from a newer HardwareCockpit.
fn newer_file(data: Option<&serde_json::Value>) -> String {
    match (
        shared::number_in(data, "found"),
        shared::number_in(data, "supported"),
    ) {
        (Some(found), Some(supported)) => format!(
            "The file comes from a newer version of HardwareCockpit (format {}, this version knows up to {}). Update HardwareCockpit to import it.",
            shared::plain(found),
            shared::plain(supported)
        ),
        _ => "The file comes from a newer version of HardwareCockpit. Update HardwareCockpit to import it."
            .to_owned(),
    }
}

/// A count with its noun in the form the count takes (`plural`).
fn counted_noun(locale: &Locale, count: usize, one: &str, other: &str) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a count of a few")]
    let form = locale.plural(count as f64, one, other);
    format!("{count} {form}")
}

/// The counts, with what there was before beside each one that changed
/// (`counted_against`).
fn counted_against(
    locale: &Locale,
    now: &crate::contents::Counted,
    before: Option<&crate::contents::Counted>,
) -> String {
    let was = |mine: usize, theirs: Option<usize>| match theirs {
        Some(theirs) if theirs != mine => format!(" (previously {theirs})"),
        _ => String::new(),
    };
    [
        format!(
            "{}{}",
            counted_noun(locale, now.profiles, "profile", "profiles"),
            was(now.profiles, before.map(|b| b.profiles))
        ),
        format!(
            "{}{}",
            counted_noun(locale, now.curves, "curve", "curves"),
            was(now.curves, before.map(|b| b.curves))
        ),
        format!(
            "{}{}",
            counted_noun(
                locale,
                now.configured,
                "configured output",
                "configured outputs"
            ),
            was(now.configured, before.map(|b| b.configured))
        ),
        format!(
            "{}{}",
            counted_noun(locale, now.custom, "custom sensor", "custom sensors"),
            was(now.custom, before.map(|b| b.custom))
        ),
    ]
    .join(", ")
}

/// Which profile runs now, and which ran before where that changed
/// (`running_against`).
fn running_against(
    now: &crate::contents::Counted,
    before: Option<&crate::contents::Counted>,
) -> String {
    let running = now.active.as_ref().map_or_else(
        || "No profile is active".to_owned(),
        |active| format!("The profile “{active}” is running"),
    );
    match before {
        Some(before) if before.active != now.active => match &before.active {
            None => format!("{running} (previously none)."),
            Some(was) => format!("{running} (previously “{was}”)."),
        },
        _ => format!("{running}."),
    }
}

impl Words for English {
    fn locale(&self) -> &Locale {
        &self.locale
    }

    fn host(&self) -> &'static Host {
        &HOST
    }

    fn palette_open(&self) -> &'static str {
        "Search or command…"
    }

    fn palette_keys(&self) -> [&'static str; 2] {
        ["Ctrl", "K"]
    }

    fn link_up(&self) -> &'static str {
        "connected"
    }

    fn link_down(&self) -> &'static str {
        "disconnected"
    }

    fn fact_rights(&self) -> &'static str {
        "Rights"
    }

    fn right(&self, right: Right) -> &'static str {
        match right {
            Right::Read => "Read",
            Right::Operate => "Operate",
            Right::Manage => "Manage",
            Right::Unknown => NOT_KNOWN,
        }
    }

    fn nav_monitor(&self) -> &'static str {
        "Monitor"
    }

    fn nav_hardware(&self) -> &'static str {
        "Hardware"
    }

    fn nav_rules(&self) -> &'static str {
        "Regulate"
    }

    fn nav_system(&self) -> &'static str {
        "System"
    }

    fn nav_unreadable(&self) -> &'static str {
        "unreadable"
    }

    fn nav_temperature(&self, celsius: f64) -> String {
        self.locale.temperature(celsius, Places::default())
    }

    fn nav_load(&self, percent: f64) -> String {
        shared::whole_load(&self.locale, percent)
    }

    fn overview(&self) -> &'static str {
        "Overview"
    }

    fn sensors_page(&self) -> &'static str {
        "Sensors"
    }

    fn events(&self) -> &'static str {
        "Events"
    }

    fn processor(&self) -> &'static str {
        "Processor"
    }

    fn graphics(&self) -> &'static str {
        GRAPHICS
    }

    fn graphics_label(&self, index: usize, count: usize) -> String {
        if count > 1 {
            format!("{GRAPHICS} {}", index + 1)
        } else {
            GRAPHICS.to_owned()
        }
    }

    fn main_memory(&self) -> &'static str {
        "Memory"
    }

    fn drives(&self) -> &'static str {
        "Drives"
    }

    fn network(&self) -> &'static str {
        "Network"
    }

    fn wireless(&self) -> &'static str {
        "Wifi"
    }

    fn wireless_absent(&self) -> &'static str {
        "This machine has no wireless card the service reads from."
    }

    fn wireless_never(&self) -> &'static str {
        "Not searched yet. HardwareCockpit does not search by itself: a search sends probe requests and makes the connection it measures slower."
    }

    fn wireless_running(&self) -> &'static str {
        "Searching - up to four seconds. The connection is slower while it runs."
    }

    fn wireless_withheld(&self) -> &'static str {
        "Cannot search: Windows gives up the list of networks only where programs may use your precise location - the networks nearby give away where the machine stands. Change it under “Privacy & security → Location”."
    }

    fn wireless_failed(&self) -> &'static str {
        "The search failed. Windows refused it and named no reason a setting could change."
    }

    fn wireless_none(&self) -> &'static str {
        "No network found."
    }

    fn wireless_search(&self) -> &'static str {
        "Search now"
    }

    fn wireless_found(&self, count: usize) -> String {
        if count == 1 {
            "1 network found".to_owned()
        } else {
            format!("{count} networks found")
        }
    }

    fn wireless_band_tab(&self, band: &str, count: usize) -> String {
        format!("{band} GHz · {count}")
    }

    fn wireless_hidden(&self) -> &'static str {
        "(hidden)"
    }

    fn wireless_column(&self, column: &str) -> &'static str {
        match column {
            "name" => "Network",
            "signal" => "Signal",
            "quality" => "Quality",
            "channel" => "Channel",
            "width" => "Width",
            "band" => "Band",
            "standard" => "Standard",
            "streams" => "Streams",
            "rate" => "Up to",
            "secured" => "Security",
            "busy" => "Busy",
            _ => "Clients",
        }
    }

    fn wireless_band(&self, band: &str) -> String {
        format!("{band} GHz")
    }

    fn wireless_secured(&self, secured: bool) -> &'static str {
        if secured { "secured" } else { "open" }
    }

    fn rate_of(&self, tenths: u32) -> String {
        self.locale
            .figure(f64::from(tenths) / 10.0, Digits::most(1))
    }

    fn wireless_ours(&self) -> &'static str {
        "this connection"
    }

    fn wireless_signal_unit(&self) -> &'static str {
        "dBm"
    }

    /// Plain, without the locale's thousands mark: the figure is read
    /// against its neighbours on the axis, where a mark every three
    /// digits only makes the row restless.
    fn wireless_megahertz(&self, megahertz: u32) -> String {
        format!("{megahertz}")
    }

    /// Under the names the picture had room for, for the rest of a
    /// channel's stack.
    fn wireless_further(&self, count: usize) -> String {
        format!("+{count} more")
    }

    fn wireless_hour(&self, minutes: u32) -> String {
        format!("This signal · the {}", self.chart_window(minutes))
    }

    /// Over the page's card: how many networks and when they were found.
    fn wireless_searched_at(&self, count: usize, clock: &str, ago: &str) -> String {
        let networks = if count == 1 { "network" } else { "networks" };
        format!("{count} {networks} · searched {clock}, {ago}")
    }

    /// The label of one reading in the detail under the table.
    fn wireless_fact(&self, fact: &str) -> &'static str {
        match fact {
            "signal" => "Signal",
            "stands" => "Stands on",
            "standard" => "Standard",
            "streams" => "Streams",
            "rate" => "Up to",
            "negotiated" => "Connected at",
            "busy" => "Busy",
            "secured" => "Security",
            _ => "On this channel",
        }
    }

    /// What stands under it, in the fainter ink: where the reading comes
    /// from, or what it is not.
    fn wireless_fact_under(&self, fact: &str) -> &'static str {
        match fact {
            "streams" => "from the MCS set",
            "rate" => "reckoned, not measured",
            "negotiated" => "what this card has negotiated",
            "secured" => "which kind is in elements that are not read",
            _ => "",
        }
    }

    fn wireless_stands_on(&self, channel: Option<u32>, width_mhz: Option<u32>) -> String {
        match (channel, width_mhz) {
            (Some(channel), Some(width)) => format!("Channel {channel} · {width} MHz"),
            (Some(channel), None) => format!("Channel {channel}"),
            (None, Some(width)) => format!("{width} MHz"),
            (None, None) => "–".to_owned(),
        }
    }

    fn wireless_spans(&self, band: &str, from: u32, to: u32) -> String {
        let figure = |megahertz: u32| self.locale.figure(f64::from(megahertz), Digits::most(0));
        format!("{band} GHz, {}–{} MHz", figure(from), figure(to))
    }

    fn wireless_clients_under(&self, clients: Option<u32>) -> String {
        match clients {
            Some(1) => "1 station on the access point".to_owned(),
            Some(clients) => format!("{clients} stations on the access point"),
            None => String::new(),
        }
    }

    fn wireless_on_this_channel(&self, count: usize) -> String {
        let networks = if count == 1 { "network" } else { "networks" };
        format!("{count} {networks}")
    }

    fn wireless_negotiated(&self, bits: Option<u64>) -> String {
        bits.map_or_else(
            || "–".to_owned(),
            |bits| {
                #[expect(clippy::cast_precision_loss, reason = "a link rate, not millions")]
                let megabits = bits as f64 / 1_000_000.0;
                format!("{} Mbit/s", self.locale.figure(megabits, Digits::most(1)))
            },
        )
    }

    fn battery(&self) -> &'static str {
        "Battery"
    }

    fn profiles_and_curves(&self) -> &'static str {
        "Profiles & curves"
    }

    fn control(&self) -> &'static str {
        "Outputs"
    }

    fn service_page(&self) -> &'static str {
        "Service"
    }

    fn logs_page(&self) -> &'static str {
        "Log"
    }

    fn settings(&self) -> &'static str {
        "Settings"
    }

    fn info_page(&self) -> &'static str {
        "Info"
    }

    fn state_disconnected(&self) -> &'static str {
        "No connection"
    }

    fn state_emergency(&self) -> &'static str {
        STATE_EMERGENCY
    }

    fn state_released(&self) -> &'static str {
        STATE_RELEASED
    }

    fn state_limited(&self) -> &'static str {
        STATE_LIMITED
    }

    fn state_readings_only(&self) -> &'static str {
        "Readings only"
    }

    fn loading(&self) -> &'static str {
        "Loading…"
    }

    fn regulated_of(&self, held: usize, of: usize) -> String {
        format!("{held} of {of} controlled")
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of alarms is far below 2^53"
    )]
    fn alarms_unacknowledged(&self, count: usize) -> String {
        self.locale.plural(
            count as f64,
            format!("{count} alarm"),
            format!("{count} alarms"),
        )
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of alarms is far below 2^53"
    )]
    fn alarms_open(&self, count: usize) -> String {
        self.locale.plural(
            count as f64,
            format!("{count} alarm open"),
            format!("{count} alarms open"),
        )
    }

    fn regulation(&self) -> &'static str {
        "Control"
    }

    fn regulating(&self) -> &'static str {
        REGULATING
    }

    fn regulating_of(&self, held: usize, of: usize) -> String {
        format!("{REGULATING} {held} of {of}")
    }

    fn holding(&self, code: Option<&str>) -> String {
        match code {
            None => "halted".to_owned(),
            Some("starting") => "starting".to_owned(),
            Some("no_writable_control") => "readings only – no output enabled".to_owned(),
            Some("no_control") => "readings only – this machine reports no output".to_owned(),
            Some("nothing_assigned") => "readings only – no output has a curve assigned".to_owned(),
            Some("emergency_unarmed") => {
                "readings only – the emergency rule has no source".to_owned()
            }
            Some("unguarded") => "readings only – a safeguard of the service is missing".to_owned(),
            Some("data_directory_unsafe") => {
                "readings only – the data folder is not secured".to_owned()
            }
            Some("state_unreadable") => {
                "readings only – the saved hardware state is unreadable".to_owned()
            }
            Some("emergency_source_lost") => {
                "handed back to the BIOS – the emergency rule has no reading".to_owned()
            }
            Some("released") => "handed to the BIOS".to_owned(),
            Some(other) => self.unknown_word(other),
        }
    }

    fn not_known(&self) -> &'static str {
        NOT_KNOWN
    }

    fn profile(&self) -> &'static str {
        "Profile"
    }

    fn profile_last_known(&self, name: &str) -> String {
        format!("{name} (last known)")
    }

    fn status_safeguards(&self) -> &'static str {
        "Safeguards"
    }

    fn safeguards_word(&self, state: Safeguards) -> &'static str {
        match state {
            Safeguards::Active => "active",
            Safeguards::Missing => "missing",
            Safeguards::Unknown => NOT_KNOWN,
        }
    }

    fn status_uptime(&self) -> &'static str {
        "Uptime"
    }

    fn duration(&self, seconds: u64) -> String {
        shared::duration(seconds)
    }

    fn status_cycles(&self) -> &'static str {
        "Cycles"
    }

    fn status_sampling(&self) -> &'static str {
        "Sampling"
    }

    fn sampling_rate(&self, cycle_ms: u32) -> String {
        shared::sampling_rate(&self.locale, cycle_ms)
    }

    fn log_strip_button(&self) -> &'static str {
        "Log"
    }

    fn log_strip_to_page(&self) -> &'static str {
        "To the log page"
    }

    fn log_reload(&self) -> &'static str {
        "Reload"
    }

    fn log_follow(&self) -> &'static str {
        "Follow"
    }

    fn close(&self) -> &'static str {
        "Close"
    }

    fn level_name(&self, level: &str) -> String {
        match level {
            "error" => "Error",
            "warn" => "Warning",
            "info" => "Info",
            "debug" => "Verbose",
            other => other,
        }
        .to_owned()
    }

    /// English writes the fraction of a second after a full stop, not a
    /// comma.
    fn tick(&self, unix_ms: u64) -> String {
        format!(
            "{}.{:03}",
            shared::moment(&self.locale, unix_ms),
            unix_ms % 1000
        )
    }

    fn log_empty(&self) -> &'static str {
        "No line at this level."
    }

    fn log_failed(&self) -> &'static str {
        "The service returned no lines."
    }

    fn log_offline(&self) -> &'static str {
        "No connection to the service – without it there are no lines to show."
    }

    fn log_back(&self, button: &str) -> String {
        format!("The connection to the service is back – “{button}” fetches the lines.")
    }

    fn skip_to_content(&self) -> &'static str {
        "Skip to content"
    }

    fn page_title(&self, page: &str) -> String {
        format!("{page} – HardwareCockpit")
    }

    fn reading(&self, value: Option<f64>, kind: &str) -> String {
        shared::reading(&self.locale, value, kind)
    }

    fn unit(&self, kind: &str, value: Option<f64>) -> String {
        shared::unit(&self.locale, kind, value)
    }

    fn unknown_reason(&self, code: &str) -> String {
        format!(
            "The reason came as a code this version of the window does not know: “{code}”. The service and the window probably come from different versions – which ones is shown under Info › Components."
        )
    }

    fn unknown_word(&self, code: &str) -> String {
        format!("{NOT_KNOWN} (“{code}”)")
    }

    fn with_key(&self, name: &str, key: &str) -> String {
        shared::with_key(name, key)
    }

    fn connected_as(&self, user: &str, service: &str, protocol: &str) -> String {
        format!("Connected as {user}. Service {service}, protocol version {protocol}.")
    }

    fn safeguards_why(&self, state: Safeguards) -> &'static str {
        match state {
            Safeguards::Active => {
                "The watchdog and the standby message are running: if the control loop stands still, the watchdog hands the fans back to the BIOS, and before standby HardwareCockpit does so itself."
            }
            Safeguards::Missing => {
                "The watchdog or the standby message did not start at start-up. Until the service next starts, all fans stay with the BIOS – the service's log says why."
            }
            Safeguards::Unknown => {
                "Without a connection to the service it is not known whether its safeguards are running."
            }
        }
    }

    fn sampling_why(&self, cycle_ms: u32) -> String {
        let seconds = shared::cycle_seconds(&self.locale, cycle_ms);
        format!(
            "The service reads the sensors once every {seconds} s and regulates at the same pace, as the configuration says. A changed length takes effect the next time the service starts."
        )
    }

    fn log_strip_key(&self) -> &'static str {
        "Ctrl+J"
    }

    fn log_strip_show(&self) -> &'static str {
        "Show the log under the page"
    }

    fn log_strip_hide(&self) -> &'static str {
        "Hide the log under the page"
    }

    fn palette_placeholder(&self) -> &'static str {
        "Page, sensor, fan or command…"
    }

    fn palette_search(&self) -> &'static str {
        "Search for a page, sensor, fan or command"
    }

    fn palette_recent(&self) -> &'static str {
        "Recent"
    }

    fn palette_pages(&self) -> &'static str {
        "Pages"
    }

    fn palette_sensors(&self) -> &'static str {
        "Sensors"
    }

    fn palette_controls(&self) -> &'static str {
        "Outputs"
    }

    fn palette_actions(&self) -> &'static str {
        "Commands"
    }

    fn palette_empty(&self, query: &str) -> String {
        format!("Nothing found for “{query}”.")
    }

    fn palette_select(&self) -> &'static str {
        "select"
    }

    fn palette_enter(&self) -> &'static str {
        "open"
    }

    fn palette_only_actions(&self) -> &'static str {
        "commands only"
    }

    fn palette_only_sensors(&self) -> &'static str {
        "sensors only"
    }

    fn palette_safety(&self) -> &'static str {
        "“Everything to the BIOS” acts at once, “Stop service” asks first."
    }

    fn palette_offline(&self) -> &'static str {
        "No connection to the service – readings are missing, and commands that need the service are locked."
    }

    fn palette_current(&self) -> &'static str {
        "current page"
    }

    fn palette_target(&self, page: &str) -> String {
        format!("→ {page}")
    }

    fn key_enter(&self) -> &'static str {
        "Enter"
    }

    fn key_esc(&self) -> &'static str {
        "Esc"
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one list an entry, as `PALETTE_WORDS` has them"
    )]
    fn palette_words(&self, finds: Finds) -> &'static [&'static str] {
        match finds {
            Finds::Overview => &["Dashboard", "Start", "Home", "Summary", "Readings"],
            Finds::Sensors => &[
                "Readings",
                "List",
                "Table",
                "Explorer",
                "Search",
                "Filter",
                "ID",
                "Identifier",
            ],
            Finds::Events => &["Log", "Messages", "Warnings", "Emergency"],
            Finds::Processor => &[
                "CPU",
                "Temperature",
                "TjMax",
                "TCC",
                "Emergency rule",
                "Throttle point",
                "Tctl",
                "Package",
                "Power",
                "Watt",
                "Watts",
                "Hardware",
                "Core",
                "Cores",
                "Chiplet",
                "Chiplets",
                "CCD",
                "Tdie",
            ],
            Finds::Graphics => &[
                "GPU",
                "Graphics",
                "Graphics card",
                "Video card",
                "Load",
                "Usage",
                "Engine",
                "Memory",
                "Power",
                "Clock",
                "Hardware",
            ],
            Finds::GraphicsIntegrated => &["Integrated", "iGPU", "Onboard"],
            Finds::GraphicsSensor => &["Graphics"],
            Finds::Memory => &[
                "RAM",
                "Memory",
                "Usage",
                "Commit charge",
                "Committed",
                "Commit",
                "Paging",
                "Page file",
                "Pagefile",
                "Standby",
                "Available",
                "Hardware",
            ],
            Finds::Drives => &[
                "SSD",
                "Hard drive",
                "HDD",
                "Drive",
                "Disk",
                "NVMe",
                "SATA",
                "SMART",
                "Health",
                "Lifetime",
                "Wear",
                "Temperature",
                "Storage",
                "Hardware",
            ],
            Finds::Wireless => &[
                "Wifi",
                "Radio",
                "Wi-Fi",
                "WLAN",
                "Networks",
                "Nearby",
                "Channel",
                "Band",
                "Neighbours",
                "Search",
                "Hardware",
            ],
            Finds::Network => &[
                "Network",
                "LAN",
                "Wi-Fi",
                "WLAN",
                "Ethernet",
                "Adapter",
                "Throughput",
                "Bandwidth",
                "Data rate",
                "Hardware",
            ],
            Finds::Battery => &[
                "Battery",
                "Charge level",
                "Charging",
                "Time left",
                "Capacity",
                "Notebook",
                "Hardware",
            ],
            Finds::Curves => &[
                "Curves",
                "Curve editor",
                "New profile",
                "Copy profile",
                "Profile overview",
                "Assign fans",
                "Assignment",
                "Fan curve",
                "Control",
                "Custom sensors",
                "Time average",
                "Mix",
                "Combination",
                "Offset",
            ],
            Finds::Control => &[
                "Control",
                "Actuator",
                "Output",
                "Fan",
                "Identify",
                "Prove writing",
                "Minimum",
                "Firmware",
                "BIOS",
                "Signal flow",
            ],
            Finds::Custom => &[
                "Custom sensor",
                "Custom sensors",
                "Computed",
                "Calculated",
                "Custom",
            ],
            Finds::Settings => &[
                "Options",
                "Preferences",
                "Export",
                "Import",
                "Emergency rule",
                "Threshold",
                "Language",
                "Sprache",
                "Unit",
                "Celsius",
                "Fahrenheit",
            ],
            Finds::Service => &[
                "Windows service",
                "Daemon",
                "Start type",
                "Startup type",
                "Autostart",
                "Restart",
                "Log level",
                "Event log",
            ],
            Finds::Controls => &["Fan", "Pump", "Output", "Speed", "rpm"],
            Finds::LogLevel => &["Log", "Logging", "Debug", "Verbose"],
            Finds::Info => &[
                "Version", "Licence", "Licences", "License", "Driver", "Info", "About",
            ],
            Finds::Sidebar => &[
                "Sidebar",
                "Collapse",
                "Expand",
                "Fold",
                "Navigation",
                "Room",
                "Space",
                "Column",
            ],
            Finds::Theme => &[
                "Theme",
                "Appearance",
                "Design",
                "Colour scheme",
                "Color scheme",
                "Look",
                "Mode",
            ],
            Finds::ThemeSystem => &["Windows", "Automatic", "Auto"],
            Finds::ThemeLight => &["Light", "Bright"],
            Finds::ThemeDark => &["Dark", "Night mode"],
            Finds::Profile => &["Profile", "Switch", "Change"],
            Finds::Setup => &["Wizard", "First-run setup", "Setup"],
            Finds::Calibrate => &["Calibration", "Measure", "Response curve"],
            Finds::RestoreBackup => &[
                "Backup",
                "Restore",
                "Copy",
                "Version",
                "Earlier",
                "Previous",
                "Undo",
                "Roll back",
            ],
            Finds::ExportConfig => &["Export", "Save", "File", "Save to file"],
            Finds::ImportConfig => &["Import", "Load", "File", "Open"],
            Finds::ResumeAll => &[
                "Firmware", "BIOS", "Control", "Resume", "Continue", "Reclaim", "Curves",
            ],
            Finds::ReleaseAll => &[
                "Firmware",
                "BIOS",
                "Emergency",
                "Safe",
                "Back",
                "Release",
                "Hand back",
                "Motherboard",
            ],
            // "BIOS", "Firmware" and "Motherboard" left out on purpose: they
            // are those of handing everything to the BIOS.
            Finds::StopService => &["End", "Halt", "Shut down", "Quit", "Switch off"],
            Finds::Quit => &["Exit", "End", "Program", "Notification area", "Tray"],
            Finds::Zoom => &[
                "Zoom",
                "Size",
                "Font size",
                "Text size",
                "Bigger",
                "Smaller",
                "Larger",
                "Enlarge",
                "Shrink",
                "Scale",
                "Magnify",
            ],
        }
    }

    fn kind_label<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "temperature" => "Temperature",
            "speed" => "Speed",
            "voltage" => "Voltage",
            "load" => "Load",
            "clock" => "Clock",
            "power" => "Power",
            "throughput" => "Throughput",
            "data" => "Memory",
            "count" => "Count",
            "duration" => "Duration",
            "signal" => "Signal",
            "current" => "Current",
            "flow" => "Flow",
            "energy" => "Energy",
            "level" => "Level",
            other => other,
        }
    }

    fn kind_words(&self, kind: &str) -> &'static [&'static str] {
        match kind {
            "load" => &["Usage", "Utilisation", "Utilization"],
            "data" => &["Amount of data", "RAM"],
            "power" => &["Watts"],
            "count" => &["Counter"],
            "duration" => &["Time", "Hours", "Power-on hours"],
            "signal" => &["Signal strength", "Reception", "Wi-Fi", "RSSI"],
            "current" => &["Amperes", "Amps"],
            "flow" => &["Flow rate", "Water cooling", "Litres"],
            "energy" => &["Watt-hours", "Capacity", "Battery"],
            "level" => &["Charge", "State of charge", "Battery"],
            _ => &[],
        }
    }

    fn reading_name<'a>(&self, reading: &'a str) -> &'a str {
        match reading {
            "package" => "Package",
            "tctl" => "Tctl",
            other => other,
        }
    }

    fn vendor_name<'a>(&self, vendor: &'a str) -> &'a str {
        match vendor {
            "intel" => "Intel",
            "amd" => "AMD",
            "nvidia" => "NVIDIA",
            other => other,
        }
    }

    fn build_name(&self, integrated: bool) -> &'static str {
        if integrated {
            "in the processor"
        } else {
            "dedicated card"
        }
    }

    fn reason(&self, code: &str, duty: Option<f64>, control: &str) -> String {
        let keeper = if control.starts_with("lpc/") || control.starts_with("mock/") {
            "BIOS"
        } else {
            "device"
        };
        let fixed = |what: &str| match duty {
            None => format!("{what} – controlled by the {keeper}"),
            Some(duty) => format!(
                "{what} – fixed value {} %",
                shared::decimal(&self.locale, duty)
            ),
        };
        match code {
            "curve" => "Curve".to_owned(),
            "manual" => "Fixed value".to_owned(),
            "blind" => fixed("Sensor failed"),
            "implausible" => fixed("Sensor implausible"),
            "hardware" => format!("Controlled by the {keeper}"),
            "emergency" => "Emergency".to_owned(),
            "calibration" => "Calibration".to_owned(),
            "proof" => "Proof run".to_owned(),
            "foreign" => format!("written by another program – handed back to the {keeper}"),
            // ADR-0272, as the German says it.
            "foreign_unreturned" => {
                format!("written by another program – not handed back to the {keeper}")
            }
            "undriveable" if duty.is_some() => format!("{UNDRIVEABLE} – full speed"),
            "undriveable" => UNDRIVEABLE.to_owned(),
            // Found on 2026-11-20, as the German says it.
            "undriveable_unreached" => format!("{UNDRIVEABLE} – {UNREACHED}"),
            "source_lost" if duty.is_some() => {
                "Emergency rule without a reading – full speed".to_owned()
            }
            "source_lost" => {
                format!("Emergency rule without a reading – controlled by the {keeper}")
            }
            "all_full" => "100 % on request".to_owned(),
            // ADR-0255, as the German says it.
            "stall_full" if duty.is_some() => {
                "Pump or CPU fan at a standstill – full speed".to_owned()
            }
            "stall_full" => {
                format!("Pump or CPU fan at a standstill – controlled by the {keeper}")
            }
            _ => self.unknown_word(code),
        }
    }

    fn sidebar_fold(&self) -> &'static str {
        "Collapse sidebar"
    }

    fn sidebar_unfold(&self) -> &'static str {
        "Expand sidebar"
    }

    fn sidebar_fold_key(&self) -> &'static str {
        "Ctrl+B"
    }

    fn sidebar_fold_why(&self) -> &'static str {
        "More room for the content"
    }

    fn sidebar_fold_fixed(&self) -> &'static str {
        "Window too narrow"
    }

    fn change_log_level(&self) -> &'static str {
        "Change log level…"
    }

    fn change_log_level_why(&self) -> &'static str {
        "Opens the “Service” page."
    }

    fn quit_app(&self) -> &'static str {
        "Quit HardwareCockpit"
    }

    fn quit_app_why(&self) -> &'static str {
        "Closes the window and the icon in the notification area – fan control carries on."
    }

    fn theme_command(&self, choice: &str) -> String {
        let name = match choice {
            "light" => "Light",
            "dark" => "Dark",
            _ => "System",
        };
        format!("Theme: {name}")
    }

    fn theme_why_palette(&self) -> &'static str {
        "Changes only how this window looks."
    }

    fn theme_in_force(&self) -> &'static str {
        "chosen"
    }

    fn zoom(&self) -> &'static str {
        "Zoom"
    }

    fn zoom_percent(&self, percent: u32) -> String {
        shared::zoom_percent(&self.locale, percent)
    }

    fn zoom_change(&self) -> &'static str {
        "Change zoom"
    }

    fn zoom_in(&self) -> &'static str {
        "Zoom in"
    }

    fn zoom_out(&self) -> &'static str {
        "Zoom out"
    }

    fn zoom_reset(&self) -> &'static str {
        "Reset zoom to 100 %"
    }

    fn zoom_in_key(&self) -> &'static str {
        "Ctrl+Plus"
    }

    fn zoom_out_key(&self) -> &'static str {
        "Ctrl+Minus"
    }

    fn zoom_reset_key(&self) -> &'static str {
        "Ctrl+0"
    }

    fn zoom_step_to(&self, percent: u32) -> String {
        format!("To {}", self.zoom_percent(percent))
    }

    fn zoom_now(&self, percent: u32) -> String {
        format!("Currently {}", self.zoom_percent(percent))
    }

    fn zoom_largest(&self) -> &'static str {
        "largest step"
    }

    fn zoom_smallest(&self) -> &'static str {
        "smallest step"
    }

    fn zoom_at_100(&self) -> &'static str {
        "already 100 %"
    }

    fn log_copied(&self) -> &'static str {
        "Copied."
    }

    fn start_connected(&self) -> &'static str {
        "Connecting to the service"
    }

    fn start_described(&self) -> &'static str {
        "Describing the computer"
    }

    fn start_sensors(&self) -> &'static str {
        "Sensors"
    }

    fn start_configured(&self) -> &'static str {
        "Configuration"
    }

    fn start_hour(&self) -> &'static str {
        "The last hour"
    }

    fn problem(&self, code: Option<&str>) -> String {
        match code {
            None => "No connection to the service.".to_owned(),
            Some("unreachable") => "The service is not running or cannot be reached.".to_owned(),
            Some("server_untrusted") => "An unknown process is answering on the service's pipe. HardwareCockpit has sent nothing and shows no values from it. Is the service running?".to_owned(),
            Some("protocol_mismatch") => format!(
                "The service and the window speak different protocol versions – one half was updated, the other was not. {REINSTALL}"
            ),
            Some("timeout") => "The service is not answering.".to_owned(),
            Some(other) => format!("No connection to the service. {}", self.unknown_reason(other)),
        }
    }

    fn connection_consequence(&self) -> &'static str {
        "If the service is still running, it keeps controlling. If it has ended, the BIOS controls all fans. This window cannot see which of the two applies."
    }

    fn connection_lost_at(&self, at: &str, lasted: &str) -> String {
        format!("Disconnected at {at}, {lasted} ago.")
    }

    fn outage_lasted(&self, seconds: u64) -> String {
        shared::outage_lasted(seconds)
    }

    fn moment(&self, unix_ms: u64) -> String {
        shared::moment(&self.locale, unix_ms)
    }

    fn stale(&self) -> &'static str {
        "No readings are arriving any more – the lists only show the names last reported."
    }

    fn last_readings_at(&self, at: &str) -> String {
        format!("The last readings are from {at}; the history charts end there.")
    }

    fn connection_retries(&self, seconds: u64) -> String {
        format!(
            "The window retries by itself every {seconds} s and connects as soon as the service answers."
        )
    }

    fn connection_retries_growing(&self) -> &'static str {
        "The window retries by itself at growing intervals, at least once a minute."
    }

    fn connection_start(&self, service: &str) -> String {
        format!(
            "Start the service: Windows Services › {service}, or in a command prompt run as administrator:"
        )
    }

    fn connection_start_by_hand(&self, service: &str) -> String {
        format!(
            "Or by hand: Windows Services › {service}, or in a command prompt run as administrator:"
        )
    }

    fn copy_command(&self) -> &'static str {
        "Copy command"
    }

    fn info_copy_path(&self) -> &'static str {
        "Copy path"
    }

    fn info_copy_address(&self) -> &'static str {
        "Copy address"
    }

    fn connection_log(&self) -> &'static str {
        "What the service last wrote is in:"
    }

    fn connection_log_default(&self) -> &'static str {
        "What the service last wrote is in the default location:"
    }

    fn service_start(&self) -> &'static str {
        "Start service"
    }

    fn service_start_asks(&self) -> &'static str {
        "Windows will ask for administrator rights."
    }

    fn service_start_connecting(&self) -> &'static str {
        "Service running – connecting…"
    }

    fn waiting_for_windows(&self) -> &'static str {
        "Waiting for Windows…"
    }

    fn service_runs_silent(&self) -> &'static str {
        "Windows reports the service as running, but it is not answering this window yet. The window keeps trying."
    }

    fn service_start_refusal(&self, code: &str, log: bool) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Nothing was started."),
            "timeout" => "The command line did not finish in time. This window only knows whether the service is running once it answers – it then connects by itself.".to_owned(),
            "cli_missing" => format!("The service was not started. {CLI_MISSING}"),
            "service_held" => format!("The service ended again at once: {SERVICE_HELD}"),
            "elevated_failed" | "unreachable" => format!(
                "The service could not be started. This window cannot see why – it may not be installed, may be disabled, or may have ended again straight away. {} shows whether it is installed and enabled.",
                if log {
                    "What it last wrote is in the folder below; Windows Services"
                } else {
                    "Windows Services"
                }
            ),
            "internal_error" => "Starting failed inside this program itself, not at the service (internal error). The way by hand below still works.".to_owned(),
            other => format!("Starting failed. {}", self.unknown_reason(other)),
        }
    }

    fn preset_name<'a>(&self, id: &'a str) -> &'a str {
        match id {
            "leise" => "Quiet",
            "ausgewogen" => "Balanced",
            "leistung" => "Performance",
            other => other,
        }
    }

    fn history_title(&self, kind: &str) -> String {
        match kind {
            "temperature" => "Temperature history".to_owned(),
            "speed" => "Speed history".to_owned(),
            other => format!("History: {}", self.kind_label(other)),
        }
    }

    fn charted(&self, drawn: usize, total: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a count of sensors")]
        let count = total as f64;
        self.locale.plural(
            count,
            format!("{drawn} of {total} sensor"),
            format!("{drawn} of {total} sensors"),
        )
    }

    fn why_four(&self) -> &'static str {
        "A chart draws four lines at most: more colours can no longer be told apart reliably – not with colour vision deficiency either."
    }

    fn pick_lines(&self) -> &'static str {
        "Which lines"
    }

    fn pick_open(&self) -> &'static str {
        "Choose lines"
    }

    fn picked(&self, drawn: usize, most: usize) -> String {
        format!("{drawn} of {most} chosen")
    }

    fn pick_full(&self) -> &'static str {
        "All slots are taken – one more tick removes the first one again."
    }

    fn pick_all(&self) -> &'static str {
        "This machine has no more sensors of this kind."
    }

    fn range_label(&self, minutes: u32) -> String {
        shared::range_label(minutes)
    }

    fn span_entry(&self, minutes: u32) -> String {
        shared::capitalised(&self.chart_window(minutes))
    }

    fn span_of(&self, chart: &str, minutes: u32) -> String {
        format!("Span: {chart}, {}", shared::range_label(minutes))
    }

    fn span_small(&self) -> &'static str {
        "Small charts"
    }

    fn span_small_of(&self, minutes: u32) -> String {
        format!("Span of the small charts, {}", shared::range_label(minutes))
    }

    fn chart_window(&self, minutes: u32) -> String {
        match minutes {
            60 => "last hour".to_owned(),
            1 => "last minute".to_owned(),
            hours if hours > 60 => format!("last {} hours", hours / 60),
            minutes => format!("last {minutes} minutes"),
        }
    }

    fn chart_band(&self) -> &'static str {
        "Range per pixel"
    }

    fn chart_band_why(&self) -> &'static str {
        "The span shown holds more readings than the chart is pixels wide. The area therefore shows the range per pixel – from the smallest to the largest value – and the line the mean."
    }

    fn chart_minutes(&self) -> &'static str {
        "before: per minute"
    }

    fn chart_minutes_said(&self, clock: &str) -> String {
        format!(
            "Before {clock}, summarised per minute: the line is the mean, the area runs from the lowest to the highest reading of the minute."
        )
    }

    fn chart_moment(&self, clock: &str, label: &str) -> String {
        format!("Marked at {clock}: {label}.")
    }

    fn chart_at(&self) -> &'static str {
        "Readings at this moment"
    }

    fn no_history(&self) -> &'static str {
        "No readings recorded yet."
    }

    fn chart_read(&self) -> &'static str {
        "Read values off the chart"
    }

    fn chart_keys(&self) -> &'static str {
        "Arrow keys: one measurement on, with Shift ten. Home and End: oldest and newest measurement. Esc: hide the crosshair."
    }

    fn chart_read_none(&self) -> &'static str {
        "No moment chosen"
    }

    fn chart_at_said(&self, when: &str, readings: &[(&str, Option<f64>, &str)]) -> String {
        let parts: Vec<String> = readings
            .iter()
            .map(|(name, value, kind)| match value {
                None => format!("{name} no measurement"),
                Some(_) => format!(
                    "{name} {}",
                    shared::reading_with_unit(&self.locale, *value, kind)
                ),
            })
            .collect();
        format!("{when}: {}", parts.join(", "))
    }

    fn chart_summary(&self) -> &'static str {
        "Summary of the period shown"
    }

    fn chart_line_summary(
        &self,
        name: &str,
        summary: &crate::charts::text::Summary,
        kind: &str,
    ) -> String {
        use crate::charts::text::Trend;
        if summary.current.is_none() {
            return format!("{name}: no readings in the period shown.");
        }
        let said = |value: Option<f64>| shared::reading_with_unit(&self.locale, value, kind);
        let trend = match summary.trend {
            None => "",
            Some(Trend::Rising) => ", rising",
            Some(Trend::Falling) => ", falling",
            Some(Trend::Steady) => ", steady",
        };
        format!(
            "{name}: now {}, lowest {}, highest {}, mean {}{trend}.",
            said(summary.current),
            said(summary.min),
            said(summary.max),
            said(summary.mean)
        )
    }

    fn with_unit(&self, title: &str, named: &str) -> String {
        shared::with_unit(title, named)
    }

    fn hour_now(&self) -> &'static str {
        "now"
    }

    fn hour_began(&self, seconds: f64) -> String {
        match shared::began(seconds) {
            shared::Began::Seconds(whole) => format!("{whole} s ago"),
            shared::Began::Minutes(minutes) => format!("{minutes} min ago"),
            shared::Began::Hours(hours) => format!("{hours} h ago"),
        }
    }

    fn hour_minute(&self) -> &'static str {
        "per minute"
    }

    fn hour_summary(&self, name: &str, lowest: &str, highest: &str, now: &str) -> String {
        format!("{name} over the record: lowest {lowest}, highest {highest}, now {now}.")
    }

    fn memory_in_use(&self) -> &'static str {
        "In use"
    }

    fn memory_standby(&self) -> &'static str {
        "Standby"
    }

    fn memory_standby_why(&self) -> &'static str {
        "Kept by Windows with old contents and handed out at once when a program needs memory."
    }

    fn memory_free(&self) -> &'static str {
        "Free"
    }

    fn memory_available(&self) -> &'static str {
        "Available"
    }

    fn data_like(&self, value: f64, like: f64) -> String {
        shared::data_like(&self.locale, value, like)
    }

    fn role_name<'a>(&self, role: &'a str) -> &'a str {
        match role {
            "cpu" => "CPU",
            "case" => "Case",
            "radiator" => "Radiator",
            "pump" => "Pump",
            other => other,
        }
    }

    // A reading that is not valid, and the trust of a chip's readings.

    fn value_as_of(&self, at: &str) -> String {
        format!("as of {at}")
    }

    fn value_stale(&self) -> &'static str {
        "stale"
    }

    fn value_stale_why(&self, at: Option<&str>) -> String {
        match at {
            None => "Stale value: the source no longer delivers valid readings. The last one is shown; a curve on this sensor is in its failure behaviour.".to_owned(),
            Some(at) => format!("Stale value, last valid at {at}: the source has delivered no valid readings since. The last one is shown; a curve on this sensor is in its failure behaviour."),
        }
    }

    fn value_missing(&self) -> &'static str {
        "missing"
    }

    fn value_missing_why(&self, at: Option<&str>) -> String {
        match at {
            None => "No reading: the service reports no value for this sensor.".to_owned(),
            Some(at) => format!(
                "No reading since {at}: the service no longer reports a value for this sensor."
            ),
        }
    }

    fn value_invalid(&self) -> &'static str {
        "invalid"
    }

    fn value_invalid_why(&self) -> &'static str {
        "The service reports this value as invalid, in a state this version of HardwareCockpit does not know."
    }

    fn moment_with_day(&self, unix_ms: u64) -> String {
        self.locale.moment(unix_ms, Moment::DayTime)
    }

    fn trust_mark(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("contradicted") => "Probably wrong",
            Some("from-tables") => "Unverified",
            Some("self-checked") => "Self-verified",
            _ => "",
        }
    }

    fn trust_why(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("contradicted") => {
                "The registers of this chip contradict the map HardwareCockpit reads them with. The values are shown anyway – whoever knows this board spots a wrong one at once, and only that way is the error ever found. Do not rely on them."
            }
            Some("from-tables") => {
                "What these registers mean comes from published register maps, not from the vendor's documentation, and has not been checked on any machine – this one included. The values are plausible and unconfirmed."
            }
            Some("self-checked") => {
                "The chip names its vendor, and HardwareCockpit addresses it correctly – both checked in registers with exactly one right answer. That proves the family and the access, not this one model; which model it is, the detection says. It is not yet confirmed against real hardware."
            }
            _ => "",
        }
    }

    // The overview's grid and the pieces every card draws.

    fn no_layout(&self) -> &'static str {
        "The service has not reported any hardware yet."
    }

    fn no_layout_offline(&self) -> &'static str {
        "Without a connection to the service, no hardware is known."
    }

    fn open_page(&self, name: &str) -> String {
        format!("Open page “{name}”")
    }

    fn no_reading(&self) -> &'static str {
        "No valid reading right now."
    }

    // The overview's band.

    fn system_state(&self) -> &'static str {
        "System status"
    }

    fn warmest_value(&self) -> &'static str {
        "Warmest reading"
    }

    fn emergency(&self) -> &'static str {
        "Emergency"
    }

    fn rule_active_why(&self) -> &'static str {
        "The emergency rule is holding all controlled fans at 100 % or handing them back to their device until the processor falls below the exit threshold. Fans without a profile stay controlled by the BIOS."
    }

    fn rule_active_devices_why(&self, names: &[&str], exit: Option<&str>) -> String {
        let quoted: Vec<String> = names.iter().map(|name| format!("“{name}”")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        let which = listed(&quoted);
        match (quoted.len(), exit) {
            (0, _) => self.rule_active_why().to_owned(),
            (1, Some(exit)) => format!(
                "The emergency rule is holding all controlled fans at 100 % or handing them back to their device until {which} falls below the exit threshold of {exit}. Fans without a profile stay controlled by the BIOS."
            ),
            (1, None) => format!(
                "The emergency rule is holding all controlled fans at 100 % or handing them back to their device until {which} falls below the exit threshold. Fans without a profile stay controlled by the BIOS."
            ),
            _ => format!(
                "The emergency rules are holding all controlled fans at 100 % or handing them back to their device until {which} fall below their exit thresholds. Fans without a profile stay controlled by the BIOS."
            ),
        }
    }

    fn emergency_why(&self) -> &'static str {
        "A temperature limit has been exceeded – all controlled fans run at 100 % or are back with their device."
    }

    fn emergency_action(&self) -> &'static str {
        "Check why the processor is getting so hot."
    }

    fn emergency_device_action(&self) -> &'static str {
        "Check why the graphics card or the drive is getting so hot – airflow in the case, dust, load."
    }

    fn alarm_to_processor(&self) -> &'static str {
        "Go to Processor"
    }

    fn emergency_entry(&self, at: &str) -> String {
        format!("entry at {at}")
    }

    fn emergency_source_lost(&self) -> &'static str {
        "Emergency rule without a reading"
    }

    fn emergency_source_lost_why(&self) -> &'static str {
        "The emergency rule gets no usable reading from any of its sources and so cannot trip: none at all, an impossible one, or one that has not moved for ten minutes despite changing load. Curves on this temperature go to their failure behaviour. If that lasts 30 seconds, HardwareCockpit hands every fan back to the BIOS – a USB output to full speed – until the reading has been back for 30 seconds."
    }

    fn bus_busy(&self) -> &'static str {
        "Hardware access in use"
    }

    fn bus_busy_why(&self, prefixes: &[String]) -> String {
        format!(
            "Another program is holding access to {}. HardwareCockpit waits instead of cutting in: the readings there are missing, and HardwareCockpit drives the fans connected there again only once access is free. Close the program that is holding it.",
            prefixes.join(", ")
        )
    }

    fn bus_held_why(&self, prefixes: &[String], held: &[String]) -> String {
        format!(
            "Another program is holding access to {}. HardwareCockpit waits instead of cutting in: the readings there are missing, and the fans taken over on {} stay at their last duty until access is free – neither full speed nor the handback reaches them. Close the program that is holding it.",
            prefixes.join(", "),
            held.join(", ")
        )
    }

    fn readings_overdue(&self, at: &str) -> String {
        format!("No readings have arrived since {at}, although the connection is up.")
    }

    fn state_overdue(&self) -> &'static str {
        "Readings stale"
    }

    fn messages_disconnected(&self) -> &'static str {
        "No connection to the service – what it reports cannot be seen right now."
    }

    fn alarms_heading(&self) -> &'static str {
        "Alarms"
    }

    fn alarms_none(&self) -> &'static str {
        "No alarm."
    }

    fn alarm_acknowledge(&self) -> &'static str {
        "Acknowledge"
    }

    fn alarms_acknowledge_all(&self) -> &'static str {
        "Acknowledge all"
    }

    fn alarms_acknowledge_failed(&self) -> &'static str {
        "The service did not accept the acknowledgement – please try again."
    }

    fn alarms_locked(&self) -> &'static str {
        "Acknowledging needs the “Operate” right – anyone can see these alarms."
    }

    fn alarm_rank(&self, priority: &str, cleared: bool) -> String {
        if cleared {
            return "CLEARED".to_owned();
        }
        match priority {
            "high" => "HIGH".to_owned(),
            "medium" => "MEDIUM".to_owned(),
            other => other.to_uppercase(),
        }
    }

    fn alarm_title(&self, code: &str, name: Option<&str>) -> String {
        let it = name.map_or_else(String::new, |name| format!(" “{name}”"));
        match code {
            "emergency" if name.is_some() => {
                format!(
                    "Emergency from{it} – all controlled fans at 100 % or back with their device"
                )
            }
            "emergency" => {
                "Emergency – all controlled fans at 100 % or back with their device".to_owned()
            }
            "pump_stopped" => format!("Pump{it} at a standstill"),
            "fan_stopped" => format!("Fan{it} at a standstill"),
            "emergency_source_lost" => "Emergency rule without a reading".to_owned(),
            "sensor_failed" if name.is_none() => "Curve without a reading".to_owned(),
            "sensor_failed" => format!("Curve of{it} without a reading"),
            "foreign_writer" if name.is_none() => {
                "Another program is controlling an output".to_owned()
            }
            "foreign_writer" => format!("Another program is controlling{it}"),
            "bus_held" if name.is_none() => BUS_HELD.to_owned(),
            "bus_held" => format!("Access to{it} blocked"),
            "control_undriveable" if name.is_none() => UNDRIVEABLE_TITLE.to_owned(),
            "control_undriveable" => format!("Output{it} {UNDRIVEABLE}"),
            "state_unreadable" => STATE_UNREADABLE.to_owned(),
            _ => format!("Alarm{it}: {}", self.unknown_word(code)),
        }
    }

    fn alarm_consequence(
        &self,
        code: &str,
        priority: &str,
        duty: Option<f32>,
        held_s: Option<f32>,
    ) -> String {
        let driven = duty.map_or_else(String::new, |duty| {
            let held = held_s.map_or_else(String::new, |held| {
                format!(" for {} s", shared::rounded(held))
            });
            format!("Duty {} %, speed 0{held}. ", shared::rounded(duty))
        });
        match code {
            "emergency" => format!(
                "All controlled fans run at 100 % or are back with their device. {}",
                self.emergency_action()
            ),
            "pump_stopped" => format!("{driven}{PUMP_STOPPED_ACTION}"),
            "fan_stopped" if priority == "high" => format!("{driven}{CPU_FAN_STOPPED_ACTION}"),
            "fan_stopped" => format!("{driven}Check the cables and identify the fan."),
            "emergency_source_lost" => format!("The emergency rule has no credible reading and could not trip. {SOURCE_LOST_AFTER} Look on the Processor page."),
            "sensor_failed" => format!(
                "{}; the output is in its failure behaviour. Open the curve.",
                held_s.map_or_else(
                    || "The curve has no reading".to_owned(),
                    |held| format!(
                        "The curve has had no reading for over {} s",
                        shared::rounded(held)
                    )
                )
            ),
            "foreign_writer" => "HardwareCockpit has handed the output back to the BIOS and no longer controls it – the emergency rule does not trip there either. Reclaim it once the other program has ended.".to_owned(),
            "bus_held" => BUS_HELD_ACTION.to_owned(),
            "control_undriveable" => UNDRIVEABLE_ACTION.to_owned(),
            "state_unreadable" => STATE_UNREADABLE_WHY.to_owned(),
            _ => String::new(),
        }
    }

    /// ADR-0272, as the German says it.
    fn foreign_unreturned_action(&self) -> &'static str {
        "HardwareCockpit could not hand the output back to the BIOS – the other program alone controls it, and the emergency rule does not trip there either. Reclaim it once the other program has ended."
    }

    fn undriveable_unreached_action(&self) -> &'static str {
        UNREACHED_ACTION
    }

    fn alarm_since(&self, at: &str) -> String {
        format!("since {at}")
    }

    fn alarm_acknowledged(&self) -> &'static str {
        "acknowledged"
    }

    fn alarm_cleared(&self, at: &str) -> String {
        format!("cleared {at}")
    }

    fn alarm_to_control(&self) -> &'static str {
        "Go to Outputs"
    }

    fn alarm_to_curves(&self) -> &'static str {
        "Open curve"
    }

    fn alarm_to_graphics(&self, index: usize, count: usize) -> String {
        format!("Go to {}", self.graphics_label(index, count))
    }

    fn alarm_to_drives(&self) -> &'static str {
        "Go to Drives"
    }

    fn alarm_reclaim(&self) -> &'static str {
        "Reclaim"
    }

    fn unsaved_changes(&self) -> &'static str {
        "unsaved changes"
    }

    fn close_unsaved(&self, names: &[String]) -> String {
        self.unsaved_asking(names, "Close the window anyway?")
    }

    fn close_unsaved_body(&self) -> &'static str {
        "Without saving, the draft is lost. What is saved still applies."
    }

    fn close_discard(&self) -> &'static str {
        "Close without saving"
    }

    fn close_keep_editing(&self) -> &'static str {
        "Keep editing"
    }

    fn close_apply(&self) -> &'static str {
        "Apply and close"
    }

    fn quit_unsaved(&self, names: &[String]) -> String {
        self.unsaved_asking(names, "Quit HardwareCockpit anyway?")
    }

    fn quit_discard(&self) -> &'static str {
        "Quit without saving"
    }

    fn quit_apply(&self) -> &'static str {
        "Apply and quit"
    }

    fn messages_open(&self) -> &'static str {
        "Show messages"
    }

    fn messages(&self) -> &'static str {
        "Messages"
    }

    fn window_buttons(&self) -> &'static str {
        "Window"
    }

    fn window_minimise(&self) -> &'static str {
        "Minimise"
    }

    fn window_maximise(&self) -> &'static str {
        "Maximise"
    }

    fn window_restore(&self) -> &'static str {
        "Restore down"
    }

    fn window_close(&self) -> &'static str {
        "Close"
    }

    fn navigation(&self) -> &'static str {
        "Main navigation"
    }

    fn status_bar(&self) -> &'static str {
        "Service status"
    }

    fn log_strip(&self) -> &'static str {
        "Log strip"
    }

    fn log_strip_height(&self) -> &'static str {
        "Height of the log strip"
    }

    fn log_strip_press(&self) -> &'static str {
        "Drag to change the height. A click, Enter or Space switches between the usual height and the largest; the arrow keys change it by a line, Home and End to the smallest and the largest."
    }

    fn log_strip_lines(&self) -> &'static str {
        "Log lines – a line opens it on the log page"
    }

    fn start_steps(&self) -> &'static str {
        "Getting the window ready"
    }

    fn start_step_state(&self, state: &str) -> &'static str {
        match state {
            "running" => "in progress",
            "done" => "done",
            "failed" => "failed",
            _ => "waiting",
        }
    }

    fn dismiss(&self) -> &'static str {
        "Close message"
    }

    fn palette(&self) -> &'static str {
        "Command palette"
    }

    fn profile_tabs(&self) -> &'static str {
        "Profiles"
    }

    fn new_from_template(&self) -> &'static str {
        "New curve from template"
    }

    fn add_curve(&self) -> &'static str {
        "Add curve"
    }

    fn profile_menu(&self, profile: &str) -> String {
        format!("Actions for profile “{profile}”")
    }

    fn curve_menu(&self, curve: &str) -> String {
        format!("Actions for curve “{curve}”")
    }

    fn profile_name_for(&self, profile: &str) -> String {
        format!("New name for “{profile}”")
    }

    fn zoom_name(&self, percent: u32) -> String {
        format!("Zoom {}, change", self.zoom_percent(percent))
    }

    fn explanation_open(&self) -> &'static str {
        "Show explanation"
    }

    fn explanation(&self) -> &'static str {
        "Explanation"
    }

    fn explanation_of(&self, topic: &str) -> String {
        format!("Explanation: {topic}")
    }

    fn curve_name(&self) -> &'static str {
        "Curve name"
    }

    fn plot_point_label(&self, index: usize, count: usize) -> String {
        format!("Point {} of {count}", index + 1)
    }

    fn curve_point_role(&self) -> &'static str {
        "Point"
    }

    fn curve_point_keys(&self, rpm: bool, big_step: f64) -> String {
        let value = if rpm { "Speed" } else { "Duty" };
        format!(
            "Arrows ←/→: temperature, ↑/↓: {value}, with Shift in steps of {big_step}; Escape takes the steps back. Insert adds a point beside it, Del removes it."
        )
    }

    fn now_said(
        &self,
        celsius: f64,
        target: Option<f64>,
        actual: Option<f64>,
        why: Option<&str>,
        si: &str,
    ) -> String {
        let spoken = if si == self.si_rpm() {
            "revolutions per minute"
        } else {
            "per cent"
        };
        let parts: Vec<String> = [
            target.map(|target| format!("target {} {spoken} (hollow circle)", target.round())),
            actual.map(|actual| format!("actual {} {spoken} (filled dot)", actual.round())),
        ]
        .into_iter()
        .flatten()
        .collect();
        let reason = why.map_or_else(String::new, |why| format!(" – {why}"));
        format!(
            "Operating point at {}: {}{reason}.",
            self.locale.temperature(celsius, Places::default()),
            parts.join(", ")
        )
    }

    fn band_said(&self, held: f64, from: f64, to: f64, room: f64) -> String {
        let degrees = |celsius: f64| self.locale.temperature(celsius, Places::to(1));
        format!(
            "The curve holds {}; its hysteresis band runs from {} to {}, {} more before it reacts.",
            degrees(held),
            degrees(from),
            degrees(to),
            self.locale.temperature_delta(room, Places::to(1))
        )
    }

    fn plot_point_value(&self, celsius: f64, value: f64, si: &str) -> String {
        let spoken = if si == self.si_rpm() {
            "revolutions per minute"
        } else {
            "per cent"
        };
        format!(
            "{}, {} {spoken}",
            self.locale.temperature(celsius, Places::default()),
            value.round()
        )
    }

    fn board_choose(&self) -> &'static str {
        "Choose readings"
    }

    fn board_values(&self) -> &'static str {
        "Motherboard readings"
    }

    fn control_duty(&self) -> &'static str {
        "Duty"
    }

    fn control_speed(&self) -> &'static str {
        "Speed"
    }

    fn control_source(&self) -> &'static str {
        "Source"
    }

    fn control_source_many(&self) -> &'static str {
        "several sensors"
    }

    fn control_source_none(&self) -> &'static str {
        "no sensor"
    }

    fn follows_curve(&self) -> &'static str {
        "follows"
    }

    fn control_follows(&self, curve: &str) -> String {
        format!("follows {curve}")
    }

    fn control_fixed(&self, percent: f64) -> String {
        format!(
            "fixed at {} %",
            self.locale.figure(percent, Digits::most(0))
        )
    }

    fn control_by_itself(&self, control: &str) -> String {
        let keeper = if control.starts_with("lpc/") || control.starts_with("mock/") {
            "BIOS"
        } else {
            "device"
        };
        format!("the {keeper} controls it")
    }

    fn curve_kind<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "graph" => "Graph",
            "linear" => "Linear",
            "flat" => "Fixed",
            "mix" => "Combination",
            "trigger" => "Trigger",
            "sync" => "Sync",
            "auto" => "Target",
            other => other,
        }
    }

    fn mix_operation<'a>(&self, operation: &'a str) -> &'a str {
        match operation {
            "max" => "Maximum",
            "min" => "Minimum",
            "average" => "Average",
            "sum" => "Sum",
            "subtract" => "Difference",
            other => other,
        }
    }

    fn cycle(&self) -> &'static str {
        "Control cycle"
    }

    fn cycle_every(&self, seconds: f64, cycles: f64) -> Option<String> {
        if !seconds.is_finite() || !cycles.is_finite() || cycles < 1.0 {
            return None;
        }
        Some(format!(
            "{} s per cycle",
            self.locale.figure(seconds / cycles, Digits::exactly(1))
        ))
    }

    #[expect(clippy::cast_precision_loss, reason = "a count of cycles")]
    fn cycles_said(&self, cycles: u64) -> String {
        let count = self.locale.figure(cycles as f64, Digits::default());
        self.locale.plural(
            cycles as f64,
            format!("{count} cycle"),
            format!("{count} cycles"),
        )
    }

    fn regulation_outputs(&self) -> &'static str {
        "Outputs of the control loop"
    }

    fn output_opens(&self, name: &str) -> String {
        format!("Open “{name}” on the page “{}”", self.control())
    }

    fn trouble_foreign(&self) -> &'static str {
        "Another program"
    }

    fn trouble_full(&self) -> &'static str {
        "runs at full"
    }

    fn trouble_unreached(&self) -> &'static str {
        UNREACHED
    }

    fn overview_alarms_waiting(&self, count: usize) -> String {
        format!(
            "{} – not yet acknowledged",
            self.alarms_unacknowledged(count)
        )
    }

    fn overview_alarms_open(&self, count: usize) -> String {
        format!(
            "{} – acknowledged, but still active",
            self.alarms_open(count)
        )
    }

    fn overview_alarms_where(&self) -> &'static str {
        "You can acknowledge an alarm on its output's card or in the list behind the state in the top bar."
    }

    fn open_events(&self) -> &'static str {
        "Open event history"
    }

    fn warning(&self, code: &str) -> String {
        match code {
            "driver_unavailable" => {
                "The kernel driver is not available – motherboard sensors are missing.".to_owned()
            }
            "driver_outdated" => {
                "The kernel driver is too old – motherboard sensors are missing.".to_owned()
            }
            "driver_untrusted" => {
                "The kernel driver's library carries no valid signature – motherboard sensors are missing."
                    .to_owned()
            }
            "driver_certificate_new" => {
                "PawnIO is signed with a certificate this version of HardwareCockpit does not know yet – motherboard sensors are missing."
                    .to_owned()
            }
            "driver_library_outdated" => {
                "The kernel driver's library is too old – motherboard sensors are missing.".to_owned()
            }
            "driver_too_new" => {
                "The kernel driver is too new – motherboard sensors are missing.".to_owned()
            }
            "no_mainboard_chip" => "No supported motherboard chip was detected.".to_owned(),
            "emergency_unarmed" => {
                "The emergency rule has no source – HardwareCockpit does not take over any fan.".to_owned()
            }
            "unguarded" => {
                "A safeguard of the service has not started – HardwareCockpit does not take over any fan."
                    .to_owned()
            }
            "data_directory_unsafe" => {
                "The service's data folder could not be secured – HardwareCockpit does not take over any fan."
                    .to_owned()
            }
            other => format!(
                "The service reports something this version of the window does not know: “{other}”."
            ),
        }
    }

    fn warning_why(&self, code: &str) -> Option<&'static str> {
        match code {
            "driver_unavailable" => Some(
                "Without the driver HardwareCockpit cannot reach the motherboard chip; its temperatures and fans are then missing.",
            ),
            "driver_outdated" => Some(
                "The installed version of PawnIO is older than the one this version of HardwareCockpit uses. Which modules an older one runs has not been checked – so HardwareCockpit does not use it, and the motherboard's sensors and fans are missing until the version supplied is installed.",
            ),
            "driver_untrusted" => Some(
                "HardwareCockpit loads PawnIOLib.dll from PawnIO's folder only when Windows confirms its signature and it comes from PawnIO's publisher. Here it does not – the file has been replaced or is damaged. Without it HardwareCockpit cannot reach the motherboard chip; its temperatures and fans are missing, and the fans stay with the BIOS. Installing PawnIO again puts the file back.",
            ),
            "driver_certificate_new" => Some(
                "HardwareCockpit loads PawnIOLib.dll from PawnIO's folder only with a certificate of PawnIO's publisher that it knows. The file here comes from the publisher, but this version of HardwareCockpit does not know its certificate yet. An update of HardwareCockpit uses PawnIO again; installing PawnIO again changes nothing. Until then HardwareCockpit cannot reach the motherboard chip; its temperatures and fans are missing, and the fans stay with the BIOS.",
            ),
            "driver_library_outdated" => Some(
                "PawnIO's folder holds an older PawnIOLib.dll than this version of HardwareCockpit uses. So HardwareCockpit does not load it: without it HardwareCockpit cannot reach the motherboard chip; its temperatures and fans are missing, and the fans stay with the BIOS. Installing the version of PawnIO that came with HardwareCockpit puts the right file back.",
            ),
            "driver_too_new" => Some(
                "The installed version of PawnIO has a newer interface than this version of HardwareCockpit knows. Its calls may expect something other than before – so HardwareCockpit does not use it, and the motherboard's sensors and fans are missing until HardwareCockpit is updated. Until then the fans stay with the BIOS.",
            ),
            "no_mainboard_chip" => Some(
                "This motherboard has no chip that HardwareCockpit reliably knows. It is therefore neither read nor written to.",
            ),
            "emergency_unarmed" => Some(
                "The emergency rule brings all controlled fans to 100 % when the processor reaches its limit. For that, HardwareCockpit must be able to read its temperature – here it cannot, for instance because the processor is too new or too old or the driver is missing. Without this safeguard HardwareCockpit takes over no fan; they stay with the BIOS.",
            ),
            "unguarded" => Some(
                "Every fan taken over comes with two safeguards: the watchdog, which notices a control loop that hangs and has the service restarted, and Windows' message before standby, on which HardwareCockpit hands the fans back to the BIOS. One of them did not start at start-up – the service's log says why. Until the next start all fans stay with the BIOS.",
            ),
            "data_directory_unsafe" => Some(
                "In its data folder (%ProgramData%\\HardwareCockpit) the service keeps the configuration and the saved state of the fans. Another account created it or redirected it to another place, and the service could not put that right. So it only reads: it writes nothing there and takes over no fan – they stay with the BIOS. An administrator removes what is in the way and restarts the service; the Windows event log has an entry about it.",
            ),
            _ => None,
        }
    }

    fn driver_versions(&self, installed: &str, minimum: &str) -> String {
        format!("{installed} is installed; HardwareCockpit uses {minimum} or later.")
    }

    fn driver_install(&self) -> &'static str {
        "Install driver"
    }

    /// "Update" where the German says "erneuern": the English word for
    /// putting a newer package over an older one.
    fn driver_renew(&self) -> &'static str {
        "Update driver"
    }

    fn driver_installing(&self) -> &'static str {
        "Installing driver…"
    }

    fn driver_installed(&self) -> &'static str {
        "The driver is installed, and the service has been restarted."
    }

    fn driver_reboot(&self) -> &'static str {
        "The driver is installed and needs the computer to be restarted. Until then HardwareCockpit only reads and controls no fans."
    }

    fn driver_install_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Nothing was installed."),
            "timeout" => "The command line did not finish in time. This window shows whether the driver is installed as soon as the service reports it.".to_owned(),
            "cli_missing" => format!("The driver was not installed. {CLI_MISSING}"),
            "elevated_failed" | "unreachable" => "The driver could not be installed, or the service did not start again afterwards. “hwcockpit driver install” in a command prompt running as administrator says why. If the driver's setup program is missing, installing HardwareCockpit again puts it back.".to_owned(),
            // Decided on 2026-11-14: as the command line says it
            // (`driver_setup_altered` in `crates/hwcockpit/src/words/en.rs`).
            "setup_altered" => "The driver's setup program is not the one that came with HardwareCockpit: its checksum (SHA-256) does not match, so it was not started, and nothing was installed. Installing HardwareCockpit again puts the right one back.".to_owned(),
            // ADR-0248, decided on 2026-11-15: the restart after the setup
            // found another run of the service holding the hardware.
            "service_held" => format!("The driver is installed, but the service ended again at once after the restart: {SERVICE_HELD}"),
            "internal_error" => "Installing failed inside this program itself, not at the driver (internal error). It can be done by hand with “hwcockpit driver install” in a command prompt running as administrator.".to_owned(),
            other => format!("Installing failed. {}", self.unknown_reason(other)),
        }
    }

    fn release_all(&self) -> &'static str {
        "Everything to the BIOS"
    }

    fn resume_all(&self) -> &'static str {
        "Resume control"
    }

    fn needs_operate_release(&self) -> &'static str {
        "Handing over needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn needs_operate_resume(&self) -> &'static str {
        "Resuming needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn active_profile(&self) -> &'static str {
        "Active profile"
    }

    fn needs_operate_profile(&self) -> &'static str {
        "Switching needs the “Operate” right. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn profile_switched(&self, name: &str) -> String {
        format!("Profile “{name}” is active.")
    }

    fn profile_switched_why(&self) -> &'static str {
        "The fans follow its curves from the next control cycle on."
    }

    fn profile_regulates_nothing(&self) -> &'static str {
        "This profile controls no fan – every output now follows the BIOS."
    }

    fn profile_not_switched(&self) -> &'static str {
        "Profile not switched."
    }

    fn profile_refusal(&self, code: &str) -> String {
        match code {
            "not_found" => "This profile no longer exists – perhaps it was just removed.".to_owned(),
            "unauthorized" => self.needs_operate_profile().to_owned(),
            "validation_failed" => "The service refused the switch: it would make the configuration invalid.".to_owned(),
            "unreachable" => "The service is not running or cannot be reached – nothing was switched. Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.".to_owned(),
            "timeout" => "The service did not answer – the switch shows whether the profile changed as soon as the service answers again.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn activate_profile(&self, name: &str) -> String {
        format!("Activate profile “{name}”")
    }

    fn profile_in_force(&self) -> &'static str {
        "active"
    }

    fn needs_service(&self) -> &'static str {
        "Needs the service"
    }

    fn needs_operate_right(&self) -> &'static str {
        "Needs “Operate”"
    }

    fn board_name(&self, name: &str) -> String {
        match name {
            "+3V Standby" => format!(
                "{} standby",
                shared::rail_name(&self.locale, "+3.3V").unwrap_or_else(|| name.to_owned())
            ),
            "CMOS Battery" => "CMOS battery".to_owned(),
            other => shared::rail_name(&self.locale, other).unwrap_or_else(|| other.to_owned()),
        }
    }

    fn board_choice(&self) -> &'static str {
        "Readings in the system status"
    }

    fn board_choice_hint(&self) -> &'static str {
        "What is ticked stands in the system status. Of the motherboard's temperatures, only what is ticked counts as the warmest reading. An empty name field gives back the hardware's name."
    }

    fn board_first_choice(&self) -> &'static str {
        "Nothing chosen yet – the first choice stands: temperatures that can be right, fans that turn, and voltages with something on them."
    }

    fn board_restore(&self) -> &'static str {
        "Restore the first choice"
    }

    fn board_divided(&self) -> &'static str {
        "divider from board table"
    }

    fn board_divided_why(&self) -> &'static str {
        "The voltage at the pin, converted with the divider the board table names for this board – not checked on this board."
    }

    fn needs_operate_board(&self) -> &'static str {
        "Choosing and renaming needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn setting_needs_service(&self) -> &'static str {
        "Nothing can be changed without a connection to the service: it holds the configuration, and only it writes it."
    }

    fn board_group<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "temperature" => "Temperatures",
            "speed" => "Fans",
            "voltage" => "Voltages",
            other => other,
        }
    }

    fn board_show(&self, name: &str) -> String {
        format!("Show “{name}” in the system status")
    }

    fn board_rename(&self, hardware: &str) -> String {
        format!("Name for “{hardware}”")
    }

    fn doubt_mark<'a>(&self, doubt: &'a str) -> &'a str {
        match doubt {
            "no_sensor" => "no sensor?",
            "no_fan" => "no fan?",
            "stands" => "stopped",
            "unused" => "unused?",
            "unconnected" => "unconnected per board table",
            "unread" => "no reading",
            other => other,
        }
    }

    fn doubt_why(&self, doubt: &str) -> String {
        match doubt {
            "no_sensor" => format!(
                "Reads {} or more for the whole hour, or fell below {} – there is probably no sensor on this input.",
                self.locale.temperature(100.0, Places::default()),
                self.locale.temperature(10.0, Places::default())
            ),
            "no_fan" => "0 rpm although the output drives it the whole time – there is probably no fan on this header.".to_owned(),
            "stands" => "Stopped – 0 rpm with the output at 0 or no output read.".to_owned(),
            "unused" => format!(
                "Stays below {} V – there is probably nothing connected to this input.",
                self.locale.figure(0.2, Digits::default())
            ),
            "unconnected" => "The board table lists this input as not connected on this board.".to_owned(),
            "unread" => "Has given no value in the whole time on record – the chip has probably switched this input off.".to_owned(),
            _ => String::new(),
        }
    }

    fn store_refusal(&self, code: &str, warnings: &str) -> String {
        match code {
            "needs_confirmation" if warnings.is_empty() => {
                "The service warns about this change. It cannot be confirmed here.".to_owned()
            }
            "needs_confirmation" => format!(
                "The service warns about this change: {warnings} It cannot be confirmed here."
            ),
            other => self.save_problem(other),
        }
    }

    fn save_problem(&self, code: &str) -> String {
        match code {
            "conflict" => "Somebody else has saved in the meantime. Reload the configuration and carry your change over to it.".to_owned(),
            "validation_failed" => "The service rejected the configuration.".to_owned(),
            "needs_manage" => "That needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”.".to_owned(),
            "unauthorized" => "Making changes needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account.".to_owned(),
            "unreachable" => "The service is not running or cannot be reached – nothing was saved. Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.".to_owned(),
            "timeout" => "The service did not answer – whether anything was saved is unknown. Reload the configuration.".to_owned(),
            "protocol_error" => format!("The service and the window do not understand each other – they probably come from different versions; which ones is shown under Info › Components. {REINSTALL}"),
            other => self.unknown_reason(other),
        }
    }

    fn setup_heading(&self) -> &'static str {
        "Setup"
    }

    fn setup_offer(&self) -> &'static str {
        "HardwareCockpit does not control any fan yet – all outputs follow the BIOS."
    }

    fn setup_what(&self) -> &'static str {
        "Four steps: detect hardware, calibrate fans, choose a preset, done."
    }

    fn start_setup(&self) -> &'static str {
        "Start setup"
    }

    fn setup_not_now(&self) -> &'static str {
        "Later"
    }

    fn setup_hide(&self) -> &'static str {
        "Hide"
    }

    fn setup_no_writable(&self) -> &'static str {
        "There is nothing to set up on this computer: HardwareCockpit found no output this build may drive – writing is not yet verified for the chip on this mainboard, or there is none. The fans stay with the BIOS; HardwareCockpit shows the readings all the same."
    }

    fn setup_needs_operate(&self) -> &'static str {
        "Setting up needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    // The overview's row of the hardware.

    fn cpu_temperature(&self) -> &'static str {
        "Temperature"
    }

    fn cpu_cores(&self) -> &'static str {
        "Cores"
    }

    fn cpu_peak(&self) -> &'static str {
        "Peak"
    }

    fn cpu_power(&self) -> &'static str {
        "Power"
    }

    fn cpu_spread(&self) -> &'static str {
        "Spread"
    }

    fn chiplet_peak(&self) -> &'static str {
        "Warmest chiplet"
    }

    fn chiplet_spread(&self) -> &'static str {
        "Spread across chiplets"
    }

    fn throttle_point(&self) -> &'static str {
        "Throttle point"
    }

    fn core_band(&self, low: f64, high: f64) -> String {
        format!(
            "{} – {}",
            self.locale.temperature_figure(low, Places::default()),
            self.locale.temperature(high, Places::default())
        )
    }

    fn core_band_marked(&self, low: f64, high: f64, mark: f64) -> String {
        format!(
            "{} · {} {}",
            self.core_band(low, high),
            self.throttle_point().to_lowercase(),
            self.locale.temperature(mark, Places::default())
        )
    }

    fn spread(&self, kelvin: f64) -> String {
        self.locale.temperature_delta(kelvin, Places::default())
    }

    fn graphics_engines(&self) -> &'static str {
        "Engines"
    }

    fn engine_share(&self, shown: usize, all: usize) -> String {
        format!("{shown} of {all}")
    }

    fn graphics_load(&self) -> &'static str {
        "Load"
    }

    fn dedicated_memory(&self) -> &'static str {
        "Dedicated memory"
    }

    fn shared_memory(&self) -> &'static str {
        "Shared memory"
    }

    fn graphics_missing(&self, index: usize, count: usize) -> String {
        if count == 0 {
            "The service reports no graphics. The graphics in Intel processors and NVIDIA and AMD cards are read.".to_owned()
        } else {
            let only = if count == 1 {
                "one".to_owned()
            } else {
                count.to_string()
            };
            format!(
                "This address names {GRAPHICS} {}, but the service reports only {only}.",
                index + 1
            )
        }
    }

    fn graphics_read_only_why(&self) -> &'static str {
        "HardwareCockpit only reads the graphics – nothing on them is adjusted."
    }

    fn load_total(&self) -> &'static str {
        "Total"
    }

    fn load_no_reading(&self) -> &'static str {
        "No value yet – the load only follows from two measurements."
    }

    fn load_total_why(&self) -> &'static str {
        "Total is the highest load of any engine – Task Manager counts the same way."
    }

    fn engine_scale(&self) -> &'static str {
        "Running time divided by elapsed time, 0 to 100 %"
    }

    fn engine_count(&self, count: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a handful of engines")]
        self.locale.plural(
            count as f64,
            "1 engine".to_owned(),
            format!("{count} engines"),
        )
    }

    fn engines_rested(&self, count: usize, others: bool) -> String {
        if others {
            format!("{count} more without load in the last hour")
        } else if count == 1 {
            "Without load in the last hour".to_owned()
        } else {
            format!("All {count} without load in the last hour")
        }
    }

    fn graphics_history(&self) -> &'static str {
        "History"
    }

    fn graphics_chart_choice(&self) -> &'static str {
        "Reading in the chart"
    }

    fn memory(&self) -> &'static str {
        "Memory"
    }

    fn of(&self) -> &'static str {
        "of"
    }

    fn memory_share(&self, percent: f64) -> String {
        format!("{} % used", self.locale.figure(percent, Digits::most(0)))
    }

    fn memory_scale(&self, total: &str) -> String {
        format!("Shared memory: 0 to {total}, as much as Windows leaves to the graphics")
    }

    fn own_memory_scale(&self, total: &str) -> String {
        format!("Dedicated memory: 0 to {total}, as much as the card has")
    }

    fn shared_memory_why(&self) -> &'static str {
        "System memory that Windows leaves to the graphics – whatever they take of it, programs go without."
    }

    fn not_read(&self) -> &'static str {
        "not read"
    }

    fn power_needs_pawnio(&self) -> &'static str {
        "Power: it comes from the graphics' RAPL counter, read through PawnIO. Only a service with the rights for the driver may do that – as a Windows service it has them, as a console process without administrator rights it does not."
    }

    fn library_missing(&self, names: &[&str]) -> String {
        let said = listed(names);
        #[expect(clippy::cast_precision_loss, reason = "a handful of readings")]
        self.locale.plural(
            names.len() as f64,
            format!("{said}: it comes from Intel's control library (ControlLib.dll, installed with the graphics driver). The library is missing, or it reports none of these values for this adapter."),
            format!("{said}: they come from Intel's control library (ControlLib.dll, installed with the graphics driver). The library is missing, or it reports none of these values for this adapter."),
        )
    }

    fn graphics_unreported(&self) -> &'static str {
        "Not reported"
    }

    fn card_read_so_far(&self) -> &'static str {
        "HardwareCockpit does not read more than this from this card yet – what is missing here the card may well report, but nobody asks it for that."
    }

    fn graphics_rest(&self) -> &'static str {
        "Other readings"
    }

    fn graphics_more_sensors(&self) -> &'static str {
        "More sensors of this unit"
    }

    fn temperature_shown(&self, name: &str) -> String {
        format!(
            "This is the sensor “{name}”. The unit's other temperatures are under “More sensors of this unit”."
        )
    }

    fn pci_id(&self) -> &'static str {
        "PCI ID"
    }

    fn graphics_throttles(&self) -> &'static str {
        "Throttles from"
    }

    fn graphics_throttles_why(&self, highest: Option<f64>) -> String {
        let reported =
            "From this temperature the driver throttles the card – it reports so through Windows.";
        match highest {
            None => reported.to_owned(),
            Some(highest) => format!(
                "{reported} By its word the card stays undamaged up to {}; HardwareCockpit therefore checks a curve on its temperature at {}, {} below.",
                self.celsius(highest),
                self.celsius(highest - 10.0),
                self.kelvin(10.0)
            ),
        }
    }

    fn source_load_memory(&self) -> &'static str {
        "Load, memory"
    }

    fn source_telemetry(&self) -> &'static str {
        "Clock, temperature, voltage"
    }

    fn source_from(&self, names: &[&str]) -> String {
        listed(names)
    }

    fn graphics_ids_why(&self) -> &'static str {
        "Every sensor ID of this unit begins with this – that is how it appears in the sensor list and in the configuration."
    }

    fn d3dkmt(&self) -> &'static str {
        "D3DKMT"
    }

    fn d3dkmt_origin(&self) -> &'static str {
        "Statistics of the Windows graphics kernel – no driver, no administrator rights"
    }

    fn library_origin(&self) -> &'static str {
        "The maker's control library, comes with the graphics driver"
    }

    fn not_loaded(&self) -> &'static str {
        "not loaded"
    }

    fn fans(&self) -> &'static str {
        "Fans"
    }

    fn no_fan_integrated(&self) -> &'static str {
        "The graphics in the processor has no fan of its own – the processor cooler cools it as well."
    }

    fn card_fans_foot(&self, coolers: usize, stand: CoolersStand) -> String {
        if coolers == 0 {
            return "HardwareCockpit does not control a graphics card's fans yet – and the service reports none on this card.".to_owned();
        }
        match stand {
            CoolersStand::Unproven => "HardwareCockpit controls this card's fans only once “Prove writing” has passed on them; until then the card controls them itself. What the card says about them is above under “Fans”.",
            CoolersStand::Writable => "HardwareCockpit can control this card's fans – which curve they follow is set by each profile under “Profiles & curves”. What the card says about them is above under “Fans”.",
            CoolersStand::Read => "HardwareCockpit does not control this card's fans yet. They are read, though: what the card says about them is above under “Fans”.",
        }
        .to_owned()
    }

    fn graphics_fans_written_tag(&self) -> &'static str {
        "Fans controllable"
    }

    fn graphics_fans_written_why(&self) -> &'static str {
        "Writing to the fans has been proven on this card model: HardwareCockpit can control them as the profile asks. Everything else on the card HardwareCockpit only reads."
    }

    fn cooler_tacho(&self) -> &'static str {
        "Speed sensor"
    }

    fn cooler_tacho_why(&self) -> &'static str {
        "The card itself names this sensor for this fan."
    }

    fn cooler_no_tacho(&self) -> &'static str {
        "none"
    }

    fn cooler_no_tacho_why(&self) -> &'static str {
        "The card names no speed sensor for this fan – whether anything turns, and how fast, cannot be read from it."
    }

    fn cooler_floor_reported(&self) -> &'static str {
        "Lowest fan level reported by the driver"
    }

    fn cooler_unmeasured(&self) -> &'static str {
        "The card reports no speed – whether a fan is fitted at all cannot be told from here."
    }

    fn cooler_floor_why(&self, percent: f64) -> String {
        format!(
            "This card does not accept less than {} % – it quietly raises a setting below that to this value. HardwareCockpit reads the limit from the card instead of estimating it.",
            shared::decimal(&self.locale, percent)
        )
    }

    fn cooler_standing(
        &self,
        supports_zero: bool,
        needs_release: bool,
        measured: bool,
    ) -> (&'static str, &'static str) {
        if !supports_zero {
            return (
                "not possible",
                if measured {
                    "The lowest level this card accepts is above zero – in operation this fan does not stand still."
                } else {
                    "The lowest level the driver accepts for this fan is above zero – it cannot be set to zero."
                },
            );
        }
        (
            "up to the card",
            if needs_release {
                "The card accepts zero, but it has to be unlocked for it. As long as HardwareCockpit does not control this fan, the card's own automatic mode decides whether it stops."
            } else {
                "The card accepts zero. As long as HardwareCockpit does not control this fan, the card's own automatic mode decides whether it stops."
            },
        )
    }

    fn cooler_duty_why(&self) -> &'static str {
        "The card controls these fans itself. HardwareCockpit does not fetch the duty they are driven at – that is why “not read” stands there and not a zero."
    }

    fn control_min(&self) -> &'static str {
        "Hardware minimum"
    }

    fn standing(&self) -> &'static str {
        "Standstill"
    }

    fn vendor(&self) -> &'static str {
        "Vendor"
    }

    fn writing_mark(&self, code: Option<&str>, id: Option<&str>) -> &'static str {
        if code == Some("unassigned") {
            // ADR-0228.
            "Not assignable"
        } else if code == Some("unmeasured") {
            // ADR-0177, ADR-0188.
            "Not provable"
        } else if code == Some("firmware") {
            // ADR-0288.
            "Other firmware"
        } else if code != Some("unproven") {
            ""
        } else if shared::of_a_device(id) {
            "Device unchecked"
        } else {
            "Chip unchecked"
        }
    }

    // A USB device's output (`hid/...`) is written on a template's word and
    // proven by its own proof run (ADR-0182), and so is a graphics card's
    // cooler (`gpu/...`, ADR-0188), as in the German.
    fn writing_why(&self, code: Option<&str>, id: Option<&str>) -> &'static str {
        if code == Some("unassigned") {
            "Two identical graphics cards – which is which? HardwareCockpit cannot tell the two apart and does not know which card holds which place after a restart or a driver update. Until that is assigned, HardwareCockpit does not regulate their fans; the cards regulate them themselves."
        } else if code == Some("unmeasured") {
            "HardwareCockpit sets a graphics card's fan only after “Prove writing” has shown by its measured speed that it follows. For this cooler the card reports no speed of its own to show that by. HardwareCockpit therefore only reads it; the card regulates it itself."
        } else if code == Some("firmware") {
            "HardwareCockpit sets this cooler only at firmware 6.2.0 – the only one the command is known to work on. This cooler reported another version, or none. HardwareCockpit therefore only reads it; the cooler regulates its pump and fans itself."
        } else if code != Some("unproven") {
            ""
        } else if shared::of_a_device(id) {
            "HardwareCockpit writes this device as a template describes it; writing to this device has not been proven yet. Until “Prove writing” has passed here, the device regulates its outputs itself."
        } else {
            "HardwareCockpit writes this chip by the known register map of its family; writing to it has not yet been proven on a machine. Every output with a speed sensor is calibrated before HardwareCockpit regulates it."
        }
    }

    fn writing_why_firmware(&self, version: Option<&str>) -> String {
        let reported = version.map_or_else(
            || "This cooler reported no version.".to_owned(),
            |version| format!("This cooler reports version {version}."),
        );
        format!(
            "HardwareCockpit sets this cooler only at firmware 6.2.0 – the only one the command is known to work on. {reported} HardwareCockpit therefore only reads it; the cooler regulates its pump and fans itself."
        )
    }

    fn prove(&self) -> &'static str {
        "Prove writing"
    }

    fn needs_operate_proof(&self) -> &'static str {
        "Proving requires the “Operate” right. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn memory_physical(&self) -> &'static str {
        "In use"
    }

    fn memory_used_of(&self, used: &str, whole: &str) -> String {
        format!("{used} of {whole}")
    }

    fn module_count(&self, count: usize, size: &str) -> String {
        if count == 1 {
            size.to_owned()
        } else {
            format!("{count} × {size}")
        }
    }

    fn module_maker_from_part(&self, maker: &str) -> String {
        format!("{maker} (from the part number)")
    }

    fn module_size(&self, bytes: f64) -> String {
        let named = shared::bytes_in(bytes);
        format!(
            "{} {named}",
            self.locale
                .figure(bytes / shared::bytes_per(named), Digits::most(1))
        )
    }

    fn modules_counted(&self, count: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a handful of modules")]
        let counted = count as f64;
        self.locale
            .plural(counted, "1 module".to_owned(), format!("{count} modules"))
    }

    fn programs_head(&self) -> &'static str {
        "Programs holding the most memory"
    }

    fn programs_head_why(&self) -> &'static str {
        "Per program, the sum over its processes: what they hold in memory for themselves alone – the figure the Windows Task Manager shows under “Details” as “Memory (private working set)”. The service reads the list again every five seconds while it is in view."
    }

    fn programs_processes(&self, count: u32) -> String {
        self.locale.plural(
            f64::from(count),
            "1 process".to_owned(),
            format!("{count} processes"),
        )
    }

    fn programs_share_of(&self, whole: &str) -> String {
        format!("share of {whole}")
    }

    fn programs_share_why(&self, whole: &str) -> String {
        format!(
            "Each bar is the program's share of the whole memory, {whole}. What it shares with other programs is not counted – which is why the bars together do not make up what is in use."
        )
    }

    fn programs_why(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("unsupported") => {
                "This Windows does not report the memory of programs. The figure came with the update of September 2023 for Windows 10 22H2 and Windows 11 22H2."
            }
            _ => "Windows did not hand out the list of programs.",
        }
    }

    fn programs_no_answer(&self) -> &'static str {
        "The service did not answer the question about the programs."
    }

    fn programs_none(&self) -> &'static str {
        "The service named no program."
    }

    fn programs_offline(&self) -> &'static str {
        "Without a connection to the service, no programs are known."
    }

    fn programs_older(&self) -> &'static str {
        "The service is older than this window and does not know this list yet – once it is installed again, the list appears here."
    }

    // The overview's tiles under the hour.

    fn drive_no_medium(&self) -> &'static str {
        "no medium"
    }

    fn drive_no_medium_why(&self) -> &'static str {
        "The drive reports that no medium is inserted – a card reader without a card, for instance. It has nothing to measure and stays listed all the same."
    }

    fn drive_temperature(&self) -> &'static str {
        "Temperature"
    }

    fn drive_verdict(&self, code: &str) -> String {
        match code {
            "healthy" => "healthy".to_owned(),
            "watch" => "watch".to_owned(),
            "serious" => "critical".to_owned(),
            other => self.unknown_word(other),
        }
    }

    fn drive_verdict_why(&self, code: &str) -> String {
        match code {
            "healthy" => "No uncorrected errors, spare above the threshold, life not at its end.".to_owned(),
            "watch" => "Under 10 % of its life left. The drive works, but its maker no longer stands behind it.".to_owned(),
            "serious" => "Uncorrected errors, spare used up or life used up. Check the backup.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn drive_disk_verdict_why(&self, code: &str, attribute: Option<(&str, u32)>) -> String {
        let named =
            attribute.map(|(key, number)| format!("“{}”", self.drive_word(key, Some(number))));
        match (code, named) {
            ("healthy", _) => "The hard disk counts no reallocated, pending or uncorrectable sector, and no attribute stands below the threshold the disk itself sets for it.".to_owned(),
            ("watch", None) => "The hard disk counts sectors it had to replace or cannot read. It works, but that is a sign of wear. Check the backup.".to_owned(),
            ("watch", Some(named)) => format!("The hard disk counts more than nought at {named}. It works, but a sector it had to replace or cannot read is a sign of wear. Check the backup."),
            ("serious", None) => "An attribute has fallen below the threshold the hard disk itself sets for it – by its own judgement it is failing. Check the backup.".to_owned(),
            ("serious", Some(named)) => format!("The attribute {named} has fallen below the threshold the hard disk itself sets for it – by its own judgement it is failing there. Check the backup."),
            (other, _) => self.unknown_reason(other),
        }
    }

    fn drive_word(&self, key: &str, number: Option<u32>) -> String {
        if let Some(sensor) = key
            .strip_prefix("temperature-sensor-")
            .filter(|rest| !rest.is_empty() && rest.chars().all(|letter| letter.is_ascii_digit()))
        {
            return format!("Sensor {sensor}");
        }
        let profiled = |name: &str| {
            number.map_or_else(|| name.to_owned(), |number| format!("{name} ({number})"))
        };
        match key {
            "critical-warning" => "Critical warning".to_owned(),
            "composite-temperature" => "Temperature (composite)".to_owned(),
            "available-spare" => "Spare".to_owned(),
            "available-spare-threshold" => "Spare threshold".to_owned(),
            "percentage-used" => "Life used".to_owned(),
            "data-read" => "Read".to_owned(),
            "data-written" => "Written".to_owned(),
            "host-reads" => "Read commands".to_owned(),
            "host-writes" => "Write commands".to_owned(),
            "controller-busy-time" => "Controller busy time".to_owned(),
            "power-cycles" => "Power cycles".to_owned(),
            "power-on-hours" => "Power-on time".to_owned(),
            "unsafe-shutdowns" => profiled("Unsafe shutdowns"),
            "media-errors" => "Media errors".to_owned(),
            "error-log-entries" => "Error log entries".to_owned(),
            "warning-temperature-time" => "Time above the warning threshold".to_owned(),
            "critical-temperature-time" => "Time above the critical threshold".to_owned(),
            "thermal-transitions-1" => "Throttle events (level 1)".to_owned(),
            "thermal-transitions-2" => "Throttle events (level 2)".to_owned(),
            "thermal-time-1" => "Time throttled (level 1)".to_owned(),
            "thermal-time-2" => "Time throttled (level 2)".to_owned(),
            "temperature" => profiled("Temperature"),
            "reallocated-sectors" => profiled("Reallocated sectors"),
            "unused-reserved-blocks" => profiled("Unused reserved blocks"),
            "program-fails" => profiled("Program fails"),
            "erase-fails" => profiled("Erase fails"),
            "wear-leveling" => profiled("Wear levelling"),
            "unexpected-power-loss" => profiled("Unexpected power losses"),
            "used-reserved-blocks" => profiled("Used reserved blocks"),
            "runtime-bad-blocks" => profiled("Runtime bad blocks"),
            "error-detection" => profiled("Error detection"),
            "uncorrectable-errors" => profiled("Uncorrectable errors"),
            "airflow-temperature" => profiled("Airflow temperature"),
            "ecc-error-rate" => profiled("ECC error rate"),
            "offline-uncorrectable" => profiled("Offline uncorrectable"),
            "crc-errors" => profiled("CRC errors"),
            "supercap-status" => profiled("Supercap status"),
            "ssd-mode-status" => profiled("SSD mode"),
            "media-wearout" => profiled("Media wearout"),
            "por-recoveries" => profiled("Power-loss recoveries"),
            "host-written" => profiled("Host data written"),
            "host-read" => profiled("Host data read"),
            "read-error-rate" => profiled("Read error rate"),
            "throughput-performance" => profiled("Throughput performance"),
            "spin-up-time" => profiled("Spin-up time"),
            "start-stop-count" => profiled("Start/stop count"),
            "read-channel-margin" => profiled("Read channel margin"),
            "seek-error-rate" => profiled("Seek error rate"),
            "seek-time-performance" => profiled("Seek time performance"),
            "spin-retry-count" => profiled("Spin retry count"),
            "recalibration-retries" => profiled("Recalibration retries"),
            "soft-read-error-rate" => profiled("Soft read error rate"),
            "helium-level" => profiled("Helium level"),
            "helium-condition-lower" => profiled("Helium condition (lower)"),
            "helium-condition-upper" => profiled("Helium condition (upper)"),
            "mamr-health" => profiled("MAMR health"),
            "end-to-end-errors" => profiled("End-to-end errors"),
            "command-timeouts" => profiled("Command timeouts"),
            "high-fly-writes" => profiled("High fly writes"),
            "g-sense-error-rate" => profiled("G-sense error rate"),
            "power-off-retracts" => profiled("Power-off retracts"),
            "load-unload-cycles" => profiled("Load/unload cycles"),
            "hardware-ecc-recovered" => profiled("Hardware ECC recovered"),
            "reallocation-events" => profiled("Reallocation events"),
            "pending-sectors" => profiled("Pending sectors"),
            "uncorrectable-sectors" => profiled("Uncorrectable sectors"),
            "write-error-rate" => profiled("Write error rate"),
            "data-address-mark-errors" => profiled("Data address mark errors"),
            "run-out-cancel" => profiled("Run out cancel"),
            "soft-ecc-corrections" => profiled("Soft ECC corrections"),
            "thermal-asperity-rate" => profiled("Thermal asperity rate"),
            "flying-height" => profiled("Flying height"),
            "spin-high-current" => profiled("Spin high current"),
            "spin-buzz" => profiled("Spin buzz"),
            "offline-seek-performance" => profiled("Offline seek performance"),
            "vibration-during-write" => profiled("Vibration during write"),
            "shock-during-write" => profiled("Shock during write"),
            "disk-shift" => profiled("Disk shift"),
            "loaded-hours" => profiled("Loaded hours"),
            "load-friction" => profiled("Load friction"),
            "load-in-time" => profiled("Load-in time"),
            "torque-amplification-count" => profiled("Torque amplification count"),
            "gmr-head-amplitude" => profiled("GMR head amplitude"),
            "head-flying-hours" => profiled("Head flying hours"),
            "read-error-retry-rate" => profiled("Read error retry rate"),
            "free-fall-protection" => profiled("Free fall protection"),
            "remaining-life" => profiled("Remaining life"),
            _ => number.map_or_else(|| key.to_owned(), |number| format!("Attribute {number}")),
        }
    }

    fn drives_health_beat(&self) -> &'static str {
        "Health: every minute"
    }

    fn drives_health_beat_why(&self) -> &'static str {
        "The temperature comes with every control cycle. The values the verdict rests on – life used, spare blocks, error counters – are read by the service once a minute; a verdict can therefore be a minute and a cycle old. Everything about a drive is on its own page."
    }

    fn drives_health_beat_disk_why(&self) -> &'static str {
        "The temperature comes with every control cycle. The attributes a hard disk's verdict rests on are read by the service once a minute, and this window asks for them once a minute; a verdict can therefore be up to two minutes old. Everything about a drive is on its own page."
    }

    fn drive_asleep(&self, since: u64, now: u64) -> String {
        format!(
            "asleep since {}",
            shared::asleep_moment(&self.locale, since, now)
        )
    }

    fn drive_asleep_why(&self) -> &'static str {
        "Windows has put the hard disk to sleep. While it sleeps HardwareCockpit does not read it, because a query could wake it. Its values are from the last reading before it fell asleep; there is a temperature again once it runs."
    }

    fn drive_space(&self) -> &'static str {
        "In use"
    }

    fn drive_space_free(&self) -> &'static str {
        "Free"
    }

    fn drive_space_total(&self) -> &'static str {
        "Total"
    }

    fn drive_space_unlettered(&self) -> &'static str {
        "No drive letter"
    }

    fn drive_space_unreported(&self) -> &'static str {
        "Not reported"
    }

    fn drive_space_used(&self) -> &'static str {
        "Used"
    }

    fn drive_space_on(&self, letter: &str) -> String {
        format!("Drive {letter}:")
    }

    fn drive_life(&self) -> &'static str {
        "Life"
    }

    fn drive_life_left(&self) -> &'static str {
        "left"
    }

    fn drive_spare_said(&self, spare: f64, threshold: Option<f64>) -> String {
        let spare = format!("{} {}", self.drive_spare(), self.drive_used_percent(spare));
        match threshold {
            Some(threshold) => format!(
                "{spare} · warning threshold {}",
                self.drive_used_percent(threshold)
            ),
            None => spare,
        }
    }

    fn drive_busy(&self) -> &'static str {
        "busy"
    }

    fn drive_warns_from(&self, celsius: f64) -> String {
        format!(
            "warns at {}",
            self.locale.temperature(celsius, Places::default())
        )
    }

    // The drives' page.

    fn drives_none(&self) -> &'static str {
        "The service reports no drives."
    }

    fn drive_bus(&self, bus: &str) -> &'static str {
        match bus {
            "nvme" => "NVMe",
            "ata" => "SATA",
            "usb" => "USB",
            _ => "Other bus",
        }
    }

    fn drive_removable(&self) -> &'static str {
        "Removable"
    }

    fn drive_serial(&self) -> &'static str {
        "Serial number"
    }

    fn drive_firmware(&self) -> &'static str {
        "Firmware"
    }

    fn drive_firmware_why(&self) -> &'static str {
        "The firmware revision, as the drive itself reports it."
    }

    fn drive_partitions(&self) -> &'static str {
        "Partitions"
    }

    fn drive_partitions_why(&self) -> &'static str {
        "The partition table as Windows read it when the service found the drive, in its own order. A drive letter stands where one begins; a partition without one may still be in use."
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of partitions is far below 2^53"
    )]
    fn drive_partition_table(&self, style: &str, count: usize) -> String {
        if style == "raw" {
            return "no partition table".to_owned();
        }
        let counted = self.locale.plural(
            count as f64,
            format!("{count} partition"),
            format!("{count} partitions"),
        );
        match style {
            "gpt" => format!("GPT · {counted}"),
            "mbr" => format!("MBR · {counted}"),
            _ => counted,
        }
    }

    fn drive_partitions_none(&self) -> &'static str {
        "The drive has no partition table Windows knows – it is not initialised, or divided some other way."
    }

    fn drive_partition_kind(&self, kind: &str) -> &'static str {
        match kind {
            "data" => "Data",
            "efi" => "EFI system partition",
            "reserved" => "Microsoft reserved",
            "recovery" => "Recovery partition",
            "dynamic" => "Dynamic disk",
            "extended" => "Extended partition",
            _ => "Other type",
        }
    }

    fn drive_activity(&self) -> &'static str {
        "Activity"
    }

    fn drive_activity_why(&self) -> &'static str {
        "Share of the time the drive was busy, and what it reads and writes a second, as Windows counts it. A sleeping hard disk is not woken for it; while it sleeps, nothing is shown."
    }

    fn drive_read_rate(&self) -> &'static str {
        "Read"
    }

    fn drive_write_rate(&self) -> &'static str {
        "Write"
    }

    fn drive_spare(&self) -> &'static str {
        "Spare"
    }

    fn drive_spare_why(&self) -> &'static str {
        "Spare blocks the drive uses to replace failed ones. If the value falls below the maker's threshold, things get serious."
    }

    fn drive_written(&self) -> &'static str {
        "Written"
    }

    fn drive_read(&self) -> &'static str {
        "Read"
    }

    fn drive_power_on(&self) -> &'static str {
        "Power-on time"
    }

    fn drive_errors(&self) -> &'static str {
        "Media errors"
    }

    fn drive_errors_why(&self) -> &'static str {
        "Errors the drive could not correct. Anything above zero is a reason to check the backup."
    }

    fn drive_thresholds(&self, warning: Option<f64>, critical: Option<f64>) -> Option<String> {
        let degrees = |value: f64| {
            format!(
                "{} {}",
                self.reading(Some(value), "temperature"),
                self.unit("temperature", None)
            )
        };
        let parts: Vec<String> = [
            warning.map(|value| format!("Warning at {}", degrees(value))),
            critical.map(|value| format!("critical at {}", degrees(value))),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }

    fn drive_temp_no_scale(&self) -> &'static str {
        "This drive names neither a warning nor a critical threshold. That is why there is no bar here: a scale would need an end, and any end would be a limit nobody has measured."
    }

    fn drive_sensors(&self) -> &'static str {
        "More sensors"
    }

    fn drive_table(&self) -> &'static str {
        "All of the drive's values"
    }

    fn drive_table_why(&self) -> &'static str {
        "What the drive itself reports, unchanged. The values on this card are derived from it."
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of rows is far below 2^53"
    )]
    fn drive_row_count(&self, count: usize) -> String {
        self.locale.plural(
            count as f64,
            format!("{count} attribute"),
            format!("{count} attributes"),
        )
    }

    fn drive_table_name(&self) -> &'static str {
        "Attribute"
    }

    fn drive_table_value(&self) -> &'static str {
        "Value"
    }

    fn drive_table_current(&self) -> &'static str {
        "Current"
    }

    fn drive_table_worst(&self) -> &'static str {
        "Worst"
    }

    fn drive_table_threshold(&self) -> &'static str {
        "Threshold"
    }

    fn drive_read_at(&self, at: u64, now: u64) -> String {
        shared::read_minutes_ago(at, now).map_or_else(
            || "just read".to_owned(),
            |minutes| format!("read {minutes} min ago"),
        )
    }

    fn drive_read_at_why(&self) -> &'static str {
        "The service reads a drive's health page once a minute, and this window asks for it once a minute. The values on this card can therefore be up to two minutes old. Only the temperature comes every second – and even that only for drives whose driver delivers it cheaply."
    }

    fn drive_why(&self, code: &str) -> String {
        if code.starts_with("gone") {
            return "The drive can no longer be reached.".to_owned();
        }
        match code {
            "needs_service" => "Only the service reads the health values – as a console process without administrator rights HardwareCockpit cannot get at them.".to_owned(),
            "drive_silent" => "This drive reports no health values – usually a USB enclosure or card reader that does not pass them through.".to_owned(),
            "asleep_protected" => "Windows cannot say whether this hard disk is running. HardwareCockpit therefore does not read it: a query could wake a sleeping disk. Its values come as soon as Windows says it is running.".to_owned(),
            other => format!("The service gives a reason this version of the window does not know: “{other}”. The service is probably newer than this window."),
        }
    }

    fn drive_profile_names(&self, code: &str) -> String {
        format!("Names per the {} profile", shared::drive_maker(code))
    }

    fn drive_profile_source(&self, code: &str, numbers: &[u32]) -> String {
        let which = match numbers.split_last() {
            Some((last, rest)) if !rest.is_empty() => {
                let rest: Vec<String> = rest.iter().map(u32::to_string).collect();
                format!("attributes {} and {last}", rest.join(", "))
            }
            _ => {
                let all: Vec<String> = numbers.iter().map(u32::to_string).collect();
                format!("attribute {}", all.join(""))
            }
        };
        format!("per the {} profile · {which}", shared::drive_maker(code))
    }

    fn drive_value(&self, raw: f64, quantity: &str) -> String {
        shared::drive_value(&self.locale, raw, quantity)
    }

    fn drive_critical_warning(&self, raw: f64) -> String {
        if raw == 0.0 {
            "none".to_owned()
        } else {
            self.drive_value(raw, "flags")
        }
    }

    fn drive_size(&self, bytes: f64) -> String {
        shared::drive_size(&self.locale, bytes)
    }

    fn drive_physical(&self, number: u32) -> String {
        format!("PhysicalDrive{number}")
    }

    fn drive_per_hour(&self, amount: &str) -> String {
        format!("Ø {amount} per power-on hour")
    }

    fn drive_ratio(&self, times: f64) -> String {
        let said = |value: f64| self.locale.figure(value, Digits::most(1));
        if times >= 1.0 {
            format!("{} × as much as written", said(times))
        } else {
            format!("{} × as much written as read", said(1.0 / times))
        }
    }

    fn drive_session(&self, seconds: f64) -> String {
        format!("Ø {} per session", shared::session_length(seconds))
    }

    fn drive_errors_since(&self, cycles: f64) -> String {
        let count = self.locale.figure(cycles, Digits::default());
        self.locale.plural(
            cycles,
            format!("over {count} session"),
            format!("over {count} sessions"),
        )
    }

    fn drive_used(&self) -> &'static str {
        "Used"
    }

    fn drive_used_percent(&self, used: f64) -> String {
        format!(
            "{} {}",
            self.locale.figure(used, Digits::most(0)),
            self.unit("load", None)
        )
    }

    fn drive_used_of(&self) -> &'static str {
        "of 100 %"
    }

    fn drive_used_step(&self) -> &'static str {
        "The drive counts wear in whole per cent. One step of this figure is one per cent of the total rated life."
    }

    fn drive_moved(&self) -> &'static str {
        "Written / Read"
    }

    fn drive_moved_why(&self) -> &'static str {
        "The ratio of the two amounts to each other, not a share of an upper limit: no drive names a write limit, and HardwareCockpit does not invent one."
    }

    fn drive_bar_new(&self) -> &'static str {
        "new"
    }

    fn drive_bar_mid(&self) -> &'static str {
        "50 %"
    }

    fn drive_bar_end(&self) -> &'static str {
        "End of rating"
    }

    fn drive_no_wear(&self) -> &'static str {
        "This drive reports no wear."
    }

    fn drive_spare_threshold(&self, percent: f64) -> String {
        format!(
            "Spare blocks. The drive reports {} % as its threshold.",
            self.locale.figure(percent, Digits::most(0))
        )
    }

    fn drive_projection(&self) -> &'static str {
        "Projected"
    }

    fn drive_projected(&self, hours: f64) -> String {
        let figure = shared::roughly(&self.locale, hours);
        let noun = if figure == "1" {
            "power-on hour"
        } else {
            "power-on hours"
        };
        format!("about {figure} {noun} left")
    }

    fn drive_projection_why(&self, behind: f64, used: f64, coarse: bool) -> String {
        let hours = behind.round();
        let how = format!(
            "From {} {} for {} % of its life used.",
            self.locale.figure(hours, Digits::default()),
            self.locale.plural(hours, "power-on hour", "power-on hours"),
            self.locale.figure(used, Digits::most(0))
        );
        if coarse {
            format!("{how} Very rough: the drive reports wear in whole per cent only.")
        } else {
            how
        }
    }

    fn network_in(&self) -> &'static str {
        "Received"
    }

    fn network_out(&self) -> &'static str {
        "Sent"
    }

    fn network_off(&self) -> &'static str {
        "not connected"
    }

    fn battery_numbered(&self, number: usize) -> String {
        format!("{} {number}", self.battery())
    }

    fn battery_level(&self) -> &'static str {
        "Charge level"
    }

    fn battery_remaining(&self) -> &'static str {
        "Time left"
    }

    fn battery_state(&self, state: &str) -> &'static str {
        match state {
            "charging" => "Charging",
            "discharging" => "Discharging",
            "idle" => "On mains, not charging",
            _ => "State unknown",
        }
    }

    fn battery_critical(&self) -> &'static str {
        "Critical"
    }

    fn battery_time_left(&self, seconds: f64) -> String {
        let (hours, minutes) = shared::hours_and_minutes(seconds);
        if hours == 0 {
            format!("{minutes} min left")
        } else {
            format!("{hours} h {:02} min left", minutes % 60)
        }
    }

    fn network_on(&self) -> &'static str {
        "connected"
    }

    fn network_none(&self) -> &'static str {
        "No network interface found. HardwareCockpit lists real hardware only – loopback, tunnels and virtual adapters are left out."
    }

    fn network_link(&self) -> &'static str {
        "Link"
    }

    fn network_load(&self) -> &'static str {
        "Load"
    }

    fn network_transferred(&self) -> &'static str {
        "Transferred"
    }

    fn network_medium(&self) -> &'static str {
        "Medium"
    }

    fn network_throughput(&self) -> &'static str {
        "Throughput"
    }

    fn network_all(&self) -> &'static str {
        "All values"
    }

    fn network_history(&self) -> &'static str {
        "Last hour"
    }

    fn network_quiet(&self) -> &'static str {
        "Not connected. The interface stays here so that curves and history that follow it keep their place."
    }

    fn network_load_why(&self) -> &'static str {
        "Share of the reported link speed. On Wi-Fi that speed shifts with the signal quality – the load is measured against the speed of this moment."
    }

    fn network_number_why(&self) -> &'static str {
        "The index Windows assigns today. It changes when an adapter is switched off and on again."
    }

    fn network_no_scale(&self) -> &'static str {
        "The driver reports no link speed. Without a scale there is no bar here – the figures above stand on their own."
    }

    fn network_no_scale_way(&self) -> &'static str {
        "The driver reports no speed for this direction."
    }

    fn network_foot(&self) -> &'static str {
        "The counters run since the interface started. HardwareCockpit asks for name, medium, link and state once a minute; throughput, amount and load arrive with every cycle."
    }

    fn network_foot_wireless(&self) -> &'static str {
        "The counters run since the interface started. HardwareCockpit asks for name, medium, link, state and channel once a minute, and the service asks for the standard every five minutes; throughput, amount, load and signal arrive with every cycle."
    }

    fn network_signal(&self) -> &'static str {
        "Signal"
    }

    fn network_channel(&self) -> &'static str {
        "Channel"
    }

    fn network_standard(&self) -> &'static str {
        "Standard"
    }

    fn network_channel_in(&self, channel: u32, band: &str) -> String {
        format!("{} · {band} GHz", self.network_channel_of(channel))
    }

    fn network_channel_why(&self) -> &'static str {
        "The channel's number, as Windows reports it. Windows does not name the band, and the same number exists in more than one band."
    }

    fn medium_name(&self, medium: &str) -> &'static str {
        match medium {
            "ethernet" => "Ethernet",
            "wireless" => "Wi-Fi",
            "mobile" => "Mobile",
            _ => "Other",
        }
    }

    fn network_link_of(&self, into: Option<u64>, out: Option<u64>) -> Option<String> {
        let said =
            |bits| shared::megabits(&self.locale, bits).map(|figure| format!("{figure} Mbit/s"));
        let (down, up) = (said(into), said(out));
        if down.is_none() && up.is_none() {
            return None;
        }
        if down == up {
            return Some(format!("Link {}", down.unwrap_or_default()));
        }
        let dash = || shared::MISSING.to_owned();
        Some(format!(
            "Link {} {}, {} {}",
            down.unwrap_or_else(dash),
            self.network_in().to_lowercase(),
            up.unwrap_or_else(dash),
            self.network_out().to_lowercase()
        ))
    }

    fn network_speed(&self, bits: Option<u64>) -> String {
        shared::megabits(&self.locale, bits).map_or_else(
            || shared::MISSING.to_owned(),
            |figure| format!("{figure} Mbit/s"),
        )
    }

    fn network_number(&self, number: u32) -> String {
        format!("Interface {number}")
    }

    fn network_link_tag(&self, into: Option<u64>, out: Option<u64>) -> Option<String> {
        shared::link_tag(&self.locale, into, out)
    }

    fn network_since(&self) -> &'static str {
        "since the interface started"
    }

    fn network_carried(&self, value: Option<f64>) -> Option<String> {
        value.map(|value| {
            format!(
                "{} {} transferred {}",
                self.reading(Some(value), "data"),
                self.unit("data", Some(value)),
                self.network_since()
            )
        })
    }

    fn network_carried_both(&self, into: Option<f64>, out: Option<f64>) -> String {
        let amount = |value: Option<f64>| match value {
            Some(value) => format!(
                "{} {}",
                self.reading(Some(value), "data"),
                self.unit("data", Some(value))
            ),
            None => self.reading(None, "data"),
        };
        format!(
            "{} {} · {} {}, {}",
            amount(into),
            self.network_in().to_lowercase(),
            amount(out),
            self.network_out().to_lowercase(),
            self.network_since()
        )
    }

    fn network_channel_tag(&self, channel: u32) -> String {
        format!(
            "{} {}",
            self.network_channel(),
            self.network_channel_of(channel)
        )
    }

    fn network_signal_tag(&self, value: Option<f64>) -> String {
        let said = value.map_or_else(
            || self.reading(None, "signal"),
            |value| {
                format!(
                    "{} {}",
                    self.reading(Some(value), "signal"),
                    self.unit("signal", Some(value))
                )
            },
        );
        format!("{} {said}", self.network_signal())
    }

    fn network_off_named(&self, names: &[&str]) -> String {
        format!("Not connected: {}", names.join(", "))
    }

    fn network_scale(&self, bits: u64) -> String {
        format!("of {}", self.network_speed(Some(bits)))
    }

    fn network_channel_of(&self, channel: u32) -> String {
        self.locale
            .figure(f64::from(channel), Digits::most(0).ungrouped())
    }

    fn wifi_standard(&self, code: &str) -> &'static str {
        match code {
            "wifi7" => "Wi-Fi 7",
            "wifi6" => "Wi-Fi 6 or 6E",
            "wifi5" => "Wi-Fi 5",
            "wifi4" => "Wi-Fi 4",
            "older" => "older than Wi-Fi 4",
            _ => "unknown",
        }
    }

    fn wifi_standard_missing(&self, code: &str) -> Option<&'static str> {
        match code {
            "location" => Some("not available – location is off in Windows"),
            _ => None,
        }
    }

    fn battery_rate(&self) -> &'static str {
        "Rate"
    }

    fn battery_voltage(&self) -> &'static str {
        "Voltage"
    }

    fn battery_temperature(&self) -> &'static str {
        "Temperature"
    }

    fn battery_capacity(&self) -> &'static str {
        "Capacity"
    }

    fn battery_cycles(&self) -> &'static str {
        "Charge cycles"
    }

    fn battery_name(&self) -> &'static str {
        "Name"
    }

    fn battery_maker(&self) -> &'static str {
        "Maker"
    }

    fn battery_chemistry(&self) -> &'static str {
        "Chemistry"
    }

    fn battery_saver(&self) -> &'static str {
        "Battery saver"
    }

    fn battery_rate_of(&self, watts: f64) -> String {
        let figure = format!("{} W", self.reading(Some(watts.abs()), "power"));
        if watts > 0.0 {
            format!("charging at {figure}")
        } else if watts < 0.0 {
            format!("discharging at {figure}")
        } else {
            "neither charging nor discharging".to_owned()
        }
    }

    fn battery_capacity_of(
        &self,
        full_wh: Option<f64>,
        design_wh: Option<f64>,
        percent: Option<f64>,
    ) -> String {
        let share = percent.map(|percent| shared::battery_share(&self.locale, percent));
        if let (Some(full), Some(design)) = (full_wh, design_wh) {
            let of = format!(
                "full charge {} of {} as delivered",
                shared::battery_wh(&self.locale, full),
                shared::battery_wh(&self.locale, design)
            );
            return match share {
                None => of,
                Some(share) => format!("{of} ({share})"),
            };
        }
        share.map_or_else(
            || self.battery_not_reported().to_owned(),
            |share| format!("full charge {share} of the capacity as delivered"),
        )
    }

    fn battery_capacity_why(&self) -> &'static str {
        "The full charge compared with the capacity as delivered – this is how Windows estimates wear. No source says at which share a battery counts as worn out, so HardwareCockpit does not judge the share. Above 100 % is possible where the battery reports it so."
    }

    fn battery_relative(&self) -> &'static str {
        "This battery reports its capacity and rate without a unit. HardwareCockpit therefore shows the charge level and the share of the full charge, but no watt-hours and no rate."
    }

    fn battery_not_reported(&self) -> &'static str {
        "not reported"
    }

    fn battery_cycles_of(&self, cycles: Option<u32>) -> String {
        match cycles {
            None | Some(0) => self.battery_not_reported().to_owned(),
            Some(cycles) => self.locale.figure(f64::from(cycles), Digits::default()),
        }
    }

    fn battery_chemistry_of(&self, code: Option<&str>) -> Option<&'static str> {
        match code? {
            "lithium_ion" => Some("Lithium-ion"),
            "lead_acid" => Some("Lead-acid"),
            "nickel_cadmium" => Some("Nickel-cadmium"),
            "nickel_metal_hydride" => Some("Nickel-metal hydride"),
            "nickel_zinc" => Some("Nickel-zinc"),
            "alkaline_manganese" => Some("Alkaline-manganese, rechargeable"),
            _ => None,
        }
    }

    fn battery_saver_of(&self, on: bool) -> &'static str {
        if on { "on" } else { "off" }
    }

    fn battery_history_level(&self) -> &'static str {
        "Charge level"
    }

    fn battery_history_rate(&self) -> &'static str {
        "Charge and discharge rate"
    }

    fn battery_scale(&self) -> &'static str {
        "0 to 100 % of the full charge"
    }

    fn battery_none(&self) -> &'static str {
        "The service reports no battery."
    }

    fn battery_foot(&self) -> &'static str {
        "The service asks the battery every five seconds; in between, its last answers stand."
    }

    fn sensors_lede(&self) -> &'static str {
        "Every reading of this machine, searched, filtered and looked up one by one."
    }

    fn sensors_card(&self) -> &'static str {
        "What is measured"
    }

    fn sensors_shown(&self, shown: usize, total: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a count of sensors")]
        let counted = total as f64;
        let noun = self.locale.plural(counted, "sensor", "sensors");
        if shown == total {
            format!("{} {noun}", self.count(total))
        } else {
            format!("{} of {} {noun}", self.count(shown), self.count(total))
        }
    }

    fn sensors_search(&self) -> &'static str {
        "Search name, identifier or device"
    }

    fn sensors_search_clear(&self) -> &'static str {
        "Clear search"
    }

    fn sensors_kind(&self) -> &'static str {
        "Kind"
    }

    fn sensors_all_kinds(&self) -> &'static str {
        "all kinds"
    }

    fn sensors_group(&self) -> &'static str {
        "Group by"
    }

    fn sensors_grouping(&self, grouping: &str) -> &'static str {
        match grouping {
            "kind" => "Kind",
            "device" => "Device",
            "none" => "none",
            _ => "Tree",
        }
    }

    fn sensors_favourites(&self) -> &'static str {
        "Favourites"
    }

    fn sensors_favourite(&self) -> &'static str {
        "Favourite"
    }

    fn sensors_hiding(&self) -> &'static str {
        "Hide"
    }

    fn sensors_open_all(&self) -> &'static str {
        "Expand all"
    }

    fn sensors_fold_all(&self) -> &'static str {
        "Collapse all"
    }

    fn sensors_folds_held(&self) -> &'static str {
        "While a search or a kind is in force, the tree is open at every match."
    }

    fn sensors_column(&self, column: &str) -> &'static str {
        match column {
            "sensor" => "Sensor",
            "kind" => "Kind",
            "value" => "Current",
            "low" => "Min (1 h)",
            "high" => "Max (1 h)",
            _ => "Name",
        }
    }

    fn sorted_by(&self, column: &str, ascending: bool) -> String {
        let direction = if ascending { "ascending" } else { "descending" };
        format!("Sorted by {column}, {direction}")
    }

    fn sensors_in_kind(&self, many: usize) -> String {
        if many == 1 {
            "1 sensor".to_owned()
        } else {
            format!("{} sensors", self.count(many))
        }
    }

    fn sensors_none_found(&self) -> &'static str {
        "No sensor matches the search and filter."
    }

    fn sensors_reset(&self) -> &'static str {
        "Reset filters"
    }

    fn favourite_mark(&self, name: &str) -> String {
        format!("Mark {name} as a favourite")
    }

    fn favourite_unmark(&self, name: &str) -> String {
        format!("Take {name} out of the favourites")
    }

    fn sensor_hide(&self, name: &str) -> String {
        format!("Hide {name}")
    }

    fn sensor_unhide(&self, name: &str) -> String {
        format!("Show {name} again")
    }

    fn sensor_hidden(&self) -> &'static str {
        "hidden"
    }

    fn sensors_hidden_too(&self, many: usize) -> String {
        format!("Show hidden ({})", self.count(many))
    }

    fn sensors_hidden_why(&self) -> &'static str {
        "Hidden sensors are missing from this list only. They are still measured, still recorded and still read by curves."
    }

    fn sensors_all_hidden(&self) -> &'static str {
        "What matches the search and filter is hidden."
    }

    fn sensors_show_hidden(&self) -> &'static str {
        "Show hidden"
    }

    fn sensor_detail(&self) -> &'static str {
        "Sensor details"
    }

    fn sensor_pick(&self) -> &'static str {
        "Pick a sensor to see its last hour."
    }

    fn sensor_lowest(&self) -> &'static str {
        "Minimum"
    }

    fn sensor_highest(&self) -> &'static str {
        "Maximum"
    }

    fn sensor_mean(&self) -> &'static str {
        "Mean"
    }

    fn sensor_over_hour(&self) -> &'static str {
        "over the last hour, as the service recorded it"
    }

    fn sensor_over_since(&self, at: u64) -> String {
        format!(
            "over the time since {}, as the service recorded it",
            self.moment(at)
        )
    }

    fn sensor_hour_since(&self, at: u64) -> String {
        format!("since {}", self.moment(at))
    }

    fn sensor_hour_end(&self, at: u64) -> String {
        format!("until {}", self.moment(at))
    }

    fn sensor_hour_age_why(&self) -> &'static str {
        "The history is fetched once, as soon as a sensor is picked, and not again after that – so browsing the list costs no query per second. The large reading above arrives every second; curve, minimum, maximum and mean stand as they were fetched at the time shown. Another sensor fetches them afresh."
    }

    fn sensor_hour_empty(&self) -> &'static str {
        "The service has not recorded anything for this sensor yet."
    }

    fn sensor_hour_failed(&self) -> &'static str {
        "The history could not be loaded."
    }

    fn sensor_no_frame(&self) -> &'static str {
        "No measurement cycle has arrived yet."
    }

    fn sensor_no_reading(&self) -> &'static str {
        "The service listed this sensor but reported no value for it in this cycle."
    }

    fn sensor_source(&self, id: &str) -> &'static str {
        match shared::source_of(id) {
            shared::Source::Board => "Motherboard chip via PawnIO",
            shared::Source::Telemetry => "Processor telemetry via PawnIO",
            shared::Source::Smu => "Processor’s SMU table via PawnIO",
            shared::Source::Processor => "Processor via PawnIO",
            shared::Source::Graphics => "Graphics driver",
            shared::Source::Memory => "Windows",
            shared::Source::Storage => "Drive via Windows",
            shared::Source::Usb => "USB device",
            shared::Source::Battery => "Battery via Windows",
            shared::Source::Controller => "The board’s embedded controller via PawnIO",
            shared::Source::Firmware => "The notebook’s firmware via Windows",
            shared::Source::Custom => "computed from other sensors",
            shared::Source::Placeholder => "Placeholder without hardware",
            shared::Source::Unknown => "unknown",
        }
    }

    fn trust_help(&self) -> &'static str {
        "A report from this computer shows what the chip really reports – under Settings › Hardware report."
    }

    fn usb_unread(&self, name: &str, absent: &str) -> String {
        if absent == "held" {
            format!("{name} – held by another program, not read by HardwareCockpit")
        } else {
            format!("{name} – not read by HardwareCockpit")
        }
    }

    fn usb_unread_why(&self, absent: &str) -> &'static str {
        if absent == "held" {
            "Another program keeps the device to itself. HardwareCockpit leaves it alone and tries again the next time the hardware is read in."
        } else {
            "HardwareCockpit recognises the device by its identifier but reads no values from it."
        }
    }

    fn ec_off_note(&self) -> &'static str {
        "This board’s embedded controller measures further values. Reading it is switched off – it can be switched on in the settings."
    }

    fn af_off_note(&self) -> &'static str {
        "This ASUS notebook’s firmware reports the speed of its fans. Reading it is switched off – it can be switched on in the settings."
    }

    fn custom_sensors(&self) -> &'static str {
        "Custom sensors"
    }

    fn usb_device(&self) -> &'static str {
        "USB device"
    }

    fn embedded_controller(&self) -> &'static str {
        "Embedded controller"
    }

    fn notebook_firmware(&self) -> &'static str {
        "Notebook firmware"
    }

    fn external_program(&self) -> &'static str {
        "Program"
    }

    fn simulator(&self) -> &'static str {
        "Simulator"
    }

    fn drive_title(&self, number: u32) -> String {
        format!("Drive {number}")
    }

    fn interface_title(&self, number: u32) -> String {
        format!("Network connection {number}")
    }

    // The events page.

    fn events_lede(&self) -> &'static str {
        "What the service has noted, as far as its buffer reaches. Older lines are in its log file."
    }

    fn events_now(&self) -> &'static str {
        "What is open now"
    }

    fn messages_none(&self) -> &'static str {
        "Nothing to report."
    }

    fn events_card(&self) -> &'static str {
        "What happened"
    }

    fn events_none(&self) -> &'static str {
        "No event in the service's buffer."
    }

    fn events_none_at_tier(&self) -> &'static str {
        "No event of this level in the buffer."
    }

    fn log_folder(&self, path: &str) -> String {
        format!("Older lines are in {path}")
    }

    fn log_no_folder(&self) -> &'static str {
        "The service writes no log file – its data folder could not be secured."
    }

    fn log_folder_default(&self, path: &str) -> String {
        format!("Older lines are in the service's log file, at the default location {path}")
    }

    fn refresh(&self) -> &'static str {
        "Refresh"
    }

    fn event_code(&self, code: &str, fields: Option<&str>) -> String {
        match code {
            "service_failed" => "The service stopped because it could not carry on.".to_owned(),
            "emergency_on" => match shared::field_number(fields, "controls") {
                None => "The emergency rule tripped.".to_owned(),
                Some(controls) if shared::exactly(controls, 0.0) => "The emergency threshold was exceeded – HardwareCockpit controls no output, the fans stayed with the BIOS.".to_owned(),
                Some(_) => "The emergency rule tripped – every controlled output ran at full or went back to its device.".to_owned(),
            },
            "emergency_off" => "The emergency rule released again.".to_owned(),
            "device_emergency_on" => match shared::field_number(fields, "controls") {
                None => "A device's emergency rule tripped.".to_owned(),
                Some(controls) if shared::exactly(controls, 0.0) => "A device reached its own temperature limit – HardwareCockpit controls no output, the fans stayed with the BIOS.".to_owned(),
                Some(_) => "A device reached its own temperature limit – every controlled output ran at full or went back to its device.".to_owned(),
            },
            "device_emergency_off" => "The device's emergency rule released again.".to_owned(),
            "hand_back_failed" => "An output could not be handed back to the BIOS.".to_owned(),
            "restore_rescued" => {
                "An earlier run had taken over outputs – they have been handed back.".to_owned()
            }
            "restore_incomplete" => {
                "Not every output of an earlier run could be handed back.".to_owned()
            }
            "configuration_unreadable" => {
                "The configuration file could not be read – nothing is controlled.".to_owned()
            }
            "data_directory_unsafe" => {
                "The data folder could not be secured – the service only reads and controls nothing."
                    .to_owned()
            }
            "not_elevated" => "The service is running without administrator rights – no motherboard readings, no processor temperature and therefore no emergency rule, no drive health, and only a single connection to the window.".to_owned(),
            "loop_stalled" => "The control loop has not been heard from for too long.".to_owned(),
            "start_stalled" => "The service's start did not reach the control loop in time – the outputs an earlier run had taken over went back to the BIOS until the loop ran.".to_owned(),
            "panicked" => "The service crashed.".to_owned(),
            "panic_report" => "The service crashed – the service's log says where and with what message.".to_owned(),
            "request_panicked" => "A request to the service crashed – only its connection was closed, and the service keeps running.".to_owned(),
            "source_panicked" => "A source of readings crashed – it delivers nothing until the service restarts, and fan control carries on.".to_owned(),
            "ipc_unreachable" => "The service could not accept connections – the window and the command line could not reach it.".to_owned(),
            "unguarded" => "A safeguard of the service did not start at start-up – HardwareCockpit takes over no fan in this run.".to_owned(),
            "state_recaptured" => "The firmware set outputs anew while the computer was asleep – HardwareCockpit saved that state afresh as their original.".to_owned(),
            "controls_released" => "All outputs were handed to the BIOS on request.".to_owned(),
            "controls_resumed" => "The curves decide over the outputs again.".to_owned(),
            "state_unreadable" => {
                "The saved hardware state could not be read – the service controls nothing in this run.".to_owned()
            }
            "controls_full" => {
                "All fans run at full speed on request – until the computer restarts.".to_owned()
            }
            "configuration_warned" => configuration_warned(&self.locale, fields),
            "backup_restored" => "A saved version of the configuration was restored.".to_owned(),
            "emergency_thresholds_changed" => self.thresholds_changed(fields),
            "emergency_thresholds_refused" => self.thresholds_refused(fields),
            "throttle_point_changed" => self.throttle_point_moved(fields),
            "power_plan_changed" => self.power_plan_changed(fields),
            "curve_source_frozen" => self.curve_source_frozen(fields),
            "curve_source_moving" => format!("{} moves again.", still_which(fields)),
            "external_requested" => format!(
                "{} asks to deliver {}.",
                program_which(fields),
                program_counted(fields)
            ),
            "external_granted" => format!(
                "{} may deliver {}.",
                program_which(fields),
                program_counted(fields)
            ),
            "external_declined" => format!("{} was refused.", program_which(fields)),
            "external_revoked" => format!(
                "{} is no longer allowed – its sensors are gone.",
                program_which(fields)
            ),
            other => alarm_event_code(other).map_or_else(|| other.to_owned(), str::to_owned),
        }
    }

    fn event_said(&self, occasion: &crate::events::Occasion) -> String {
        let said = self.event_code(&occasion.code, occasion.fields.as_deref());
        if occasion.times > 1 {
            format!("{} times: {said}", occasion.times)
        } else {
            said
        }
    }

    fn lasted_for(&self, seconds: u64) -> String {
        shared::lasted_for(seconds)
    }

    // Not "still running" for an alarm: a fan that stood still is still
    // standing still.
    fn event_ongoing(&self, code: &str) -> &'static str {
        if code == "emergency_on" || code == "device_emergency_on" {
            "still running"
        } else {
            "still active"
        }
    }

    fn event_end_unknown(&self) -> &'static str {
        "no end in the buffer"
    }

    fn event_count(&self, level: &str, many: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a count of lines")]
        let one = self.locale.plural(many as f64, true, false);
        match (level, one) {
            ("error", true) => format!("{many} error"),
            ("error", false) => format!("{many} errors"),
            ("warn", true) => format!("{many} warning"),
            ("warn", false) => format!("{many} warnings"),
            (_, true) => format!("{many} notice"),
            (_, false) => format!("{many} notices"),
        }
    }

    fn event_count_none(&self, level: &str) -> &'static str {
        match level {
            "error" => "– errors",
            "warn" => "– warnings",
            _ => "– notices",
        }
    }

    fn events_below_kept(&self, kept: hwcockpit_config::LogLevel) -> String {
        format!(
            "The service only keeps lines from “{}” up. Whatever lies below is neither in the buffer nor in the log file – it was not left uncounted, it was never written. The level is under System › Service.",
            self.log_level_name(kept)
        )
    }

    fn log_level_name(&self, level: hwcockpit_config::LogLevel) -> &'static str {
        match level {
            hwcockpit_config::LogLevel::Error => "Error",
            hwcockpit_config::LogLevel::Warn => "Warning",
            hwcockpit_config::LogLevel::Info => "Info",
            hwcockpit_config::LogLevel::Debug => "Verbose",
        }
    }

    fn events_kept_unknown(&self) -> &'static str {
        "This window does not know right now from which level the service keeps lines: the environment variable HWCOCKPIT_LOG decides instead of the setting, or the settings have not been read yet. The number counts what is in the list – not what happened."
    }

    fn events_count_why(&self) -> &'static str {
        "What is counted is what stands in this list – not what happened on this machine. The service keeps only the latest lines in memory: older ones drop out, and when the service restarts, the buffer starts afresh. An answer also covers at most 500 lines. “0 errors” therefore means: none in this list. Whether there was one earlier, only the log file can say."
    }

    fn events_reach(&self, at: u64, cut: bool, most: usize) -> String {
        if cut {
            format!(
                "the latest {most} lines, since {}",
                self.moment_with_day(at)
            )
        } else {
            format!("since {}", self.moment_with_day(at))
        }
    }

    fn events_tier(&self) -> &'static str {
        "Minimum level of events"
    }

    fn event_tier_label(&self, tier: EventTier) -> &'static str {
        match tier {
            EventTier::All => "All",
            EventTier::Warn => "Warning and above",
            EventTier::Error => "Errors only",
        }
    }

    fn power_mode(&self, code: &str) -> &'static str {
        match code {
            "battery_saver" => "Battery saver",
            "better_battery" => "Best power efficiency",
            "balanced" => "Balanced",
            "high_performance" => "Better performance",
            "max_performance" => "Best performance",
            "game_mode" => "Game mode",
            "mixed_reality" => "Mixed reality",
            _ => "another mode",
        }
    }

    // The processor's page.

    fn celsius(&self, value: f64) -> String {
        self.locale.temperature(value, Places::to(1))
    }

    fn kelvin(&self, value: f64) -> String {
        self.locale.temperature_delta(value, Places::to(1))
    }

    fn read_only_tag(&self) -> &'static str {
        "read-only"
    }

    fn read_only_why(&self) -> &'static str {
        "HardwareCockpit only reads the processor – nothing is written to its registers."
    }

    fn cpu_no_reading(&self) -> &'static str {
        "No valid reading right now."
    }

    fn below_the_rule(&self, kelvin: f64) -> String {
        if kelvin > 0.0 {
            format!(
                "{} below the emergency threshold",
                self.locale.temperature_delta(kelvin, Places::default())
            )
        } else {
            "at the emergency threshold".to_owned()
        }
    }

    fn same_source(&self) -> &'static str {
        "The emergency rule watches this same temperature, and the presets go by it first."
    }

    fn core_count(&self, count: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a processor's cores")]
        let counted = count as f64;
        self.locale
            .plural(counted, "1 core".to_owned(), format!("{count} cores"))
    }

    fn cpu_chiplets(&self) -> &'static str {
        "Chiplets"
    }

    fn chiplet_count(&self, count: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a processor's chiplets")]
        let counted = count as f64;
        self.locale
            .plural(counted, "1 chiplet".to_owned(), format!("{count} chiplets"))
    }

    fn chiplet_tdie(&self) -> &'static str {
        "These values are Tdie, the junction temperature of each chiplet; the figure above is Tctl, the quantity the firmware controls by. Two references – the difference is no measurement error, and HardwareCockpit does not reckon one against the other."
    }

    fn cpu_parts_order(&self) -> &'static str {
        "in the processor's order"
    }

    fn power_source(&self, vendor: &str, module: &str) -> String {
        let register = if vendor == "amd" {
            "MSR_AMD_PKG_ENERGY_STATUS, 0xC001029B"
        } else {
            "MSR_PKG_ENERGY_STATUS, 0x611"
        };
        format!(
            "From the package's energy counter ({register}), read through the PawnIO module {module} like the temperature."
        )
    }

    fn rule(&self) -> &'static str {
        "Emergency rule"
    }

    fn rule_armed(&self) -> &'static str {
        "ready"
    }

    fn rule_active(&self) -> &'static str {
        "active"
    }

    fn rule_enter(&self) -> &'static str {
        "Enter"
    }

    fn rule_exit(&self) -> &'static str {
        "Exit"
    }

    /// "after immediately" is not English, so the "after" goes with the
    /// seconds only.
    fn rule_handover(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String {
        let waits = if hold_seconds <= 0.0 {
            self.hold_for(hold_seconds)
        } else {
            format!("after {}", self.hold_for(hold_seconds))
        };
        format!(
            "Takes over at {} {waits}, hands back below {}",
            self.celsius(enter_celsius),
            self.celsius(exit_celsius)
        )
    }

    fn rule_basis(&self, basis: &str, by_itself: Option<f64>) -> String {
        match basis {
            "throttle" => "Enter at the throttle point, which the processor reports itself.".to_owned(),
            "near_limit" => format!(
                "Enter {} below the limit the processor reports – its firmware has it throttle earlier than that.",
                self.locale.temperature_delta(5.0, Places::default())
            ),
            "assumed" => format!(
                "The processor reports no limit; {} Tctl is assumed. If your model's limit is lower, the rule only trips once you lower the entry under Settings › Emergency rule.",
                self.locale.temperature(95.0, Places::default())
            ),
            "stated" => "The processor reports no limit; enter at the maximum operating temperature AMD states for this model, converted to Tctl.".to_owned(),
            "set" => by_itself.map_or_else(
                || "Enter set, under Settings › Emergency rule.".to_owned(),
                |by_itself| {
                    format!(
                        "Enter set, under Settings › Emergency rule. By itself it would be at {}.",
                        self.celsius(by_itself)
                    )
                },
            ),
            "simulator" => "The simulator's thresholds – it stands in for the hardware while none is detected.".to_owned(),
            other => other.to_owned(),
        }
    }

    fn at_emergency_threshold(&self) -> &'static str {
        "Processor at the emergency threshold"
    }

    fn rule_nothing_to_move(&self) -> &'static str {
        "nothing to move on this computer"
    }

    fn rule_nothing_to_move_why(&self) -> &'static str {
        "The processor is at the emergency threshold. The emergency rule is ready and has nothing to move on this computer: HardwareCockpit controls no output; the BIOS controls the fans. That is not an emergency."
    }

    fn rule_with_nothing_to_move(&self, enter_celsius: f64) -> String {
        format!(
            "emergency threshold {}, {}",
            self.celsius(enter_celsius),
            self.rule_nothing_to_move()
        )
    }

    fn tj_max(&self) -> &'static str {
        "TjMax"
    }

    fn tcc_offset(&self) -> &'static str {
        "TCC offset"
    }

    fn not_reported(&self) -> &'static str {
        "not reported"
    }

    fn limit_why_intel(&self) -> &'static str {
        "From the throttle point on, the processor lowers its own clock. It lies the TCC offset below TjMax – without an offset it is TjMax."
    }

    fn limit_why_amd(&self) -> &'static str {
        "On Zen the firmware sets the limit; no register reports it."
    }

    fn limit_why_unreported(&self) -> &'static str {
        "This processor reports no limit HardwareCockpit can read."
    }

    fn power_limit_pl1(&self) -> &'static str {
        "Sustained power (PL1)"
    }

    fn power_limit_pl2(&self) -> &'static str {
        "Short-term power (PL2)"
    }

    fn design_power(&self) -> &'static str {
        "TDP"
    }

    fn turbo_clock(&self) -> &'static str {
        "Turbo clock"
    }

    fn watts_figure(&self, watts: f64) -> String {
        shared::watts_figure(&self.locale, watts)
    }

    fn limit_window(&self, seconds: f64) -> String {
        shared::limit_window(&self.locale, seconds)
    }

    fn power_limit(&self, watts: f64, window_s: f64, enabled: bool) -> String {
        if enabled {
            format!(
                "{} over {}",
                self.watts_figure(watts),
                self.limit_window(window_s)
            )
        } else {
            format!("{}, not enabled", self.watts_figure(watts))
        }
    }

    fn power_limits_why(&self, locked: bool) -> String {
        let said = "What the processor allows its package to draw: up to PL1 on average over the time window, up to PL2 for a short while. Above them it lowers its clock. Read when the service started; HardwareCockpit never changes the limits.";
        if locked {
            format!("{said} The firmware has locked them until the next restart.")
        } else {
            said.to_owned()
        }
    }

    fn turbo_up_to(&self, megahertz: f64) -> String {
        format!("up to {}", shared::gigahertz(&self.locale, megahertz))
    }

    fn turbo_steps_why(&self, megahertz: &[f64]) -> String {
        let steps = megahertz
            .iter()
            .map(|step| self.gigahertz_figure(*step))
            .collect::<Vec<_>>()
            .join(" · ");
        format!(
            "The highest clock per step: {steps} {}. Up to the hybrid processors the first step holds with one core active, the second with two; otherwise they are groups whose size the processor does not let HardwareCockpit read.",
            self.si_gigahertz()
        )
    }

    fn power_limited(&self) -> &'static str {
        "Held back by power limit"
    }

    fn power_limited_why(&self) -> &'static str {
        "The share of the time since the last reading in which a power limit held the processor back."
    }

    fn source_sensor(&self) -> &'static str {
        "Sensor"
    }

    fn source_module(&self) -> &'static str {
        "PawnIO module"
    }

    fn module_origin(&self, release: &str, file: Option<&str>) -> String {
        file.map_or_else(
            || format!("Release {release}, embedded, checksum verified"),
            |file| format!("replaced by {file}"),
        )
    }

    fn cpu_clock(&self) -> &'static str {
        "Clock"
    }

    fn cpu_load(&self) -> &'static str {
        "Load"
    }

    fn cpu_voltage(&self) -> &'static str {
        "Voltage"
    }

    fn cpu_clock_why(&self) -> &'static str {
        "The clock each core runs at while it works. At idle a core sleeps most of the time – the load and the power show that, not the clock."
    }

    fn cpu_clock_mean_why(&self) -> &'static str {
        "The mean over all cores, each at the clock it runs at while it works. At idle a core sleeps most of the time – the load and the power show that, not the clock."
    }

    fn cpu_npu(&self) -> &'static str {
        "NPU"
    }

    fn cpu_npu_why(&self) -> &'static str {
        "The load of the NPU, the processor's AI unit – that of its busiest engine, as Windows' graphics kernel reports it."
    }

    fn cpu_voltage_requested(&self) -> &'static str {
        "Requested voltage"
    }

    fn cpu_voltage_requested_why(&self) -> &'static str {
        "The voltage each core asks the board's voltage regulator for (VID) – a request, not a measurement."
    }

    fn cpu_core_power(&self) -> &'static str {
        "Power"
    }

    fn cpu_core_power_why(&self) -> &'static str {
        "From the energy counter the processor keeps for each core, over the time since the last reading."
    }

    fn regulator_core(&self) -> &'static str {
        "Core voltage (SVI2)"
    }

    fn regulator_soc(&self) -> &'static str {
        "SoC voltage (SVI2)"
    }

    fn regulator_why(&self) -> &'static str {
        "What the board's voltage regulator reports to the processor over its telemetry (SVI2): for the cores together and for the SoC."
    }

    fn cpu_history(&self) -> &'static str {
        "Last hour"
    }

    fn over_the_hour(&self) -> &'static str {
        "last hour"
    }

    fn span_lowest(&self) -> &'static str {
        "min"
    }

    fn span_highest(&self) -> &'static str {
        "max"
    }

    /// "Ø" for the mean is a German convention; English readers expect
    /// "avg".
    fn span_mean(&self) -> &'static str {
        "avg"
    }

    fn span_legend(&self) -> &'static str {
        "lighter area: where the value lay over the last hour"
    }

    fn group_scale(&self, measurement: &str, from: f64, to: Option<f64>) -> String {
        match (measurement, to) {
            ("temperature", None) => "Scale open – this processor reports no limit".to_owned(),
            ("temperature", Some(to)) => format!(
                "{} to {}, the throttle point",
                self.locale.temperature_figure(from, Places::default()),
                self.celsius(to)
            ),
            ("clock", None) => "Scale open – no clock measured yet".to_owned(),
            ("clock", Some(to)) => format!(
                "0 to {}, the highest measured",
                shared::gigahertz(&self.locale, to)
            ),
            ("voltage", None) => "Scale open – no voltage measured yet".to_owned(),
            ("voltage", Some(to)) => format!(
                "0 to {} V, the highest measured",
                shared::volt_figure(&self.locale, to)
            ),
            ("power", None) => "Scale open – no power measured yet".to_owned(),
            ("power", Some(to)) => format!(
                "0 to {} W, the highest measured",
                self.reading(Some(to), "power")
            ),
            _ => "0 to 100 %".to_owned(),
        }
    }

    fn group_scale_marked(&self, from: f64, to: f64, mark: f64) -> String {
        format!(
            "{} to {}, the processor's limit · mark: {} {}",
            self.locale.temperature_figure(from, Places::default()),
            self.celsius(to),
            self.throttle_point().to_lowercase(),
            self.celsius(mark)
        )
    }

    fn si_gigahertz(&self) -> &'static str {
        "GHz"
    }

    fn gigahertz_figure(&self, megahertz: f64) -> String {
        shared::gigahertz_figure(&self.locale, megahertz)
    }

    fn core_label(&self, index: usize) -> String {
        shared::core_label(index)
    }

    fn group_range(&self, measurement: &str, low: f64, high: f64) -> String {
        shared::group_range(&self.locale, measurement, low, high)
    }

    fn group_shape_choice(&self) -> &'static str {
        "Shape of the measurement groups"
    }

    fn group_shape_label(&self, shape: GroupShape) -> &'static str {
        match shape {
            GroupShape::Rows => "Rows",
            GroupShape::Bands => "Columns",
        }
    }

    fn group_mark(&self, measurement: &str, value: f64, step: f64) -> String {
        shared::group_mark(&self.locale, measurement, value, step)
    }

    fn processor_unreadable(&self) -> &'static str {
        "The processor's temperature cannot be read – the driver is missing, the service lacks the right to read it, or this processor is not known. Without it the emergency rule has no source, and HardwareCockpit takes over no fan."
    }

    fn core_class_fast(&self) -> &'static str {
        "fast"
    }

    fn core_class_middle(&self) -> &'static str {
        "medium"
    }

    fn core_class_thrifty(&self) -> &'static str {
        "efficient"
    }

    fn core_class_rank_word(&self, rank: usize, count: usize) -> String {
        format!("Rank {} of {count}", rank + 1)
    }

    fn core_class_why(&self, rank: usize, count: usize) -> String {
        if rank == 0 {
            "Windows ranks this core among the most powerful of the processor.".to_owned()
        } else if rank + 1 == count {
            "Windows ranks this core lowest. If its clock stays below the other cores' under load, that is the core's ceiling, not idleness.".to_owned()
        } else {
            "Windows ranks this core between the fastest and the most efficient.".to_owned()
        }
    }

    fn core_class_vendor_why(&self, vendor: &str, vendor_word: &str) -> String {
        format!("{vendor} calls it {vendor_word}.")
    }

    fn core_class_run(&self, from: &str, to: &str, badge: &str) -> String {
        shared::core_class_run(from, to, badge)
    }

    fn core_class_run_separator(&self) -> &'static str {
        " · "
    }

    fn power_plan_said(&self, plan: Option<&str>, mode: Option<&str>) -> String {
        let mode = mode
            .filter(|mode| !mode.is_empty())
            .map(|mode| self.power_mode(mode));
        shared::power_plan_said(plan, mode, ("Plan", "Mode"))
    }

    fn power_plan(&self) -> &'static str {
        "Windows power plan"
    }

    fn busy_head(&self) -> &'static str {
        "Programs using the most processor time"
    }

    fn busy_scale(&self) -> &'static str {
        "share of the whole processor"
    }

    fn busy_scale_why(&self) -> &'static str {
        "Per program, the sum over its processes: how much of the whole processor – every logical processor together – they used over the last five seconds, as the Task Manager’s “CPU” column. A program that keeps one of 22 logical processors fully busy stands at 4.5 %. The bar runs from nothing to the whole processor."
    }

    fn busy_measuring(&self) -> &'static str {
        "Measuring … A share needs two readings five seconds apart; the list follows with the next."
    }

    fn busy_why(&self, code: Option<&str>) -> String {
        match code {
            Some("unsupported") => "This system does not report the processor time of programs.",
            _ => "Windows did not hand out the list of programs.",
        }
        .to_owned()
    }

    fn particulars(&self) -> &'static str {
        "Particulars"
    }

    fn particulars_open(&self) -> &'static str {
        "Show the processor’s particulars"
    }

    fn particulars_processor(&self) -> &'static str {
        "Processor"
    }

    fn particulars_build(&self) -> &'static str {
        "Clock and build"
    }

    fn particulars_cache(&self) -> &'static str {
        "Cache"
    }

    fn particulars_code_name(&self) -> &'static str {
        "Code name"
    }

    fn particulars_socket(&self) -> &'static str {
        "Socket"
    }

    fn particulars_family(&self) -> &'static str {
        "Family"
    }

    fn particulars_model(&self) -> &'static str {
        "Model"
    }

    fn particulars_stepping(&self) -> &'static str {
        "Stepping"
    }

    fn particulars_threads(&self) -> &'static str {
        "Threads"
    }

    fn particulars_instructions(&self) -> &'static str {
        "Instruction sets"
    }

    /// A unified cache by its level alone: "L2".
    fn particulars_cache_name(&self, level: u8, kind: &str) -> String {
        match kind {
            "data" => format!("L{level} data"),
            "instruction" => format!("L{level} instructions"),
            "trace" => format!("L{level} trace"),
            _ => format!("L{level}"),
        }
    }

    fn particulars_cache_ways(&self, ways: Option<u8>, full: bool) -> Option<String> {
        if full {
            Some("fully associative".to_owned())
        } else {
            ways.map(|ways| format!("{ways}-way"))
        }
    }

    fn smu_table(&self) -> &'static str {
        "From the SMU table"
    }

    fn smu_tdc(&self) -> &'static str {
        "TDC"
    }

    fn smu_edc(&self) -> &'static str {
        "EDC"
    }

    fn smu_fabric_clock(&self) -> &'static str {
        "Fabric clock (FCLK)"
    }

    fn smu_uncore_clock(&self) -> &'static str {
        "Memory controller clock (UCLK)"
    }

    fn smu_memory_clock(&self) -> &'static str {
        "Memory clock (MCLK)"
    }

    fn smu_soc_temperature(&self) -> &'static str {
        "SoC temperature"
    }

    fn smu_currents_why(&self) -> &'static str {
        "HardwareCockpit shows TDC and EDC as currents, as the table carries them. Whether they are the current of now or the limit the firmware sets is not established."
    }

    fn telemetry_heading(&self) -> &'static str {
        "Processor telemetry"
    }

    fn telemetry_what(&self) -> &'static str {
        "The processor keeps readings of its parts in a region that HardwareCockpit only reads: the temperatures of the PCH, the system agent, the camera, display, AI and media units, the memory and the graphics silicon, and energy counters and amounts of data. None of these values drives the emergency rule."
    }

    fn telemetry_unproven(&self) -> &'static str {
        "Read as Intel’s description has it and checked against no measurement – the value may be off by a fixed factor."
    }

    fn telemetry_state(&self, state: &str, reason: Option<&str>) -> String {
        match (state, reason) {
            ("reading", _) => "Being read.",
            ("unknown", _) => {
                "Not read: HardwareCockpit does not know the layout of the regions this processor reports. The diagnostic report names their identifiers."
            }
            ("not_walked", Some("no_telemetry")) => "Not read: the device reports no telemetry.",
            ("not_walked", Some("past_window")) => {
                "Not read: the telemetry’s directory lies outside the range the module reads."
            }
            ("not_walked", _) => {
                "Not read: the telemetry’s directory has a layout HardwareCockpit does not read."
            }
            ("failed", Some("lock")) => {
                "Not read: another program held the PCI bus’s shared lock at the start."
            }
            ("failed", _) => "Not read: the telemetry’s module did not answer at the start.",
            (other, _) => other,
        }
        .to_owned()
    }

    fn telemetry_region(&self, reason: Option<&str>) -> String {
        match reason {
            None => "read".to_owned(),
            Some("unknown_guid") => "not read – layout unknown".to_owned(),
            Some("past_window") => "not read – outside the range the module reads".to_owned(),
            Some("access_type" | "other_bar") => {
                "not read – attached otherwise than HardwareCockpit reads".to_owned()
            }
            Some("unpaired") => "not read – its second region is missing".to_owned(),
            Some("duplicate") => "not read – reported twice".to_owned(),
            Some(other) => format!("not read ({other})"),
        }
    }

    fn telemetry_guid(&self, guid: u32) -> String {
        shared::telemetry_guid(guid)
    }

    fn telemetry_label<'a>(&self, field: &'a str) -> &'a str {
        match field {
            "pch" => "PCH",
            "system_agent" => "System agent",
            "ipu" => "Camera unit (IPU)",
            "display" => "Display unit",
            "vpu" => "AI unit (VPU)",
            "media" => "Media unit",
            "dram" => "Memory (DRAM)",
            "graphics_min" => "Graphics silicon, coolest point",
            "graphics_max" => "Graphics silicon, hottest point",
            "package_power" => "Package power by the telemetry",
            "ia_power" => "Cores’ voltage regulator",
            "gt_power" => "Graphics’ voltage regulator",
            "memory_read" => "Memory, read",
            "memory_write" => "Memory, written",
            "io_read" => "I/O, read",
            "io_write" => "I/O, written",
            other => other,
        }
    }

    fn memory_physical_why(&self) -> &'static str {
        "Whatever is not available – programs and Windows itself. Windows keeps no counter for it; the value is the difference."
    }

    fn memory_available_why(&self) -> &'static str {
        "What programs can get at once."
    }

    fn memory_available_diff(&self) -> &'static str {
        "Standby and free together – what Windows calls available. Total memory minus what is in use; the service does not read this value itself."
    }

    fn memory_free_diff(&self) -> &'static str {
        "Total memory minus what is in use and on standby. The service does not read this value itself."
    }

    fn memory_commit(&self) -> &'static str {
        "Committed"
    }

    fn memory_commit_why(&self) -> &'static str {
        "Memory plus page file. This is how much Windows may promise altogether; as the value nears the limit, the computer gets sluggish."
    }

    fn memory_commit_scale_why(&self) -> &'static str {
        "The scale is not a fixed number: if Windows enlarges the page file, the limit grows with it."
    }

    fn memory_commit_mark_why(&self, whole: &str) -> String {
        format!(
            "The mark stands at the size of the memory ({whole}). Whatever is committed beyond it has to be covered by the page file."
        )
    }

    fn memory_breakdown(&self) -> &'static str {
        "Breakdown"
    }

    fn memory_source(&self) -> &'static str {
        "Windows itself, without a driver"
    }

    fn memory_parts(&self) -> &'static str {
        "Parts"
    }

    fn memory_promise(&self) -> &'static str {
        "Commit"
    }

    fn memory_limit(&self) -> &'static str {
        "Limit"
    }

    fn memory_total(&self) -> &'static str {
        "Total memory"
    }

    fn memory_history(&self) -> &'static str {
        "Last hour"
    }

    fn memory_history_why(&self) -> &'static str {
        "In GiB, so that what is in use and the commit fit on the same axis. When the commit rises above the memory, the computer is paging."
    }

    fn memory_ids_why(&self) -> &'static str {
        "This is how the identifiers of the memory sensors begin – under this path they appear in the sensor list and as a curve source."
    }

    fn memory_read_only_why(&self) -> &'static str {
        "HardwareCockpit only reads the memory – nothing about it is set."
    }

    fn memory_unreadable(&self) -> &'static str {
        "The service reports no memory readings."
    }

    fn memory_no_reading(&self) -> &'static str {
        "No valid reading right now."
    }

    fn memory_no_share(&self) -> &'static str {
        "No share without a whole: the service reports no total size."
    }

    fn modules_head(&self) -> &'static str {
        "Fitted memory"
    }

    fn modules_source(&self) -> &'static str {
        "as the firmware says"
    }

    fn modules_source_why(&self) -> &'static str {
        "What the firmware enters about the memory in its SMBIOS table – one entry per socket or soldered package. The service reads it once at start. What the firmware leaves empty is missing here as well; entries that are alike share one line."
    }

    fn module_size_unknown(&self) -> &'static str {
        "size unknown"
    }

    fn module_form<'a>(&self, code: &'a str) -> &'a str {
        match code {
            "dimm" => "DIMM",
            "sodimm" => "SO-DIMM",
            "row_of_chips" => "row of chips on the board",
            "chip" => "single chip",
            // Not "die" alone: the catalogue's check for German left
            // standing reads it as the German article.
            "die" => "bare-die chip",
            "simm" => "SIMM",
            "sip" => "SIP",
            "dip" => "DIP",
            "zip" => "ZIP",
            "proprietary_card" => "proprietary card",
            "tsop" => "TSOP",
            "rimm" => "RIMM",
            "srimm" => "SO-RIMM",
            "fb_dimm" => "FB-DIMM",
            other => other,
        }
    }

    fn module_speed(&self, speed: Option<u32>, configured: Option<u32>) -> String {
        match (speed, configured) {
            (None, None) => String::new(),
            (None, Some(configured)) => format!("configured {configured} MT/s"),
            (Some(speed), None) => format!("{speed} MT/s"),
            (Some(speed), Some(configured)) if configured == speed => format!("{speed} MT/s"),
            (Some(speed), Some(configured)) => format!("{speed} MT/s, configured {configured}"),
        }
    }

    fn module_place(&self, place: Option<&str>, bank: Option<&str>) -> String {
        match (place, bank) {
            (None, None) => "unnamed".to_owned(),
            (None, Some(bank)) => bank.to_owned(),
            (Some(place), None) => place.to_owned(),
            (Some(place), Some(bank)) => format!("{place} ({bank})"),
        }
    }

    fn module_places(&self, places: &[String]) -> String {
        format!("As the firmware names them: {}", places.join(", "))
    }

    fn modules_free(&self, count: usize) -> String {
        if count == 1 {
            "1 socket free".to_owned()
        } else {
            format!("{count} sockets free")
        }
    }

    fn module_temps_head(&self) -> &'static str {
        "Module temperatures"
    }

    fn module_temps_source(&self) -> &'static str {
        "over the SMBus, read only"
    }

    fn module_temps_source_why(&self) -> &'static str {
        "What the sensors on the modules report, read over the board's SMBus. The service looks for them once at start and writes nothing to the bus – a module that could only be read after a write stays unread and says why."
    }

    fn module_temp_unreadable(&self) -> &'static str {
        "Temperature not readable"
    }

    fn module_on_bus(&self, slot: u8) -> String {
        format!("Module at place {slot}")
    }

    fn module_on_bus_why(&self, slot: u8) -> String {
        let address = 0x50 + u16::from(slot);
        format!(
            "Place {slot} on the SMBus, SPD address {address:X}h. Which socket that is cannot be read without a write, so the firmware's name for it is not shown here."
        )
    }

    fn module_temp_reason<'a>(&self, code: &'a str) -> &'a str {
        match code {
            "no_sensor" => "The module has no temperature sensor.",
            "sensor_disabled" => {
                "The module's sensor is switched off; switching it on would be a write."
            }
            "registers_hidden" => {
                "The SPD hub hides its registers behind another page; changing the page would be a write. Once the machine has been without power, it can be read again."
            }
            "two_byte_addressing" => {
                "The SPD hub is set to two-byte addressing; setting it back would be a write."
            }
            "no_driver" => "The service needs the PawnIO driver for this.",
            "no_controller" => {
                "No SMBus controller that HardwareCockpit reads through answers on this machine."
            }
            "bus_busy" => "Another program held the SMBus for too long at start.",
            "bus_refused" => "Another program shuts HardwareCockpit out of the SMBus.",
            "no_lock" => "The shared lock of the SMBus could not be created.",
            "other_port" => {
                "The SMBus controller is set to another port; HardwareCockpit does not switch it."
            }
            other => other,
        }
    }

    // The curve editor's frame and plot.

    fn curves_heading(&self) -> &'static str {
        "Curves"
    }

    fn no_curves(&self) -> &'static str {
        "No curve created yet."
    }

    fn no_fan(&self) -> &'static str {
        "no fan"
    }

    fn card_no_shape(&self) -> &'static str {
        "no shape over temperature"
    }

    fn fans_listed(&self, fans: &[&str]) -> String {
        if fans.is_empty() {
            "No fan follows it.".to_owned()
        } else {
            format!("Followed by: {}.", listed(fans))
        }
    }

    fn curve_dangerous(&self) -> &'static str {
        "Dangerous"
    }

    fn rename_curve(&self) -> &'static str {
        "Curve name. Enter applies, Escape discards."
    }

    fn undo(&self) -> &'static str {
        "Undo"
    }

    fn redo(&self) -> &'static str {
        "Redo"
    }

    fn apply_tip(&self) -> &'static str {
        "Apply (Ctrl+S)"
    }

    fn undo_tip(&self, said: Option<&str>) -> String {
        said.map_or_else(
            || format!("{} (Ctrl+Z)", self.undo()),
            |said| format!("{}: {said} (Ctrl+Z)", self.undo()),
        )
    }

    fn redo_tip(&self, said: Option<&str>) -> String {
        said.map_or_else(
            || format!("{} (Ctrl+Y)", self.redo()),
            |said| format!("{}: {said} (Ctrl+Y)", self.redo()),
        )
    }

    fn step_said(&self, what: &str, name: Option<&str>) -> String {
        let inside = name.map_or_else(String::new, |name| format!(" in “{name}”"));
        let called = name.map_or_else(String::new, |name| format!(" “{name}”"));
        let at = name.map_or_else(String::new, |name| format!(" for “{name}”"));
        match what {
            "point_moved" => format!("Point moved{inside}"),
            "point_added" => format!("Point added{inside}"),
            "point_removed" => format!("Point removed{inside}"),
            "renamed" => format!("Curve renamed{inside}"),
            "kind" => format!("Type changed{inside}"),
            "source" => format!("Source changed{inside}"),
            "curve_changed" => format!("Setting changed{inside}"),
            "curve_added" => format!("Curve{called} created"),
            "curve_removed" => format!("Curve{called} deleted"),
            "output" => format!("Output changed{at}"),
            "assigned" => format!("Assignment changed{at}"),
            "sensor_added" => format!("Sensor{called} created"),
            "sensor_removed" => format!("Sensor{called} deleted"),
            "sensor_changed" => format!("Sensor{called} changed"),
            "profile_added" => format!("Profile{called} created"),
            "profile_renamed" => format!("Profile renamed to{called}"),
            "profile_removed" => format!("Profile{called} deleted"),
            "discarded" => "Discard".to_owned(),
            "reloaded" => "Reload".to_owned(),
            _ => format!("Several changes{inside}"),
        }
    }

    fn apply(&self) -> &'static str {
        "Apply"
    }

    fn discard(&self) -> &'static str {
        "Discard"
    }

    #[expect(clippy::cast_precision_loss, reason = "a count of a few changes")]
    fn changes_open(&self, count: usize) -> String {
        self.locale.plural(
            count as f64,
            "1 change not applied".to_owned(),
            format!("{} changes not applied", shared::count(&self.locale, count)),
        )
    }

    fn plot_title(&self) -> &'static str {
        "Fan duty over temperature"
    }

    fn plot_title_rpm(&self) -> &'static str {
        "Speed over temperature"
    }

    fn preview_against(&self) -> &'static str {
        "Preview against"
    }

    fn preview_none(&self) -> &'static str {
        "no output"
    }

    fn preview_option(&self, name: &str, follows: bool, writable: bool) -> String {
        if follows {
            format!("{name} (follows this curve)")
        } else if writable {
            name.to_owned()
        } else {
            format!("{name} (read only)")
        }
    }

    fn preview_of(&self, name: &str) -> String {
        format!("Preview: {name}")
    }

    fn preview_why(&self) -> &'static str {
        "Drawn as if this output followed the curve – with its minimum, start and stop. None of it is written; it can be assigned under “Fans of this curve”. Ramps and the emergency rule can still decide otherwise at the fan."
    }

    fn rising(&self) -> &'static str {
        "while warming"
    }

    fn falling(&self) -> &'static str {
        "while cooling"
    }

    fn this_curve(&self) -> &'static str {
        "This curve"
    }

    fn saved_curve(&self) -> &'static str {
        "Saved before"
    }

    fn plot_target(&self) -> &'static str {
        "Target: curve at the reading"
    }

    fn plot_target_held(&self) -> &'static str {
        "Target: curve at the held temperature"
    }

    fn plot_actual(&self) -> &'static str {
        "Actual: output, as the service reports"
    }

    fn plot_hysteresis_band(&self) -> &'static str {
        "Hysteresis band around the held temperature"
    }

    fn mark_computed(&self, mark: &str) -> String {
        format!("{mark} ({})", self.computed_here())
    }

    fn computed_here(&self) -> &'static str {
        "computed in the window"
    }

    fn how_to_edit(&self) -> &'static str {
        "Drag a point or reach it with Tab and move it with the arrow keys (Shift = steps of 5); Escape puts it back where it started. Double-clicking the area or pressing Ins adds a point; Del removes the selected one."
    }

    fn plot_temperature_axis(&self) -> String {
        format!("Temperature in {}", self.locale.temperature_symbol())
    }

    fn right_now(&self, celsius: f64, value: f64, si: &str) -> String {
        format!(
            "now {} → {} {si}",
            self.locale.temperature(celsius, Places::default()),
            self.locale.figure(value, Digits::most(0))
        )
    }

    fn right_now_apart(
        &self,
        celsius: f64,
        target: f64,
        actual: Option<f64>,
        why: &str,
        si: &str,
    ) -> String {
        let whole = |value: f64| self.locale.figure(value, Digits::most(0));
        let is = actual.map_or_else(
            || why.to_owned(),
            |actual| format!("{} {si} ({why})", whole(actual)),
        );
        format!(
            "now {} → target {} {si}, actual {is}",
            self.locale.temperature(celsius, Places::default()),
            whole(target)
        )
    }

    fn hysteresis_holds(&self, room: f64) -> String {
        format!(
            "Hysteresis, {} more before it reacts",
            self.locale.temperature_delta(room, Places::to(1))
        )
    }

    fn unreachable(&self, minimum: f64, may_stop: bool, si: &str) -> String {
        let (minimum, below) = (
            shared::as_written(minimum),
            shared::as_written(minimum - 1.0),
        );
        if may_stop {
            format!(
                "unreachable · between 1 {si} and {below} {si} HardwareCockpit applies {minimum} {si}; 0 {si} means standstill"
            )
        } else {
            format!(
                "unreachable · below {minimum} {si} HardwareCockpit applies {minimum} {si}; this output cannot stand still"
            )
        }
    }

    fn stops_below(&self, stop: f64, si: &str) -> String {
        format!(
            "below {} {si} the fan stands still",
            shared::as_written(stop)
        )
    }

    fn starts_with(&self, start: f64, si: &str) -> String {
        format!("Start at {} {si}", shared::as_written(start))
    }

    fn start_why(&self, start: f64, si: &str) -> String {
        format!(
            "When the fan starts from standstill, it briefly gets {} {si} first, then the effective value.",
            shared::as_written(start)
        )
    }

    fn floor_label(&self, value: f64, si: &str) -> String {
        format!("at least {} {si}", shared::as_written(value))
    }

    fn ceiling_label(&self, value: f64, si: &str) -> String {
        format!("at most {} {si}", shared::as_written(value))
    }

    fn holds_still(&self) -> &'static str {
        "Deadband – the duty holds here"
    }

    fn points_heading(&self) -> &'static str {
        "Points"
    }

    fn temperature_column(&self) -> &'static str {
        "Temperature"
    }

    fn output_column(&self) -> &'static str {
        "Duty"
    }

    fn effective_column(&self) -> &'static str {
        "Effective"
    }

    fn effective_why(&self) -> &'static str {
        "The output's offset, minimum and stop convert this value before it reaches the fan. The curve stays as it was entered."
    }

    fn no_conversion(&self) -> &'static str {
        "Without a calibration, the speed cannot be converted into a duty."
    }

    fn remove(&self) -> &'static str {
        "Remove"
    }

    fn add_point(&self) -> &'static str {
        "+ Point"
    }

    fn no_room_for_point(&self) -> &'static str {
        "There is no whole degree left free between the points, and the ends have reached the edge."
    }

    fn curve_warning_lead(&self) -> &'static str {
        "This curve does not cool as it should:"
    }

    fn curve_warning_title(&self) -> &'static str {
        "Save this curve anyway?"
    }

    fn curve_warning_body(&self) -> &'static str {
        "HardwareCockpit saves it if that is what you want – it is your computer. The emergency rules trip regardless: if the processor, the graphics card or a drive reaches its threshold, all controlled fans go to 100 %."
    }

    fn curve_warning_keep(&self) -> &'static str {
        "Save anyway"
    }

    fn cancel(&self) -> &'static str {
        "Cancel"
    }

    fn curve_warning(&self, issue: &hwcockpit_config::Issue) -> String {
        match issue.code.as_deref() {
            Some("curve_falls") => {
                "It falls as it gets warmer – the fan turns slower the hotter it is.".to_owned()
            }
            Some("curve_standstill") => {
                "It stops the fan above its warmest point – and there is nothing beyond that."
                    .to_owned()
            }
            Some("curve_too_low_hot") if issue.params.is_empty() => {
                "It gives too little at its sensor's critical temperature – and the emergency rules only watch over the processor, the graphics card and the drives."
                    .to_owned()
            }
            Some("curve_too_low_hot") => {
                super::issues::too_little_in_the_heat(issue, "It", &self.locale)
                    .unwrap_or_else(|| issue.message.clone())
            }
            Some(
                "manual_zero"
                | "curve_flat_zero"
                | "offset_zero_hot"
                | "offset_zero_flat"
                | "offset_zero_manual"
                | "file_sensor_gone",
            ) => super::issues::issue_said(issue, &self.locale),
            _ => issue.message.clone(),
        }
    }

    fn warns_below_minimum(&self, minimum: f64) -> String {
        format!(
            "A point lies below the hardware minimum. This output cannot produce values between 1 % and {} %; HardwareCockpit applies {} % there (solid line).",
            shared::as_written(minimum - 1.0),
            shared::as_written(minimum)
        )
    }

    fn warns_stops_hot(&self, celsius: f64) -> String {
        format!(
            "This curve stops the fan above {}. Check that this is intended – an emergency rule is not affected by it.",
            self.locale.temperature(celsius, Places::to(2))
        )
    }

    fn never_runs(&self) -> &'static str {
        "This curve never lets the fan start: its upper limit lies below what the output can produce."
    }

    fn curve_kept(&self, name: &str) -> String {
        format!("Curve “{name}” is active – keep it?")
    }

    fn curve_not_in_force(&self, released: bool) -> String {
        if released {
            self.tuned_not_in_force(true)
        } else {
            "Saved – no output of the running profile follows this change.".to_owned()
        }
    }

    fn confirm_title(&self) -> &'static str {
        "Change is active – keep it?"
    }

    fn confirm_body(&self) -> String {
        format!("The change takes effect immediately. {CONFIRM_WAITS}")
    }

    fn keep(&self) -> &'static str {
        "Keep"
    }

    fn take_back(&self) -> &'static str {
        "Take back"
    }

    fn no_service_edit(&self) -> &'static str {
        "Without a connection to the service, nothing can be applied."
    }

    fn actual_held_and_ramps(&self) -> &'static str {
        "hysteresis, plus ramp or start"
    }

    fn actual_lags(&self) -> &'static str {
        "hysteresis, ramp or start"
    }

    fn actual_other_curve(&self) -> &'static str {
        "follows another curve"
    }

    fn actual_unapplied(&self) -> &'static str {
        "change not applied yet"
    }

    fn add_profile(&self) -> &'static str {
        "Profile"
    }

    fn profile_not_running(&self, shown: &str, running: Option<&str>) -> String {
        running.map_or_else(
            || format!("“{shown}” is not running."),
            |running| format!("“{shown}” is not running – “{running}” is."),
        )
    }

    fn activate_named(&self, profile: &str) -> String {
        format!("Activate “{profile}”")
    }

    fn changed_elsewhere(&self) -> &'static str {
        "The configuration was changed elsewhere. What was changed there is now in your draft as well."
    }

    fn reload(&self) -> &'static str {
        "Reload"
    }

    fn revert_failed(&self) -> &'static str {
        "Taking back failed. The new version still applies – check it, or get the previous one back under Settings › Restore earlier versions."
    }

    fn reload_question(&self) -> &'static str {
        "Replace your draft with what is stored?"
    }

    fn reload_body(&self) -> &'static str {
        "“Reload” puts what is stored in place of your draft. Ctrl+Z brings the draft back."
    }

    fn conflict_said(&self, kind: &str, name: &str) -> String {
        let what = match kind {
            "curve" => format!("The curve “{name}”"),
            "output" => format!("The output “{name}”"),
            "sensor" => format!("The sensor “{name}”"),
            "profile" => format!("The profile “{name}”"),
            _ => format!("“{name}”"),
        };
        format!("{what} was changed here and elsewhere – which version should hold?")
    }

    fn keep_mine(&self) -> &'static str {
        "Keep mine"
    }

    fn take_stored(&self) -> &'static str {
        "Take the stored one"
    }

    fn conflicts_first(&self, names: &[&str]) -> String {
        let quoted: Vec<String> = names.iter().map(|name| format!("“{name}”")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        format!(
            "First decide which version holds – for {}.",
            listed(&quoted)
        )
    }

    fn no_config_offline(&self) -> &'static str {
        "Without a connection to the service no configuration is known."
    }

    fn config_load_failed(&self, code: &str) -> String {
        let why = match code {
            "unauthorized" => "The right needed for reading is missing.".to_owned(),
            "unreachable" => {
                format!("The service is not running or cannot be reached. {START_SERVICE_HOW}")
            }
            "timeout" => "The service did not answer.".to_owned(),
            "protocol_error" => not_understood(),
            other => format!("The service answered with “{other}”."),
        };
        format!("The configuration could not be loaded. {why}")
    }

    fn no_points(&self) -> &'static str {
        "This curve type has no points – it is set below."
    }

    fn right_now_heading(&self) -> &'static str {
        "Now"
    }

    fn profile_has_no_curve(&self, profile: &str, controllable: bool) -> String {
        if controllable {
            format!("“{profile}” has no curve yet – every fan stays with the BIOS.")
        } else {
            format!(
                "“{profile}” has no curve yet – this machine has no fan that can be controlled."
            )
        }
    }

    fn no_curves_why(&self) -> &'static str {
        "A curve says which duty a fan should run at which temperature. Create one, then assign it to an output."
    }

    fn unit_heading(&self) -> &'static str {
        "Unit"
    }

    fn percent_mode(&self) -> &'static str {
        "Percentage"
    }

    fn rpm_mode(&self) -> &'static str {
        "Speed"
    }

    fn si_percent(&self) -> &'static str {
        "%"
    }

    fn si_rpm(&self) -> &'static str {
        "rpm"
    }

    fn not_calibrated(&self) -> &'static str {
        "Speed needs the assigned output to be calibrated – only the measurement tells which duty produces which speed."
    }

    fn no_operating_point(&self) -> &'static str {
        "There is no reading at the moment from which an operating point would follow."
    }

    fn no_operating_point_kind(&self) -> &'static str {
        "This curve type has no operating point from a single temperature – what it runs depends on where it comes from."
    }

    fn no_operating_point_control(&self) -> &'static str {
        "For this curve type the operating point comes from the assigned output. It stays empty while none is assigned, there is no reading, or the output is not following this curve right now."
    }

    fn point_from_control(&self) -> &'static str {
        "Measured at the output: what is running right now, not what an unsaved draft would ask for."
    }

    fn min_temperature(&self) -> &'static str {
        "Temperature from"
    }

    fn max_temperature(&self) -> &'static str {
        "Temperature to"
    }

    fn min_output(&self) -> &'static str {
        "Duty from"
    }

    fn max_output(&self) -> &'static str {
        "Duty to"
    }

    fn idle_temperature(&self) -> &'static str {
        "Idle temperature"
    }

    fn load_temperature(&self) -> &'static str {
        "Load temperature"
    }

    fn idle_output(&self) -> &'static str {
        "Idle duty"
    }

    fn load_output(&self) -> &'static str {
        "Load duty"
    }

    fn hold_time(&self) -> &'static str {
        "Hold time"
    }

    fn hold_why(&self) -> &'static str {
        "The load duty stays this long before it may fall back. The rise never waits for it."
    }

    fn trigger_why(&self) -> &'static str {
        "Below the idle temperature the idle duty applies, above the load temperature the load duty. In between, whatever applies at the moment stays – the distance between the two is the hysteresis."
    }

    fn add_word(&self) -> &'static str {
        "Add"
    }

    fn add_input(&self) -> &'static str {
        "+ Input"
    }

    fn mix_function(&self) -> &'static str {
        "Function"
    }

    fn mix_inputs(&self) -> &'static str {
        "Input curves"
    }

    fn move_up(&self) -> &'static str {
        "Move up"
    }

    fn move_down(&self) -> &'static str {
        "Move down"
    }

    fn order_matters(&self) -> &'static str {
        "With “Difference” the order counts: the first curve minus all the others."
    }

    fn too_few_inputs(&self) -> &'static str {
        "A combination curve needs at least two inputs – with fewer, the service refuses it on Apply."
    }

    fn too_many_inputs(&self) -> &'static str {
        "The service accepts no more than eight inputs."
    }

    fn target_temperature(&self) -> &'static str {
        "Target temperature"
    }

    fn deadband(&self) -> &'static str {
        "Deadband"
    }

    fn deadband_why(&self) -> &'static str {
        "This close to the target nothing is changed – without a deadband the speed would chase the last tenth of a degree."
    }

    fn step_size(&self) -> &'static str {
        "Step size"
    }

    fn step_why(&self, rpm: bool) -> &'static str {
        if rpm {
            "The setpoint moves by this many revolutions per second when it moves."
        } else {
            "The duty moves by this many per cent per second when it moves."
        }
    }

    fn output_floor(&self) -> &'static str {
        "Lowest duty"
    }

    fn output_ceiling(&self) -> &'static str {
        "Highest duty"
    }

    fn auto_why(&self) -> &'static str {
        "This curve works towards the target temperature: too warm, and the duty rises by the step size; too cool, and it falls. Inside the deadband it holds."
    }

    fn follows(&self) -> &'static str {
        "Follows"
    }

    fn sync_offset(&self) -> &'static str {
        "Shift"
    }

    fn sync_absolute(&self) -> &'static str {
        "Percentage points"
    }

    fn sync_proportional(&self) -> &'static str {
        "Proportional"
    }

    fn sync_why(&self) -> &'static str {
        "This curve follows what the chosen output actually runs in this cycle – after its minimum, steps and stop."
    }

    fn sync_no_control(&self) -> &'static str {
        "No output chosen yet. Without one, the curve cannot be saved."
    }

    fn sync_offset_why(&self, absolute: bool) -> &'static str {
        if absolute {
            "Percentage points are added; negative values subtract."
        } else {
            "A proportion of what the other output runs: 0.9 is nine tenths."
        }
    }

    fn behaviour(&self) -> &'static str {
        "Behaviour"
    }

    fn hysteresis(&self) -> &'static str {
        "Hysteresis"
    }

    fn hysteresis_why(&self, kelvin: f64) -> String {
        if kelvin == 0.0 {
            "The duty follows every temperature change immediately.".to_owned()
        } else {
            format!(
                "Control reacts again only after a change of {} – this keeps the speed from pumping up and down.",
                self.locale.temperature_delta(kelvin, Places::to(2))
            )
        }
    }

    fn ignore_at_limits(&self) -> &'static str {
        "Ignore at the ends"
    }

    fn ignore_at_limits_why(&self) -> &'static str {
        "Beyond the first and last point the duty cannot change anyway; there the hysteresis would only delay reaching 0 % or 100 %."
    }

    fn limits(&self) -> &'static str {
        "Limits"
    }

    fn minimum(&self) -> &'static str {
        "Minimum"
    }

    fn stop(&self) -> &'static str {
        "Stop"
    }

    fn may_stand(&self) -> &'static str {
        "May stand still (0 %)"
    }

    fn standing_why(&self, capable: bool, needs_release: bool, allowed: bool) -> &'static str {
        match (capable, needs_release, allowed) {
            (false, _, _) => "This output cannot stand still – 0 % is raised to the minimum.",
            (true, true, true) => {
                "Unlocked – the fans of this card stand still as soon as the curve asks for 0 %."
            }
            (true, true, false) => {
                "Zero-RPM is a feature of this card that you unlock here. Until it is unlocked, the fan keeps running even when the curve asks for 0 %."
            }
            (true, false, true) => "0 % means: the fan stands still.",
            (true, false, false) => {
                "Locked – the fan runs at least at the minimum, even when the curve asks for 0 %."
            }
        }
    }

    fn standing_processor(&self) -> &'static str {
        "A processor fan stands still only once you allow it here – until then it keeps running at its minimum, even when the curve asks for 0 %."
    }

    fn needs_manage_standing(&self) -> &'static str {
        "Allowing an output to stand still needs the right “Manage”: Windows asks once for administrator rights, and it applies at once – without “Apply”."
    }

    fn floor_refusal(&self, code: &str, warnings: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Nothing was changed."),
            "unauthorized" | "needs_manage" => "Even with administrator rights the service did not allow the change – nothing was changed.".to_owned(),
            "conflict" => "The configuration was just changed somewhere else – nothing was changed. Try again.".to_owned(),
            "not_found" => "The service does not know this output – nothing was changed.".to_owned(),
            "invalid_params" | "validation_failed" => "The service refused the value – nothing was changed.".to_owned(),
            "needs_confirmation" => self.store_refusal(code, warnings),
            _ => elevated_refusal(code, "hwcockpit floor", "the value", self.save_problem(code)),
        }
    }

    fn standing_undecided(&self) -> &'static str {
        "Not decided yet: at 0 % the fan stands still today. Whether it may is decided by whoever has the right “Manage”."
    }

    fn pump_never_stands(&self, name: Option<&str>) -> String {
        let who = name.map_or_else(
            || "A pump".to_owned(),
            |name| format!("{name} is a pump and"),
        );
        format!("{who} never stands still – if the curve asks for 0 %, it runs at its minimum.")
    }

    fn fallback(&self) -> &'static str {
        "Failure behaviour"
    }

    fn fallback_choice(&self) -> &'static str {
        "Without a reading"
    }

    fn fallback_fixed(&self) -> &'static str {
        "Fixed value"
    }

    fn fallback_when(&self) -> &'static str {
        "Applies after 3 cycles without a reading; after 3 valid cycles in a row the output follows its curve again."
    }

    fn fallback_keeper(&self, control: &str) -> String {
        format!("The {} controls it", keeper_of(control))
    }

    fn fallback_pump(&self, control: &str) -> String {
        format!(
            "Without a reading, a pump always runs at 100 % – it must not stand still, and nobody knows what the {} would do with it.",
            keeper_of(control)
        )
    }

    fn fallback_why(&self, fixed: Option<f64>, floor: f64, control: &str) -> String {
        let keeper = keeper_of(control);
        if fixed.is_none() {
            format!("The output goes back to the {keeper}; the {keeper} controls it by itself.")
        } else {
            format!(
                "The output runs at this value, at least at {} % – without a reading it never stands still.",
                shared::decimal(&self.locale, floor)
            )
        }
    }

    fn fallback_full(&self) -> &'static str {
        "Full speed"
    }

    fn fallback_unregulated(&self) -> &'static str {
        "The output runs at 100 % – the device has no control of its own HardwareCockpit could hand it back to: handed back, it would keep the value it had before (a channel of the Arctic fan controller at least 50 %), however warm it gets."
    }

    fn refused_here(&self, message: &str) -> String {
        format!("Refused by the service: {message}")
    }

    fn control_params_elsewhere(&self) -> &'static str {
        "Offset, minimum, start, stop, rise and fall belong to the output, not to the curve."
    }

    fn set_at_fan(&self, name: Option<&str>) -> String {
        name.map_or_else(
            || "Set at the output".to_owned(),
            |name| format!("Set at the output “{name}”"),
        )
    }

    fn ramps_said(&self, rise: Option<f64>, fall: Option<f64>) -> String {
        let ramp = |seconds: Option<f64>| {
            seconds.map_or_else(
                || "off".to_owned(),
                |seconds| format!("in {} s", shared::decimal(&self.locale, seconds)),
            )
        };
        format!("Rise {} · Fall {}", ramp(rise), ramp(fall))
    }

    fn source(&self) -> &'static str {
        "Source"
    }

    fn sensor_label(&self) -> &'static str {
        "Sensor"
    }

    fn sensor_search(&self) -> &'static str {
        "Search sensors"
    }

    fn sensor_list(&self) -> &'static str {
        "Show all sensors"
    }

    fn sensor_none_found(&self) -> &'static str {
        "No sensor matches this search."
    }

    fn sensor_gone_group(&self) -> &'static str {
        "No longer reported"
    }

    fn device_group(&self, title: &str, detail: Option<&str>) -> String {
        shared::device_group(title, detail)
    }

    fn implausible(&self) -> &'static str {
        "implausible"
    }

    fn implausible_why(&self) -> String {
        format!(
            "An input of the motherboard chip that reports {} or more is usually not connected. A fan on this source would run at full duty all the time.",
            self.locale.temperature(100.0, Places::default())
        )
    }

    fn custom_tag(&self) -> &'static str {
        "custom sensor"
    }

    fn pending(&self) -> &'static str {
        "not applied yet"
    }

    fn pending_source(&self) -> &'static str {
        "This custom sensor has not been applied yet. It delivers readings as soon as it is applied as well."
    }

    fn source_still(&self) -> &'static str {
        "has not moved for 10 min although the load swung"
    }

    fn source_still_mark(&self) -> &'static str {
        "standing still"
    }

    fn source_gone(&self, sensor: &str) -> String {
        format!(
            "{sensor} reports no value at the moment. The assigned output goes into its failure behaviour, not to this curve."
        )
    }

    fn source_stale(&self, sensor: &str) -> String {
        format!(
            "{sensor} no longer delivers a valid reading; the one shown is the last and does not count. The curve has no valid reading to work on at the moment, and the assigned output goes into its failure behaviour."
        )
    }

    fn mixed_into(&self) -> &'static str {
        "Combined in"
    }

    fn custom_type<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "time_average" => "Time average",
            "mix" => "Mix",
            "offset" => "Offset",
            other => other,
        }
    }

    fn custom_type_hint(&self, kind: &str) -> &'static str {
        match kind {
            "time_average" => {
                "Smooths a temperature over a few seconds so that short peaks do not drive the fan up."
            }
            "mix" => {
                "Combines several temperatures into one, such as the highest. The duty of several curves is combined by a curve of type Combination."
            }
            "offset" => "Shifts a temperature by a fixed amount or factor.",
            _ => "",
        }
    }

    fn curve_kind_hint(&self, kind: &str) -> &'static str {
        match kind {
            "graph" => {
                "You set points: which duty at which temperature. In between they are joined by straight lines."
            }
            "linear" => {
                "A straight line between two temperatures: below it the lowest duty, above it the highest."
            }
            "flat" => "Always the same duty, however warm it is.",
            "mix" => {
                "Combines the duty of several curves, such as the higher of two. Temperatures are combined by a custom sensor of type Mix."
            }
            "trigger" => "Two steps: up from one temperature, down again only below a lower one.",
            "sync" => "Follows the duty of another output, with an offset if you want one.",
            "auto" => "Adjusts itself until the temperature stands at the target value.",
            _ => "",
        }
    }

    fn fans_of_curve(&self) -> &'static str {
        "Fans of this curve"
    }

    fn add_fans(&self) -> &'static str {
        "Add fans"
    }

    fn no_fans_yet(&self) -> &'static str {
        "No fan follows it yet. “+” adds some."
    }

    fn no_output_to_control(&self) -> &'static str {
        "This machine reports no output HardwareCockpit can control."
    }

    fn fan_now(&self, percent: f64) -> String {
        format!("now {} %", self.locale.figure(percent, Digits::most(0)))
    }

    fn fan_would(&self, percent: f64) -> String {
        format!(
            "in this profile it would be {} % now",
            self.locale.figure(percent, Digits::most(0))
        )
    }

    fn release_fan(&self, fan: &str, control: &str) -> String {
        format!(
            "Take off {fan} – goes back to the {} in this profile",
            keeper_of(control)
        )
    }

    fn spin_mark(&self, spin: crate::fan_header::Spin, rpm: Option<f64>) -> String {
        let speed = format!(
            "{} {}",
            shared::reading(&self.locale, rpm, "speed"),
            shared::unit(&self.locale, "speed", rpm)
        );
        match spin {
            crate::fan_header::Spin::Turns => format!("turns · {speed}"),
            crate::fan_header::Spin::Stands => format!("stands · {speed}"),
            crate::fan_header::Spin::Unread => "no reading".to_owned(),
        }
    }

    fn spin_why(&self, spin: crate::fan_header::Spin) -> &'static str {
        match spin {
            crate::fan_header::Spin::Turns => {
                "The chosen sensor measures a speed right now – a fan turns on this header."
            }
            crate::fan_header::Spin::Stands => {
                "The chosen sensor measures 0 rpm right now: the fan stands still, or nothing hangs on this header. Only the measurement tells which."
            }
            crate::fan_header::Spin::Unread => {
                "The chosen sensor has no value – often its counter is switched off in the chip. Nothing can be measured by it."
            }
        }
    }

    fn nothing_to_add(&self) -> &'static str {
        "Every output of this machine already follows it in this profile."
    }

    fn offer_read_only(&self) -> &'static str {
        "read only – HardwareCockpit does not write this output"
    }

    fn no_controls(&self, chip: bool) -> &'static str {
        if chip {
            "This machine reports no output. The chip on the mainboard supplies readings only."
        } else {
            "This machine reports no output. Without a recognised chip there is nothing to assign."
        }
    }

    fn offer_moves(&self, curve: &str) -> String {
        format!("follows “{curve}” – will be moved")
    }

    fn offer_waits(&self, wait: crate::owed::Wait) -> &'static str {
        match wait {
            crate::owed::Wait::Consent => "waits for consent",
            crate::owed::Wait::Proof => "waits for its proof",
            crate::owed::Wait::Calibration => "waits for its calibration",
        }
    }

    fn mode_auto(&self, control: &str) -> String {
        keeper_of(control).to_owned()
    }

    fn create(&self) -> &'static str {
        "Create"
    }

    fn sensor_type(&self) -> &'static str {
        "Sensor type"
    }

    fn name_label(&self) -> &'static str {
        "Name"
    }

    fn name_example(&self) -> &'static str {
        "e.g. CPU, averaged"
    }

    fn new_sensor(&self) -> &'static str {
        "New sensor"
    }

    fn no_custom_why(&self) -> &'static str {
        "A custom sensor smooths, mixes or shifts existing temperatures – a curve follows it like any other sensor."
    }

    fn pending_why(&self) -> &'static str {
        "So far this sensor exists only here. The service computes it only once it has been applied."
    }

    fn sensor_refused(&self) -> &'static str {
        "The service refused something about this sensor – the field says what."
    }

    fn too_many_custom(&self) -> &'static str {
        "The service takes no more than 64 custom sensors."
    }

    fn id_will_be(&self, id: &str) -> String {
        format!("ID: {id}")
    }

    fn custom_summary(
        &self,
        sensor: &hwcockpit_config::CustomSensor,
        name_of: &dyn Fn(&str) -> Option<String>,
    ) -> String {
        match sensor {
            hwcockpit_config::CustomSensor::TimeAverage {
                sensor, window_s, ..
            } => {
                let over = format!(
                    "Average over {} s",
                    shared::decimal(&self.locale, f64::from(*window_s))
                );
                name_of(sensor).map_or_else(
                    || format!("{over}, no sensor yet"),
                    |of| format!("{over} of {of}"),
                )
            }
            hwcockpit_config::CustomSensor::Mix {
                operation, sensors, ..
            } => {
                let count = sensors.len();
                #[expect(clippy::cast_precision_loss, reason = "a few inputs")]
                let many = count as f64;
                format!(
                    "{} of {count} {}",
                    self.mix_operation(shared::operation_word(*operation)),
                    self.locale.plural(many, "sensor", "sensors")
                )
            }
            hwcockpit_config::CustomSensor::Offset { sensor, offset, .. } => {
                let of = name_of(sensor).unwrap_or_else(|| "no sensor yet".to_owned());
                format!("{of} {}", shared::shift_said(&self.locale, *offset))
            }
        }
    }

    fn custom_no_value(&self) -> &'static str {
        "No valid value right now – at least one input delivers none."
    }

    fn custom_value_stored(&self) -> &'static str {
        "The value is for the saved version. The change here takes effect only after “Apply”."
    }

    fn delete_sensor(&self) -> &'static str {
        "Delete sensor"
    }

    fn id_label(&self) -> &'static str {
        "ID"
    }

    fn id_stays(&self) -> &'static str {
        "Stays the same when renamed – curves and other sensors refer to it."
    }

    fn loops_left_out(&self) -> &'static str {
        "Custom sensors that are themselves computed from this one are not offered – they would make a loop."
    }

    fn mix_invalid_why(&self) -> &'static str {
        "If one of the sensors delivers no reading, the whole mix is invalid – a maximum does not quietly drop because one input falls silent."
    }

    fn name_needed(&self) -> &'static str {
        "Without a name the service refuses the sensor on Apply."
    }

    fn sensors_hardware(&self) -> &'static str {
        "Hardware"
    }

    fn sensor_inputs(&self) -> &'static str {
        "Input sensors"
    }

    fn sensor_too_few(&self) -> &'static str {
        "A mix needs at least two sensors – with fewer, the service refuses it on Apply."
    }

    fn shift(&self) -> &'static str {
        "Shift"
    }

    fn shift_factor(&self) -> &'static str {
        "Factor"
    }

    fn shift_degrees(&self) -> &'static str {
        if self.locale.unit == Unit::Fahrenheit {
            "Degrees Fahrenheit"
        } else {
            "Kelvin"
        }
    }

    fn subtract_order(&self) -> &'static str {
        "With “Difference” the order counts: the first sensor minus all the others."
    }

    fn unused(&self) -> &'static str {
        "Not used by any curve or other sensor yet."
    }

    fn used_by(&self) -> &'static str {
        "Used by"
    }

    fn time_window(&self) -> &'static str {
        "Time window"
    }

    fn shift_why(&self, offset: hwcockpit_config::SensorOffset) -> String {
        match offset {
            hwcockpit_config::SensorOffset::Proportional { .. } => {
                "The reading is multiplied by the factor: 1.1 is ten percent more. Anything above 0 up to 10 is allowed.".to_owned()
            }
            hwcockpit_config::SensorOffset::Absolute { celsius } => {
                let most = self.locale.temperature_delta(50.0, Places::to(0));
                if celsius == 0.0 {
                    format!(
                        "With {} the sensor follows its input unchanged. Up to {most} in either direction is allowed.",
                        self.locale.temperature_delta(0.0, Places::to(0))
                    )
                } else {
                    format!(
                        "The value is added on; negative values subtract. Up to {most} in either direction is allowed."
                    )
                }
            }
        }
    }

    fn still_used(&self, users: &[&str]) -> String {
        format!(
            "Still used by {}. Choose another sensor there first; then it can be deleted.",
            listed(users)
        )
    }

    fn window_why(&self, seconds: f64) -> String {
        format!(
            "Averaged over the valid readings of the last {} s; after start-up, over whatever is already there. If the sensor delivers no reading, the average is invalid too.",
            shared::decimal(&self.locale, seconds)
        )
    }

    fn with_reading(&self, name: &str, value: f64) -> String {
        format!(
            "{name} · {} {}",
            shared::reading(&self.locale, Some(value), "temperature"),
            shared::unit(&self.locale, "temperature", Some(value))
        )
    }

    fn curve_named(&self, name: &str) -> String {
        format!("Curve “{name}”")
    }

    fn sensor_named(&self, name: &str) -> String {
        format!("Sensor “{name}”")
    }

    fn computed_here_why(&self) -> &'static str {
        "This custom sensor has not been applied yet. Until then the window computes it from its inputs – as a preview; the service computes it once it is applied along with the rest."
    }

    fn computed_here_unaveraged(&self) -> &'static str {
        "This custom sensor has not been applied yet. Until then the window computes it from its inputs – as a preview. The window keeps no history of the input for the moving average, so its current value is shown without averaging."
    }

    fn released_now(&self) -> &'static str {
        "Handed to the BIOS"
    }

    fn released_now_why(&self) -> &'static str {
        "Every output is with the BIOS. No curve takes effect, not even a calibration. This holds until you resume control – or until the service restarts; then HardwareCockpit takes up control again by itself."
    }

    fn release_all_why(&self) -> &'static str {
        "Hands every output back to the BIOS. HardwareCockpit keeps measuring and controls nothing until you resume control."
    }

    fn foreign_write(&self) -> &'static str {
        "Taken over by another program"
    }

    fn foreign_write_reclaim(&self) -> &'static str {
        "Take over again"
    }

    fn foreign_write_why(&self) -> String {
        foreign_write_why("BIOS")
    }

    fn foreign_unreturned_why(&self, foreign: usize, left: usize) -> String {
        if left >= foreign {
            return foreign_unreturned_why("BIOS");
        }
        let those = if left == 1 {
            "one of them could not be handed back, and the other program alone controls it"
                .to_owned()
        } else {
            format!(
                "{left} of them could not be handed back, and the other program alone controls those"
            )
        };
        format!(
            "Another program is writing to these outputs. HardwareCockpit has handed them back to the BIOS where it could and controls none of them any more – {those}. The emergency rule covers none of them."
        )
    }

    fn needs_operate_reclaim(&self) -> &'static str {
        "Taking over needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn foreign_write_reclaim_all(&self, count: usize) -> String {
        format!("Take over all {count} again")
    }

    fn consent_give(&self) -> &'static str {
        "Take over"
    }

    fn consent_given_why(&self) -> &'static str {
        "Its outputs are calibrated first and regulated after that; “Prove writing” lifts the mark “Chip unchecked” on this computer."
    }

    fn consent_question(&self) -> &'static str {
        "This chip is written through its embedded controller and has not been checked on any device. Take it over?"
    }

    fn needs_operate_consent(&self) -> &'static str {
        "Taking a chip over requires the “Operate” right. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn consent_chip(&self, model: &str) -> String {
        format!("Chip {model}")
    }

    fn needs_manage_consent(&self) -> &'static str {
        "Agreeing needs the right “Manage”: Windows asks once for administrator rights."
    }

    fn consent_elevated_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} The chip goes on waiting for the consent."),
            "unauthorized" => "Even with administrator rights the service did not take the consent – the chip goes on waiting for it.".to_owned(),
            "elevated_failed" | "invalid_params" => "The consent failed even with administrator rights. “hwcockpit consent” gives the reason in a Command Prompt run as administrator.".to_owned(),
            "timeout" => "The command line did not finish in time. This page shows whether the consent holds as soon as the service reports it.".to_owned(),
            _ => elevated_refusal(code, "hwcockpit consent", "the consent", self.consent_refusal(code)),
        }
    }

    fn consent_output(&self, name: &str) -> String {
        format!("Output {name}")
    }

    fn output_consent_question(&self, pump: bool) -> String {
        format!(
            "This chip has not been checked on any device, and this output cannot be checked beforehand ({}). Take it over?",
            if pump { "pump" } else { "no speed signal" }
        )
    }

    fn output_consent_given_why(&self) -> &'static str {
        "The output then follows the profile; “Prove writing” on a fan output with a speed signal checks the chip on this computer."
    }

    fn output_consent_refusal(&self, code: &str) -> String {
        match code {
            "not_found" => "The service does not know this output (any more), or it does not wait for a consent.".to_owned(),
            "not_stored" => "The consent could not be stored. The output goes on waiting for it.".to_owned(),
            other => self.consent_refusal(other),
        }
    }

    fn output_consent_elevated_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} The output goes on waiting for the consent."),
            "unauthorized" => "Even with administrator rights the service did not take the consent – the output goes on waiting for it.".to_owned(),
            other => self.consent_elevated_refusal(other),
        }
    }

    fn consent_refusal(&self, code: &str) -> String {
        match code {
            "unauthorized" => self.needs_operate_consent().to_owned(),
            "needs_manage" => self.needs_manage_consent().to_owned(),
            "not_found" => "The service does not know this chip (any more), or asks for no consent for it.".to_owned(),
            "not_stored" => "The consent could not be stored. The chip goes on waiting for it.".to_owned(),
            "unreachable" => "The service is not running or cannot be reached. Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.".to_owned(),
            "timeout" => "The service did not answer.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn flow(&self) -> &'static str {
        "Signal path"
    }

    fn flow_lines(&self) -> &'static str {
        "Solid is what takes effect right now: the output follows this curve now. Dashed is what is saved and does not take effect right now – with the BIOS, or because the emergency, a failed sensor, another program or a measurement is holding the output."
    }

    fn lane_sensors(&self) -> &'static str {
        "Sensors"
    }

    fn lane_sensors_what(&self) -> &'static str {
        "what is measured"
    }

    fn lane_curves(&self) -> &'static str {
        "Curves"
    }

    fn lane_curves_what(&self) -> &'static str {
        "what follows from it"
    }

    fn lane_controls(&self) -> &'static str {
        "Outputs"
    }

    fn lane_controls_what(&self) -> &'static str {
        "what turns"
    }

    fn curve_unused(&self) -> &'static str {
        "no output follows it"
    }

    fn no_curves_yet(&self) -> &'static str {
        "No curve yet. A curve is made in the curve editor and can then be given to an output here."
    }

    fn output_read_only(&self) -> &'static str {
        "This service only reads the output; setting it is not enabled in this build."
    }

    fn curves_unused(&self, count: usize) -> String {
        if count == 1 {
            format!("{count} curve without an output")
        } else {
            format!("{count} curves without an output")
        }
    }

    fn flow_now(&self, said: &str) -> String {
        format!("now: {said}")
    }

    fn profile_assigned_said(&self, taken: usize, all: usize) -> String {
        if all == 1 {
            format!("{taken} of {all} output assigned")
        } else {
            format!("{taken} of {all} outputs assigned")
        }
    }

    fn control_rows(&self) -> &'static str {
        "Outputs"
    }

    fn control_output(&self) -> &'static str {
        "Output"
    }

    fn control_mode(&self) -> &'static str {
        "Mode"
    }

    fn control_hour(&self) -> &'static str {
        "Last hour"
    }

    fn control_no_hour(&self) -> &'static str {
        "no history"
    }

    fn control_no_hour_why(&self) -> &'static str {
        "HardwareCockpit records no history for this output: it does not report its duty as a reading, and no speed sensor is paired."
    }

    fn mode_curve(&self) -> &'static str {
        "Curve"
    }

    fn mode_manual(&self) -> &'static str {
        "Manual"
    }

    fn calibrate_first(&self) -> &'static str {
        "Calibrate first"
    }

    fn calibrate_first_why(&self) -> &'static str {
        "Until a calibration has shown that the fan follows the output, the board keeps it."
    }

    fn consent_waiting(&self) -> &'static str {
        "Awaiting consent"
    }

    fn consent_waiting_why(&self) -> &'static str {
        "This chip is written through its embedded controller and has not been checked on any device. Until somebody agrees to the takeover, the board keeps it."
    }

    fn output_consent_waiting_why(&self, pump: bool) -> String {
        format!(
            "This chip has not been checked on any device, and this output cannot be checked beforehand ({}). Until somebody agrees to the takeover or “Prove writing” has passed on a fan output of the chip, the board keeps it.",
            if pump { "pump" } else { "no speed signal" }
        )
    }

    fn prove_first(&self) -> &'static str {
        "Prove first"
    }

    fn prove_first_why(&self) -> &'static str {
        "This device is written as a template describes it and has not been checked on any device. Until “Prove writing” has passed here, it regulates this output itself."
    }

    fn mode_itself(&self, control: &str) -> String {
        format!("The {} controls it", keeper_of(control))
    }

    fn reason_why(&self, code: &str, duty: Option<f64>, control: &str) -> Option<String> {
        let keeper = keeper_of(control);
        Some(match code {
            "curve" => "The value comes from the assigned curve.".to_owned(),
            "manual" => "The profile holds this output at a fixed value – it follows no curve.".to_owned(),
            "blind" if duty.is_none() => format!("The sensor the curve calculates from is giving no value. Until it does again, the failure behaviour hands the output back to the {keeper}; the {keeper} controls it itself."),
            // A pump, and an output without an automatic of its own where
            // no fixed duty is stored, at full (ADR-0019, ADR-0250).
            "blind" => "The sensor the curve calculates from is giving no value. Until it does again, the output holds the fixed value of its failure behaviour – 100 % for a pump and for an output without a control of its own.".to_owned(),
            "implausible" if duty.is_none() => format!("The sensor the curve calculates from reports a value no sensor of its kind can give. Until it reports a believable one again, the failure behaviour hands the output back to the {keeper}; the {keeper} controls it itself."),
            "implausible" => "The sensor the curve calculates from reports a value no sensor of its kind can give. Until it reports a believable one again, the output holds the fixed value of its failure behaviour – 100 % for a pump and for an output without a control of its own.".to_owned(),
            "hardware" => format!("No profile controls this output; the {keeper} controls it itself."),
            "emergency" if duty.is_none() => format!("A temperature limit has been exceeded – the emergency rule hands this output back to the {keeper}; the {keeper} controls it itself until the emergency is over."),
            "emergency" => "A temperature limit has been exceeded – this value is set by the emergency, not by the curve.".to_owned(),
            "calibration" => "The fan is being calibrated right now. Its curve takes over again as soon as the measurement ends.".to_owned(),
            "proof" => "A proof run is driving this output right now, to show that its chip is written correctly. Afterwards the board has it again.".to_owned(),
            "foreign" => foreign_write_why(keeper),
            // ADR-0272, as the German says it.
            "foreign_unreturned" => foreign_unreturned_why(keeper),
            "undriveable" if duty.is_some() => "The writes to this output kept failing for longer than the watchdog waits, and handing it back did not work either – so it runs at full speed. HardwareCockpit controls it again only once it is reclaimed.".to_owned(),
            "undriveable" => format!("The writes to this output kept failing for longer than the watchdog waits. HardwareCockpit has handed it back to the {keeper} and controls it again only once it is reclaimed."),
            // Found on 2026-11-20, as the German says it.
            "undriveable_unreached" => format!("HardwareCockpit has given this output up, and neither is its hand-back to the {keeper} confirmed nor does it run at full speed – it stands at whatever it was last given. The writes to it kept failing for longer than the watchdog waits; HardwareCockpit asks for the hand-back again on every pass and controls it again only once it is reclaimed."),
            "source_lost" if duty.is_some() => "The emergency rule has had no reading for 30 seconds. This output has no control of its own HardwareCockpit could hand it back to, so it runs at full speed until the reading has been back for 30 seconds.".to_owned(),
            "source_lost" => format!("The emergency rule has had no reading for 30 seconds. So HardwareCockpit has handed this output back to the {keeper}; the curve takes over again once the reading has been back for 30 seconds."),
            "all_full" => "The saved hardware state is unreadable, and on request every fan runs at 100 % – without a saved state, until the computer restarts.".to_owned(),
            // ADR-0255, as the German says it.
            "stall_full" if duty.is_none() => format!("An output with the role pump or CPU stands still although it is being driven. As in an emergency, HardwareCockpit hands this output back to the {keeper} meanwhile; the {keeper} controls it itself until the standing one has turned again for five seconds."),
            "stall_full" => "An output with the role pump or CPU stands still although it is being driven. So that the other fans carry the heat away, every controlled output runs at full speed until it has turned again for five seconds – the standing one included.".to_owned(),
            _ => return None,
        })
    }

    fn control_identity(&self) -> &'static str {
        "Name and role"
    }

    fn control_identity_save(&self) -> &'static str {
        "Save"
    }

    fn control_name_empty(&self) -> &'static str {
        "Leave it empty and the output is called again what the hardware calls it."
    }

    fn needs_operate_identity(&self) -> &'static str {
        "Renaming needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn role_label(&self) -> &'static str {
        "Role"
    }

    fn role_none(&self) -> &'static str {
        "no role"
    }

    fn role_pump_in_setup(&self) -> &'static str {
        "The role “Pump” is given by the setup: it switches the pump protection on – never a standstill, 100 % without a reading, by hand never below the pump's minimum or 60 % – and for that asks for the minimum from the data sheet."
    }

    fn role_pump_kept(&self) -> &'static str {
        "Only the setup takes the role “Pump” back: without it the pump protection falls away and the output may stand still."
    }

    fn role_cpu_keeps_turning(&self) -> &'static str {
        "Without the role “CPU” the fan keeps turning as before – until “May stand still (0 %)” is ticked for it under “Profiles & curves”."
    }

    fn control_no_duty_hour(&self) -> &'static str {
        "HardwareCockpit records no history of this output's duty – only the mainboard's outputs report it as a reading."
    }

    fn control_no_tacho(&self) -> &'static str {
        "No speed sensor paired – HardwareCockpit does not measure how fast this fan turns."
    }

    fn control_set(&self) -> &'static str {
        "Operate"
    }

    fn assign_on_curves(&self) -> &'static str {
        "Assign on “Profiles & curves”"
    }

    fn control_all(&self) -> &'static str {
        "All details"
    }

    fn control_curve(&self) -> &'static str {
        "Curve"
    }

    fn control_asks(&self) -> &'static str {
        "Curve asks for"
    }

    fn control_asks_elsewhere(&self) -> &'static str {
        "The service computes this value – the window does not resolve combination and sync curves itself."
    }

    fn control_role(&self) -> &'static str {
        "Role"
    }

    fn standing_allowed(&self) -> &'static str {
        "allowed"
    }

    fn standing_blocked(&self) -> &'static str {
        "not allowed"
    }

    fn control_floor(&self, percent: f64, measured: bool) -> String {
        let percent = shared::decimal(&self.locale, percent);
        if measured {
            format!("Below {percent} % this fan does not start – as the calibration measured.")
        } else {
            format!("Below {percent} % this output's hardware does not control.")
        }
    }

    fn follows_in_running(&self, profile: Option<&str>) -> (String, String) {
        (
            "follows curve “".to_owned(),
            profile.map_or_else(
                || "”".to_owned(),
                |profile| format!("” in the running profile “{profile}”"),
            ),
        )
    }

    fn fixed_in_running(&self, percent: f64, profile: Option<&str>) -> String {
        match profile {
            None => self.control_fixed(percent),
            Some(profile) => format!(
                "{} in the running profile “{profile}”",
                self.control_fixed(percent)
            ),
        }
    }

    fn board_in_running(&self, control: &str, profile: Option<&str>) -> String {
        let keeper = keeper_of(control);
        match profile {
            None => format!("{keeper} – no profile is running"),
            Some(profile) => format!(
                "{keeper} – this output follows no curve in the running profile “{profile}”"
            ),
        }
    }

    fn card_port_why(&self, lowest: f64) -> String {
        format!(
            "No calibration needed – the card controls its fan itself, lower limit {} %.",
            shared::decimal(&self.locale, lowest)
        )
    }

    fn identify(&self) -> &'static str {
        "Identify"
    }

    fn identify_stop(&self) -> &'static str {
        "Stop identifying"
    }

    fn identify_why(&self) -> &'static str {
        "For about 16 seconds, drives the fan first to 100 %, then down a little, and watches which speed sensor follows. Nothing is saved."
    }

    fn identified_none(&self) -> &'static str {
        "No speed sensor followed. Is a fan with a speed signal on this header? One without a tach wire looks like an empty header from here."
    }

    fn needs_operate_identify(&self) -> &'static str {
        "Identifying needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn calibrate(&self) -> &'static str {
        "Calibrate"
    }

    fn calibrated(&self) -> &'static str {
        "calibrated"
    }

    fn calibration_running(&self) -> &'static str {
        "Calibration running"
    }

    fn watch(&self) -> &'static str {
        "Watch"
    }

    fn proof_running(&self) -> &'static str {
        "Proof run under way"
    }

    fn needs_operate(&self) -> &'static str {
        "Calibrating requires the “Operate” right. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn another_running(&self) -> &'static str {
        "A calibration or detection is already running. Only one fan is driven at a time."
    }

    fn consent_first(&self) -> &'static str {
        "Somebody has to agree to this chip's takeover first – the question stands above the outputs."
    }

    fn pump_not_measured(&self) -> &'static str {
        "A pump is not calibrated: the measurement runs down to a standstill, and a pump must not stand still."
    }

    fn proof_holds_bench(&self) -> &'static str {
        "A proof run is under way. Only one fan is ever driven at a time."
    }

    fn unproven_why(&self) -> &'static str {
        "This device has not been proven on this computer yet. Until “Prove writing” has passed, HardwareCockpit writes to it for that proof alone."
    }

    fn identifying_at(&self, duty: Option<f64>) -> String {
        duty.map_or_else(
            || "Identifying…".to_owned(),
            |duty| format!("Identifying – running at {duty:.0} %"),
        )
    }

    fn identified_one(&self, sensor: &str, high: f64, low: f64) -> String {
        format!(
            "Identified: {sensor} ({} → {} rpm). It is now selected.",
            high.round(),
            low.round()
        )
    }

    fn identified_several(&self, sensors: &[String]) -> String {
        format!(
            "Several speed sensors followed – probably a Y-cable: {}. The clearest one is selected.",
            sensors.join(", ")
        )
    }

    fn identify_problem(&self, code: Option<&str>) -> String {
        match code {
            None => "The identification ended without a result.".to_owned(),
            Some(code) => self.calibration_problem(Some(code)),
        }
    }

    fn identify_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        if code == "busy" {
            return self.another_running().to_owned();
        }
        if code == "unsupported"
            && data
                .and_then(|data| data.get("reason"))
                .and_then(serde_json::Value::as_str)
                == Some("no_speed_sensor")
        {
            return "This machine reports no speed sensor – there is nothing that could follow."
                .to_owned();
        }
        self.calibration_refusal(code, data)
    }

    fn calibration_problem(&self, code: Option<&str>) -> String {
        match code {
            Some("cancelled") => "Cancelled.".to_owned(),
            Some("lease_expired") => "The window did not check in with the service for more than 10 s.".to_owned(),
            Some("disconnected") => "The connection to the service broke off.".to_owned(),
            Some("no_speed_reading") => "The speed sensor delivers no reading – without it nothing can be measured.".to_owned(),
            Some("never_turned") => "The fan did not turn even at 100 %. Is the right speed sensor chosen?".to_owned(),
            Some("emergency") => "The emergency rule tripped – a machine at its limit is not calibrated.".to_owned(),
            Some("source_lost") => "The emergency rule has had no reading for 30 seconds – without it as a safeguard nothing is measured.".to_owned(),
            // Every output at full for a standing pump or processor fan
            // (ADR-0255; decided on 2026-11-20).
            Some("stall_full") => "An output with the role pump or CPU stands still although it is being driven – while every fan runs at full speed for it, nothing is measured.".to_owned(),
            Some("out_of_budget") => "The measurement took too long.".to_owned(),
            Some("does_not_follow") => "The speed did not follow the output – hardly faster at 100 % than at the bottom. The output does not seem to drive this fan, and HardwareCockpit does not regulate it.".to_owned(),
            Some("write_failed") => "The output could not be written.".to_owned(),
            Some("not_stored") => "Measured, but the result could not be saved.".to_owned(),
            Some("machine_woke") => "The computer was asleep in between.".to_owned(),
            Some("rescanned") => "The hardware was detected again in between.".to_owned(),
            Some("stopping") => "The service was stopped.".to_owned(),
            Some("lost") => "The service lost track of the measurement and ended it.".to_owned(),
            None => "Ended without a result.".to_owned(),
            Some(other) => self.unknown_reason(other),
        }
    }

    fn calibration_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        let field = |name: &str| {
            data.and_then(|data| data.get(name))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        match code {
            "busy" => field("calibrating").filter(|running| !running.is_empty()).map_or_else(
                || self.another_running().to_owned(),
                |running| format!("A calibration or detection is running on {running} right now. Only one fan is driven at a time."),
            ),
            "invalid_params" if field("missing").as_deref() == Some("tachometer") => {
                "Which speed sensor belongs to this fan? Without one, the service does not measure.".to_owned()
            }
            "invalid_params" => "The details given do not fit.".to_owned(),
            "not_found" => "The service does not know this output or speed sensor (any more).".to_owned(),
            "unsupported" => match field("reason").as_deref() {
                Some("pump") => self.pump_not_measured().to_owned(),
                Some("pump_not_ruled_out") => "HardwareCockpit does not know what is connected to this header. The measurement runs the output down to a standstill – that would harm a pump.".to_owned(),
                Some("emergency_unarmed") => "Without an emergency rule HardwareCockpit drives no fan – the processor's temperature cannot be read.".to_owned(),
                Some("unguarded") => "Without the watchdog and the standby message HardwareCockpit drives no fan – one of the two did not start at start-up.".to_owned(),
                Some("data_directory_unsafe") => "Without a secured data folder HardwareCockpit drives no fan – the state before the takeover could not be saved safely.".to_owned(),
                Some("state_unreadable") => "The saved hardware state is unreadable – HardwareCockpit drives no fan in this run.".to_owned(),
                Some("no_consent") => "This output's chip is written through its embedded controller, and nobody has agreed to its takeover yet.".to_owned(),
                // An output that waits for a consent of its own (ADR-0252;
                // decided on 2026-11-20).
                Some("uncheckable") => UNCHECKABLE_REFUSED.to_owned(),
                Some("unproven") => self.unproven_why().to_owned(),
                Some("card") => "HardwareCockpit neither calibrates nor identifies a graphics card's fan: the card controls it itself, keeps it above its own minimum and cannot stop it.".to_owned(),
                Some("released") => format!(
                    "Everything is with the BIOS right now (“{}”). “{}” first, then try again.",
                    self.release_all(),
                    self.resume_all()
                ),
                _ => "This build may only read this output, not drive it.".to_owned(),
            },
            "unauthorized" => self.needs_operate().to_owned(),
            "unreachable" => "The service is not running or cannot be reached. Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.".to_owned(),
            "timeout" => "The service did not answer.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn calibrated_why(&self, start: f64, stop: f64, rpm_min: u32, rpm_max: u32) -> String {
        format!("Starts at {start:.0} %, stops at {stop:.0} %, {rpm_min}–{rpm_max} rpm")
    }

    fn control_behaviour(&self) -> &'static str {
        "Behaviour"
    }

    fn control_rise(&self) -> &'static str {
        "Rise"
    }

    fn control_fall(&self) -> &'static str {
        "Fall"
    }

    fn control_offset(&self) -> &'static str {
        "Offset"
    }

    fn control_minimum(&self) -> &'static str {
        "Minimum"
    }

    fn control_hold(&self) -> &'static str {
        "Hold time"
    }

    fn control_start(&self) -> &'static str {
        "Start"
    }

    fn control_stop(&self) -> &'static str {
        "Stop"
    }

    fn needs_operate_behaviour(&self) -> &'static str {
        "Changing the behaviour needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn ramp_off(&self) -> &'static str {
        "Off"
    }

    fn ramp_limited(&self) -> &'static str {
        "Limited"
    }

    fn ramp_in(&self) -> &'static str {
        "in"
    }

    fn offset_why(&self) -> &'static str {
        "Added to what the curve asks for – negative makes the fan quieter, positive louder. The minimum applies after that."
    }

    fn rule_seconds(&self) -> &'static str {
        "s"
    }

    fn start_stop_why(&self) -> &'static str {
        "Start: from this value the fan starts from standstill. Stop: below it a running fan stops. Both are entered by the calibration, and a new measurement replaces them – they are not set by hand on this card."
    }

    fn not_measured(&self) -> &'static str {
        "not calibrated"
    }

    fn not_taken_over(&self) -> &'static str {
        "measured, not adopted"
    }

    fn measured_take(&self) -> &'static str {
        "Adopt measured values"
    }

    fn ramp_span(&self, rise: bool) -> &'static str {
        if rise {
            "s from 0 to 100 %"
        } else {
            "s from 100 to 0 %"
        }
    }

    fn ramp_why(&self, rise: bool, seconds: Option<f64>, low: f64, high: f64) -> String {
        if seconds.is_none() {
            return if rise {
                "No limit: the fan follows the curve upward at once.".to_owned()
            } else {
                "No limit: the fan follows the curve downward at once.".to_owned()
            };
        }
        let range = format!("Possible: {low} to {high} s.");
        if rise {
            format!(
                "A short jump in load is cushioned. The emergency rule bypasses it and goes to 100 %. {range}"
            )
        } else {
            format!("After a load peak the fan turns down slowly instead of up and down. {range}")
        }
    }

    fn minimum_why(&self, pump: bool, high: f64, cap: crate::outputs::MinimumCap) -> String {
        let own = if pump {
            "For a pump this is also its lower limit by hand. Never 0 – a pump on a curve needs a minimum."
        } else {
            "HardwareCockpit does not drive this fan below this while it is running."
        };
        let high = shared::decimal(&self.locale, high);
        match cap {
            crate::outputs::MinimumCap::Fallback => format!(
                "{own} At most {high} %: the failure behaviour without a reading is set that high."
            ),
            crate::outputs::MinimumCap::Manual => {
                format!("{own} At most {high} %: a profile holds the pump that high by hand.")
            }
            crate::outputs::MinimumCap::None => own.to_owned(),
        }
    }

    fn hold_default(&self, seconds: f64) -> String {
        format!("default {} s", shared::decimal(&self.locale, seconds))
    }

    fn control_hold_why(&self, seconds: f64, high: f64) -> String {
        if seconds == 0.0 {
            return "No hold time: the fan stops and starts as soon as the curve asks – on its stop threshold, every second.".to_owned();
        }
        format!(
            "A fan that has started runs at least this long before it stops again, and one that has stopped stands this long before it starts again. A stopped fan whose curve asks for {} % or more starts at once. The emergency rule goes past it to 100 %. From 0 to {} s.",
            shared::decimal(&self.locale, f64::from(hwcockpit_config::CLEAR_REQUEST)),
            shared::decimal(&self.locale, high)
        )
    }

    fn measured_duty(&self, percent: f64, measured: bool) -> String {
        format!(
            "{} % · {}",
            shared::decimal(&self.locale, percent),
            if measured {
                "from the calibration"
            } else {
                "from the configuration file"
            }
        )
    }

    fn measured_offer(&self, start: f64, stop: f64) -> String {
        format!(
            "The calibration measured a start of {} % and a stop of {} %. The control uses them only once they are adopted; a value from the configuration file is replaced.",
            shared::decimal(&self.locale, start),
            shared::decimal(&self.locale, stop)
        )
    }

    fn tuned_heading(&self, output: &str, change: &crate::outputs::Tuned) -> String {
        format!("{output}: {} – keep?", self.tuned_what(change))
    }

    fn tuned_body(&self, change: &crate::outputs::Tuned) -> String {
        use crate::outputs::Tuned;
        let decimal = |value: f64| shared::decimal(&self.locale, value);
        let said = match *change {
            Tuned::Rise(None) => {
                "From now on the fan follows the curve upward without a limit.".to_owned()
            }
            Tuned::Rise(Some(seconds)) => format!(
                "From now on the fan rises at most so fast that it needs {} s from 0 to 100 %. The emergency rule bypasses this.",
                decimal(seconds)
            ),
            Tuned::Fall(None) => {
                "From now on the fan follows the curve downward without a limit.".to_owned()
            }
            Tuned::Fall(Some(seconds)) => format!(
                "From now on the fan falls at most so fast that it needs {} s from 100 to 0 %.",
                decimal(seconds)
            ),
            Tuned::Offset(0.0) => {
                "From now on the fan follows the curve without an offset.".to_owned()
            }
            Tuned::Offset(percent) => format!(
                "From now on {}{} % is added to what the curve asks for.",
                if percent > 0.0 { "+" } else { "" },
                decimal(percent)
            ),
            Tuned::Minimum(0.0) => {
                "From now on the fan has no minimum of its own – only the hardware's applies."
                    .to_owned()
            }
            Tuned::Minimum(percent) => format!(
                "From now on the fan does not run below {} % while it is running.",
                decimal(percent)
            ),
            Tuned::Hold(seconds) => {
                let seconds = seconds.unwrap_or(f64::from(hwcockpit_config::CONTROL_HOLD_S));
                if seconds == 0.0 {
                    "From now on the fan stops and starts as soon as the curve asks.".to_owned()
                } else {
                    format!(
                        "From now on the fan runs at least {} s before it stops again, and stands as long before it starts again.",
                        decimal(seconds)
                    )
                }
            }
            Tuned::Measured { start, stop } => format!(
                "From now on the calibration's readings apply: from standstill the fan starts at no less than {} %, and where it may stand still it stops below {} % instead of running on slowly.",
                decimal(start),
                decimal(stop)
            ),
        };
        format!("{said} {CONFIRM_WAITS}")
    }

    fn tuned_not_in_force(&self, released: bool) -> String {
        if released {
            "Saved – takes effect as soon as control is resumed.".to_owned()
        } else {
            "Saved – takes effect once HardwareCockpit controls this output.".to_owned()
        }
    }

    fn tuned_said(&self, output: &str, change: &crate::outputs::Tuned) -> String {
        format!("{output}: {}", self.tuned_what(change))
    }

    fn resume_not_done(&self) -> &'static str {
        "Control not resumed."
    }

    fn resume_all_why_palette(&self) -> &'static str {
        "Without asking: the curves of the active profile take effect again at once."
    }

    fn palette_busy(&self) -> &'static str {
        "in use"
    }

    // --- The service's page -----------------------------------------------

    fn service_lede(&self) -> &'static str {
        "Whether it runs, how Windows keeps it, what it controls and what it writes down."
    }

    fn elevation_why(&self) -> &'static str {
        "Starting, stopping, restarting, the start type, the log level and the event log need administrator rights: Windows asks each time before anything happens."
    }

    fn service_standing(&self) -> &'static str {
        "How the service stands"
    }

    fn service_runs(&self, since: Option<&str>) -> String {
        since.map_or_else(
            || "The service is running.".to_owned(),
            |since| format!("The service has been running since {since}."),
        )
    }

    fn service_holds(&self, code: Option<&str>) -> String {
        format!("It is not controlling: {}.", self.holding(code))
    }

    fn service_regulates(&self, held: usize, of: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "a count of outputs")]
        let many = of as f64;
        format!(
            "It is {} {}.",
            self.regulating_of(held, of),
            self.locale.plural(many, "output", "outputs")
        )
    }

    fn service_facts_failed(&self) -> &'static str {
        "What Windows knows about the service could not be asked right now. The page keeps asking."
    }

    fn service_stopped(&self) -> &'static str {
        "The service is not running."
    }

    fn service_bios(&self) -> &'static str {
        "The BIOS controls all fans – HardwareCockpit neither controls nor watches."
    }

    fn service_start_disabled(&self) -> &'static str {
        "It cannot be started from here: its start type is “Disabled”, and Windows does not start a disabled service. Set the start type under “Operation” back to “Automatic” or “Manual” – “Start service” then stands here."
    }

    fn service_moving(&self) -> &'static str {
        "The service is starting or stopping right now."
    }

    fn service_moving_why(&self) -> &'static str {
        "What holds afterwards is shown here in a few seconds."
    }

    fn service_missing(&self) -> &'static str {
        "No HardwareCockpit service is set up in Windows, and none answers this window either."
    }

    fn service_console_missing(&self) -> &'static str {
        "A HardwareCockpit service answers this window that is not set up as a service in Windows."
    }

    fn service_console_stopped(&self) -> &'static str {
        "A HardwareCockpit service answers this window – but not the one set up in Windows: that one is not running."
    }

    fn service_console_why(&self) -> &'static str {
        "That is how it is when the service was started by hand in a console. Readings and control are not affected. Starting, stopping and restarting act on the Windows service and would not reach the one answering here – so this page does not offer them now."
    }

    fn service_silent(&self) -> &'static str {
        "The service is running, but it does not answer this window."
    }

    fn service_silent_why(&self) -> &'static str {
        "Windows reports it as started. As long as it runs it keeps controlling – this window just sees none of it. Restarting the service usually brings the connection back."
    }

    fn service_unseen(&self) -> &'static str {
        "This window cannot see right now whether the service is running: it does not answer, and Windows did not answer the question about it."
    }

    fn service_asking(&self) -> &'static str {
        "Asking Windows about the service…"
    }

    fn service_restart_button(&self) -> &'static str {
        "Restart service…"
    }

    fn service_stop_button(&self) -> &'static str {
        "Stop service…"
    }

    fn service_operation(&self) -> &'static str {
        "Operation"
    }

    fn start_type(&self) -> &'static str {
        "Start type"
    }

    fn start_type_hint(&self) -> &'static str {
        "Automatic: the service starts with Windows. Manual: it starts only when somebody starts it – with “Start service” in this window, say. Disabled: it cannot be started until the start type is changed again."
    }

    fn start_type_fault(&self) -> &'static str {
        "If the service ends through a fault, Windows starts it again by itself. If a person stops it, it stays off – until somebody starts it or, with “Automatic”, until Windows restarts."
    }

    fn start_type_reinstall(&self) -> &'static str {
        "Installing HardwareCockpit again sets the start type back to “Automatic”."
    }

    fn start_type_no_service(&self) -> &'static str {
        "No HardwareCockpit service is set up in Windows – there is no start type to set."
    }

    fn start_type_not_changed(&self) -> &'static str {
        "Start type not changed."
    }

    fn start_type_name(&self, start_type: &str) -> String {
        match start_type {
            "automatic" => "Automatic".to_owned(),
            "manual" => "Manual".to_owned(),
            "disabled" => "Disabled".to_owned(),
            "other" => "Other (set by Windows)".to_owned(),
            other => self.unknown_word(other),
        }
    }

    fn start_type_changed(&self, start_type: &str) -> String {
        format!(
            "Start type “{}” applies from now on.",
            self.start_type_name(start_type)
        )
    }

    fn start_type_refusal(&self, code: &str) -> String {
        elevated_refusal(
            code,
            "hwcockpit service start-type",
            "the start type",
            self.unknown_reason(code),
        )
    }

    fn service_account(&self) -> &'static str {
        "Account"
    }

    fn service_process(&self) -> &'static str {
        "Process"
    }

    fn service_pid(&self, pid: u32) -> String {
        format!("PID {pid}")
    }

    fn service_installed(&self) -> &'static str {
        "Installed on"
    }

    fn service_installed_why(&self) -> &'static str {
        "The day the program file was written to this machine – for an installed program, the day it was installed. It does not say how old the build is; the commit below says that."
    }

    fn service_program(&self) -> &'static str {
        "Program"
    }

    fn service_build(&self) -> &'static str {
        "Build"
    }

    fn service_build_unheard(&self) -> &'static str {
        "Not known yet: the service names its build itself, and it has not answered this window so far."
    }

    fn service_build_unsaid(&self) -> &'static str {
        "The service does not name its build – it dates from before it could."
    }

    fn service_build_answers(&self) -> &'static str {
        "The build is that of the service answering this window – not necessarily that of the program file above."
    }

    fn build_named(&self, version: &str, commit: &str, day: Option<&str>) -> String {
        day.map_or_else(
            || format!("{version}, commit {commit}"),
            |day| format!("{version}, commit {commit} of {day}"),
        )
    }

    fn build_compared(&self, compared: crate::builds::Compared, mine: &str) -> String {
        use crate::builds::{Compared, Why};
        match compared {
            Compared::Same => "The same build as this window.".to_owned(),
            Compared::Older => format!("Older than this window ({mine})."),
            Compared::Newer => format!("Newer than this window ({mine})."),
            Compared::Unknown(Why::Absent) => "Whether it is this window's build cannot be said: one of the two names none.".to_owned(),
            Compared::Unknown(Why::Unnamed) => "Whether it is this window's build cannot be said: one of the two was built without a Git checkout and does not know its commit.".to_owned(),
            Compared::Unknown(Why::Dirty) => format!("Whether it is this window's build ({mine}) cannot be said: one of the two was built from a working tree with uncommitted changes, and its commit does not name it."),
            Compared::Unknown(Why::SameDay) => format!("Not this window's build ({mine}). Which one is older cannot be said: both commits are of the same day."),
            Compared::Unknown(Why::Undated) => format!("Not this window's build ({mine}). Which one is older cannot be said: one of the two lacks the day of its commit."),
        }
    }

    fn calendar_day(&self, unix_ms: u64) -> String {
        self.locale.moment(unix_ms, Moment::Date)
    }

    fn calendar_date(&self, year: u16, month: u16, day: u16) -> String {
        self.locale.moment_of(
            hwcockpit_platform::LocalMoment {
                year,
                month,
                day,
                hour: 0,
                minute: 0,
                second: 0,
            },
            Moment::Date,
        )
    }

    fn service_outputs(&self) -> &'static str {
        "Outputs"
    }

    fn service_outputs_held(&self, held: usize, of: usize) -> String {
        let rest = of.saturating_sub(held);
        if rest > 0 {
            format!("{held} of {of} controlled, {rest} with the BIOS")
        } else {
            format!("{held} of {of} controlled")
        }
    }

    fn service_no_outputs(&self, holding: Option<&str>) -> &'static str {
        if holding == Some("no_control") {
            "none reported"
        } else {
            "none enabled"
        }
    }

    fn service_rule(&self, state: &str, handover: Option<&str>, emergency: bool) -> String {
        match state {
            "armed" => handover.map_or_else(
                || self.rule_armed().to_owned(),
                |handover| format!("{} – {handover}", self.rule_armed()),
            ),
            "active" if emergency => format!(
                "{} – all controlled fans run at 100 % or are back with their device",
                self.rule_active()
            ),
            "active" => format!(
                "{} – {}, {}",
                self.rule_armed(),
                self.at_emergency_threshold().to_lowercase(),
                self.rule_nothing_to_move()
            ),
            "source_lost" => "without a reading – it could not take hold right now".to_owned(),
            "unarmed" => "not ready – it has no source".to_owned(),
            "" => NOT_KNOWN.to_owned(),
            other => self.unknown_word(other),
        }
    }

    fn service_regulation_gone(&self) -> &'static str {
        "Only the service itself says what it controls – and it does not answer this window right now."
    }

    fn service_logging(&self) -> &'static str {
        "Logs"
    }

    fn log_level(&self) -> &'static str {
        "Log level"
    }

    fn log_level_default(&self) -> String {
        format!(
            "Default: {}",
            self.log_level_name(hwcockpit_config::LogLevel::default())
        )
    }

    fn log_level_hint(&self) -> &'static str {
        "The higher the level, the more the service logs. “Verbose” records every control cycle with all readings – several lines per second, over 100 MB a day. Both higher levels are meant for troubleshooting; set it back to “Warning” afterwards. Who changed what is in the log at every level."
    }

    fn log_level_keeps_events(&self) -> &'static str {
        "The level also decides what the service keeps for the events page. At “Warning” the info lines are missing there – among them the end of the emergency rule and the resumption of control. An emergency that is over is therefore shown without a duration: “no end in the buffer”. At “Info” the duration is there."
    }

    fn log_level_overridden(&self) -> &'static str {
        "The environment variable HWCOCKPIT_LOG is set for the service. It decides instead of this setting until it is removed."
    }

    fn log_level_not_changed(&self) -> &'static str {
        "Log level not changed."
    }

    fn log_no_file(&self) -> &'static str {
        "The service is not writing a log file at the moment: it could not secure its data folder – for instance because it was started without administrator rights."
    }

    fn log_level_changed(&self, level: hwcockpit_config::LogLevel) -> String {
        format!(
            "Log level “{}” applies from now on.",
            self.log_level_name(level)
        )
    }

    fn log_level_refusal(&self, code: &str) -> String {
        elevated_refusal(
            code,
            "hwcockpit log-level",
            "the level",
            self.unknown_reason(code),
        )
    }

    fn event_log(&self) -> &'static str {
        "Windows event log"
    }

    fn event_log_default(&self) -> &'static str {
        "Default: off"
    }

    fn event_log_hint(&self) -> &'static str {
        "Also writes the few events an administrator needs to know about to the Windows event log (Application, source HardwareCockpit) – such as a service that does not start, an emergency rule that takes hold and ends again, a hand-back that failed, an unreadable configuration or a crash in the service. Everything else stays in the log file only. Off until somebody switches it on. Even when it is off, what an administrator must be able to find goes there – such as the report of a crash, hardware access blocked, a second run of the service."
    }

    fn event_log_not_changed(&self) -> &'static str {
        "Windows event log not changed."
    }

    fn event_log_name(&self, on: bool) -> &'static str {
        if on { "On" } else { "Off" }
    }

    fn event_log_changed(&self, on: bool) -> &'static str {
        if on {
            "The Windows event log now receives the important events."
        } else {
            "HardwareCockpit no longer writes anything to the Windows event log."
        }
    }

    fn event_log_refusal(&self, code: &str) -> String {
        elevated_refusal(
            code,
            "hwcockpit event-log",
            "the setting",
            self.unknown_reason(code),
        )
    }

    fn default_suffix(&self) -> &'static str {
        " (default)"
    }

    fn apply_elevated(&self) -> &'static str {
        "Apply"
    }

    fn setting_not_read(&self) -> &'static str {
        "The saved setting has not been read yet. What applies appears here as soon as the service has answered."
    }

    fn log_files_in(&self, directory: &str) -> String {
        format!("Logs are kept in {directory} and deleted after 7 days.")
    }

    fn service_recent(&self) -> &'static str {
        "Most recent"
    }

    fn service_recent_none(&self) -> &'static str {
        "The service's buffer holds nothing about the service itself. At the log level “Warning” it only keeps warnings and errors."
    }

    fn service_recent_offline(&self) -> &'static str {
        "Without a connection the list cannot be asked for: the service keeps it in memory. What it last wrote is in its log file."
    }

    fn service_recent_shown(&self, shown: usize, of: usize) -> String {
        if shown < of {
            format!("the last {shown} of {of} in the buffer")
        } else {
            "from the service's buffer".to_owned()
        }
    }

    // The log page (ADR-0094).

    fn log_buffer(&self) -> &'static str {
        "Ring buffer"
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of lines is far below 2^53"
    )]
    fn log_lines_of(&self, shown: usize, held: usize) -> String {
        if shown == held {
            self.locale
                .plural(held as f64, format!("{held} line"), format!("{held} lines"))
        } else {
            self.locale.plural(
                held as f64,
                format!("{shown} of {held} line"),
                format!("{shown} of {held} lines"),
            )
        }
    }

    fn log_recording(&self) -> &'static str {
        "Service recording level"
    }

    fn log_recording_why(&self) -> &'static str {
        "Decides what the service writes down at all. “Debug” and “Trace” cost disk space and time and should not stay on permanently."
    }

    fn log_search(&self) -> &'static str {
        "Search"
    }

    fn log_search_scope(&self) -> &'static str {
        "Searches the loaded lines – message, fields and target. Older lines are only in the log file."
    }

    fn log_target(&self) -> &'static str {
        "Target"
    }

    fn log_target_all(&self) -> &'static str {
        "all targets"
    }

    fn log_follow_why(&self) -> &'static str {
        "Asks the service again every two seconds while this page is open. Off as soon as you leave it."
    }

    fn log_strip_follow_why(&self) -> &'static str {
        "Asks the service again every two seconds while this strip is open. Rests as soon as it is closed."
    }

    fn log_copy(&self) -> &'static str {
        "Copy all visible"
    }

    fn log_copy_line(&self) -> &'static str {
        "Copy line"
    }

    fn log_pick(&self) -> &'static str {
        "Pick a line to read it in full."
    }

    fn log_none_match(&self) -> &'static str {
        "None of the loaded lines matches."
    }

    fn log_time(&self) -> &'static str {
        "Time"
    }

    fn log_level_column(&self) -> &'static str {
        "Level"
    }

    fn log_code(&self) -> &'static str {
        "Code"
    }

    fn log_message(&self) -> &'static str {
        "Message"
    }

    fn log_field_values(&self) -> &'static str {
        "Fields"
    }

    /// The German says the events list is "in German"; in English it is in
    /// plain words.
    fn log_also_event(&self) -> &'static str {
        "This line carries a code – it also appears under Events, there in plain words."
    }

    fn log_buffer_says(&self) -> &'static str {
        "The service keeps the latest lines in memory; they end when it restarts. Anything older is in the log file."
    }

    // The settings page.

    fn settings_lede(&self) -> &'static str {
        "How the window looks and whether HardwareCockpit starts with Windows, what the service logs, how the configuration is backed up, and what the chips of this computer really report."
    }

    fn settings_service_moved(&self) -> &'static str {
        "The log level, the Windows event log and stopping the service are now under System › Service."
    }

    fn appearance_section(&self) -> &'static str {
        "Window"
    }

    fn appearance_theme(&self) -> &'static str {
        "Theme"
    }

    fn theme_name(&self, choice: &str) -> &'static str {
        match choice {
            "light" => "Light",
            "dark" => "Dark",
            _ => "System",
        }
    }

    fn appearance_theme_why(&self) -> &'static str {
        "“System” follows the Windows setting and changes with it, even while the window is open."
    }

    fn appearance_language(&self) -> &'static str {
        "Language"
    }

    fn language_name(&self, language: &str) -> String {
        match language {
            "de" => "Deutsch".to_owned(),
            "en" => "English".to_owned(),
            other => other.to_owned(),
        }
    }

    fn appearance_language_why(&self) -> &'static str {
        "Without a choice of your own, the window follows the Windows display language. A change takes effect at once."
    }

    fn appearance_unit(&self) -> &'static str {
        "Temperature in"
    }

    fn temperature_unit_name(&self, unit: Unit) -> &'static str {
        unit.symbol()
    }

    fn appearance_unit_why(&self) -> &'static str {
        "For readings, thresholds and charts, and for curves and custom sensors as well. Switching alters no curve, only how it is shown and entered. A change takes effect at once."
    }

    fn appearance_zoom_why(&self) -> &'static str {
        "How large the window draws everything. Ctrl with plus, minus or the wheel changes it as well, and Ctrl+0 puts it back to 100 %. The zoom is stored and applies again at the next start."
    }

    fn display_not_changed(&self) -> &'static str {
        "Setting not changed."
    }

    fn display_not_changed_hint(&self) -> &'static str {
        "It could not be saved. The window stays as it is."
    }

    /// Word for word the label of the tray menu.
    fn autostart(&self) -> &'static str {
        "Start with Windows"
    }

    fn autostart_hint(&self) -> &'static str {
        "Starts HardwareCockpit in the notification area, without a window, when you sign in to this Windows account. The same switch is in the menu of the HardwareCockpit icon beside the clock."
    }

    fn autostart_not_read(&self) -> &'static str {
        "The entry in the Windows registry could not be read."
    }

    fn autostart_switched_off(&self) -> &'static str {
        "Windows has switched the start off in its startup apps. Ticking the box switches it back on there."
    }

    fn autostart_not_changed(&self) -> &'static str {
        "Start with Windows not changed."
    }

    fn autostart_problem(&self, code: &str) -> &'static str {
        match code {
            "write_failed" => {
                "Windows did not accept the entry in the registry. The switch shows what is there now."
            }
            _ => "The entry could not be changed. The switch shows what is in the registry.",
        }
    }

    fn notify_section(&self) -> &'static str {
        "Notifications"
    }

    fn notify_windows(&self) -> &'static str {
        "Whether Windows shows them is also decided by “Do not disturb” and the per-app notifications in the Windows settings."
    }

    fn notify_emergency(&self) -> &'static str {
        "On an emergency or an urgent alarm"
    }

    fn notify_emergency_hint(&self) -> &'static str {
        "Notifies once when the emergency rule takes hold, with the sensor that tripped it and its temperature – and once per urgent alarm, for instance when a pump or the CPU fan is at a standstill, with the name of the output. Even with the window closed."
    }

    fn notify_service_lost(&self) -> &'static str {
        "When the service cannot be reached"
    }

    fn notify_service_lost_hint(&self) -> &'static str {
        "Notifies when the connection to the service has been missing for longer than 10 seconds. It is then unknown whether the fans are still being controlled."
    }

    fn notify_not_read(&self) -> &'static str {
        "The setting could not be read. Open the page again to try once more."
    }

    fn notify_not_changed(&self) -> &'static str {
        "Notification not changed."
    }

    fn notify_not_changed_hint(&self) -> &'static str {
        "The setting could not be saved. The switches show what is saved."
    }

    fn rule_what(&self) -> &'static str {
        "The rule brings all controlled fans to 100 % once the processor has reached the entry for the hold time, and hands them back below the exit. It cannot be switched off."
    }

    fn rule_thresholds(&self) -> &'static str {
        "Thresholds"
    }

    fn rule_automatic(&self) -> &'static str {
        "Automatic"
    }

    fn rule_own(&self) -> &'static str {
        "Own values"
    }

    fn rule_by_itself(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String {
        let hold = if hold_seconds <= 0.0 {
            self.hold_for(hold_seconds)
        } else {
            format!("after {}", self.hold_for(hold_seconds))
        };
        format!(
            "By itself the rule takes over on this computer at {} {hold} and lets go below {}.",
            self.celsius(enter_celsius),
            self.celsius(exit_celsius)
        )
    }

    fn rule_by_itself_in_force(&self) -> &'static str {
        "That is how it runs at the moment."
    }

    /// The sentence it quotes begins with a capital; after a colon, in the
    /// middle of this one, it does not.
    fn rule_own_in_force(
        &self,
        enter_celsius: f64,
        hold_seconds: f64,
        exit_celsius: f64,
    ) -> String {
        format!(
            "At the moment own values apply instead: {}.",
            lower_first(&self.rule_handover(enter_celsius, hold_seconds, exit_celsius))
        )
    }

    fn rule_in_force(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String {
        format!(
            "In force: {}.",
            lower_first(&self.rule_handover(enter_celsius, hold_seconds, exit_celsius))
        )
    }

    fn rule_older_service(&self) -> &'static str {
        "The thresholds cannot be set with this service: it is older than this window."
    }

    fn rule_nothing_to_set(&self) -> &'static str {
        "As long as that is so, there is nothing to set here."
    }

    fn rule_hold(&self) -> &'static str {
        "Hold time"
    }

    fn rule_enter_hint(&self, min_celsius: f64, max_celsius: f64) -> String {
        format!(
            "From this processor temperature on, the rule takes over. Allowed are {} to {} – the upper bound is this computer's.",
            self.locale.temperature_figure(min_celsius, Places::to(1)),
            self.celsius(max_celsius)
        )
    }

    fn rule_exit_hint(&self, min_kelvin: f64, max_kelvin: f64) -> String {
        format!(
            "This far below the entry the rule lets go again. Allowed are {} to {}.",
            shared::decimal(&self.locale, self.locale.to_shown_delta(min_kelvin)),
            self.kelvin(max_kelvin)
        )
    }

    fn rule_hold_hint(&self, max_seconds: f64) -> String {
        format!(
            "The processor has to hold the entry this long before the rule takes over. Allowed are 0 to {} s.",
            shared::decimal(&self.locale, max_seconds)
        )
    }

    fn rule_below_enter(&self) -> &'static str {
        "below the entry"
    }

    fn rule_exits_below(&self, exit_celsius: f64) -> String {
        format!(
            "{}, so below {}",
            self.rule_below_enter(),
            self.celsius(exit_celsius)
        )
    }

    fn rule_save(&self) -> &'static str {
        "Save"
    }

    fn rule_stored(&self, own: bool) -> &'static str {
        if own {
            "Own values for the emergency rule saved."
        } else {
            "The emergency rule decides automatically again."
        }
    }

    fn rule_not_changed(&self) -> &'static str {
        "Emergency rule not changed."
    }

    fn needs_manage_rule(&self) -> &'static str {
        "Changing the emergency rule needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”."
    }

    fn rule_incomplete(&self) -> &'static str {
        "Own values need all three: entry, exit and hold time."
    }

    fn rule_refusal(&self, code: &str) -> String {
        match code {
            "validation_failed" => {
                "The service refused the values – what does not fit is said at its field."
                    .to_owned()
            }
            "needs_confirmation" => "The service warns about these thresholds and only saves them after asking. This card cannot ask – with these values they cannot be changed here.".to_owned(),
            "unauthorized" => self.needs_manage_rule().to_owned(),
            "conflict" => "The configuration was just changed several times in a row somewhere else. Nothing was saved; try again in a moment.".to_owned(),
            "config_sealed" => self.config_sealed_why().to_owned(),
            other => self.save_problem(other),
        }
    }

    fn rule_set_refused(&self, min_celsius: f64, max_celsius: f64) -> String {
        format!(
            "The configuration holds own values this computer cannot follow: the entry is not between {} and {}. So the rule runs by itself.",
            self.locale.temperature_figure(min_celsius, Places::to(1)),
            self.celsius(max_celsius)
        )
    }

    fn rule_stored_not_reported(&self) -> &'static str {
        "What is saved differs from what the service last told this window is in force."
    }

    fn saving(&self) -> &'static str {
        "Saving…"
    }

    fn config_sealed(&self) -> &'static str {
        "Configuration unreadable"
    }

    fn config_too_new(&self) -> &'static str {
        "Configuration of a newer version"
    }

    fn config_too_new_why(&self, found: u32, known: u32, kept: Option<u64>) -> String {
        let way = kept.map_or_else(
            || "There is no version from before the change – install the newer version again.".to_owned(),
            |kept| {
                format!(
                    "Restore the version of {} from before the change? What was changed since is not in it.",
                    self.backup_taken(kept)
                )
            },
        );
        format!(
            "This configuration comes from a newer HardwareCockpit version (format {found}); this version knows format {known}. Nothing is damaged: the file stays as it is, and nothing is controlled. {way}"
        )
    }

    fn backup_format(&self, format: u32) -> String {
        format!("before the change · format {format}")
    }

    fn backups_open(&self) -> &'static str {
        "Restore a backup"
    }

    fn state_unreadable(&self) -> &'static str {
        STATE_UNREADABLE
    }

    fn state_unreadable_why(&self) -> &'static str {
        STATE_UNREADABLE_WHY
    }

    fn all_full_do(&self) -> &'static str {
        "All fans to 100 %"
    }

    fn all_full_done(&self) -> &'static str {
        "All fans run at 100 % – without a saved state, until the computer restarts."
    }

    fn needs_manage_all_full(&self) -> &'static str {
        "Setting all fans to 100 % needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”."
    }

    fn all_full_not_done(&self) -> &'static str {
        "Fans not set to 100 %."
    }

    /// What the button changed is said first: nothing, or nothing known.
    fn all_full_refusal(&self, code: &str, reason: Option<&str>) -> String {
        match (code, reason) {
            ("unauthorized", _) => self.needs_manage_all_full().to_owned(),
            ("unsupported", Some("not_unreadable")) => "The saved hardware state is readable in this run – HardwareCockpit controls the fans itself, and 100 % on request exists only without it.".to_owned(),
            ("unreachable", _) => "The service is not running or cannot be reached – nothing changed at the fans. Restarting the computer hands them back to the firmware.".to_owned(),
            ("timeout", _) => "The service did not answer – whether the fans go to 100 % is open. The band says so as soon as it has happened.".to_owned(),
            (other, _) => self.unknown_reason(other),
        }
    }

    fn config_sealed_why(&self) -> &'static str {
        "The service cannot read config.json and leaves the file as it is – nothing is overwritten and nothing is controlled. Restore a saved version. Or repair the file – %ProgramData%\\HardwareCockpit\\config.json, writable only as administrator – and have the service read it again: in a Command Prompt run as administrator, in HardwareCockpit's program folder, with “hwcockpit-cli.exe config reload”."
    }

    fn operators(&self) -> &'static str {
        "Approved accounts"
    }

    fn operators_what(&self) -> &'static str {
        "Members of the Administrators group may always operate HardwareCockpit. The accounts and groups listed here may as well – set fans, change curves and profiles, calibrate – but never manage."
    }

    fn operators_when(&self) -> &'static str {
        "A change applies from the next time a window or the command line connects."
    }

    fn operators_none(&self) -> &'static str {
        "None approved – only the administrators may operate."
    }

    fn operators_withheld(&self) -> &'static str {
        "Which accounts are approved is shown only to whoever may operate HardwareCockpit."
    }

    fn operator_unknown(&self) -> &'static str {
        "Account unknown – deleted, or of a domain this computer cannot reach right now."
    }

    fn operator_everyone(&self) -> &'static str {
        "This approves everybody who signs in at this computer."
    }

    fn operator_remove(&self) -> &'static str {
        "Remove"
    }

    fn operator_remove_named(&self, name: &str) -> String {
        format!("Remove {name}")
    }

    fn operator_field(&self) -> &'static str {
        "Account or group"
    }

    fn operator_field_hint(&self) -> &'static str {
        "The name as Windows knows it – an account of this computer or of the domain, or a group such as “Users”."
    }

    fn operator_add(&self) -> &'static str {
        "Approve"
    }

    fn operator_looking(&self) -> &'static str {
        "Looking up…"
    }

    fn operator_not_found(&self, name: &str) -> String {
        format!("Windows knows no account and no group named “{name}”.")
    }

    fn operator_already(&self, name: &str) -> String {
        format!("“{name}” is approved already.")
    }

    fn operator_lookup_failed(&self) -> &'static str {
        "Windows could not look the name up just now. Try again in a moment."
    }

    fn operator_added(&self, name: &str) -> String {
        format!("“{name}” approved.")
    }

    fn operator_removed(&self, name: &str) -> String {
        format!("“{name}” no longer approved.")
    }

    fn operators_not_changed(&self) -> &'static str {
        "Approved accounts not changed."
    }

    fn needs_manage_operators(&self) -> &'static str {
        "Changing the approved accounts needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”."
    }

    fn operators_refusal(&self, code: &str) -> String {
        match code {
            "validation_failed" => "The service refused the list.".to_owned(),
            "unauthorized" => self.needs_manage_operators().to_owned(),
            "conflict" => "The configuration was just changed several times in a row somewhere else. Nothing was saved; try again in a moment.".to_owned(),
            "config_sealed" => self.config_sealed_why().to_owned(),
            other => self.save_problem(other),
        }
    }

    fn waiting_for_choice(&self) -> &'static str {
        "Waiting for a selection…"
    }

    fn transfer_busy(&self) -> &'static str {
        "An export or import is still running. HardwareCockpit does only one of them at a time."
    }

    fn programs(&self) -> &'static str {
        "Programs with sensors of their own"
    }

    fn programs_what(&self) -> &'static str {
        "Other programs can deliver readings of their own to HardwareCockpit – temperatures, speeds and flow – once somebody with the right “Operate” has agreed. Curves can follow their temperatures, the emergency rule never."
    }

    fn external_programs_none(&self) -> &'static str {
        "No program allowed, none asking."
    }

    fn program_waiting(&self) -> &'static str {
        "Asking"
    }

    fn program_account(&self, name: &str) -> String {
        format!("Account {name}")
    }

    fn another_account(&self) -> &'static str {
        "Another account"
    }

    fn program_validity(&self, seconds: u32) -> String {
        format!("A value counts for {seconds} s; after that the sensor shows none.")
    }

    fn program_asks_more(&self) -> &'static str {
        "Asks for more sensors."
    }

    /// The kind in lower case, inside the brackets.
    fn program_sensor(&self, name: &str, kind: &str) -> String {
        format!("{name} ({})", self.kind_label(kind).to_lowercase())
    }

    fn program_allow(&self) -> &'static str {
        "Allow"
    }

    fn program_decline(&self) -> &'static str {
        "Refuse"
    }

    fn program_revoke(&self) -> &'static str {
        "Take back"
    }

    fn program_allow_named(&self, name: &str) -> String {
        format!("Allow “{name}”")
    }

    fn program_decline_named(&self, name: &str) -> String {
        format!("Refuse “{name}”")
    }

    fn program_revoke_named(&self, name: &str) -> String {
        format!("Take back “{name}”")
    }

    fn program_allowed(&self, name: &str) -> String {
        format!("“{name}” allowed.")
    }

    fn program_declined(&self, name: &str) -> String {
        format!("“{name}” refused.")
    }

    fn program_revoked(&self, name: &str) -> String {
        format!("“{name}” taken back – its sensors are gone.")
    }

    fn program_no_longer_asks(&self, name: &str) -> String {
        format!("“{name}” no longer asks – nothing was changed.")
    }

    fn programs_not_changed(&self) -> &'static str {
        "Nothing changed."
    }

    fn needs_operate_programs(&self) -> &'static str {
        "Allowing, refusing and taking back requires the “Operate” right. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn programs_refusal(&self, code: &str) -> String {
        match code {
            "unauthorized" => self.needs_operate_programs().to_owned(),
            "not_found" => "This request no longer exists – it was answered already, or the service was restarted.".to_owned(),
            "validation_failed" => "The service refused the approval: it takes no more than 8 programs, nor more than 32 sensors of one program.".to_owned(),
            "conflict" => "The configuration was just changed somewhere else. Nothing was changed; try again in a moment.".to_owned(),
            "config_sealed" => self.config_sealed_why().to_owned(),
            "unreachable" => "The service is not running or cannot be reached. Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.".to_owned(),
            "timeout" => "The service did not answer.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn ec_switch(&self) -> &'static str {
        "Read the embedded controller’s sensors"
    }

    fn ec_what(&self) -> &'static str {
        "On this board the embedded controller measures more than the motherboard chip – depending on the board the chipset, the voltage regulators, water in and out, the flow and further fan headers. The readings appear among the sensors and can be chosen for curves."
    }

    fn ec_risk(&self) -> &'static str {
        "The embedded controller belongs to the firmware. HardwareCockpit reads it without the firmware’s lock, which cannot be reached on Windows. If the firmware accesses it at the same moment, it or HardwareCockpit can read or write a wrong value. HardwareCockpit itself only reads. This has not been checked on this board."
    }

    fn needs_manage_ec(&self) -> &'static str {
        "Switching it needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”."
    }

    fn ec_state(&self, state: &str, reason: Option<&str>) -> String {
        match state {
            "off" => "Off – HardwareCockpit does not address the embedded controller.".to_owned(),
            "reading" => "On – the sensors are read.".to_owned(),
            "no_driver" => "On, but not readable: the PawnIO driver or its module for the embedded controller is not available.".to_owned(),
            "stopped" if reason == Some("bank_not_restored") => "Stopped: HardwareCockpit could not set the embedded controller’s register bank back and no longer addresses it until the switch is turned off and on again or the service restarts.".to_owned(),
            "stopped" => "Stopped: the embedded controller did not answer several times. HardwareCockpit no longer addresses it until the switch is turned off and on again or the service restarts.".to_owned(),
            "unlisted" => "No layout of the embedded controller is known for this board – HardwareCockpit never addresses it.".to_owned(),
            other => other.to_owned(),
        }
    }

    fn ec_changed(&self, on: bool) -> &'static str {
        if on {
            "The embedded controller is now read."
        } else {
            "HardwareCockpit no longer addresses the embedded controller."
        }
    }

    fn af_heading(&self) -> &'static str {
        "Notebook fans"
    }

    fn af_switch(&self) -> &'static str {
        "Read the fans through the ASUS firmware"
    }

    fn af_what(&self) -> &'static str {
        "This ASUS notebook’s firmware reports the speed of its fans. HardwareCockpit asks for it at most once a second. The readings appear among the sensors and in the history and can be chosen for curves and alarms. Nothing is controlled – the firmware keeps running the fans."
    }

    fn af_risk(&self) -> &'static str {
        "HardwareCockpit asks for the speed through a firmware method whose code nobody has checked on this model. On the one model checked, the same method sets a value for other IDs or hands the call to the firmware’s system management mode. HardwareCockpit asks only fixed fan IDs and sets nothing itself. What this firmware does with them has not been checked."
    }

    fn needs_manage_af(&self) -> &'static str {
        "Switching it needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”."
    }

    fn af_state(&self, state: &str, reason: Option<&str>, listed: bool) -> String {
        let until = if listed {
            "until the service restarts"
        } else {
            "until the switch is turned off and on again or the service restarts"
        };
        match state {
            "off" => "Off – HardwareCockpit does not ask the firmware for the fans.".to_owned(),
            "reading" => "On – the fans are read.".to_owned(),
            "stopped" if reason == Some("failed") => format!(
                "Stopped: the firmware refused the query several times. HardwareCockpit no longer asks it {until}."
            ),
            "stopped" => format!(
                "Stopped: the firmware did not answer in time several times. HardwareCockpit no longer asks it {until}."
            ),
            "no_interface" => match reason {
                Some("no_class") => "This firmware offers no interface for the fans – HardwareCockpit asks nothing.",
                Some("no_instance") => "The firmware’s interface belongs to another device here – HardwareCockpit asks nothing.",
                Some("access_denied") => "The firmware’s interface could not be opened: Windows denied access.",
                _ => "The firmware’s interface could not be opened – HardwareCockpit asks nothing.",
            }
            .to_owned(),
            "unlisted" => "Not an ASUS machine – HardwareCockpit never asks the firmware for the fans.".to_owned(),
            other => other.to_owned(),
        }
    }

    fn af_changed(&self, on: bool) -> &'static str {
        if on {
            "The fans are now read through the firmware."
        } else {
            "HardwareCockpit no longer asks the firmware for the fans."
        }
    }

    fn notebook_fan_name(&self, key: &str) -> Option<&'static str> {
        match key {
            "cpu" => Some("CPU fan"),
            "gpu" => Some("Fan 2"),
            "mid" => Some("Middle fan"),
            _ => None,
        }
    }

    fn smu_heading(&self) -> &'static str {
        "SMU table"
    }

    fn smu_switch(&self) -> &'static str {
        "Read the processor’s SMU table"
    }

    fn smu_what(&self) -> &'static str {
        "This AMD processor’s management unit (SMU) keeps a table of its own measurements. HardwareCockpit reads TDC and EDC from it, the clocks of the Infinity Fabric, the memory controller and the memory, and the SoC’s temperature, as far as the table has them. The readings appear on the processor’s page and among the sensors and can be chosen for curves."
    }

    fn smu_risk(&self) -> &'static str {
        "To read the table, HardwareCockpit sends the processor’s management unit a command with every reading – through a mailbox that tuning programs use as well. HardwareCockpit takes the shared lock for it and sends only the fixed commands that ask for the table. A program that does not take the lock can come in between: then its command runs with HardwareCockpit’s arguments, or HardwareCockpit’s with its own. Which value sits where in the table has not been published by AMD; this has not been checked on this processor."
    }

    fn needs_manage_smu(&self) -> &'static str {
        "Switching it needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”."
    }

    fn smu_state(&self, state: &str, reason: Option<&str>) -> String {
        const UNTIL: &str = "until the switch is turned off and on again or the service restarts";
        match state {
            "off" => "Off – HardwareCockpit sends the SMU nothing.".to_owned(),
            "reading" => "On – the table is read.".to_owned(),
            "unknown_version" => format!(
                "On, but not read: HardwareCockpit does not know the layout of this version of the table. HardwareCockpit sends the SMU nothing more {UNTIL}."
            ),
            "implausible" if reason == Some("memory_speed_unknown") => "On, but discarded: the firmware names no single speed for the memory modules. Without it there is no checking whether the table is laid out as HardwareCockpit assumes – none of it is shown.".to_owned(),
            "implausible" => "On, but discarded: the memory clock in the table is not half the speed the firmware names for the memory modules. The table is laid out differently from what HardwareCockpit assumes – none of it is shown.".to_owned(),
            "no_driver" => "On, but not readable: the PawnIO driver or its module for the SMU is not available.".to_owned(),
            "stopped" => match reason {
                Some("code_name") => format!(
                    "Stopped: the SMU’s module takes the processor for another one. HardwareCockpit sends the SMU nothing {UNTIL}."
                ),
                Some("version_moved") => format!(
                    "Stopped: the table changed its version while running. HardwareCockpit sends the SMU nothing more {UNTIL}."
                ),
                _ => format!(
                    "Stopped: the table could not be read several times. HardwareCockpit sends the SMU nothing more {UNTIL}."
                ),
            },
            "unlisted" => "No layout of the SMU table is known for this processor – HardwareCockpit never asks the SMU.".to_owned(),
            other => other.to_owned(),
        }
    }

    fn smu_version(&self, version: u32) -> String {
        format!("Table version: 0x{version:08X}")
    }

    fn smu_memory_clock_check(&self, found: &str, expected: &str) -> String {
        format!("Memory clock in the table: {found}, expected: {expected}")
    }

    fn smu_changed(&self, on: bool) -> &'static str {
        if on {
            "The SMU table is now read."
        } else {
            "HardwareCockpit no longer sends the SMU anything."
        }
    }

    fn backup_section(&self) -> &'static str {
        "Back up the configuration"
    }

    fn export_label(&self) -> &'static str {
        "Export"
    }

    fn export_why(&self) -> &'static str {
        "Writes the saved configuration – curves, profiles, custom sensors, names and calibrations – to a file in a place you choose."
    }

    fn export_button(&self) -> &'static str {
        "Export…"
    }

    fn import_label(&self) -> &'static str {
        "Import"
    }

    fn import_why(&self) -> &'static str {
        "Replaces the whole configuration with the one from such a file – only after a summary, and afterwards HardwareCockpit asks whether the import should stay."
    }

    fn import_button(&self) -> &'static str {
        "Import…"
    }

    fn backups_earlier(&self) -> &'static str {
        "Restore earlier versions"
    }

    fn backups_earlier_why(&self) -> &'static str {
        "Brings back one of the last ten versions that HardwareCockpit saves by itself before every change. The configuration that applies now is not deleted but put aside."
    }

    fn backups_earlier_button(&self) -> &'static str {
        "Choose version…"
    }

    fn backups_needs_service(&self) -> &'static str {
        "Earlier versions need the connection to the service: it holds the copies."
    }

    fn export_needs_service(&self) -> &'static str {
        "Exporting needs the connection to the service: it holds the configuration."
    }

    fn import_needs_service(&self) -> &'static str {
        "Importing needs the connection to the service: it saves the configuration."
    }

    fn import_needs_operate(&self) -> &'static str {
        "Importing needs the “Operate” right. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn needs_manage_backups(&self) -> &'static str {
        "Restoring a saved version needs the right “Manage”. HardwareCockpit only has it when it runs as administrator: quit it from its icon in the notification area (Quit) and start it again with right-click › “Run as administrator”."
    }

    fn backups_title(&self) -> &'static str {
        "Saved versions"
    }

    fn backups_why(&self) -> &'static str {
        "HardwareCockpit keeps a copy of the configuration before every change. Choose the version you want back – the file that is there now is not deleted but set aside under a name of its own. If it is readable, HardwareCockpit then asks whether the version should stay."
    }

    fn backups_none(&self) -> &'static str {
        "There are no saved versions. Copies are only made once a configuration has been saved."
    }

    fn backup_damaged(&self) -> &'static str {
        "damaged – cannot be restored"
    }

    fn backup_restore(&self) -> &'static str {
        "Restore this version"
    }

    fn backup_holds(&self, curves: usize, profiles: usize) -> String {
        #[expect(clippy::cast_precision_loss, reason = "counts of a few")]
        let (curve_word, profile_word) = (
            self.locale.plural(curves as f64, "curve", "curves"),
            self.locale.plural(profiles as f64, "profile", "profiles"),
        );
        format!("{curves} {curve_word}, {profiles} {profile_word}")
    }

    fn backup_taken(&self, seconds: u64) -> String {
        self.locale
            .moment(seconds.saturating_mul(1000), Moment::DateTime)
    }

    fn restore_problem(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        match code {
            "validation_failed" => "This version is itself damaged and was not restored. The previous file is still there, unchanged.".to_owned(),
            "unsupported_version" => newer_file(data),
            "not_found" => "This version no longer exists – it has probably been pushed out by newer ones in the meantime. Reload the list.".to_owned(),
            "unauthorized" => self.needs_manage_backups().to_owned(),
            "invalid_params" | "protocol_error" => not_understood(),
            "unreachable" => format!("The service is not running or cannot be reached – nothing was restored. {START_SERVICE_HOW}"),
            "timeout" => "The service did not answer. Whether the version was restored is unknown. Reload the list and check what is in effect.".to_owned(),
            "internal_error" => "The service could not restore the version. The previous file is unchanged in its place; the service's log says why.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn backup_kept(&self) -> &'static str {
        "Earlier version is active – keep it?"
    }

    fn backup_kept_body(
        &self,
        taken: u64,
        now: Option<&crate::contents::Counted>,
        before: &crate::contents::Counted,
    ) -> String {
        let waits = "Take your time – HardwareCockpit waits and takes nothing back on its own: “Keep” leaves this version in place, “Take back” restores the configuration from a moment ago.";
        let when = self.backup_taken(taken);
        match now {
            None => format!("The version from {when} is now in effect. {waits}"),
            Some(now) => format!(
                "The version from {when} is now in effect: {}. {} {waits}",
                counted_against(&self.locale, now, Some(before)),
                running_against(now, Some(before))
            ),
        }
    }

    fn backup_restored_hint(
        &self,
        now: Option<&crate::contents::Counted>,
        set_aside: Option<&str>,
    ) -> Option<String> {
        let said: Vec<String> = [
            now.map(|now| {
                format!(
                    "Now in effect: {}. {}",
                    counted_against(&self.locale, now, None),
                    running_against(now, None)
                )
            }),
            set_aside.map(|name| self.backup_set_aside(name, true)),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    fn backup_taken_back(&self) -> &'static str {
        "Earlier version taken back."
    }

    fn backup_taken_back_why(&self) -> &'static str {
        "The configuration from before is in effect again."
    }

    fn backup_not_taken_back(&self) -> &'static str {
        "Earlier version not taken back."
    }

    fn backup_revert_problem(&self, code: &str, set_aside: Option<&str>) -> String {
        let place = set_aside.map_or_else(String::new, |name| {
            format!(
                " The configuration from before is in HardwareCockpit's data folder under the name {name}."
            )
        });
        match code {
            "conflict" => "Someone else has saved in the meantime, and taking back does not overwrite that. What was saved last is in effect.".to_owned(),
            "unreachable" => format!("The service cannot be reached. The restored version is still in effect.{place} {START_SERVICE_HOW}"),
            "unauthorized" => format!("Taking back needs the right “Operate”. {OPERATE_HOW}"),
            "protocol_error" | "invalid_params" => not_understood(),
            _ => format!("The restored version is still in effect.{place}"),
        }
    }

    fn backup_restored(&self) -> &'static str {
        "Version restored."
    }

    fn backup_set_aside(&self, name: &str, unreadable: bool) -> String {
        if unreadable {
            format!(
                "The file that could not be read is still in the same folder – under the name {name}."
            )
        } else {
            format!("The previous file is still in the same folder – under the name {name}.")
        }
    }

    fn backups_earlier_palette(&self) -> String {
        format!("{}…", self.backups_earlier())
    }

    fn backups_earlier_why_palette(&self) -> &'static str {
        "Opens the list of versions that HardwareCockpit saves by itself."
    }

    fn export_config(&self) -> &'static str {
        "Export configuration…"
    }

    fn export_config_why(&self) -> &'static str {
        "Asks where, in the Windows Save dialog."
    }

    fn import_config(&self) -> &'static str {
        "Import configuration…"
    }

    fn import_config_why(&self) -> &'static str {
        "Asks which file – nothing is replaced until after a summary."
    }

    fn needs_manage_right(&self) -> &'static str {
        "Needs “Manage”"
    }

    fn import_title(&self) -> &'static str {
        "Import configuration"
    }

    fn import_file(&self) -> &'static str {
        "File"
    }

    fn import_lede(&self) -> &'static str {
        "This is what the file contains. Nothing has been saved yet."
    }

    fn import_profiles(&self) -> &'static str {
        "Profiles"
    }

    fn import_active(&self) -> &'static str {
        "Active profile"
    }

    fn import_controls(&self) -> &'static str {
        "Outputs"
    }

    fn none_of_them(&self) -> &'static str {
        "none"
    }

    fn no_active_profile(&self) -> &'static str {
        "none"
    }

    fn controls_held(&self, configured: usize, calibrated: usize) -> String {
        if configured == 0 {
            return self.none_of_them().to_owned();
        }
        format!("{configured} set up, {calibrated} of them calibrated")
    }

    fn import_replaces(&self) -> &'static str {
        "The import replaces the whole configuration of this computer, calibrations and couplings included. Afterwards exactly what is in the file applies."
    }

    fn absent_controls(&self, count: usize) -> String {
        if count == 1 {
            "This computer does not have one output from the file:".to_owned()
        } else {
            format!("This computer does not have {count} outputs from the file:")
        }
    }

    fn absent_why(&self, count: usize) -> &'static str {
        if count == 1 {
            "It stays in the configuration, like a fan that was taken out – but nothing is driven here."
        } else {
            "They stay in the configuration, like fans that were taken out – but none of them is driven here."
        }
    }

    fn log_level_stays(
        &self,
        file: hwcockpit_config::LogLevel,
        current: hwcockpit_config::LogLevel,
    ) -> String {
        format!(
            "The file sets the log level “{}”. Changing it needs the “Manage” right, so it stays at “{}”; everything else is taken over.",
            self.log_level_name(file),
            self.log_level_name(current)
        )
    }

    fn import_confirm(&self) -> &'static str {
        "Import"
    }

    fn importing(&self) -> &'static str {
        "Importing…"
    }

    fn import_unreadable(&self) -> &'static str {
        "This file cannot be imported."
    }

    fn unreadable_why(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        match code {
            "read_failed" => "The file could not be read – perhaps it is open in another program, or read permission is missing.".to_owned(),
            "file_too_large" => match (shared::number_in(data, "size"), shared::number_in(data, "largest")) {
                (Some(size), Some(largest)) => format!(
                    "The file is {}; at most {} is accepted. A configuration rarely has more than a few kilobytes – is it the right file?",
                    shared::file_size(&self.locale, size),
                    shared::file_size(&self.locale, largest)
                ),
                _ => "The file is too large for a configuration. Is it the right one?".to_owned(),
            },
            "not_json" => super::issues::not_json_said(data, &self.locale),
            "unsupported_version" => newer_file(data),
            "validation_failed" => "The file is not a valid HardwareCockpit configuration:".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn not_imported(&self) -> &'static str {
        "Not imported."
    }

    fn import_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        match code {
            "validation_failed" => "The service refused the file:".to_owned(),
            "unsupported_version" => newer_file(data),
            "conflict" => "The configuration was just changed several times in a row somewhere else. Nothing was saved; try again in a moment.".to_owned(),
            "unauthorized" => self.import_needs_operate().to_owned(),
            "unreachable" => format!("The service is not running or cannot be reached – nothing was imported. {START_SERVICE_HOW}"),
            "timeout" => "The service did not answer. Whether the import happened is open – and if it did, it cannot be taken back here. Reload the configuration and check what applies.".to_owned(),
            "internal_error" => "The service could not save the configuration. Its log gives the reason.".to_owned(),
            "protocol_error" => not_understood(),
            other => self.unknown_reason(other),
        }
    }

    fn import_kept(&self) -> &'static str {
        "Import is active – keep it?"
    }

    fn import_kept_body(
        &self,
        profiles: usize,
        curves: usize,
        custom: usize,
        active: Option<&str>,
    ) -> String {
        let parts = [
            counted_noun(&self.locale, profiles, "profile", "profiles"),
            counted_noun(&self.locale, curves, "curve", "curves"),
            counted_noun(&self.locale, custom, "custom sensor", "custom sensors"),
        ]
        .join(", ");
        let running = active.map_or_else(String::new, |active| {
            format!(" The profile “{active}” is running.")
        });
        format!(
            "The configuration from the file now applies: {parts}.{running} Take your time – HardwareCockpit waits and takes nothing back by itself: “Keep” leaves it in place, “Take back” restores the previous configuration."
        )
    }

    fn imported(&self) -> &'static str {
        "Configuration imported."
    }

    fn imported_kept(&self, kept: &[String]) -> String {
        if kept.is_empty() {
            return "Exactly what is in the file now applies.".to_owned();
        }
        let named: Vec<&str> = kept
            .iter()
            .map(|path| match path.as_str() {
                "general.log_level" => "the log level",
                "general.event_log" => "the Windows event log",
                "general.embedded_controller" => "reading the embedded controller",
                "general.smu_table" => "reading the SMU table",
                "general.asus_firmware_fans" => "reading the fans through the ASUS firmware",
                "safety" => "the emergency rule's thresholds",
                "security" => "the accounts approved to operate",
                "controls.role" => "the role “Pump”",
                "controls.pump_ruled_out" => "the statements that no pump is connected",
                "controls.zero_rpm_allowed" => "which outputs may stand still",
                "controls.params" => {
                    "the minimum and the stop of pumps and of fans that may not stand still"
                }
                other => other,
            })
            .collect();
        if let [one] = named.as_slice() {
            return format!(
                "Except for {one}: it stayed as it was – changing it needs the “Manage” right."
            );
        }
        format!(
            "Stayed as they were, because the “Manage” right is missing: {}.",
            named.join(", ")
        )
    }

    fn import_taken_back(&self) -> &'static str {
        "Import taken back."
    }

    fn import_taken_back_why(&self) -> &'static str {
        "The previous configuration applies again."
    }

    fn import_not_taken_back(&self) -> &'static str {
        "Import not taken back."
    }

    fn import_revert_problem(&self, code: &str) -> String {
        match code {
            "conflict" => "Somebody else has saved in the meantime, and taking back does not overwrite that. What was saved last applies.".to_owned(),
            "unreachable" => format!("The service cannot be reached. The imported configuration still applies. {START_SERVICE_HOW}"),
            _ => "The imported configuration still applies – check it, or bring back the previous version under Settings › Restore earlier versions.".to_owned(),
        }
    }

    fn exported(&self) -> &'static str {
        "Configuration exported."
    }

    fn not_exported(&self) -> &'static str {
        "Configuration not exported."
    }

    fn export_problem(&self, code: &str) -> String {
        match code {
            "write_failed" => WRITE_FAILED.to_owned(),
            "unreachable" => format!(
                "The service is not running or cannot be reached – without it there is nothing to export. {START_SERVICE_HOW}"
            ),
            "timeout" => "The service did not answer – nothing was written.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn export_reveal(&self) -> &'static str {
        "Open folder"
    }

    fn not_revealed(&self) -> &'static str {
        "Folder not opened."
    }

    fn reveal_problem(&self, code: &str) -> String {
        match code {
            "reveal_failed" => "Explorer could not be opened there – perhaps the file has been moved or deleted since.".to_owned(),
            "not_exported" => "HardwareCockpit only opens the folder of a file it has exported itself since the program started. Export the configuration once more.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn report_section(&self) -> &'static str {
        "Hardware report"
    }

    fn report_label(&self) -> &'static str {
        "Create report"
    }

    fn report_why(&self) -> &'static str {
        "Reads the chips of this computer and writes everything they report into a text – detection, register block and the values HardwareCockpit makes of them. With it you can check whether HardwareCockpit reads your hardware correctly."
    }

    fn report_button(&self) -> &'static str {
        "Create report…"
    }

    fn report_harmless(&self) -> &'static str {
        "It only reads. No fan is driven, no setting is changed."
    }

    fn report_running(&self) -> &'static str {
        "Reading the hardware…"
    }

    fn report_heading(&self) -> &'static str {
        "What the report contains"
    }

    fn report_privacy(&self) -> &'static str {
        "The report names this computer. Read it through before you pass it on – what is shown here is exactly what ends up in the file."
    }

    fn report_save(&self) -> &'static str {
        "Save as…"
    }

    fn report_close(&self) -> &'static str {
        "Close"
    }

    fn report_saved(&self) -> &'static str {
        "Report saved."
    }

    fn report_needs_service(&self) -> &'static str {
        "The report needs the connection to the service: only it can reach the hardware."
    }

    fn report_needs_operate(&self) -> &'static str {
        "Creating it needs the “Operate” right. The run reads a whole register block, and while it does, control waits. Accounts in the Administrators group have it – sign in to Windows with such an account."
    }

    fn report_failed(&self) -> &'static str {
        "The report could not be created."
    }

    fn report_problem(&self, code: &str) -> String {
        match code {
            "unreachable" => "The service is not running or cannot be reached – only it can reach the hardware. Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.".to_owned(),
            "timeout" => "The service did not answer in time. The run reads a whole register block; on a slow computer that can take too long without anything being broken.".to_owned(),
            "forbidden" => self.report_needs_operate().to_owned(),
            "write_failed" => WRITE_FAILED.to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn exported_to(&self, path: &str) -> String {
        format!("Saved as {path}")
    }

    fn bundle_label(&self) -> &'static str {
        "Create diagnostic bundle"
    }

    fn bundle_why(&self) -> &'static str {
        "Puts the hardware report, the system state, the configuration and the last two days of the service's and the window's logs into one text – the names of the account, the computer and the profile folder are replaced in it, and nothing is sent."
    }

    fn bundle_button(&self) -> &'static str {
        "Create diagnostic bundle…"
    }

    fn bundle_running(&self) -> &'static str {
        "Putting the bundle together…"
    }

    fn bundle_heading(&self) -> &'static str {
        "What the diagnostic bundle contains"
    }

    fn bundle_privacy(&self) -> &'static str {
        "The names of the account, the computer and the profile folder are replaced. Read the bundle through all the same before you pass it on – what is shown here is exactly what ends up in the file."
    }

    fn bundle_saved(&self) -> &'static str {
        "Diagnostic bundle saved."
    }

    fn bundle_failed(&self) -> &'static str {
        "The diagnostic bundle could not be created."
    }

    fn bundle_not_saved(&self) -> &'static str {
        "Diagnostic bundle not saved."
    }

    fn bundle_problem(&self, code: &str) -> String {
        match code {
            "write_failed" => WRITE_FAILED.to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn detailed_label(&self) -> &'static str {
        "Detailed report"
    }

    fn detailed_why(&self) -> &'static str {
        "Adds to the report a minute of readings taken once a second, the chips' raw answers and captures. It runs as a program of its own – beside the service or without it – and Windows asks once for administrator rights."
    }

    fn detailed_ticks(&self) -> &'static str {
        "In addition"
    }

    fn detailed_load(&self) -> &'static str {
        "Generate load"
    }

    fn detailed_load_risk(&self) -> &'static str {
        "The processor and the memory are fully loaded for part of the run: the computer gets warm, the fans get loud. The run then takes two minutes instead of one."
    }

    fn detailed_firmware(&self) -> &'static str {
        "Send firmware commands"
    }

    fn detailed_firmware_risk(&self) -> &'static str {
        "Asks the processor's SMU for its table, and an ASUS notebook that is not listed for its fans. In the worst case the computer hangs and has to be restarted."
    }

    fn detailed_registers(&self) -> &'static str {
        "Read extended registers"
    }

    fn detailed_registers_risk(&self) -> &'static str {
        "Reads the memory controller's registers that the service does not read. In the worst case the computer hangs."
    }

    fn detailed_button(&self) -> &'static str {
        "Create detailed report…"
    }

    fn detailed_running(&self) -> &'static str {
        "Report running…"
    }

    fn detailed_expect(&self, seconds: u32) -> &'static str {
        if seconds >= 120 {
            "First Windows asks for administrator rights, then the run measures for about two minutes."
        } else {
            "First Windows asks for administrator rights, then the run measures for about a minute."
        }
    }

    fn detailed_progress(&self, elapsed: f64, seconds: u32) -> String {
        let clock = shared::run_clock(elapsed);
        if elapsed <= f64::from(seconds) {
            format!("{clock} of about {}", shared::run_clock(f64::from(seconds)))
        } else {
            format!("{clock} – longer than expected. HardwareCockpit waits up to a minute more.")
        }
    }

    fn detailed_heading(&self) -> &'static str {
        "What the detailed report contains"
    }

    fn detailed_privacy(&self) -> &'static str {
        "The names of the account, the computer and the profile folder are replaced. Read the report through all the same before you pass it on – what is shown here is exactly what ends up in the file."
    }

    fn detailed_saved(&self) -> &'static str {
        "Detailed report saved."
    }

    fn detailed_not_saved(&self) -> &'static str {
        "Detailed report not saved."
    }

    fn detailed_failed(&self) -> &'static str {
        "The detailed report could not be created."
    }

    fn detailed_ready(&self) -> &'static str {
        "Detailed report ready."
    }

    fn detailed_ready_hint(&self) -> &'static str {
        "It is waiting to be read under Settings › Hardware report."
    }

    fn detailed_show(&self) -> &'static str {
        "Show"
    }

    fn detailed_problem(&self, code: &str, exit_code: Option<i64>, no_file: bool) -> String {
        match code {
            "declined" => "The request for administrator rights was declined – nothing ran.".to_owned(),
            "missing" => "The service's program that makes the run is missing beside the window. Reinstalling HardwareCockpit puts it back there.".to_owned(),
            "failed" => match exit_code {
                Some(0) if no_file => "The run ended but wrote no report: the service's program is older than the detailed report. A current installation brings it.".to_owned(),
                Some(code) if code == i64::from(hwcockpit_ipc::report_exit::MISPLACED) => "The run wrote no report: the HardwareCockpit folder in your account's temp folder leads somewhere else through a link, and HardwareCockpit does not write there with administrator rights. If your profile lies behind a link on purpose, the command line writes the report to a folder of your choice: hwcockpit-cli report --detailed <file>.".to_owned(),
                Some(code) => format!("The run ended with code {code} and without a report."),
                None => "Windows did not start the service's program.".to_owned(),
            },
            "timeout" => "The run did not finish in time. It goes on and leaves its report in your account's temp folder, under HardwareCockpit.".to_owned(),
            "busy" => "A detailed report is already running. HardwareCockpit makes only one at a time.".to_owned(),
            "write_failed" => WRITE_FAILED.to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn info_lede(&self) -> &'static str {
        "Fan control and hardware monitoring for Windows"
    }

    fn info_privacy(&self) -> &'static str {
        "HardwareCockpit sends nothing: no telemetry, no accounts, no connection to the internet."
    }

    fn info_verdict_good(&self) -> &'static str {
        "Everything fits together"
    }

    fn info_verdict_good_why(&self) -> &'static str {
        "Window, service and command line are the same build."
    }

    fn info_verdict_apart(&self) -> &'static str {
        "Not everything fits together"
    }

    fn info_verdict_unknown(&self) -> &'static str {
        "Not everything can be compared"
    }

    fn info_report_copy(&self) -> &'static str {
        "Copy for a bug report"
    }

    fn info_api(&self) -> &'static str {
        "Connection to the service"
    }

    fn info_api_lede(&self) -> &'static str {
        "The window and the command line talk to the service through this interface – and so can any other program on this computer. It cannot be reached from the network."
    }

    fn info_api_pipe(&self) -> &'static str {
        "Named pipe"
    }

    fn info_api_protocol(&self) -> &'static str {
        "Protocol version"
    }

    fn info_api_docs(&self) -> &'static str {
        "Protocol description"
    }

    fn info_api_held(&self) -> &'static str {
        "this window has it"
    }

    fn info_api_not_held(&self) -> &'static str {
        "this window does not have it"
    }

    fn info_api_on_request(&self) -> &'static str {
        "after the User Account Control prompt"
    }

    fn info_api_others_topic(&self) -> &'static str {
        "Other programs"
    }

    fn info_right_note(&self, right: Right) -> &'static str {
        match right {
            Right::Read => {
                "Read readings, status, configuration and log. Every account signed in at this computer has it."
            }
            Right::Operate => {
                "Switch profiles, assign curves to outputs, save the configuration, calibrate, hand the outputs to the BIOS. Administrator accounts have it, even without confirming the User Account Control prompt."
            }
            Right::Manage => {
                "Change the emergency rule and security settings, set the log level, restore backed-up versions. Only an administrator account that has confirmed the User Account Control prompt."
            }
            Right::Unknown => NOT_KNOWN,
        }
    }

    fn info_api_others(&self) -> &'static str {
        "Another program gets the rights of the account it runs under: it can read and, under an administrator account, also operate. It may deliver sensors of its own only once you allow it - the programs allowed are in the settings under “Programs with sensors of their own”."
    }

    fn info_window(&self) -> &'static str {
        "Window"
    }

    fn info_service(&self) -> &'static str {
        "Service"
    }

    fn info_protocol(&self) -> &'static str {
        "Protocol version"
    }

    fn info_apart(&self) -> &'static str {
        "The window and the service are different versions. That need not mean anything – what matters is the protocol version – but one half was updated here and the other was not."
    }

    fn info_commit(&self) -> &'static str {
        "Commit"
    }

    fn info_dirty(&self) -> &'static str {
        "Built from a working tree with uncommitted changes – this build cannot be recreated from the commit alone. Neither its commit nor its day names it, so it cannot be compared with any other build either."
    }

    fn info_no_commit(&self) -> &'static str {
        "No checkout at build time – this build does not say which version it is."
    }

    fn info_parts(&self) -> &'static str {
        "Components"
    }

    fn info_part(&self) -> &'static str {
        "Component"
    }

    fn info_version(&self) -> &'static str {
        "Version"
    }

    fn info_committed(&self) -> &'static str {
        "As of"
    }

    fn info_check(&self) -> &'static str {
        "Check"
    }

    fn info_cli(&self) -> &'static str {
        "Command line"
    }

    fn info_not_connected(&self) -> &'static str {
        "not connected"
    }

    fn info_compared(&self, compared: crate::builds::Compared) -> &'static str {
        use crate::builds::{Compared, Why};
        match compared {
            Compared::Same => "the same build as the window",
            Compared::Older => "older than the window",
            Compared::Newer => "newer than the window",
            Compared::Unknown(Why::SameDay | Why::Undated) => "a different build from the window",
            Compared::Unknown(_) => "cannot be compared",
        }
    }

    fn info_build_unsaid(&self) -> &'static str {
        "names no build"
    }

    fn info_cli_unsaid_why(&self) -> &'static str {
        "The command line beside this window did not name its build. That is so when it is missing, or when it dates from before it could."
    }

    fn info_window_dirty(&self) -> &'static str {
        "built from an edited working tree"
    }

    fn info_window_unnamed(&self) -> &'static str {
        "built without a checkout"
    }

    fn info_protocol_same(&self) -> &'static str {
        "window and service speak the same"
    }

    fn info_protocol_apart(&self) -> &'static str {
        "window and service speak different ones"
    }

    fn info_driver_row(&self) -> &'static str {
        "PawnIO driver"
    }

    fn info_driver_usable(&self) -> &'static str {
        "usable"
    }

    fn info_driver_unusable(&self) -> &'static str {
        "not reachable"
    }

    fn info_driver_lede(&self) -> &'static str {
        "HardwareCockpit brings no kernel driver of its own. Only PawnIO modules from official releases are loaded."
    }

    fn info_driver_none(&self) -> &'static str {
        "The service cannot reach the driver – so this page cannot say which modules were running."
    }

    fn info_library(&self) -> &'static str {
        "PawnIOLib"
    }

    fn info_module(&self, name: &str) -> String {
        format!("Module {name}")
    }

    fn info_schema(&self) -> &'static str {
        "Configuration schema"
    }

    fn info_embedded(&self) -> &'static str {
        "embedded, checked against the checksum recorded in the build"
    }

    fn info_replaced(&self) -> &'static str {
        "replaced by a file"
    }

    fn info_replaced_why(&self) -> &'static str {
        "A replacement has no recorded checksum it could be checked against – that is what makes it a replacement. The checksum beside it records which bytes went into the driver and is no verdict on them."
    }

    fn info_memory(&self) -> &'static str {
        "Memory"
    }

    fn info_memory_lede(&self) -> &'static str {
        "Memory is what a process holds in physical memory for itself alone right now – the figure Windows Task Manager shows under “Details” as “Memory (private working set)”."
    }

    fn info_memory_cli(&self) -> &'static str {
        "runs only when called"
    }

    fn info_memory_driver(&self) -> &'static str {
        "in the kernel"
    }

    fn info_memory_service_unsaid(&self) -> &'static str {
        "The service does not report how much memory it holds. That is so for a service older than this window, and for one whose Windows does not report the figure."
    }

    fn info_memory_why(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("unsupported") => {
                "This Windows does not report the figure. It came with the update of September 2023 for Windows 10 22H2 and Windows 11 22H2."
            }
            Some("refused") => "Windows refused the question about the process.",
            Some("gone") => "The process had ended before it could be asked.",
            _ => "Windows did not hand out the figure.",
        }
    }

    fn info_places(&self) -> &'static str {
        "Files"
    }

    fn info_places_why(&self) -> &'static str {
        "This window has no way into the file system. It shows the path and copies it."
    }

    fn info_config_file(&self) -> &'static str {
        "Configuration"
    }

    fn info_log_folder(&self) -> &'static str {
        "Log files"
    }

    fn info_ui_file(&self) -> &'static str {
        "Window settings"
    }

    fn info_docs(&self) -> &'static str {
        "Documentation"
    }

    fn info_docs_where(&self) -> &'static str {
        "The documentation is not part of the installation; it lives in HardwareCockpit's source code repository. The path applies there."
    }

    fn info_docs_online(&self) -> &'static str {
        "The documentation is not part of the installation; it lives in HardwareCockpit's repository on GitHub. A click on the address opens it in the browser."
    }

    fn info_windows(&self) -> &'static str {
        "Windows"
    }

    fn info_windows_version(&self) -> &'static str {
        "Version"
    }

    fn info_windows_firmware(&self) -> &'static str {
        "Firmware"
    }

    fn info_windows_secure_boot(&self) -> &'static str {
        "Secure Boot"
    }

    fn info_windows_integrity(&self) -> &'static str {
        "Memory integrity"
    }

    fn info_windows_blocklist(&self) -> &'static str {
        "Vulnerable driver blocklist"
    }

    fn info_windows_up(&self) -> &'static str {
        "Running for"
    }

    fn info_windows_copy(&self) -> &'static str {
        "Copy Windows details"
    }

    fn info_windows_none(&self) -> &'static str {
        "The service names no Windows – it is older than this."
    }

    fn windows_switch(&self, on: Option<bool>) -> &'static str {
        match on {
            None => "not said",
            Some(true) => "on",
            Some(false) => "off",
        }
    }

    fn windows_firmware(&self, code: &str) -> &'static str {
        match code {
            "uefi" => "UEFI",
            "bios" => "BIOS",
            _ => "unknown",
        }
    }

    fn windows_up(&self, seconds: u64) -> String {
        let days = seconds / 86_400;
        if days < 1 {
            return self.duration(seconds);
        }
        format!("{days} d {} h", (seconds % 86_400) / 3600)
    }

    fn info_licences(&self) -> &'static str {
        "Licences"
    }

    fn info_notice(&self) -> &'static str {
        "What HardwareCockpit can do to the hardware"
    }

    fn info_own_licence(&self) -> &'static str {
        "HardwareCockpit is licensed under the Mozilla Public License 2.0. The full text lies beside the program as LICENSE."
    }

    fn info_notices_lede(&self) -> &'static str {
        "Shipped, required or partly adopted – with what each of them is:"
    }

    fn info_packages(&self) -> &'static str {
        "Every Rust package whose code ends up in the program is listed with its full licence text in third-party.md beside the program. This list is generated at build time."
    }

    fn info_texts_local(&self) -> &'static str {
        "All licence texts are part of the installation. A link to the web would not fulfil them."
    }

    fn info_notices(&self) -> &'static [super::Notice] {
        &NOTICES
    }

    fn watched_title(&self) -> &'static str {
        "What the emergency rules watch"
    }

    fn watched_lede(&self) -> &'static str {
        "When one of these parts reaches the temperature given and stays there for ten seconds, every controlled fan runs at 100 %."
    }

    fn watched_entry(&self, at: &str) -> String {
        format!("emergency rule from {at}")
    }

    fn watched_with_processor(&self) -> &'static str {
        "through the processor’s emergency rule"
    }

    fn watched_no_reading(&self) -> &'static str {
        "no reading – no emergency rule watches it"
    }

    fn watched_no_rule(&self) -> &'static str {
        "no emergency rule – so HardwareCockpit takes over no fan"
    }

    fn watched_processor(&self) -> &'static str {
        "Processor"
    }

    fn watched_foot(&self) -> &'static str {
        "No emergency rule watches the voltage regulators, the chipset, the memory, the case or anything not listed here. A curve on such a sensor protects only as far as the curve itself goes."
    }

    // The first-run setup.

    fn setup_title(&self) -> &'static str {
        "First-run setup"
    }

    fn step_done(&self) -> &'static str {
        "completed"
    }

    fn step_current(&self) -> &'static str {
        "current step"
    }

    fn step_todo(&self) -> &'static str {
        "still open"
    }

    fn run_setup(&self) -> &'static str {
        "Start setup"
    }

    fn run_setup_why(&self) -> &'static str {
        "Run the first-run setup again."
    }

    fn back(&self) -> &'static str {
        "Back"
    }

    fn next(&self) -> &'static str {
        "Next"
    }

    fn setup_later(&self) -> &'static str {
        "Continue setup later"
    }

    fn notice_title(&self) -> &'static str {
        "Before you go on"
    }

    fn notice_paragraphs(&self) -> [&'static str; 4] {
        [
            "HardwareCockpit reads this machine's hardware and can drive fans and pumps. After installation it drives nothing: every fan stays with the BIOS until you assign it a curve.",
            "HardwareCockpit is an early development version. Many chips, cards and devices have not been checked on real hardware yet; the window marks them \"unchecked\". A wrong setting or a fault in the program can make a fan or a pump run too slowly or stop. Parts can get too hot and be damaged.",
            "HardwareCockpit hands the fans back to the BIOS when it stops, crashes or hangs. That is not a guarantee. Watch your temperatures while you try a new setting.",
            "HardwareCockpit is provided free of charge and without warranty (Mozilla Public License 2.0, sections 6 and 7), as far as the law allows.",
        ]
    }

    fn notice_understood(&self) -> &'static str {
        "Understood"
    }

    fn hardware_title(&self) -> &'static str {
        "This is what's in your computer"
    }

    fn hardware_lede(&self) -> &'static str {
        "HardwareCockpit has taken a look. Found means: the chip is known and HardwareCockpit knows how to talk to it. Everything else is read at most – only what is reliably recognised is written to."
    }

    fn hardware_foot(&self) -> &'static str {
        "Why so careful? HardwareCockpit never writes to a chip it does not reliably know. A wrongly written register can switch a fan off for good – and you only notice when it is too late."
    }

    fn setup_blocked(&self) -> &'static str {
        "Setup cannot go on from here yet: HardwareCockpit takes over no fan on this computer – not even to calibrate it."
    }

    fn found(&self) -> &'static str {
        "Found and usable"
    }

    fn found_read_only(&self) -> &'static str {
        "Found, read-only"
    }

    fn not_found(&self) -> &'static str {
        "Not found – and why"
    }

    fn nothing_missing(&self) -> &'static str {
        "Nothing that HardwareCockpit knows is missing."
    }

    fn driver_why(&self) -> &'static str {
        "The verified driver through which HardwareCockpit reaches the motherboard chip."
    }

    fn chip_read_write(&self) -> &'static str {
        "read and write"
    }

    fn chip_read_only(&self) -> &'static str {
        "read only"
    }

    fn simulator_why(&self) -> &'static str {
        "A simulated motherboard chip with one temperature sensor and one fan. It stands in for real hardware as long as none is detected – no real fan is controlled with it."
    }

    fn read_only_port_why(&self) -> &'static str {
        "This build may only read this output: writing has not yet been verified for its chip. It stays with the BIOS."
    }

    fn setup_calibrate_lede(&self) -> &'static str {
        "HardwareCockpit runs every output down once from 100 % to a standstill and back up. On the way it learns at what percentage a fan starts, when it stops again and which speed belongs to which duty – the response curve. Without it HardwareCockpit would have to guess, and it does not guess."
    }

    fn setup_loud(&self) -> &'static str {
        "The fans spin up audibly one after another and stop in between. This takes a few minutes per output."
    }

    fn calibrate_safe(&self) -> &'static str {
        "You can cancel at any time. The fan then goes straight back to its previous control – nothing is left in a half-finished state."
    }

    fn stop_measuring(&self) -> &'static str {
        "Cancel measurement"
    }

    fn no_tachometer(&self) -> &'static str {
        "The service reports no speed sensor. Without a tachometer signal nothing can be measured."
    }

    fn port(&self) -> &'static str {
        "Output"
    }

    fn role(&self) -> &'static str {
        "Role"
    }

    fn measured_by(&self) -> &'static str {
        "Measured by"
    }

    fn starts_from(&self) -> &'static str {
        "Starts at"
    }

    fn stops_from(&self) -> &'static str {
        "Stops at"
    }

    fn characteristic(&self) -> &'static str {
        "Response curve"
    }

    fn port_waiting(&self) -> &'static str {
        "waiting"
    }

    fn port_measuring(&self) -> &'static str {
        "being calibrated"
    }

    fn port_measured(&self) -> &'static str {
        "calibrated"
    }

    fn port_skipped(&self) -> &'static str {
        "skipped"
    }

    fn port_failed(&self) -> &'static str {
        "no result"
    }

    fn port_pump(&self) -> &'static str {
        "Pump, not calibrated"
    }

    fn port_card(&self) -> &'static str {
        "with the card, not calibrated"
    }

    fn choose_tachometer(&self) -> &'static str {
        "Choose speed sensor…"
    }

    fn paired(&self) -> &'static str {
        "paired"
    }

    fn suggested(&self) -> &'static str {
        "suggested by the chip"
    }

    fn suggested_by_device(&self) -> &'static str {
        "suggested by the device"
    }

    fn identified(&self) -> &'static str {
        "identified"
    }

    fn measure_again(&self) -> &'static str {
        "Measure again"
    }

    fn include(&self) -> &'static str {
        "Calibrate after all"
    }

    fn include_pump(&self) -> &'static str {
        "Control after all"
    }

    fn skip(&self) -> &'static str {
        "Skip"
    }

    fn calibration_starting(&self) -> &'static str {
        "Starting…"
    }

    fn failed_why(&self) -> &'static str {
        "Measure again or skip – until then you cannot go on."
    }

    fn no_tachometer_chosen(&self) -> &'static str {
        "No speed sensor chosen – without one this output cannot be calibrated."
    }

    fn pump_ruled_out_why(&self) -> &'static str {
        "The answer is saved with this output. If there is a pump there after all, give it the role “Pump” – then it is never calibrated and never runs at 0 %."
    }

    fn pump_ruled_out_confirm(&self) -> &'static str {
        "No pump here – measure"
    }

    fn needs_manage_no_pump(&self) -> &'static str {
        "Saying that no pump hangs here needs the right “Manage”: Windows asks once for administrator rights."
    }

    fn needs_manage_pump_role(&self) -> &'static str {
        "Taking the role “Pump” off needs the right “Manage”: Windows asks once for administrator rights, and the role is taken off at once."
    }

    fn role_why(&self) -> &'static str {
        "The role decides which curve a fan follows: CPU coolers and radiators go by the processor, case fans by the air in the case. Front, rear, top and side are all the same to the control – case. Without a role a fan follows the CPU curve. A pump is not calibrated and runs fixed at 100 %, unless you allow it in step 3 to follow the temperature."
    }

    fn which_fan(&self) -> &'static str {
        "Which fan is spinning right now?"
    }

    fn fan_name(&self) -> &'static str {
        "Name"
    }

    fn fan_name_suggestions(&self) -> [&'static str; 6] {
        [
            "CPU cooler",
            "Rear fan",
            "Case front",
            "Case top",
            "Radiator",
            "Side panel",
        ]
    }

    fn names_later(&self) -> &'static str {
        "Names can be changed at any time later."
    }

    fn spin_again(&self) -> &'static str {
        "Spin up once more"
    }

    fn spin_again_why(&self) -> &'static str {
        "Spins this fan up briefly once more so that you can hear which one it is – and checks which speed sensor it is on."
    }

    fn calibration_plot(&self) -> &'static str {
        "Speed over duty"
    }

    fn measure_all(&self) -> &'static str {
        "Calibrate fans"
    }

    fn step2_hint(&self) -> &'static str {
        "“Next” becomes available as soon as every output is calibrated or skipped; a pump counts without a measurement. The calibrated outputs and the pumps are controlled."
    }

    fn skipped_why(&self) -> &'static str {
        "Skipped outputs stay with the BIOS – HardwareCockpit does not control them."
    }

    fn preset_title(&self) -> &'static str {
        "How should your computer sound?"
    }

    fn preset_lede(&self) -> &'static str {
        "A preset is a ready-made set of curves for all fans – the rule for which temperature triggers which duty. It is only the starting point: you can set every single fan differently afterwards."
    }

    fn recommended_tag(&self) -> &'static str {
        "recommended"
    }

    fn no_temperature(&self) -> &'static str {
        "The service reports no temperature sensor. Without one no curve can control anything."
    }

    fn preset_follows(&self) -> &'static str {
        "Follows"
    }

    fn preset_follows_why(&self) -> &'static str {
        "The temperature that CPU coolers, radiators, fans without a role and a pump allowed to follow the temperature are controlled by. A processor sensor is suggested if there is one – you can change that here and later per curve."
    }

    fn case_follows(&self) -> &'static str {
        "Case fans follow"
    }

    fn case_follows_why(&self) -> &'static str {
        "The temperature of the air in the case. The motherboard's system sensor is suggested if the chip names one that way – otherwise the same sensor as for the CPU."
    }

    fn pump_curve(&self) -> &'static str {
        "Control pump by temperature"
    }

    fn pump_curve_why(&self) -> &'static str {
        "Unticked, the pump runs fixed at 100 % in every preset. Ticked, it follows the temperature for CPU and radiator and never runs below 60 %. Whether 60 % is enough for your pump is in its data sheet – only tick this if you know."
    }

    fn preset_floor(&self) -> &'static str {
        "Every preset's lowest level is 20 %, and calibrated fans stay above their start point. Only a fan you let stand still on its card stops – below the stop its calibration measured."
    }

    fn preset_profiles(&self) -> &'static str {
        "All three are created as profiles; the chosen one is active. The other two stay for later."
    }

    fn preset_fall_shared(&self) -> &'static str {
        "The fall belongs to the output and applies in all three profiles."
    }

    fn without_preset(&self) -> &'static str {
        "Start without a preset"
    }

    fn without_preset_why(&self) -> &'static str {
        "Without a preset HardwareCockpit controls nothing, and the setup comes back at the next start."
    }

    fn preset_apply(&self) -> &'static str {
        "Apply and continue"
    }

    fn done_title(&self) -> &'static str {
        "Done – HardwareCockpit is in control from now on"
    }

    fn done_title_held(&self) -> &'static str {
        "Saved – not controlling yet"
    }

    fn done_title_waiting(&self) -> &'static str {
        "Saved – the service is taking over"
    }

    fn done_lede(&self) -> &'static str {
        "Your fans now follow the curves that came out of the calibration and the preset. None of it is final."
    }

    fn done_lede_held(&self) -> &'static str {
        "The curves and profiles are saved. HardwareCockpit may take over the fans only once its safeguards are in place – until then they stay with the BIOS."
    }

    fn done_lede_waiting(&self) -> &'static str {
        "The curves from the calibration and the preset are saved. As soon as the service reports that it controls by them, this page says so. None of it is final."
    }

    fn set_up(&self) -> &'static str {
        "This is now set up"
    }

    fn card_port_kept(&self) -> &'static str {
        "The card controls these fans itself – they need no calibration."
    }

    fn pumps_run_why(&self) -> &'static str {
        "Not calibrated, and never at a standstill – the service holds to that, whatever a curve says. It can be set differently per profile in the Overview."
    }

    fn calibrated_fans_why(&self) -> &'static str {
        "They never run below their start point – where they reliably start from a standstill. A fan you let stand still on its card stops below its measured stop instead."
    }

    fn handback_title(&self) -> &'static str {
        "The hand-back to the BIOS is ready"
    }

    fn handback_why(&self) -> &'static str {
        "If the service stops or crashes, the BIOS gets the fans back. No output is left at a value that nobody controls any more."
    }

    fn keep_it(&self) -> &'static str {
        "To keep it that way"
    }

    fn autostart_where(&self) -> &'static str {
        "You set autostart under Settings or in the menu of the HardwareCockpit icon next to the clock. Closing the window does not quit HardwareCockpit – the program keeps running in the notification area and shows the warmest temperature there."
    }

    fn setup_again(&self) -> &'static str {
        "Run setup again"
    }

    fn next_stop(&self) -> &'static str {
        "Next stop: the Overview."
    }

    fn finish(&self) -> &'static str {
        "Finish"
    }

    fn setup_step_of(&self, step: u8, total: u8) -> String {
        format!("First-run setup, step {step} of {total}")
    }

    fn device_offers(&self, sensors: usize, controls: usize) -> String {
        let s = if sensors == 1 {
            "1 sensor".to_owned()
        } else {
            format!("{sensors} sensors")
        };
        let c = if controls == 1 {
            "1 output".to_owned()
        } else {
            format!("{controls} outputs")
        };
        format!("{s}, {c}")
    }

    fn found_totals(&self, sensors: usize, controls: usize) -> String {
        format!("Found: {}.", self.device_offers(sensors, controls))
    }

    fn port_of(&self, index: usize, total: usize) -> String {
        format!("Output {index} of {total}")
    }

    fn measuring_at(&self, duty: f64, rpm: Option<f64>) -> String {
        let speed = rpm.map_or_else(|| "–".to_owned(), |rpm| format!("{} rpm", rpm.round()));
        format!("Measuring at {duty:.0} % · {speed}")
    }

    fn which_fan_why(&self, port: &str, turning: bool) -> String {
        let when = if turning {
            format!("{port} is running right now.")
        } else {
            format!("{port} was running just now.")
        };
        format!(
            "{when} The chip does not know where this fan sits in the case – but you can hear it. Give it a name, and later it will be called what you know it as."
        )
    }

    fn preset_character(&self, preset: &str) -> &'static str {
        match preset {
            "leise" => "Fans start lazily and slow down gradually – no up and down.",
            "ausgewogen" => {
                "Reacts quickly to load peaks and stays quiet when idle. A good starting point if you do not want to decide."
            }
            "leistung" => {
                "Follows the temperature at once – clearly audible under load. Useful for overclocking or long video exports."
            }
            _ => "",
        }
    }

    fn preset_facts(
        &self,
        low: [f64; 2],
        highest: f64,
        hysteresis: f64,
        fall: Option<f64>,
    ) -> [String; 4] {
        [
            format!(
                "Up to {} at most {} %",
                self.locale.temperature(low[0], Places::to(2)),
                shared::decimal(&self.locale, low[1])
            ),
            format!(
                "Full duty from {}",
                self.locale.temperature(highest, Places::to(2))
            ),
            format!(
                "Hysteresis {}",
                self.locale.temperature_delta(hysteresis, Places::to(2))
            ),
            fall.map_or_else(
                || format!("{} without a limit", self.control_fall()),
                |fall| {
                    format!(
                        "{} from 100 to 0 % in {} s",
                        self.control_fall(),
                        shared::decimal(&self.locale, fall)
                    )
                },
            ),
        ]
    }

    fn preset_cards_show(&self, shown: &str, others: &[&str]) -> String {
        let rest: Vec<&str> = others.iter().map(|role| self.role_name(role)).collect();
        let verb = if rest.len() == 1 {
            "gets its own"
        } else {
            "get their own"
        };
        format!(
            "The cards show the curve for {}. {} {verb}, from the same preset.",
            self.role_name(shown),
            listed(&rest)
        )
    }

    fn preset_follows_beside_case(&self, roles: &[&str]) -> String {
        let named: Vec<&str> = roles
            .iter()
            .filter(|role| **role != "case")
            .map(|role| self.role_name(role))
            .collect();
        if let [one] = named.as_slice() {
            format!("{one} follows")
        } else {
            format!("{} follow", listed(&named))
        }
    }

    fn done_holding(&self, said: &str) -> String {
        format!("The service reports: {said}.")
    }

    fn regulated_ports(&self, regulated: usize, total: usize) -> String {
        if total == 1 {
            format!("{regulated} of {total} output controlled")
        } else {
            format!("{regulated} of {total} outputs controlled")
        }
    }

    fn curves_created(&self, roles: &[&str], leading: &str, case_sensor: &str) -> String {
        if roles.len() <= 1 {
            let sensor = if roles.first() == Some(&"case") {
                case_sensor
            } else {
                leading
            };
            return format!(
                "Three curves created, one each for “Quiet”, “Balanced” and “Performance”. All of them follow {sensor}."
            );
        }
        let names: Vec<&str> = roles.iter().map(|role| self.role_name(role)).collect();
        let head = format!(
            "{} curves created, one per preset for each of {}.",
            roles.len() * 3,
            listed(&names)
        );
        let by_leading: Vec<&str> = roles
            .iter()
            .filter(|role| **role != "case")
            .map(|role| self.role_name(role))
            .collect();
        if !roles.contains(&"case") {
            return format!("{head} All of them follow {leading}.");
        }
        format!(
            "{head} Those for {} follow {leading}, those for Case follow {case_sensor}.",
            listed(&by_leading)
        )
    }

    fn pumps_run(&self, count: usize, curve: bool) -> String {
        match (curve, count == 1) {
            (true, true) => "The pump follows the temperature, never below 60 %".to_owned(),
            (true, false) => format!("{count} pumps follow the temperature, never below 60 %"),
            (false, true) => "The pump runs fixed at 100 %".to_owned(),
            (false, false) => format!("{count} pumps run fixed at 100 %"),
        }
    }

    fn profile_active(&self, name: &str) -> String {
        format!("Profile “{name}” is active")
    }

    fn calibrated_fans(&self, count: usize) -> String {
        if count == 1 {
            format!("{count} fan calibrated")
        } else {
            format!("{count} fans calibrated")
        }
    }

    fn pass_down(&self) -> &'static str {
        "down"
    }

    fn pass_up(&self) -> &'static str {
        "up"
    }

    fn measured_table(&self) -> &'static str {
        "Measured points as a table"
    }

    fn output_duty(&self) -> &'static str {
        "Duty"
    }

    fn setup_steps(&self) -> [&'static str; 4] {
        ["Detect hardware", "Calibrate fans", "Choose preset", "Done"]
    }

    fn release_all_why_palette(&self) -> &'static str {
        "Without asking: the BIOS controls every output at once, until you resume control."
    }

    fn released_all(&self) -> &'static str {
        "Every output handed to the BIOS."
    }

    fn released_all_why(&self) -> &'static str {
        "HardwareCockpit keeps measuring and controls nothing until you resume control – or until the service restarts."
    }

    fn release_not_done(&self) -> &'static str {
        "Not handed to the BIOS."
    }

    fn service_stop_why_palette(&self) -> &'static str {
        "Asks first. After that the BIOS controls all fans, and HardwareCockpit watches nothing until the service is started again."
    }

    fn service_stop_title(&self) -> &'static str {
        "Stop the service?"
    }

    fn service_stop_what(&self) -> &'static str {
        "All fans go back to the BIOS at once. HardwareCockpit then controls nothing and watches nothing: no emergency rule, no alarms, no readings."
    }

    fn service_stop_what_measuring(&self) -> &'static str {
        "HardwareCockpit then watches nothing: no emergency rule, no alarms, no readings. On this computer the BIOS controls the fans anyway; nothing changes for them."
    }

    fn service_stop_until(&self) -> String {
        format!(
            "It stays that way until the service is started again. This window then offers “{}” for that.",
            self.service_start()
        )
    }

    fn service_stop_not_release(&self) -> String {
        format!(
            "If only the fans are to go to the BIOS, use “{}” on the “{}” page instead: the service keeps running and keeps measuring.",
            self.release_all(),
            self.control()
        )
    }

    fn service_stop_do(&self) -> &'static str {
        "Stop service"
    }

    fn service_stop_parting(&self) -> &'static str {
        "Service stopped – disconnecting…"
    }

    fn service_stop_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Nothing was stopped."),
            "timeout" => "The command line did not finish in time. This window shows by itself whether the service has stopped: it then loses the connection.".to_owned(),
            "cli_missing" => format!("The service was not stopped. {CLI_MISSING}"),
            "elevated_failed" | "unreachable" => "The service could not be stopped. This window cannot see why. As long as it is connected, the service is still running; it can also be stopped in Windows Services.".to_owned(),
            "internal_error" => "Stopping failed inside this program itself, not at the service (internal error). The service can also be stopped in Windows Services.".to_owned(),
            other => format!("Stopping failed. {}", self.unknown_reason(other)),
        }
    }

    fn service_stop_still_connected(&self) -> &'static str {
        "Windows reports the service as stopped, but this window is still connected. Whatever answers it is then not running as a Windows service – in a console, say – and was not stopped."
    }

    fn service_restart_title(&self) -> &'static str {
        "Restart the service?"
    }

    fn service_restart_what(&self) -> &'static str {
        "The service is stopped and started again straight away. For the moment in between the BIOS controls all fans, and HardwareCockpit neither controls nor watches."
    }

    fn service_restart_what_measuring(&self) -> &'static str {
        "The service is stopped and started again straight away. For the moment in between HardwareCockpit watches nothing: no emergency rule, no alarms, no readings. On this computer the BIOS controls the fans anyway."
    }

    fn service_restart_after(&self) -> &'static str {
        "Afterwards it controls by the active profile again – even if everything had been handed to the BIOS before. This window reconnects by itself."
    }

    fn service_restart_after_measuring(&self) -> &'static str {
        "Afterwards it measures and watches again. This window reconnects by itself."
    }

    fn service_restart_do(&self) -> &'static str {
        "Restart service"
    }

    fn service_restart_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Nothing was restarted."),
            "timeout" => "The command line did not finish in time. The “Service” page shows whether the service is running: it keeps asking Windows.".to_owned(),
            "cli_missing" => format!("The service was not restarted. {CLI_MISSING}"),
            "service_held" => format!("The service was stopped, but ended again at once after the start: {SERVICE_HELD}"),
            "elevated_failed" | "unreachable" => "Restarting failed. This window cannot see why – the service may also have been stopped and then failed to start again. The “Service” page shows whether it is running.".to_owned(),
            "internal_error" => "Restarting failed inside this program itself, not at the service (internal error). The service can also be restarted in Windows Services.".to_owned(),
            other => format!("Restarting failed. {}", self.unknown_reason(other)),
        }
    }

    fn service_disable_title(&self) -> &'static str {
        "Set the start type to “Disabled”?"
    }

    fn service_disable_what(&self) -> &'static str {
        "A disabled service no longer starts – neither with Windows nor through “Start service” in this window: Windows refuses to start a disabled service."
    }

    fn service_disable_runs_on(&self) -> &'static str {
        "A service that is running right now keeps running all the same, until it is stopped or Windows restarts. Only then does it stay off."
    }

    fn service_disable_back(&self) -> &'static str {
        "The way back is on the “Service” page: set the start type to “Automatic” or “Manual” again."
    }

    fn service_disable_do(&self) -> &'static str {
        "Disable"
    }

    fn program_asks_title(&self) -> &'static str {
        "A program wants to deliver sensors"
    }

    fn program_asks(&self, name: &str, account: &str, sensors: &[String]) -> String {
        let count = if sensors.len() == 1 {
            "one sensor".to_owned()
        } else {
            format!("{} sensors", sensors.len())
        };
        format!(
            "The program “{name}” (account {account}) wants to deliver {count}: {}. Allow it?",
            sensors.join(", ")
        )
    }

    fn program_asks_what(&self) -> &'static str {
        "Curves can follow its values, the emergency rule never. This can be taken back at any time in the settings, under “Programs with sensors of their own”."
    }

    fn calibrate_title(&self) -> &'static str {
        "Calibrate fan"
    }

    fn calibrate_what(&self) -> &'static str {
        "HardwareCockpit runs this output down once from 100 % to a standstill and back up. On the way it learns at what percentage the fan starts, when it stops and which speed belongs to which duty – the response curve. Only with it can a curve control this fan by speed. The control takes on the measured start and stop; a value that applied before is replaced."
    }

    fn calibrate_loud(&self) -> &'static str {
        "The fan spins up audibly and stops in between. This takes a few minutes."
    }

    fn calibration_done(&self) -> &'static str {
        "Done and saved."
    }

    fn calibration_done_why(&self) -> &'static str {
        "Curves can now control this fan by speed. The sensor it was measured by is now paired with it, and the measured start and stop apply to the control."
    }

    fn calibration_handed_back(&self) -> &'static str {
        "The fan is back on its previous control. Nothing was saved."
    }

    fn calibration_lost_elsewhere(&self) -> &'static str {
        "The connection to the service broke off. Whether the measurement is still running can no longer be seen from here."
    }

    fn calibration_lost_mine(&self) -> &'static str {
        "The connection to the service broke off. That ends the measurement as well, and the service hands the fan back."
    }

    fn cancel_measuring(&self) -> &'static str {
        "Cancel"
    }

    fn result_start(&self) -> &'static str {
        "Starts from standstill at"
    }

    fn result_stop(&self) -> &'static str {
        "Stops at"
    }

    fn result_speeds(&self) -> &'static str {
        "Speed"
    }

    fn result_points(&self) -> &'static str {
        "Measured points"
    }

    fn running_elsewhere(&self) -> &'static str {
        "This measurement was started elsewhere – from the command line, for instance. You can still cancel it."
    }

    fn start_measuring(&self) -> &'static str {
        "Start measurement"
    }

    fn tachometer_why(&self) -> &'static str {
        "The sensor that measures the speed of exactly this fan. A wrong sensor would give the response curve of another fan."
    }

    fn previous_calibration(&self, start: f64, stop: f64, rpm_min: u32, rpm_max: u32) -> String {
        format!(
            "Last calibrated: starts at {start:.0} %, stops at {stop:.0} %, {rpm_min}–{rpm_max} rpm. A new measurement replaces this."
        )
    }

    fn measured_points(&self, count: usize) -> String {
        if count == 1 {
            format!("{count} measured point")
        } else {
            format!("{count} measured points")
        }
    }

    fn pass_head(&self) -> &'static str {
        "Direction"
    }

    fn speed_head(&self) -> &'static str {
        "Speed"
    }

    fn starts_at(&self) -> &'static str {
        "starts"
    }

    fn stops_at(&self) -> &'static str {
        "stops"
    }

    fn proof_what(&self) -> &'static str {
        "HardwareCockpit takes this output over once, drives the fan well away from where the board has it, and hands it back to the board."
    }

    fn proof_what_device(&self) -> &'static str {
        "HardwareCockpit takes this output over once, drives the fan well away from where the device has it, and hands it back to the device."
    }

    fn proof_loud(&self) -> &'static str {
        "The fan will sound noticeably different for about a minute. The emergency rule stays in force throughout."
    }

    fn proof_tachometer_why(&self) -> &'static str {
        "The sensor that measures this very fan's speed. It is what shows whether the fan follows the output."
    }

    fn start_proof(&self) -> &'static str {
        "Start proof run"
    }

    fn proof_elsewhere(&self) -> &'static str {
        "This proof run was started elsewhere – from the command line, for instance. You can still cancel it."
    }

    fn proof_failed(&self) -> &'static str {
        "Proof not passed."
    }

    fn proof_handed_back(&self) -> &'static str {
        "The output has been handed back to the board."
    }

    fn proof_handed_back_device(&self) -> &'static str {
        "The output has been handed back to the device."
    }

    fn proof_lost_elsewhere(&self) -> &'static str {
        "The connection to the service has dropped. Whether the proof run goes on can no longer be seen from here."
    }

    fn proof_lost_mine(&self) -> &'static str {
        "The connection to the service has dropped. That ends the proof run too, and the service hands the output back to the board."
    }

    fn proof_lost_mine_device(&self) -> &'static str {
        "The connection to the service has dropped. That ends the proof run too, and the service hands the output back to the device."
    }

    fn proof_passed(&self) -> &'static str {
        "Proof passed."
    }

    fn proof_passed_everybody(&self) -> &'static str {
        "With this record the family loses the mark for everyone in the next release."
    }

    fn proof_passed_this_device(&self) -> &'static str {
        "The proof holds for this one device on this computer – a second one of the same model is proven on its own."
    }

    fn proof_passed_this_model(&self) -> &'static str {
        "On this computer, the proof holds for every card of this model."
    }

    fn proof_passed_why(&self) -> &'static str {
        "On this computer, writing to this chip is proven now: no mark “Chip unchecked”, and its outputs are controlled without a calibration."
    }

    fn proof_passed_why_device(&self) -> &'static str {
        "On this computer, writing to this device is proven now: no mark “Device unchecked”, and HardwareCockpit controls its outputs as the profile asks."
    }

    fn proof_save(&self) -> &'static str {
        "Save record"
    }

    fn proof_saved(&self) -> &'static str {
        "Record saved."
    }

    fn proof_save_failed(&self) -> &'static str {
        "The record could not be saved."
    }

    fn proof_chip(&self, model: &str) -> String {
        format!("Chip {model}")
    }

    fn proof_device(&self, name: &str) -> String {
        format!("Device {name}")
    }

    fn proof_now(&self, duty: Option<f64>, rpm: Option<f64>) -> String {
        let speed = format!("{} rpm", self.reading(rpm, "speed"));
        match duty {
            None => format!("Speed {speed}"),
            Some(duty) => format!("At {duty:.0} % · speed {speed}"),
        }
    }

    fn proof_part(&self, part: &str, id: Option<&str>) -> String {
        if shared::of_a_device(id) {
            match part {
                "before" => {
                    return "The device controls the output – HardwareCockpit watches.".to_owned();
                }
                // ADR-0254, as the German says it.
                "handing_back" => {
                    return "Handed back – the device gets back what it held before (a channel of the Arctic fan controller that stood below 50 %: 50 %).".to_owned();
                }
                "returning" => {
                    return "The device controls it again – the speed has to return.".to_owned();
                }
                _ => {}
            }
        }
        match part {
            "before" => "The board controls the output – HardwareCockpit watches.".to_owned(),
            "driven" => "Taken over and driven – the speed has to follow clearly.".to_owned(),
            "handing_back" => "Handed back – every saved byte is being checked.".to_owned(),
            "returning" => "The board controls it again – the speed has to return.".to_owned(),
            other => self.unknown_word(other),
        }
    }

    fn proof_passed_figures(
        &self,
        before: f64,
        driven: f64,
        after: f64,
        id: Option<&str>,
    ) -> String {
        let (before, driven, after) = (
            self.reading(Some(before), "speed"),
            self.reading(Some(driven), "speed"),
            self.reading(Some(after), "speed"),
        );
        if shared::of_a_device(id) {
            format!("{before} → {driven} rpm, handed back to the device, back at {after} rpm.")
        } else {
            format!("{before} → {driven} rpm, every byte back, back at {after} rpm.")
        }
    }

    fn proof_problem(&self, code: Option<&str>, id: Option<&str>) -> String {
        if shared::of_a_device(id) {
            match code {
                Some("did_not_move") => return "The speed did not clearly follow the output, or went the wrong way. The device stays unchecked.".to_owned(),
                Some("not_as_found") => return "After the hand-back, the device did not hold again what it held before (a channel of the Arctic fan controller that stood below 50 %: 50 %). The device stays unchecked – the record helps the project.".to_owned(),
                Some("did_not_return") => return "After the hand-back the speed did not return – the device apparently did not take the output back. The device stays unchecked.".to_owned(),
                _ => {}
            }
        }
        match code {
            Some("did_not_move") => "The speed did not clearly follow the output, or went the wrong way. The chip stays unchecked.".to_owned(),
            Some("not_as_found") => "After the hand-back, not every saved byte was back in its register. The chip stays unchecked – the record helps the project.".to_owned(),
            Some("did_not_return") => "After the hand-back the speed did not return – the board apparently did not take the output back. The chip stays unchecked.".to_owned(),
            Some("not_stored") => "Passed, but the proof could not be stored – the mark stays.".to_owned(),
            other => self.calibration_problem(other),
        }
    }

    fn proof_refused(
        &self,
        code: &str,
        data: Option<&serde_json::Value>,
        id: Option<&str>,
    ) -> String {
        if code == "unauthorized" {
            // The right to manage, where the service asked for it for a
            // first run (ADR-0262); the right to operate otherwise.
            let manage = data
                .and_then(|data| data.get("required"))
                .and_then(serde_json::Value::as_str)
                == Some("manage");
            return if manage {
                self.needs_manage_proof()
            } else {
                self.needs_operate_proof()
            }
            .to_owned();
        }
        let reason = if code == "unsupported" {
            data.and_then(|data| data.get("reason"))
                .and_then(serde_json::Value::as_str)
        } else {
            None
        };
        if shared::of_a_device(id) {
            match reason {
                Some("driven") => {
                    return format!(
                        "A profile is controlling this output right now. The proof run watches the device take it back – set it to “{}” in the profile first.",
                        self.mode_auto(id.unwrap_or_default())
                    );
                }
                Some("pump_runs_high") => return "A pump is only ever driven upwards, and this one is already running high. Prove the device on another output.".to_owned(),
                _ => {}
            }
        }
        match reason {
            Some("no_chip") => "This output belongs to no mainboard chip – what is proven is a chip.".to_owned(),
            Some("driven") => "A profile is controlling this output right now. The proof run watches the board take it back – set it to BIOS in the profile first.".to_owned(),
            Some("foreign") => "Another program is writing to this output right now – nothing can be proven like that.".to_owned(),
            Some("pump_runs_high") => "A pump is only ever driven upwards, and this one is already running high. Prove the chip on another output.".to_owned(),
            Some("not_ready") => "The service does not have its readings together yet – try again in a moment.".to_owned(),
            _ => self.identify_refusal(code, data),
        }
    }

    fn needs_manage_proof(&self) -> &'static str {
        "A first proof needs the right “Manage”: Windows asks once for administrator rights."
    }

    fn proof_elevated_refusal(&self, code: &str, id: Option<&str>) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Nothing was started."),
            "unauthorized" => "Even with administrator rights the service did not allow the proof run – nothing was started.".to_owned(),
            "elevated_failed" | "invalid_params" => "The proof run could not be started even with administrator rights. “hwcockpit prove” gives the reason in a Command Prompt run as administrator.".to_owned(),
            "timeout" => "The command line did not finish in time. This dialog shows whether the proof run is under way as soon as the service reports it.".to_owned(),
            _ => elevated_refusal(code, "hwcockpit prove", "the proof run", self.proof_refused(code, None, id)),
        }
    }

    fn calibrate_control(&self, name: &str) -> String {
        format!("Calibrate {name}…")
    }

    fn calibrate_why_palette(&self) -> &'static str {
        "Opens the calibration dialog – only there does anything turn."
    }

    fn palette_pump(&self) -> &'static str {
        "Pump"
    }

    fn activate(&self) -> &'static str {
        "Activate"
    }

    fn already_running(&self) -> &'static str {
        "running already"
    }

    fn activate_after_apply(&self) -> &'static str {
        "Apply or discard the open changes first – activating stores the configuration anew."
    }

    fn profile_rename(&self) -> &'static str {
        "Rename"
    }

    fn profile_copy_as_new(&self) -> &'static str {
        "Copy as new profile …"
    }

    fn profile_delete_ask(&self) -> &'static str {
        "Delete …"
    }

    fn delete_running(&self) -> &'static str {
        "running – activate another profile first"
    }

    fn delete_last(&self) -> &'static str {
        "The last profile stays: without a profile the service controls nothing."
    }

    fn profiles_full(&self) -> &'static str {
        "The service takes no more than 32 profiles."
    }

    fn profile_name_refused(&self, code: &str) -> &'static str {
        match code {
            "empty" => "Please enter a name.",
            "too_long" => "At most 64 characters.",
            _ => "A profile already has this name.",
        }
    }

    fn new_profile(&self) -> &'static str {
        "New profile"
    }

    fn profile_starts_as(&self) -> &'static str {
        "Starts as"
    }

    fn profile_copy_of(&self) -> &'static str {
        "Copy of"
    }

    fn profile_empty(&self) -> &'static str {
        "empty – every output with the BIOS"
    }

    fn create_profile(&self) -> &'static str {
        "Create"
    }

    fn profile_offered(&self, name: &str, running: bool) -> String {
        if running {
            format!("{name} (running)")
        } else {
            name.to_owned()
        }
    }

    fn delete_profile_question(&self, profile: &str) -> String {
        format!("Delete profile “{profile}”?")
    }

    fn profile_delete_body(&self, curves: &[&str]) -> String {
        let going = match curves {
            [] => "It has no curve of its own.".to_owned(),
            [one] => format!("Its curve “{one}” is deleted with it."),
            many => {
                let quoted: Vec<String> = many.iter().map(|name| format!("“{name}”")).collect();
                let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
                format!(
                    "Its {} curves are deleted with it: {}.",
                    many.len(),
                    listed(&quoted)
                )
            }
        };
        format!(
            "{going} Ctrl+Z or “Discard” bring everything back; nothing is stored before “Apply”."
        )
    }

    fn profile_delete(&self) -> &'static str {
        "Delete"
    }

    fn new_curve(&self) -> &'static str {
        "New curve"
    }

    fn template_name<'a>(&self, template: &'a str) -> &'a str {
        if template == "empty" {
            "Empty"
        } else {
            self.preset_name(template)
        }
    }

    fn template_hint(&self, template: &str, kelvin: f64) -> String {
        let hold = format!(
            "{} hysteresis",
            self.locale.temperature_delta(kelvin, Places::to(2))
        );
        match template {
            "leise" => format!("Spins up late and gently – {hold}."),
            "ausgewogen" => format!("The middle way between quiet and cooling – {hold}."),
            "leistung" => format!("Cools early and hard – {hold}."),
            _ => format!("Three points to shape yourself – {hold}."),
        }
    }

    fn other_kinds(&self) -> &'static str {
        "Other kinds"
    }

    fn copy_from_profile(&self) -> &'static str {
        "Copy from another profile …"
    }

    fn curve_rename(&self) -> &'static str {
        "Rename"
    }

    fn duplicate_curve(&self) -> &'static str {
        "Duplicate"
    }

    fn copy_to_profile(&self) -> &'static str {
        "Copy to another profile …"
    }

    fn curve_delete_ask(&self) -> &'static str {
        "Delete …"
    }

    fn curve_in_mix(&self, mixes: &[&str]) -> String {
        let quoted: Vec<String> = mixes.iter().map(|name| format!("“{name}”")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        format!("Take it out of the combination {} first", listed(&quoted))
    }

    fn no_other_profile(&self) -> &'static str {
        "There is no other profile."
    }

    fn copy_of(&self, name: &str) -> String {
        format!("Copy of {name}")
    }

    fn delete_curve_question(&self, curve: &str) -> String {
        format!("Delete curve “{curve}”?")
    }

    fn delete_curve_body(&self, fans: &[&str], keeper: &str) -> String {
        let going = match fans {
            [] => "No fan follows it.".to_owned(),
            [one] => format!("{one} follows it and goes back to the {keeper}."),
            many => format!("{} follow it and go back to the {keeper}.", listed(many)),
        };
        format!("{going} Ctrl+Z brings it back; nothing is stored before “Apply”.")
    }

    fn new_of_kind(&self, kind: &str) -> String {
        format!("Create {} curve", self.curve_kind(kind).to_lowercase())
    }

    fn copy_curve_from_profile(&self) -> &'static str {
        "Copy a curve from another profile …"
    }

    fn no_other_profile_curve(&self) -> &'static str {
        "No other profile has a curve."
    }

    fn controllable_here(&self) -> &'static str {
        "Controllable here"
    }

    fn no_outputs_here(&self) -> &'static str {
        "This machine reports no output. Curves can still be made and looked at against a sensor – here they drive nothing."
    }

    fn output_left(&self, control: &str) -> String {
        format!("with the {}", keeper_of(control))
    }

    fn copy_from_title(&self) -> &'static str {
        "Copy a curve from another profile"
    }

    fn copy_to_title(&self, curve: &str) -> String {
        format!("Copy “{curve}” to another profile")
    }

    fn copy_from_label(&self) -> &'static str {
        "From profile"
    }

    fn copy_into_label(&self) -> &'static str {
        "To profile"
    }

    fn curve_to_copy(&self) -> &'static str {
        "Curve"
    }

    fn copy(&self) -> &'static str {
        "Copy"
    }

    fn copy_takes(&self, profile: &str) -> String {
        format!(
            "Only the curve goes to “{profile}”, without its fans – they are chosen there afterwards. Where the name is taken there, “(2)” is added."
        )
    }

    fn copy_brings_inputs(&self, inputs: &[&str]) -> String {
        let quoted: Vec<String> = inputs.iter().map(|name| format!("“{name}”")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        format!(
            "The curves it combines come along as copies: {}.",
            listed(&quoted)
        )
    }

    fn profile_without_curve(&self) -> &'static str {
        "This profile has no curve."
    }

    fn program_asks_later(&self) -> &'static str {
        "Without an answer the request goes on waiting; it then stands in the settings."
    }
}

/// The posts of `THIRD-PARTY-NOTICES` in English (`INFO_NOTICES`).
const NOTICES: [super::Notice; 7] = [
    super::Notice {
        name: "PawnIO modules",
        kind: "shipped with HardwareCockpit",
        licence: "LGPL-2.1",
        note: "From official releases, checksum recorded in the build.",
    },
    super::Notice {
        name: "PawnIOLib",
        kind: "required at run time, not shipped",
        licence: "see vendor",
        note: "Loaded dynamically; if it is missing, HardwareCockpit starts anyway.",
    },
    super::Notice {
        name: "PawnIO driver and installer",
        kind: "not shipped",
        licence: "see vendor",
        note: "The kernel driver comes from its vendor; HardwareCockpit never installs it.",
    },
    super::Notice {
        name: "LibreHardwareMonitor",
        kind: "partly ported",
        licence: "MPL-2.0",
        note: "Technical template of the hardware layer; every ported file names its source and commit.",
    },
    super::Notice {
        name: "DiskInfoToolkit",
        kind: "partly ported",
        licence: "MPL-2.0",
        note: "For reading the health of a drive.",
    },
    super::Notice {
        name: "Intel Platform Monitoring Technology",
        kind: "facts taken",
        licence: "Apache-2.0",
        note: "Where the values of the processor's telemetry lie and what they count in; no file shipped.",
    },
    super::Notice {
        name: "jep106",
        kind: "facts taken",
        licence: "Apache-2.0",
        note: "The manufacturer codes that name a memory module's maker; no file shipped.",
    },
];

/// A file that could not be written, said alike by the report, the bundle
/// and the detailed report.
const WRITE_FAILED: &str = "The file could not be written – perhaps the chosen folder lacks write permission, or the file is open in another program.";

/// A sentence with its first letter in lower case, to stand after a colon
/// in the middle of another.
fn lower_first(sentence: &str) -> String {
    let mut letters = sentence.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(letters).collect()
    })
}

/// Why a change made through the elevated command line did not come about
/// (`elevated_refusal`), as the German catalogue says it.
fn elevated_refusal(code: &str, command: &str, what: &str, unknown: String) -> String {
    match code {
        "declined" => ELEVATION_DECLINED.to_owned(),
        "unreachable" => "The service is not running or cannot be reached – nothing was changed. Start the service under Windows Services › HardwareCockpit; the window then reconnects by itself.".to_owned(),
        "timeout" => format!("The command line did not finish in time. This page shows whether {what} was changed as soon as the service reports it."),
        "cli_missing" => CLI_MISSING.to_owned(),
        "elevated_failed" => format!("The change failed even with administrator rights. “{command}” gives the reason in a Command Prompt run as administrator."),
        _ => unknown,
    }
}

/// Why another program's writing hands an output back.
fn foreign_write_why(keeper: &str) -> String {
    format!(
        "Another program is writing to this output. HardwareCockpit has handed it back to the {keeper} and no longer controls it – otherwise both would be setting it at the same time, and the state HardwareCockpit restores when it exits would no longer be the one the other program finds. The emergency rule no longer covers it either."
    )
}

/// Why an output another program wrote to is with that program alone
/// (ADR-0272), as the German says it.
fn foreign_unreturned_why(keeper: &str) -> String {
    format!(
        "HardwareCockpit could not hand this output back to the {keeper} after another program wrote to it. The other program alone controls it now – HardwareCockpit writes nothing more to it, as otherwise both would be setting it at the same time. The emergency rule no longer covers it either."
    )
}

/// Who controls an output that is handed back: the BIOS for a
/// board's header, the device for anything else.
fn keeper_of(control: &str) -> &'static str {
    if control.starts_with("lpc/") || control.starts_with("mock/") {
        "BIOS"
    } else {
        "device"
    }
}

impl English {
    /// The question over an unsaved draft about the curves `names`, ending
    /// in `ask` (`close_unsaved`, `quit_unsaved`).
    fn unsaved_asking(&self, names: &[String], ask: &str) -> String {
        match names {
            [] => format!("Unsaved changes under “{}” – {ask}", self.curves_heading()),
            [first] => format!("Unsaved changes to “{first}” – {ask}"),
            [first, second] => format!("Unsaved changes to “{first}” and “{second}” – {ask}"),
            [first, rest @ ..] => format!(
                "Unsaved changes to “{first}” and {} other curves – {ask}",
                rest.len()
            ),
        }
    }

    /// What a change of an output's behaviour set, in a few words
    /// (`tuned_what`).
    fn tuned_what(&self, change: &crate::outputs::Tuned) -> String {
        use crate::outputs::Tuned;
        let decimal = |value: f64| shared::decimal(&self.locale, value);
        let ramp = |seconds: Option<f64>| {
            seconds.map_or_else(
                || "off".to_owned(),
                |seconds| format!("in {} s", decimal(seconds)),
            )
        };
        match *change {
            Tuned::Rise(seconds) => format!("{} {}", self.control_rise(), ramp(seconds)),
            Tuned::Fall(seconds) => format!("{} {}", self.control_fall(), ramp(seconds)),
            Tuned::Offset(percent) => format!(
                "{} {}{} %",
                self.control_offset(),
                if percent > 0.0 { "+" } else { "" },
                decimal(percent)
            ),
            Tuned::Minimum(percent) => format!("{} {} %", self.control_minimum(), decimal(percent)),
            Tuned::Hold(None) => format!(
                "{} {}",
                self.control_hold(),
                self.hold_default(f64::from(hwcockpit_config::CONTROL_HOLD_S))
            ),
            Tuned::Hold(Some(seconds)) => format!("{} {} s", self.control_hold(), decimal(seconds)),
            Tuned::Measured { start, stop } => format!(
                "{} {} % · {} {} %",
                self.control_start(),
                decimal(start),
                self.control_stop(),
                decimal(stop)
            ),
        }
    }

    /// A count written as the window's language writes numbers.
    fn count(&self, many: usize) -> String {
        shared::count(&self.locale, many)
    }

    /// How long the rule waits before it takes hold.
    fn hold_for(&self, seconds: f64) -> String {
        if seconds <= 0.0 {
            "immediately".to_owned()
        } else {
            format!("{} s", shared::decimal(&self.locale, seconds))
        }
    }

    /// The rule's thresholds as a line of the log names them
    /// (`thresholds_said`).
    fn thresholds_said(&self, word: Option<&str>) -> Option<String> {
        if word == Some("auto") {
            return Some("automatic".to_owned());
        }
        let [enter, below, hold] = shared::three_numbers(word?)?;
        Some(format!(
            "enter {}, exit {} below it, hold time {} s",
            self.celsius(enter),
            self.kelvin(below),
            shared::decimal(&self.locale, hold)
        ))
    }

    /// Somebody changed the rule's thresholds.
    fn thresholds_changed(&self, fields: Option<&str>) -> String {
        let user = shared::field_name(fields, "user");
        let from = self.thresholds_said(shared::field_word(fields, "from"));
        let to = self.thresholds_said(shared::field_word(fields, "to"));
        let what = user.map_or_else(
            || "The emergency rule's thresholds were changed".to_owned(),
            |user| format!("{user} changed the emergency rule's thresholds"),
        );
        match (from, to) {
            (Some(from), Some(to)) => format!("{what}: before {from}, now {to}."),
            _ => format!("{what}."),
        }
    }

    /// Set thresholds are not followed: the handover's first letter in lower
    /// case, inside the sentence.
    fn thresholds_refused(&self, fields: Option<&str>) -> String {
        let what = "The thresholds set for the emergency rule do not fit this computer – it runs by itself";
        match (
            shared::field_number(fields, "enter_celsius"),
            shared::field_number(fields, "exit_celsius"),
            shared::field_number(fields, "hold_s"),
        ) {
            (Some(enter), Some(exit), Some(hold)) => {
                let handover = self.rule_handover(enter, hold, exit);
                let mut letters = handover.chars();
                let first = letters
                    .next()
                    .map(|letter| letter.to_lowercase().collect::<String>())
                    .unwrap_or_default();
                format!("{what}: {first}{}.", letters.as_str())
            }
            _ => format!("{what}."),
        }
    }

    /// The throttling point moved.
    fn throttle_point_moved(&self, fields: Option<&str>) -> String {
        let follow = "the emergency rule and the display follow it.";
        let (Some(from), Some(to)) = (
            shared::field_number(fields, "from_celsius"),
            shared::field_number(fields, "to_celsius"),
        ) else {
            return format!("The processor's throttle point moved – {follow}");
        };
        let by = shared::field_number(fields, "offset_kelvin").map_or_else(String::new, |offset| {
            format!(" (TCC offset {})", self.kelvin(offset))
        });
        format!(
            "The processor's throttle point moved from {} to {}{by} – {follow}",
            self.celsius(from),
            self.celsius(to)
        )
    }

    /// Windows changed its power plan or mode.
    fn power_plan_changed(&self, fields: Option<&str>) -> String {
        let now = shared::field_word(fields, "mode")
            .filter(|mode| !mode.is_empty())
            .map(|mode| self.power_mode(mode));
        let within = shared::field_quoted(fields, "plan")
            .filter(|plan| !plan.is_empty())
            .map_or_else(String::new, |plan| format!(" in the plan \"{plan}\""));
        now.map_or_else(
            || format!("Windows changed its power plan{within}."),
            |now| format!("Windows changed its power mode: now {now}{within}."),
        )
    }

    /// A temperature a curve follows stands still.
    fn curve_source_frozen(&self, fields: Option<&str>) -> String {
        let value = shared::field_number(fields, "celsius")
            .map_or_else(String::new, |at| format!(" at {}", self.celsius(at)));
        format!(
            "{} has stood{value} for 10 min although the load swung – the curve still follows it.",
            still_which(fields)
        )
    }
}

/// A warning of the configuration in force.
fn configuration_warned(locale: &Locale, fields: Option<&str>) -> String {
    let path = shared::field_word(fields, "path").unwrap_or("");
    let general =
        "The configuration in force carries a warning – HardwareCockpit follows it anyway.";
    match shared::field_word(fields, "issue") {
        Some("curve_falls") => "A curve of the configuration in force falls as it gets warmer – HardwareCockpit follows it anyway.".to_owned(),
        Some("curve_standstill") => "A curve of the configuration in force keeps a fan at a standstill up to the highest temperature – HardwareCockpit follows it anyway.".to_owned(),
        Some("curve_too_low_hot") => "A curve of the configuration in force gives too little duty at a critical temperature – HardwareCockpit follows it anyway.".to_owned(),
        Some("out_of_range") if path.contains(".params.step_") => {
            let floor = shared::decimal(locale, shared::RAMP_FLOOR);
            format!("An output of the configuration in force changes its duty more slowly than {floor} % per second – HardwareCockpit runs it at {floor} % per second.")
        }
        _ => general.to_owned(),
    }
}

/// Which temperature a notice of a still source is of.
fn still_which(fields: Option<&str>) -> String {
    let name = shared::field_quoted(fields, "name")
        .filter(|name| !name.is_empty())
        .or_else(|| shared::field_quoted(fields, "sensor").filter(|name| !name.is_empty()));
    name.map_or_else(
        || "A temperature a curve follows".to_owned(),
        |name| format!("\"{name}\""),
    )
}

/// The program a notice of ADR-0214 is about.
fn program_which(fields: Option<&str>) -> String {
    let name = shared::field_quoted(fields, "name")
        .filter(|name| !name.is_empty())
        .or_else(|| {
            shared::field_word(fields, "program")
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        });
    name.map_or_else(
        || "A program".to_owned(),
        |name| format!("The program “{name}”"),
    )
}

/// The sensors such a notice counts.
fn program_counted(fields: Option<&str>) -> String {
    match shared::field_number(fields, "sensors") {
        None => "sensors of its own".to_owned(),
        Some(count) if shared::exactly(count, 1.0) => "one sensor".to_owned(),
        Some(count) => format!("{count} sensors"),
    }
}

/// The occasions of the alarms (`alarm_event_code`, ADR-0105).
fn alarm_event_code(code: &str) -> Option<&'static str> {
    Some(match code {
        "fan_stopped" => "A fan stood still although it was being driven.",
        "fan_turns_again" => "The fan is turning again.",
        "pump_stopped" => "A pump stood still although it was being driven.",
        "pump_turns_again" => "The pump is turning again.",
        "emergency_source_lost" => "The emergency rule has lost its reading.",
        "emergency_source_back" => "The emergency rule has a reading again.",
        "sensor_failed" => "A curve had no reading for ten seconds.",
        "sensor_back" => "The curve has its reading again.",
        "foreign_write" => "Another program wrote to an output – it went back to the BIOS.",
        "foreign_writer_gone" => {
            "An output that another program had written to is controlled again."
        }
        "bus_held" => {
            "Another program held hardware access – the fans taken over there stayed at their last duty."
        }
        "bus_free" => "The hardware access is free again, or nothing on it is taken over any more.",
        "control_undriveable" => {
            "The writes to an output kept failing – HardwareCockpit handed it back and no longer controls it."
        }
        "control_driven_again" => "An output that was not controllable is controlled again.",
        "lost_source_handback" => {
            "The emergency rule was without a reading for 30 seconds – every fan went back to the BIOS."
        }
        "lost_source_takeover" => {
            "The emergency rule has had its reading back for 30 seconds – the curves control again."
        }
        _ => return None,
    })
}

/// The English words of the tray and the notifications.
const HOST: Host = Host {
    open: "Open",
    profile: "Profile",
    release: "Everything to the BIOS",
    resume: "Resume control",
    autostart: "Start with Windows",
    quit: "Quit",
    not_connected: "not connected",
    made_up: "Made-up service (--mock)",
    fan: "Fan",
    no_readings: "no readings",
    limited: STATE_LIMITED,
    released: STATE_RELEASED,
    emergency: STATE_EMERGENCY,
    export_title: "Export configuration",
    import_title: "Import configuration",
    config_filter: "HardwareCockpit configuration (JSON)",
    export_stem: "hwcockpit-configuration",
    report_title: "Save hardware report",
    report_filter: "Text file",
    record_title: "Save proof record",
    bundle_title: "Save diagnostic bundle",
    emergency_title: "Emergency: all controlled fans at 100 % or back with their device",
    emergency_no_source: "The emergency rule has taken over.",
    trigger: "Trigger",
    lost_title: "HardwareCockpit: no connection to the service",
    lost_body: "Whether the fans are still controlled is unknown.",
    // Shorter than the window's list (`alarm_title` and
    // `alarm_consequence`), for the reason the German table gives.
    pump_stopped: AlarmWords {
        now: "Pump not turning",
        past: "Pump was not turning",
        action: PUMP_STOPPED_ACTION,
    },
    cpu_fan_stopped: AlarmWords {
        now: "CPU fan not turning",
        past: "CPU fan was not turning",
        action: CPU_FAN_STOPPED_ACTION,
    },
    source_lost: AlarmWords {
        now: "Emergency rule without a reading",
        past: "Emergency rule was without a reading",
        action: "The emergency rule has no credible reading and could not trip. If that lasts 30 seconds, HardwareCockpit hands every fan back to the BIOS – a USB output to full speed – until the reading has been back for 30 seconds. See the Processor page.",
    },
    bus_held: AlarmWords {
        now: BUS_HELD,
        past: "Hardware access was blocked",
        action: BUS_HELD_ACTION,
    },
    undriveable: AlarmWords {
        now: UNDRIVEABLE_TITLE,
        past: "Output was not controllable",
        action: UNDRIVEABLE_ACTION,
    },
    unreached: AlarmWords {
        now: UNDRIVEABLE_TITLE,
        past: "Output was not controllable",
        action: UNREACHED_ACTION,
    },
    state_unreadable: AlarmWords {
        now: STATE_UNREADABLE,
        past: "Hardware state was unreadable",
        action: STATE_UNREADABLE_WHY,
    },
    urgent: AlarmWords {
        now: "Urgent alarm",
        past: "There was an urgent alarm",
        action: "Details are in HardwareCockpit's list of alarms.",
    },
    emergency_past: "There was an emergency",
    // For the reasons the German table gives ("Closing the window does not
    // quit HardwareCockpit").
    close_hint_title: "HardwareCockpit keeps running",
    close_hint_body: "Click the icon beside the clock (or under ^) to open the window again. To quit for good: right-click the icon › “Quit”.",
    panicked_title: "HardwareCockpit had an internal error",
    panicked_body: "Last time an internal error occurred in the window. Fan control was not affected. Details are in the log under %LOCALAPPDATA%\\HardwareCockpit\\logs.",
    undrawn_title: "The window could not be shown",
    undrawn_body: "Last time no graphics driver could draw the window, not even the processor. Fan control was not affected. Details are in the log under %LOCALAPPDATA%\\HardwareCockpit\\logs.",
    undrawable_title: "The window cannot be shown",
    undrawable_body: "No graphics driver can draw the window. It is tried again only once HardwareCockpit starts anew: right-click the icon › “Quit”, then open HardwareCockpit again.",
    handed: HandedWords {
        released: "Every output with the BIOS",
        released_body: "HardwareCockpit keeps measuring and controls nothing until you resume control: right-click the icon › “Resume control”.",
        resumed: "Control resumed",
        resumed_body: "The curves of the active profile take effect again.",
        not_released: "Not handed to the BIOS",
        not_resumed: "Control not resumed",
        unauthorized: "This needs the right “Operate”. Accounts in the Administrators group have it – sign in to Windows with such an account.",
        unreachable: "The service is not running or cannot be reached – nothing was changed.",
        timeout: "The service did not answer. The icon’s tooltip says whether it happened once the service answers again.",
        refused: "The reason is in the log under %LOCALAPPDATA%\\HardwareCockpit\\logs.",
    },
};
