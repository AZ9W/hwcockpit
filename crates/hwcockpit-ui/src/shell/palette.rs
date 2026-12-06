// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The command palette (docs/04-design/hardware-and-command-palette.md,
//! section 4): what outlives one opening and the search, and the
//! entries, built from the same state the pages read.
//! `command_palette.rs` draws it and takes its keys.
//!
//! The palette writes nothing a click elsewhere in the window would not
//! write: it goes to pages and does what the frame's own controls do - the
//! fold, the zoom, the theme. Every entry says what running it does as a
//! [`Run`], which the frame carries out ([`super::State::run`]).
//!
//! The saved copies, the export and the import go through the window's
//! stores of them (`backups.rs`, `transfer.rs`), as the settings page's
//! buttons do, Windows' own file dialogs among them (`files.rs`).

use hwcockpit_ipc::GraphicsInfo;

use super::icons::Icon;
use super::route::Page;
use super::theme::ThemeChoice;
use crate::model::Model;
use crate::words::locale::Unit;
use crate::words::{Finds, Words};

/// The groups, as the list shows them; "Zuletzt" is drawn from these
/// (`Group`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Pages,
    Sensors,
    Controls,
    Actions,
}

/// What running an entry does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Run {
    /// Opens a page (`route.go`).
    Go(Page),
    /// Opens the outputs' page with an output's row open (`route.keep`,
    /// `reveal`).
    Control(String),
    /// Opens the sensors page and asks it for a sensor's row.
    Sensor(String),
    /// Folds the side bar or opens it again (`side.toggle`).
    Fold,
    /// The zoom a step up, a step down, back to 100 %.
    ZoomIn,
    ZoomOut,
    ZoomReset,
    /// Draws a theme (`theme.choose`).
    Theme(ThemeChoice),
    /// Puts a profile in force, through the switch the overview has
    /// (`activation.activate`): its identifier, its name, and whether it
    /// regulates nothing.
    Profile(String, String, bool),
    /// Takes every output back from the BIOS, asked by nobody, as the
    /// outputs' page does (`handover.resume`).
    Resume,
    /// Hands every output to the BIOS, asked by nobody, as the outputs'
    /// page and the tray do (`handover.release`, ADR-0244).
    Release,
    /// Asks whether the service may be stopped (`stopping.ask`).
    Stop,
    /// Ends the program, window and tray, as the tray's "Beenden" does -
    /// after the question over a curve draft not stored, where there is one
    /// (`State::quit_requested`, `State::take_quit`, `App::quit` in
    /// `app.rs`).
    Quit,
    /// Opens the first-run setup at its first step (`setup.reopen`).
    Setup,
    /// Opens the calibration's dialog of an output
    /// (`calibrations.show`); it is the dialog that measures.
    Calibrate(String),
    /// Opens the list of saved copies (`backups.show`).
    Backups,
    /// Exports the configuration, and imports one: each opens Windows'
    /// dialog first (`transfer.export`, `transfer.import`).
    Export,
    Import,
}

/// One line of the palette (`Entry`).
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing about how the line is set"
)]
pub(crate) struct Entry {
    /// Stable for as long as what it stands for exists: what "Zuletzt" keeps,
    /// and what the list is keyed by.
    pub(crate) key: String,
    pub(crate) group: Group,
    pub(crate) icon: Icon,
    pub(crate) title: String,
    /// The line under the title: an id, a group, or what the command does.
    pub(crate) detail: Option<String>,
    /// Whether the detail is an id, set in the type ids are read in.
    pub(crate) detail_is_id: bool,
    /// The page running it opens, said after the detail.
    pub(crate) target: Option<String>,
    /// At the right: a reading, a state, or why the command cannot be run.
    pub(crate) aside: Option<String>,
    /// Whether the aside is a reading, set like the readings.
    pub(crate) aside_is_reading: bool,
    /// Whether the aside is a warning, set in the warning's colour.
    pub(crate) aside_warns: bool,
    /// The key that runs the same command, as a person reads it (ADR-0103).
    pub(crate) shortcut: Option<&'static str>,
    /// Found by, besides title and detail. Searched, never shown.
    pub(crate) keywords: Vec<String>,
    /// Listed, but not to be run - `aside` says why.
    pub(crate) disabled: bool,
    pub(crate) run: Run,
}

/// What was typed, taken apart (`Query`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Query {
    /// `>` asks for commands only, `@` for sensors only.
    pub(crate) only: Option<Group>,
    /// The words to find, folded. The prefix is not one of them.
    pub(crate) terms: Vec<String>,
}

/// How many entries "Zuletzt" keeps (`RECENT`).
const RECENT: usize = 5;

/// A letter without its accent, as Unicode's canonical decomposition takes
/// it apart: the Latin letters of Latin-1 and Latin Extended-A, which is
/// every letter a German or English word or a sensor's name carries.
fn base_letter(letter: char) -> Option<char> {
    DECOMPOSED
        .iter()
        .find(|(_, accented)| accented.contains(letter))
        .map(|(base, _)| *base)
}

/// The letters [`base_letter`] takes apart, by the letter they come from.
const DECOMPOSED: [(char, &str); 40] = [
    ('A', "ÀÁÂÃÄÅĀĂĄ"),
    ('a', "àáâãäåāăą"),
    ('C', "ÇĆĈĊČ"),
    ('c', "çćĉċč"),
    ('D', "Ď"),
    ('d', "ď"),
    ('E', "ÈÉÊËĒĔĖĘĚ"),
    ('e', "èéêëēĕėęě"),
    ('G', "ĜĞĠĢ"),
    ('g', "ĝğġģ"),
    ('H', "Ĥ"),
    ('h', "ĥ"),
    ('I', "ÌÍÎÏĨĪĬĮİ"),
    ('i', "ìíîïĩīĭį"),
    ('J', "Ĵ"),
    ('j', "ĵ"),
    ('K', "Ķ"),
    ('k', "ķ"),
    ('L', "ĹĻĽ"),
    ('l', "ĺļľ"),
    ('N', "ÑŃŅŇ"),
    ('n', "ñńņň"),
    ('O', "ÒÓÔÕÖŌŎŐ"),
    ('o', "òóôõöōŏő"),
    ('R', "ŔŖŘ"),
    ('r', "ŕŗř"),
    ('S', "ŚŜŞŠ"),
    ('s', "śŝşš"),
    ('T', "ŢŤ"),
    ('t', "ţť"),
    ('U', "ÙÚÛÜŨŪŬŮŰŲ"),
    ('u', "ùúûüũūŭůűų"),
    ('W', "Ŵ"),
    ('w', "ŵ"),
    ('Y', "ÝŶŸ"),
    ('y', "ýÿŷ"),
    ('Z', "ŹŻŽ"),
    ('z', "źżž"),
    ('N', "Ǹ"),
    ('n', "ǹ"),
];

/// Whether a character is a diacritic on its own (`\p{Diacritic}`): the
/// combining marks a decomposition leaves, and the spacing ones of ASCII and
/// Latin-1 - circumflex, grave, diaeresis, macron, acute, middle dot,
/// cedilla.
fn diacritic(letter: char) -> bool {
    matches!(
        letter,
        '\u{0300}'..='\u{036F}' | '^' | '`' | '¨' | '¯' | '´' | '·' | '¸'
    )
}

/// Lower case and without accents (`fold`): so that "ubersicht" finds
/// "Übersicht", and "tjmax" finds "TjMax".
pub(crate) fn fold(text: &str) -> String {
    text.chars()
        .filter(|letter| !diacritic(*letter))
        .map(|letter| base_letter(letter).unwrap_or(letter))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Takes apart what was typed into the field (`parse`).
pub(crate) fn parse(text: &str) -> Query {
    let trimmed = text.trim();
    let only = match trimmed.chars().next() {
        Some('>') => Some(Group::Actions),
        Some('@') => Some(Group::Sensors),
        _ => None,
    };
    let rest = if only.is_some() {
        trimmed.get(1..).unwrap_or("")
    } else {
        trimmed
    };
    Query {
        only,
        terms: fold(rest).split_whitespace().map(str::to_owned).collect(),
    }
}

/// Whether an entry answers the query (`matches`): every word has to be
/// found somewhere in it - its title, the line under it, or its keywords -
/// as a part of a word, in any order.
pub(crate) fn matches(entry: &Entry, query: &Query) -> bool {
    if query.only.is_some_and(|only| entry.group != only) {
        return false;
    }
    if query.terms.is_empty() {
        return true;
    }
    let mut all = vec![entry.title.as_str(), entry.detail.as_deref().unwrap_or("")];
    all.extend(entry.keywords.iter().map(String::as_str));
    let haystack = fold(&all.join(" "));
    query
        .terms
        .iter()
        .all(|term| haystack.contains(term.as_str()))
}

/// The palette's state for the window (`Palette`).
#[derive(Debug, Default)]
pub(crate) struct Commands {
    /// Whether the palette is open.
    pub(crate) open: bool,
    /// What is typed into its field. Empty every time it opens.
    pub(crate) query: String,
    /// The keys of the entries last run, newest first. This window only.
    pub(crate) recent: Vec<String>,
    /// The line the keys are on, by its value - the group and the key, as
    /// the library keyed its items - so that it stays the line it is while
    /// the readings change under it.
    pub(crate) selected: Option<String>,
    /// How far the list is scrolled, in points.
    pub(crate) scroll: f32,
    /// The query the selection was made for: a new one puts the keys on the
    /// first line again, as the library does on a change of the filter.
    pub(crate) chosen_for: Option<String>,
    /// What had the focus before the palette took it.
    pub(crate) before: Option<egui::Id>,
    /// Whether the last opening put the focus into the field yet.
    pub(crate) focused: bool,
    /// What the keyboard goes back to as the palette closes, handed over at
    /// the start of the next frame: egui takes the focus from a widget a
    /// press was not on, and the press that closed the palette was on the
    /// scrim or a line of it.
    pub(crate) hand_back: Option<egui::Id>,
}

impl Commands {
    /// Opens the palette (`show`), and notes what had the focus.
    pub(crate) fn show(&mut self, before: Option<egui::Id>) {
        if self.open {
            return;
        }
        self.before = before;
        self.query.clear();
        self.selected = None;
        self.chosen_for = None;
        self.scroll = 0.0;
        self.focused = false;
        self.open = true;
    }

    /// Closes it, and says where the focus goes back to - what had it
    /// before, where that was something (`restore`).
    pub(crate) fn close(&mut self) -> Option<egui::Id> {
        self.open = false;
        self.before.take()
    }

    /// Runs an entry, and closes (`run`): closed first, then run. Says what
    /// to run and where the focus goes back to, or nothing for an entry that
    /// cannot be used.
    pub(crate) fn take(&mut self, entry: &Entry) -> Option<(Run, Option<egui::Id>)> {
        if entry.disabled {
            return None;
        }
        self.recent.retain(|key| *key != entry.key);
        self.recent.insert(0, entry.key.clone());
        self.recent.truncate(RECENT);
        let before = self.close();
        Some((entry.run.clone(), before))
    }
}

/// One group as the list shows it: its identifier, heading and entries.
pub(crate) struct Shown {
    pub(crate) id: &'static str,
    pub(crate) heading: &'static str,
    pub(crate) entries: Vec<Entry>,
}

/// What the entries are built from besides the model: what the frame keeps.
pub(crate) struct Frame<'a> {
    pub(crate) page: Page,
    pub(crate) folded: bool,
    pub(crate) choosable: bool,
    pub(crate) theme: ThemeChoice,
    pub(crate) zoom: &'a super::zoom::Zoom,
    /// Whether every output is being taken back from the BIOS already
    /// (`handover.busy`).
    pub(crate) resuming: bool,
    /// The output a calibration is under way at, whoever started it, and
    /// whether one is (`calibrations.busy`, `calibrations.run`).
    pub(crate) calibrating: Option<String>,
    /// The output an identification is under way at (`identifications`).
    pub(crate) identifying: Option<String>,
}

/// A reading and its unit, as the lists show them; a dash for none
/// (`measured`).
fn measured(words: &dyn Words, value: Option<f64>, kind: &str) -> String {
    format!("{} {}", words.reading(value, kind), words.unit(kind, value))
        .trim()
        .to_owned()
}

/// A sensor's reading in the current frame, where the layout has it.
fn now(model: &Model, id: &str) -> Option<f64> {
    let at = model.sensors.iter().position(|sensor| sensor.id == id)?;
    model.now.get(at).copied().flatten()
}

/// A finite number, or nothing.
fn finite(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite())
}

/// The words of a list, owned.
fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// The one reading a graphics unit is built round, and whether it is a
/// temperature.
fn headline(adapter: &GraphicsInfo) -> (Option<&str>, bool) {
    let sensors = &adapter.sensors;
    if !adapter.integrated && sensors.temperature.is_some() {
        return (sensors.temperature.as_deref(), true);
    }
    match &sensors.total {
        Some(total) => (Some(total.as_str()), false),
        None => (sensors.temperature.as_deref(), true),
    }
}

/// The pages, as the side bar lists them: only those there are, each with
/// the reading the side bar carries beside it (`pages`).
#[expect(
    clippy::too_many_lines,
    reason = "one entry a page, in the side bar's order, as `pages` lists them"
)]
fn pages(model: &Model, frame: &Frame<'_>, words: &dyn Words) -> Vec<Entry> {
    let page =
        |id: Page, title: String, group: &str, keywords: Vec<String>, reading: Option<String>| {
            let current = frame.page == id;
            let icon = id.mark(words, 1).0;
            Entry {
                key: format!("page:{}", id.hash().trim_start_matches("#/")),
                group: Group::Pages,
                icon,
                title,
                detail: Some(group.to_owned()),
                detail_is_id: false,
                target: None,
                aside_is_reading: !current && reading.is_some(),
                aside: if current {
                    Some(words.palette_current().to_owned())
                } else {
                    reading
                },
                aside_warns: false,
                shortcut: None,
                keywords,
                disabled: false,
                run: Run::Go(id),
            }
        };
    let finds = |which| owned(words.palette_words(which));
    let monitor = words.nav_monitor();
    let hardware = words.nav_hardware();
    let mut all = vec![
        page(
            Page::Overview,
            words.overview().to_owned(),
            monitor,
            finds(Finds::Overview),
            None,
        ),
        page(
            Page::Sensors,
            words.sensors_page().to_owned(),
            monitor,
            finds(Finds::Sensors),
            None,
        ),
        page(
            Page::Events,
            words.events().to_owned(),
            monitor,
            finds(Finds::Events),
            None,
        ),
    ];
    let info = model.info.as_ref();
    if let Some(processor) = info.and_then(|info| info.processor.as_ref()) {
        let mut keywords = finds(Finds::Processor);
        keywords.push(processor.brand.clone());
        keywords.push(words.reading_name(&processor.reading).to_owned());
        let reading =
            finite(now(model, &processor.sensor)).map(|value| words.nav_temperature(value));
        all.push(page(
            Page::Processor,
            words.processor().to_owned(),
            hardware,
            keywords,
            reading,
        ));
    }
    let graphics = info.map_or(&[][..], |info| info.graphics.as_slice());
    for (index, adapter) in graphics.iter().enumerate() {
        let (source, temperature) = headline(adapter);
        let reading = finite(source.and_then(|id| now(model, id))).map(|value| {
            if temperature {
                words.nav_temperature(value)
            } else {
                words.nav_load(value)
            }
        });
        let mut keywords = finds(Finds::Graphics);
        if adapter.integrated {
            keywords.extend(finds(Finds::GraphicsIntegrated));
        }
        keywords.push(adapter.name.clone());
        keywords.push(words.vendor_name(&adapter.vendor).to_owned());
        keywords.push(words.build_name(adapter.integrated).to_owned());
        all.push(page(
            Page::Graphics(index),
            words.graphics_label(index, graphics.len()),
            hardware,
            keywords,
            reading,
        ));
    }
    let sensors = &model.sensors;
    // The memory's identifiers are fixed (F-035, ADR-0032): the page is
    // listed where the service enumerated the memory.
    if sensors.iter().any(|sensor| sensor.id == MEMORY_LOAD) {
        let reading = finite(now(model, MEMORY_LOAD)).map(|value| words.nav_load(value));
        all.push(page(
            Page::Memory,
            words.main_memory().to_owned(),
            hardware,
            finds(Finds::Memory),
            reading,
        ));
    }
    let values = || sensors.iter().zip(&model.now);
    // One page for every drive, so its reading is the warmest of them.
    if sensors
        .iter()
        .any(|sensor| sensor.id.starts_with("storage/"))
    {
        let warmest = values()
            .filter(|(sensor, _)| {
                sensor.id.starts_with("storage/") && sensor.id.ends_with("/temp/composite")
            })
            .filter_map(|(_, value)| finite(*value))
            .reduce(f64::max);
        all.push(page(
            Page::Drives,
            words.drives().to_owned(),
            hardware,
            finds(Finds::Drives),
            warmest.map(|value| words.nav_temperature(value)),
        ));
    }
    // One page for every interface, so its reading is both directions of
    // all of them added up.
    if sensors
        .iter()
        .any(|sensor| sensor.id.starts_with("network/"))
    {
        let traffic = values()
            .filter(|(sensor, _)| {
                sensor.id.starts_with("network/")
                    && (sensor.id.ends_with("/throughput/in")
                        || sensor.id.ends_with("/throughput/out"))
            })
            .filter_map(|(_, value)| finite(*value))
            .reduce(|sum, value| sum + value);
        all.push(page(
            Page::Network,
            words.network().to_owned(),
            hardware,
            finds(Finds::Network),
            traffic.map(|bytes| measured(words, Some(bytes), "throughput")),
        ));
    }
    // The wireless card's page, where the service reads a signal for one
    // (ADR-0157, ADR-0278). No reading beside it: what the page is for is
    // searched for and not read every cycle.
    if model
        .sensors
        .iter()
        .any(|sensor| sensor.id.starts_with("network/") && sensor.id.ends_with("/signal"))
    {
        all.push(page(
            Page::Wireless,
            words.wireless().to_owned(),
            hardware,
            finds(Finds::Wireless),
            None,
        ));
    }
    if let Some(battery) = info.and_then(|info| info.batteries.first()) {
        let level = finite(now(model, &format!("{}/level/charge", battery.prefix)));
        all.push(page(
            Page::Battery,
            words.battery().to_owned(),
            hardware,
            finds(Finds::Battery),
            level.map(|value| words.nav_load(value)),
        ));
    }
    let rules = words.nav_rules();
    let system = words.nav_system();
    all.extend([
        page(
            Page::Curves,
            words.profiles_and_curves().to_owned(),
            rules,
            finds(Finds::Curves),
            None,
        ),
        page(
            Page::Control,
            words.control().to_owned(),
            rules,
            finds(Finds::Control),
            None,
        ),
        page(
            Page::Service,
            words.service_page().to_owned(),
            system,
            finds(Finds::Service),
            None,
        ),
        page(
            Page::Logs,
            words.logs_page().to_owned(),
            system,
            finds(Finds::LogLevel),
            None,
        ),
        page(
            Page::Settings,
            words.settings().to_owned(),
            system,
            {
                // And by the symbols of the units chosen there, "°F", as
                // the locale writes them.
                let mut keywords = finds(Finds::Settings);
                keywords
                    .extend([Unit::Celsius, Unit::Fahrenheit].map(|unit| unit.symbol().to_owned()));
                keywords
            },
            None,
        ),
        page(
            Page::Info,
            words.info_page().to_owned(),
            system,
            finds(Finds::Info),
            None,
        ),
    ]);
    all
}

/// The memory's load.
const MEMORY_LOAD: &str = "memory/0/load/used";

/// Where a sensor's identifier begins if it is one of this window's own
/// computed sensors (ADR-0022).
const CUSTOM_PREFIX: &str = "custom/";

/// The glyph of a sensor kind: the neutral one for a kind
/// this build does not know.
fn kind_icon(kind: &str) -> Icon {
    match kind {
        "temperature" => Icon::Temperature,
        "speed" => Icon::Speed,
        "voltage" => Icon::Voltage,
        "load" => Icon::Load,
        "clock" => Icon::Clock,
        "power" => Icon::Power,
        "throughput" => Icon::Throughput,
        _ => Icon::Data,
    }
}

/// Every sensor of the layout, with its reading in the current frame and the
/// page it is best seen on.
fn sensors(model: &Model, words: &dyn Words) -> Vec<Entry> {
    let info = model.info.as_ref();
    let processor = info.and_then(|info| info.processor.as_ref());
    // With a slash after it, so that `gpu/intel/1` is not found under
    // `gpu/intel/10`.
    let prefixes: Vec<String> = info
        .map(|info| {
            info.graphics
                .iter()
                .map(|adapter| format!("{}/", adapter.prefix))
                .collect()
        })
        .unwrap_or_default();
    model
        .sensors
        .iter()
        .enumerate()
        .map(|(index, sensor)| {
            let id = sensor.id.as_str();
            let adapter = prefixes
                .iter()
                .position(|prefix| id.starts_with(prefix.as_str()));
            let custom = id.starts_with(CUSTOM_PREFIX);
            let (home, name) = if processor.is_some_and(|processor| {
                processor.sensor == id || processor.power.as_deref() == Some(id)
            }) {
                (Page::Processor, words.processor().to_owned())
            } else if let Some(adapter) = adapter {
                (
                    Page::Graphics(adapter),
                    words.graphics_label(adapter, prefixes.len()),
                )
            } else if custom {
                (Page::Curves, words.profiles_and_curves().to_owned())
            } else {
                (Page::Sensors, words.sensors_page().to_owned())
            };
            let mut keywords = vec![words.kind_label(&sensor.kind).to_owned()];
            keywords.extend(owned(words.kind_words(&sensor.kind)));
            if adapter.is_some() {
                keywords.extend(owned(words.palette_words(Finds::GraphicsSensor)));
            } else if custom {
                keywords.extend(owned(words.palette_words(Finds::Custom)));
            }
            Entry {
                key: format!("sensor:{index}:{id}"),
                group: Group::Sensors,
                icon: kind_icon(&sensor.kind),
                title: sensor.name.clone(),
                detail: Some(sensor.id.clone()),
                detail_is_id: true,
                target: Some(name),
                aside: Some(measured(
                    words,
                    model.now.get(index).copied().flatten(),
                    &sensor.kind,
                )),
                aside_is_reading: true,
                aside_warns: false,
                shortcut: None,
                keywords,
                disabled: false,
                // The sensors page is asked for the row rather than the row
                // looked for from here.
                run: if home == Page::Sensors {
                    Run::Sensor(sensor.id.clone())
                } else {
                    Run::Go(home)
                },
            }
        })
        .collect()
}

/// Every output, with its duty as the list of outputs shows it and the
/// speed of the sensor it is paired with (`controls`). Named after the state
/// and never after one of its causes: an output nothing here drives says so
/// in words, in the warning's colour.
fn controls(model: &Model, words: &dyn Words) -> Vec<Entry> {
    let Some(layout) = &model.layout else {
        return Vec::new();
    };
    let profiles = model.profiles.as_ref();
    layout
        .controls
        .iter()
        .enumerate()
        .map(|(index, control)| {
            let name = profiles
                .map_or(control.name.as_str(), |profiles| {
                    profiles.display_name(&control.id, &control.name)
                })
                .to_owned();
            let (duty, why) = model
                .controls
                .as_ref()
                .and_then(|duties| duties.get(index))
                .map_or((None, None), |(duty, why)| {
                    (duty.map(f64::from), Some(why.as_str()))
                });
            let left = why.is_some_and(|why| super::light::UNHELD.contains(&why));
            let said = (duty.is_none() || left)
                .then(|| words.reason(why.unwrap_or("hardware"), duty, &control.id));
            let speed = profiles
                .and_then(|profiles| profiles.paired.get(&control.id))
                .filter(|paired| model.sensors.iter().any(|sensor| sensor.id == **paired))
                .map(|paired| format!(" · {}", measured(words, now(model, paired), "speed")))
                .unwrap_or_default();
            let detail = if name == control.name {
                control.id.clone()
            } else {
                format!("{} · {}", control.id, control.name)
            };
            let mut keywords = owned(words.palette_words(Finds::Controls));
            keywords.push(control.name.clone());
            Entry {
                key: format!("control:{index}:{}", control.id),
                group: Group::Controls,
                icon: Icon::Control,
                title: name,
                detail: Some(detail),
                detail_is_id: true,
                target: None,
                aside_is_reading: said.is_none(),
                aside: Some(format!(
                    "{}{speed}",
                    said.unwrap_or_else(|| measured(words, duty, "load"))
                )),
                aside_warns: left,
                shortcut: None,
                keywords,
                disabled: false,
                run: Run::Control(control.id.clone()),
            }
        })
        .collect()
}

/// What can be done from here, each of it the same thing a press elsewhere
/// in the window does (`actions`): those built so far.
#[expect(
    clippy::too_many_lines,
    reason = "one command after the other, as `actions` lists them"
)]
fn actions(model: &Model, frame: &Frame<'_>, words: &dyn Words) -> Vec<Entry> {
    let command =
        |key: &str, title: String, detail: Option<String>, aside: Option<String>, run: Run| Entry {
            key: key.to_owned(),
            group: Group::Actions,
            icon: Icon::Command,
            title,
            detail,
            detail_is_id: false,
            target: None,
            disabled: aside.is_some(),
            aside,
            aside_is_reading: false,
            aside_warns: false,
            shortcut: None,
            keywords: Vec::new(),
            run,
        };
    let mut found = Vec::new();

    // One press, no question first, like the switch on the overview - and
    // through the same code, so it says the same thing afterwards. Locked
    // with the reason where the service is not there or the right is
    // missing (`held("operate")`), and the profile in force with "aktiv".
    let operate = if !model.connected {
        Some(words.needs_service().to_owned())
    } else if model
        .connection
        .as_ref()
        .is_some_and(|connection| connection.rights.contains(&hwcockpit_ipc::Right::Operate))
    {
        None
    } else {
        Some(words.needs_operate_right().to_owned())
    };
    let stored = model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| &stored.0.config);
    if let Some(config) = stored {
        for profile in &config.profiles {
            let aside = if config.active_profile.as_deref() == Some(profile.id.as_str()) {
                Some(words.profile_in_force().to_owned())
            } else {
                operate.clone()
            };
            found.push(Entry {
                keywords: owned(words.palette_words(Finds::Profile)),
                ..command(
                    &format!("profile:{}", profile.id),
                    words.activate_profile(&profile.name),
                    Some(words.profile().to_owned()),
                    aside,
                    Run::Profile(
                        profile.id.clone(),
                        profile.name.clone(),
                        crate::pages::overview::profile_switch::decides_nothing(profile),
                    ),
                )
            });
        }
    }

    // Every output to the BIOS, or back again (ADR-0037) - one of the two at a
    // time, as the outputs' page carries one button at a time, and through the
    // same store. Neither asks first (ADR-0244): a hand-over is said by the
    // window's receipt, with the way back on it. Neither is listed where the
    // machine has no output HardwareCockpit may write.
    let status = model.status.as_ref();
    let handing = operate
        .clone()
        .or_else(|| frame.resuming.then(|| words.palette_busy().to_owned()));
    let offers_handing = !crate::processor::nothing_to_control(status);
    if offers_handing && status.and_then(|status| status.holding.as_deref()) == Some("released") {
        found.push(Entry {
            keywords: owned(words.palette_words(Finds::ResumeAll)),
            ..command(
                "resume-all",
                words.resume_all().to_owned(),
                Some(words.resume_all_why_palette().to_owned()),
                handing,
                Run::Resume,
            )
        });
    } else if offers_handing {
        found.push(Entry {
            keywords: owned(words.palette_words(Finds::ReleaseAll)),
            ..command(
                "release-all",
                words.release_all().to_owned(),
                Some(words.release_all_why_palette().to_owned()),
                handing,
                Run::Release,
            )
        });
    }

    // Calibrating an output: opening its dialog is all this does, and it is
    // the dialog that measures (`calibrations.show`). Offered as the
    // outputs' page offers it: only where this build may write, never for
    // a pump (ADR-0019), and a fan being measured is always open to watch.
    for (index, control) in model
        .layout
        .as_ref()
        .map_or(&[][..], |layout| layout.controls.as_slice())
        .iter()
        .enumerate()
    {
        if !control.writable {
            continue;
        }
        let watching = frame.calibrating.as_deref() == Some(control.id.as_str());
        let pump = stored
            .and_then(|config| config.controls.get(&control.id))
            .and_then(|entry| entry.role)
            == Some(hwcockpit_config::FanRole::Pump);
        let taken = frame.calibrating.is_some()
            || frame
                .identifying
                .as_deref()
                .is_some_and(|identifying| identifying != control.id);
        let aside = if watching {
            Some(words.calibration_running().to_owned())
        } else if pump {
            Some(words.palette_pump().to_owned())
        } else {
            operate
                .clone()
                .or_else(|| taken.then(|| words.palette_busy().to_owned()))
        };
        let busy = aside.as_deref() == Some(words.palette_busy());
        let mut keywords = owned(words.palette_words(Finds::Calibrate));
        keywords.extend([control.id.clone(), control.name.clone()]);
        found.push(Entry {
            keywords,
            disabled: !watching && aside.is_some(),
            ..command(
                &format!("calibrate:{index}:{}", control.id),
                words.calibrate_control(&crate::outputs::display_name(stored, control)),
                Some(
                    if pump {
                        words.pump_not_measured()
                    } else if busy {
                        words.another_running()
                    } else {
                        words.calibrate_why_palette()
                    }
                    .to_owned(),
                ),
                aside,
                Run::Calibrate(control.id.clone()),
            )
        });
    }

    // The first-run setup again, at its first step (`setup.reopen`); it
    // needs the right "Bedienen", as the offer on the overview does.
    found.push(Entry {
        keywords: owned(words.palette_words(Finds::Setup)),
        ..command(
            "setup",
            words.run_setup().to_owned(),
            Some(words.run_setup_why().to_owned()),
            operate.clone(),
            Run::Setup,
        )
    });

    // The level is set on the service's page (ADR-0129), through Windows
    // asking for an administrator, so this goes to a page and needs no right
    // of its own.
    found.push(Entry {
        keywords: owned(words.palette_words(Finds::LogLevel)),
        ..command(
            "log-level",
            words.change_log_level().to_owned(),
            Some(words.change_log_level_why().to_owned()),
            None,
            Run::Go(Page::Service),
        )
    });

    // Ending the program - the window and the tray, as the tray's "Beenden"
    // does, asking nothing but where a curve draft is not stored, as that
    // asks (`closing.rs`) -, before the service's stop, so that "beenden"
    // lists first what most who type it want: the window gone, the fans
    // still regulated. Never locked: it needs neither the service nor a
    // right.
    found.push(Entry {
        keywords: owned(words.palette_words(Finds::Quit)),
        ..command(
            "quit",
            words.quit_app().to_owned(),
            Some(words.quit_app_why().to_owned()),
            None,
            Run::Quit,
        )
    });

    // Stopping the service (2026-10-11), beside the other command about the
    // service itself: the window's question and nothing more
    // (`dialogs/service_stop.rs`). No right of its own - Windows asks for an
    // administrator when it is answered -, and locked without the service,
    // which the window offers to stop only while it is connected.
    let ending = (!model.connected).then(|| words.needs_service().to_owned());
    found.push(Entry {
        keywords: owned(words.palette_words(Finds::StopService)),
        ..command(
            "service-stop",
            words.service_stop_button().to_owned(),
            Some(words.service_stop_why_palette().to_owned()),
            ending,
            Run::Stop,
        )
    });

    // The copies the service keeps by itself (ADR-0069), ahead of the export
    // and the import: "Backup", "Sicherung" and "wiederherstellen" lead here,
    // and an earlier state of this machine is more often what such a word is
    // after than a file somebody wrote. Locked as the row on the settings page
    // is: listing the copies takes the right "Verwalten".
    let restoring = if !model.connected {
        Some(words.needs_service().to_owned())
    } else if model
        .connection
        .as_ref()
        .is_some_and(|connection| connection.rights.contains(&hwcockpit_ipc::Right::Manage))
    {
        None
    } else {
        Some(words.needs_manage_right().to_owned())
    };
    found.push(Entry {
        keywords: owned(words.palette_words(Finds::RestoreBackup)),
        ..command(
            "config-backups",
            words.backups_earlier_palette(),
            Some(words.backups_earlier_why_palette().to_owned()),
            restoring,
            Run::Backups,
        )
    });

    // Both only open a dialog - Windows', which asks where to or what from
    // (ADR-0023); an import then shows what the file holds before anything is
    // replaced. The same code as the settings page's buttons.
    let exporting = (!model.connected).then(|| words.needs_service().to_owned());
    found.push(Entry {
        keywords: owned(words.palette_words(Finds::ExportConfig)),
        ..command(
            "config-export",
            words.export_config().to_owned(),
            Some(words.export_config_why().to_owned()),
            exporting,
            Run::Export,
        )
    });
    found.push(Entry {
        keywords: owned(words.palette_words(Finds::ImportConfig)),
        ..command(
            "config-import",
            words.import_config().to_owned(),
            Some(words.import_config_why().to_owned()),
            operate.clone(),
            Run::Import,
        )
    });

    // The fold: listed where the width leaves no choice as well, locked and
    // with the reason, because a search deserves an answer (ADR-0103). The
    // title and the glyph turn with what running it would do.
    let fixed = (!frame.choosable).then(|| words.sidebar_fold_fixed().to_owned());
    found.push(Entry {
        icon: if frame.folded {
            Icon::Unfold
        } else {
            Icon::Fold
        },
        shortcut: Some(words.sidebar_fold_key()),
        keywords: owned(words.palette_words(Finds::Sidebar)),
        ..command(
            "sidebar-fold",
            if frame.folded {
                words.sidebar_unfold()
            } else {
                words.sidebar_fold()
            }
            .to_owned(),
            Some(words.sidebar_fold_why().to_owned()),
            fixed,
            Run::Fold,
        )
    });

    // The zoom: a step up, a step down and the way back to 100 %, each with
    // where it leads and the key that does the same; locked with the reason
    // where it has nothing to do.
    let zoom = frame.zoom;
    let zoom_words = owned(words.palette_words(Finds::Zoom));
    let larger = zoom.larger().map(super::zoom::percent_of);
    found.push(Entry {
        shortcut: Some(words.zoom_in_key()),
        keywords: zoom_words.clone(),
        ..command(
            "zoom-in",
            words.zoom_in().to_owned(),
            larger.map(|percent| words.zoom_step_to(percent)),
            larger.is_none().then(|| words.zoom_largest().to_owned()),
            Run::ZoomIn,
        )
    });
    let smaller = zoom.smaller().map(super::zoom::percent_of);
    found.push(Entry {
        shortcut: Some(words.zoom_out_key()),
        keywords: zoom_words.clone(),
        ..command(
            "zoom-out",
            words.zoom_out().to_owned(),
            smaller.map(|percent| words.zoom_step_to(percent)),
            smaller.is_none().then(|| words.zoom_smallest().to_owned()),
            Run::ZoomOut,
        )
    });
    found.push(Entry {
        shortcut: Some(words.zoom_reset_key()),
        keywords: zoom_words,
        ..command(
            "zoom-reset",
            words.zoom_reset().to_owned(),
            zoom.away().map(|percent| words.zoom_now(percent)),
            (!zoom.resettable()).then(|| words.zoom_at_100().to_owned()),
            Run::ZoomReset,
        )
    });

    // The theme, one entry per choice in the order the settings page offers
    // them; the choice in force is listed and locked.
    for choice in ThemeChoice::ALL {
        let mut keywords = owned(words.palette_words(Finds::Theme));
        keywords.extend(owned(words.palette_words(match choice {
            ThemeChoice::System => Finds::ThemeSystem,
            ThemeChoice::Light => Finds::ThemeLight,
            ThemeChoice::Dark => Finds::ThemeDark,
        })));
        found.push(Entry {
            keywords,
            ..command(
                &format!("theme:{}", choice.word()),
                words.theme_command(choice.word()),
                Some(words.theme_why_palette().to_owned()),
                (frame.theme == choice).then(|| words.theme_in_force().to_owned()),
                Run::Theme(choice),
            )
        });
    }
    found
}

/// The groups to show, in their fixed order and only those with entries
/// (`groups`): "Zuletzt" only while nothing is asked for.
pub(crate) fn groups(
    model: &Model,
    frame: &Frame<'_>,
    palette: &Commands,
    words: &dyn Words,
) -> Vec<Shown> {
    let pages = pages(model, frame, words);
    let sensors = sensors(model, words);
    let controls = controls(model, words);
    let actions = actions(model, frame, words);
    let query = parse(&palette.query);
    let plain = query.only.is_none() && query.terms.is_empty();
    let recent: Vec<Entry> = if plain {
        palette
            .recent
            .iter()
            .filter_map(|key| {
                pages
                    .iter()
                    .chain(&sensors)
                    .chain(&controls)
                    .chain(&actions)
                    .find(|entry| entry.key == *key)
                    .cloned()
            })
            .collect()
    } else {
        Vec::new()
    };
    let pick = |entries: Vec<Entry>| -> Vec<Entry> {
        entries
            .into_iter()
            .filter(|entry| matches(entry, &query))
            .collect()
    };
    [
        ("recent", words.palette_recent(), recent),
        ("pages", words.palette_pages(), pick(pages)),
        ("sensors", words.palette_sensors(), pick(sensors)),
        ("controls", words.palette_controls(), pick(controls)),
        ("actions", words.palette_actions(), pick(actions)),
    ]
    .into_iter()
    .filter(|(_, _, entries)| !entries.is_empty())
    .map(|(id, heading, entries)| Shown {
        id,
        heading,
        entries,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;

    fn entry(group: Group, title: &str, detail: Option<&str>, keywords: &[&str]) -> Entry {
        Entry {
            key: title.to_owned(),
            group,
            icon: Icon::Command,
            title: title.to_owned(),
            detail: detail.map(str::to_owned),
            detail_is_id: false,
            target: None,
            aside: None,
            aside_is_reading: false,
            aside_warns: false,
            shortcut: None,
            keywords: owned(keywords),
            disabled: false,
            run: Run::Go(Page::Overview),
        }
    }

    #[test]
    fn what_was_typed_is_a_list_of_folded_words_to_find() {
        assert_eq!(parse("cpu temp").terms, ["cpu", "temp"]);
        assert_eq!(parse("   ").terms, Vec::<String>::new());
        assert_eq!(parse("").only, None);
        assert_eq!(parse("Übersicht TjMax").terms, ["ubersicht", "tjmax"]);
        assert_eq!(parse("Größe").terms, ["große"]);
    }

    #[test]
    fn a_mark_at_the_start_asks_for_one_group_and_another_is_a_word() {
        assert_eq!(parse(">profil").only, Some(Group::Actions));
        assert_eq!(parse(">profil").terms, ["profil"]);
        assert_eq!(parse("@ cpu").only, Some(Group::Sensors));
        assert_eq!(parse("@ cpu").terms, ["cpu"]);
        assert_eq!(parse("#cpu").only, None);
        assert_eq!(parse("#cpu").terms, ["#cpu"]);
    }

    #[test]
    fn an_entry_answers_when_every_word_is_somewhere_in_it() {
        let processor = entry(
            Group::Pages,
            "Prozessor",
            Some("Hardware"),
            &["CPU", "Temperatur"],
        );
        assert!(matches(&processor, &parse("cpu temp")));
        assert!(matches(&processor, &parse("hard proz")));
        assert!(!matches(&processor, &parse("cpu lüfter")));
        // From the middle of a word, in any order, without accents.
        assert!(matches(&processor, &parse("zessor ware")));
        let overview = entry(Group::Pages, "Übersicht", None, &[]);
        assert!(matches(&overview, &parse("ubersicht")));
        assert!(matches(&overview, &parse("ÜBER")));
        // Nothing typed answers everything; another group nothing.
        assert!(matches(&processor, &parse("")));
        assert!(!matches(&processor, &parse(">")));
        assert!(!matches(&processor, &parse("@cpu")));
    }

    #[test]
    fn running_an_entry_closes_first_and_remembers_it_newest_first_and_once() {
        let mut palette = Commands::default();
        let before = egui::Id::NULL.with("before");
        palette.show(Some(before));
        palette.query = "x".to_owned();
        let first = entry(Group::Pages, "eins", None, &[]);
        let (run, back) = palette.take(&first).expect("it runs");
        assert_eq!(run, Run::Go(Page::Overview));
        assert_eq!(back, Some(before));
        assert!(!palette.open);
        palette.show(None);
        assert_eq!(palette.query, "", "empty every time it opens");
        for title in ["zwei", "drei", "eins", "vier", "fünf", "sechs"] {
            palette.take(&entry(Group::Pages, title, None, &[]));
        }
        assert_eq!(palette.recent, ["sechs", "fünf", "vier", "eins", "drei"]);
    }

    #[test]
    fn an_entry_that_cannot_be_used_does_nothing_at_all() {
        let mut palette = Commands::default();
        palette.show(None);
        let locked = Entry {
            disabled: true,
            ..entry(Group::Actions, "gesperrt", None, &[])
        };
        assert_eq!(palette.take(&locked), None);
        assert!(palette.open);
        assert_eq!(palette.recent, Vec::<String>::new());
    }

    fn frame(zoom: &super::super::zoom::Zoom, choosable: bool) -> Frame<'_> {
        Frame {
            page: Page::Overview,
            folded: false,
            choosable,
            theme: ThemeChoice::System,
            zoom,
            resuming: false,
            calibrating: None,
            identifying: None,
        }
    }

    fn find<'a>(shown: &'a [Shown], key: &str) -> &'a Entry {
        shown
            .iter()
            .flat_map(|group| &group.entries)
            .find(|entry| entry.key == key)
            .expect("listed")
    }

    /// The fold is listed with what it is for and the key, and locked with
    /// the reason where the window is too narrow.
    #[test]
    fn the_fold_is_listed_with_its_key_and_locked_where_the_window_is_too_narrow() {
        let speech = Speech::default();
        let zoom = super::super::zoom::Zoom::default();
        let palette = Commands::default();
        let shown = groups(&Model::default(), &frame(&zoom, true), &palette, &*speech);
        let fold = find(&shown, "sidebar-fold");
        assert_eq!(fold.title, "Seitenleiste einklappen");
        assert_eq!(fold.detail.as_deref(), Some("Mehr Platz für den Inhalt"));
        assert_eq!(fold.shortcut, Some("Strg+B"));
        assert_eq!(fold.icon, Icon::Fold);
        assert!(!fold.disabled);
        let narrow = groups(&Model::default(), &frame(&zoom, false), &palette, &*speech);
        let fold = find(&narrow, "sidebar-fold");
        assert!(fold.disabled);
        assert_eq!(fold.aside.as_deref(), Some("Fenster zu schmal"));
    }

    /// The log page is found by its name and by the words of the level -
    /// "Protokoll", "Log", "Debug" - and runs to the page.
    #[test]
    fn the_log_page_is_found_by_the_words_of_the_level() {
        let speech = Speech::default();
        let zoom = super::super::zoom::Zoom::default();
        let palette = Commands::default();
        let shown = groups(&Model::default(), &frame(&zoom, true), &palette, &*speech);
        let logs = find(&shown, "page:system/logs");
        assert_eq!(logs.title, "Protokoll");
        assert_eq!(logs.run, Run::Go(Page::Logs));
        for typed in ["protokoll", "log", "debug", "ausführlich"] {
            assert!(matches(logs, &parse(typed)), "{typed}");
        }
    }

    /// The three of the zoom, each with where it leads and its key; locked
    /// at the ends of the list and at 100 % (`CommandPalette.commands`).
    #[test]
    fn the_zoom_is_listed_with_where_each_leads_and_locked_where_it_has_nothing_to_do() {
        let speech = Speech::default();
        let palette = Commands::default();
        let zoom = super::super::zoom::Zoom::default();
        let shown = groups(&Model::default(), &frame(&zoom, true), &palette, &*speech);
        assert_eq!(find(&shown, "zoom-in").detail.as_deref(), Some("Auf 110 %"));
        assert_eq!(find(&shown, "zoom-out").detail.as_deref(), Some("Auf 90 %"));
        assert_eq!(find(&shown, "zoom-in").shortcut, Some("Strg+Plus"));
        let reset = find(&shown, "zoom-reset");
        assert!(reset.disabled);
        assert_eq!(reset.aside.as_deref(), Some("bereits 100 %"));
        let top = super::super::zoom::Zoom::from_stored(Some(5.0));
        let shown = groups(&Model::default(), &frame(&top, true), &palette, &*speech);
        assert_eq!(
            find(&shown, "zoom-in").aside.as_deref(),
            Some("größte Stufe")
        );
        assert_eq!(
            find(&shown, "zoom-reset").detail.as_deref(),
            Some("Derzeit 500 %")
        );
        assert!(!find(&shown, "zoom-reset").disabled);
    }

    /// Everything to the BIOS, which acts at once (ADR-0244), where nothing
    /// is with the BIOS yet, and the stop of the service, which asks first,
    /// beside the level of the log, both locked without the service.
    #[test]
    fn the_handover_acts_and_the_stop_asks_and_both_need_the_service() {
        let speech = Speech::default();
        let palette = Commands::default();
        let zoom = super::super::zoom::Zoom::default();
        let shown = groups(&Model::default(), &frame(&zoom, true), &palette, &*speech);
        let release = find(&shown, "release-all");
        // No ellipsis: nothing more is asked before it acts.
        assert_eq!(release.title, "Alles ans BIOS");
        assert_eq!(release.run, Run::Release);
        assert!(release.disabled);
        let stop = find(&shown, "service-stop");
        assert_eq!(stop.title, "Dienst beenden …");
        assert_eq!(stop.run, Run::Stop);
        assert_eq!(stop.aside.as_deref(), Some(speech.needs_service()));
        assert!(matches(stop, &parse("anhalten")));
        let connected = Model {
            connected: true,
            ..Model::default()
        };
        let shown = groups(&connected, &frame(&zoom, true), &palette, &*speech);
        assert!(!find(&shown, "service-stop").disabled);
    }

    /// A line per output this build may write, opening the calibration's
    /// dialog: locked while another output is measured, open to watch the
    /// one measured, found by "Kalibrieren".
    #[test]
    fn every_writable_output_opens_its_calibration_and_the_one_measured_is_watched() {
        let speech = Speech::default();
        let palette = Commands::default();
        let zoom = super::super::zoom::Zoom::default();
        let layout: hwcockpit_ipc::Layout = serde_json::from_value(serde_json::json!({
            "layout": 1,
            "sensors": [],
            "controls": [
                { "id": "lpc/x/control/0", "name": "Fan 1", "min_duty": 0, "supports_zero": true, "stopping_needs_release": false, "writable": true },
                { "id": "lpc/x/control/1", "name": "Fan 2", "min_duty": 0, "supports_zero": true, "stopping_needs_release": false, "writable": true },
                { "id": "gpu/x/cooler/0", "name": "Cooler", "min_duty": 40, "supports_zero": false, "stopping_needs_release": false, "writable": false },
            ],
        }))
        .expect("a layout");
        let model = Model {
            connected: true,
            connection: Some(crate::bridge::Connection {
                connected: true,
                rights: vec![hwcockpit_ipc::Right::Operate],
                ..crate::bridge::Connection::default()
            }),
            layout: Some(layout),
            ..Model::default()
        };
        let shown = groups(&model, &frame(&zoom, true), &palette, &*speech);
        let first = find(&shown, "calibrate:0:lpc/x/control/0");
        assert_eq!(first.title, "Fan 1 kalibrieren …");
        assert_eq!(
            first.detail.as_deref(),
            Some("Öffnet den Kalibrierdialog – erst dort dreht sich etwas.")
        );
        assert_eq!(first.run, Run::Calibrate("lpc/x/control/0".to_owned()));
        assert!(!first.disabled);
        assert!(matches(first, &parse("kalibrieren")));
        assert!(
            shown
                .iter()
                .flat_map(|group| &group.entries)
                .all(|entry| entry.key != "calibrate:2:gpu/x/cooler/0")
        );
        let measuring = Frame {
            calibrating: Some("lpc/x/control/0".to_owned()),
            ..frame(&zoom, true)
        };
        let shown = groups(&model, &measuring, &palette, &*speech);
        let watched = find(&shown, "calibrate:0:lpc/x/control/0");
        assert!(!watched.disabled);
        assert_eq!(watched.aside.as_deref(), Some(speech.calibration_running()));
        let other = find(&shown, "calibrate:1:lpc/x/control/1");
        assert!(other.disabled);
        assert_eq!(other.aside.as_deref(), Some("belegt"));
        assert_eq!(other.detail.as_deref(), Some(speech.another_running()));
    }

    /// The three themes, the one chosen locked.
    #[test]
    fn the_three_themes_are_listed_and_the_one_chosen_is_locked() {
        let speech = Speech::default();
        let palette = Commands::default();
        let zoom = super::super::zoom::Zoom::default();
        let shown = groups(&Model::default(), &frame(&zoom, true), &palette, &*speech);
        let titles: Vec<&str> = ["system", "light", "dark"]
            .iter()
            .map(|word| find(&shown, &format!("theme:{word}")).title.as_str())
            .collect();
        assert_eq!(titles, ["Thema: System", "Thema: Hell", "Thema: Dunkel"]);
        assert!(find(&shown, "theme:system").disabled);
        assert_eq!(
            find(&shown, "theme:dark").run,
            Run::Theme(ThemeChoice::Dark)
        );
    }

    /// A line per profile stored, in the order stored:
    /// the one in force locked with "aktiv", every other with the reason
    /// where the service is not there or the right "Bedienen" is missing
    /// (`held("operate")`), and running one puts it to the switch.
    #[test]
    fn the_profiles_are_listed_and_the_one_in_force_is_locked() {
        use hwcockpit_config::{Config, Mode, Profile};
        use hwcockpit_ipc::{ConfigResult, Right};

        let speech = Speech::default();
        let palette = Commands::default();
        let zoom = super::super::zoom::Zoom::default();
        let mut config = Config::default();
        let regulated = std::collections::BTreeMap::from([(
            "lpc/nct6779d/control/0".to_owned(),
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        )]);
        config.profiles = vec![
            Profile {
                id: "leise".to_owned(),
                name: "Leise".to_owned(),
                assignments: regulated,
            },
            Profile {
                id: "bios".to_owned(),
                name: "BIOS".to_owned(),
                assignments: std::collections::BTreeMap::new(),
            },
        ];
        config.active_profile = Some("leise".to_owned());
        let stored = ConfigResult {
            revision: 1,
            config,
            withheld: Vec::new(),
            board: None,
        };
        let model = |connected: bool, rights: Vec<Right>| Model {
            connected,
            connection: Some(crate::bridge::Connection {
                connected,
                rights,
                ..crate::bridge::Connection::default()
            }),
            profiles: Some(crate::bridge::Profiles::of(&stored)),
            ..Model::default()
        };

        let operating = model(true, vec![Right::Read, Right::Operate]);
        let shown = groups(&operating, &frame(&zoom, true), &palette, &*speech);
        let leise = find(&shown, "profile:leise");
        assert_eq!(leise.title, "Profil „Leise“ aktivieren");
        assert_eq!(leise.aside.as_deref(), Some("aktiv"));
        assert!(leise.disabled);
        let bios = find(&shown, "profile:bios");
        assert!(!bios.disabled);
        assert_eq!(bios.detail.as_deref(), Some(speech.profile()));
        assert_eq!(
            bios.run,
            Run::Profile("bios".to_owned(), "BIOS".to_owned(), true)
        );

        let reading = model(true, vec![Right::Read]);
        let shown = groups(&reading, &frame(&zoom, true), &palette, &*speech);
        assert_eq!(
            find(&shown, "profile:bios").aside.as_deref(),
            Some("Braucht „Bedienen“")
        );
        assert!(find(&shown, "profile:bios").disabled);

        let gone = model(false, Vec::new());
        let shown = groups(&gone, &frame(&zoom, true), &palette, &*speech);
        assert_eq!(
            find(&shown, "profile:bios").aside.as_deref(),
            Some("Braucht den Dienst")
        );
    }

    /// "Zuletzt" lists what was run, as it stands now, and only while
    /// nothing is asked for.
    #[test]
    fn recent_entries_stand_first_while_nothing_is_asked_for() {
        let speech = Speech::default();
        let zoom = super::super::zoom::Zoom::default();
        let mut palette = Commands {
            recent: vec!["log-level".to_owned(), "gone".to_owned()],
            ..Commands::default()
        };
        let shown = groups(&Model::default(), &frame(&zoom, true), &palette, &*speech);
        assert_eq!(shown[0].id, "recent");
        assert_eq!(shown[0].entries.len(), 1, "a gone entry is left out");
        palette.query = "proto".to_owned();
        let shown = groups(&Model::default(), &frame(&zoom, true), &palette, &*speech);
        assert!(shown.iter().all(|group| group.id != "recent"));
        // The log's page by its keyword, and the log level's command.
        assert!(shown.iter().any(|group| group.id == "pages"));
        assert!(shown.iter().any(|group| group.id == "actions"));
    }
}
