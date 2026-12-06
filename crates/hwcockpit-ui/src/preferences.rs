// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the window was, so it opens there again.
//!
//! This matters more here than in most programs. The window is destroyed every
//! time it is closed to the tray (ADR-0218), so without this it would be
//! rebuilt at the default size in the default place several times a day - and
//! a program that forgets where it was put feels careless in a way that is
//! hard to name and easy to notice.
//!
//! Kept in `%AppData%\HardwareCockpit\ui.json`, which is where the data model puts
//! the interface's own preferences: per user, and none of the service's
//! business (`docs/02-architecture/data-model.md`, section 7). A window
//! against the made-up service keeps its own in a folder of its own
//! (`keep_in`).
//!
//! Written when the window closes and, while it is open, a moment after it
//! stopped moving or changing its size (`Settling` in `app.rs`), so that a
//! logoff, an update or a crash does not lose where it stood.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

/// Where the window was and how big.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Place {
    /// Left edge, in physical pixels.
    pub(crate) x: i32,
    /// Top edge, in physical pixels.
    pub(crate) y: i32,
    /// Width in physical pixels.
    pub(crate) width: u32,
    /// Height in physical pixels.
    pub(crate) height: u32,
    /// Whether it was maximised. Then the size above is the one to go back to.
    pub(crate) maximized: bool,
}

/// What the interface remembers between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    /// Where the window was last closed.
    pub(crate) window: Option<Place>,
    /// How the processor's page draws its four groups of cores.
    ///
    /// A string and not an enumeration, because the meaning belongs to the
    /// interface and nothing here reads it: this file stores what the window
    /// asked it to store and hands the same back. An unknown value is the
    /// window's problem to fall back from, and a value this build has never
    /// heard of survives a downgrade that way rather than being thrown out.
    pub(crate) processor_groups: Option<String>,
    /// Which sensors the overview's charts draw (ADR-0093).
    ///
    /// A string for the reason `processor_groups` is one, and here the reason
    /// weighs more: what stands in it is a sensor identifier per line and per
    /// kind of chart, and sensor identifiers belong to the hardware the window
    /// is looking at. A machine whose board was changed has written down names
    /// that mean nothing any more - which is the window's to notice and fill
    /// up from what the service enumerates, not this file's to validate.
    pub(crate) chart_lines: Option<String>,
    /// Which theme was chosen: `light`, `dark`, or `system`.
    ///
    /// A string like the two above, and stored exactly as it came. `None` is
    /// the first start and means the same as `system`: the window follows the
    /// operating system until somebody says otherwise.
    ///
    /// Unlike the two above, this one is **read here as well** - by
    /// [`frame_theme`], to colour the window's own frame (`app.rs`). Anything
    /// this build does not recognise is taken as "follow the system" for the
    /// frame while the string itself is kept, so a value written by a later
    /// build survives a downgrade with nothing worse than a title bar that
    /// follows Windows for a while.
    pub(crate) theme: Option<String>,
    /// How far the window was zoomed, as a factor.
    ///
    /// `None` is every first start and means 1.0. A number here and not a
    /// string, unlike the three above, because this one is not the window's
    /// vocabulary but a quantity the window hands straight to egui
    /// (`set_zoom_factor` in `app.rs`) - and a word it could not parse would
    /// be a window that opens at the wrong size.
    ///
    /// It is remembered for the reason the place above it is: the window is
    /// destroyed every time it is closed to the tray, so anybody who zooms
    /// because their eyes ask for it would set it again several times a day.
    pub(crate) zoom: Option<f64>,
    /// Whether the side bar was folded to its icons by hand (ADR-0098).
    ///
    /// A boolean and not a string, unlike the vocabulary above it: there is
    /// nothing here for a later build to name differently, and the two values
    /// are the whole of what can be meant. `None` is every first start and
    /// means unfolded.
    ///
    /// It says what was *chosen*, not what is drawn. A window too narrow for
    /// the labels folds the bar whatever stands here, and widening it again
    /// brings back the choice this field holds.
    pub(crate) sidebar_folded: Option<bool>,
    /// The address the window last showed, hash and page settings included:
    /// `#/sensors?q=cpu&group=device`.
    ///
    /// A string for the reason `processor_groups` is one, and nothing here
    /// reads it: which page an address names, and whether that page still
    /// exists on this machine, is the window's arithmetic. `None` is every
    /// first start, and the window then opens on the overview.
    ///
    /// Remembered for the reason the place above is: the window is destroyed
    /// every time it is closed to the tray (ADR-0218), and without this it
    /// would come back on the overview with the sensors page's search gone.
    pub(crate) last_page: Option<String>,
    /// Whether the emergency rule taking hold, and a high-priority alarm
    /// being raised, are Windows notifications (ADR-0106, ADR-0114).
    ///
    /// `None` is every first start and means on: the default ADR-0106 sets,
    /// because an emergency nobody hears of at night is the case the
    /// notification exists for. Read through [`Preferences::notifications`],
    /// which says so in one place.
    pub(crate) notify_emergency: Option<bool>,
    /// Whether a connection to the service gone for more than ten seconds is
    /// a Windows notification (ADR-0106). `None` means on, as above.
    pub(crate) notify_service_lost: Option<bool>,
    /// The language the window was set to: `de` or `en` (ADR-0107).
    ///
    /// A string for the reason `theme` is one, and stored exactly as it came.
    /// `None` is a first start without a language chosen in the installer (a
    /// silent installation, a developer's build): the window then follows the
    /// Windows display language (`restore`) and stores nothing, so a change
    /// of the display language is followed until somebody chooses. Where the
    /// installer stored a choice, the first start stores it here
    /// ([`adopt_installer_language`]).
    ///
    /// **Read here as well**, like the theme: the window, the tray, the
    /// tooltip, the file dialogs and the notifications speak it (`words.rs`).
    /// A word this build has no catalogue for is read as none stored - the
    /// display language decides (`wanted_language` in `words/locale.rs`) -
    /// and stays in the file.
    pub(crate) language: Option<String>,
    /// The unit temperatures are shown in: `celsius` or `fahrenheit`
    /// (ADR-0107).
    ///
    /// Only the showing. Every temperature is carried in °C - in the
    /// protocol, in the configuration, in the window's charts - and nothing
    /// that is stored or sent is converted. `None` is every first start and
    /// means °C. Read here as well, for the window, the tooltip and the
    /// emergency's notification (`Unit` in `words/locale.rs`).
    pub(crate) temperature_unit: Option<String>,
    /// Whether the hint "HardwareCockpit keeps running" has gone out on a close of
    /// the window.
    ///
    /// A boolean like `sidebar_folded`: there is nothing for a later build to
    /// name differently. `None` is every first start and every file from
    /// before the hint existed, and means not yet - so somebody updating
    /// from an older build is told once as well, which costs one
    /// notification and is right for whoever never read the setup's last
    /// page. Read and written by the tray only (`tray::after_close`); the
    /// window has no command for it.
    pub(crate) close_hint_shown: Option<bool>,
    /// The number of the notice of what HardwareCockpit can do to the hardware that
    /// this account has read before the setup (ADR-0286; `setup::NOTICE`).
    ///
    /// A number and not a boolean: the notice's text carries one, raised
    /// when the text changes, and an account that read an older text is
    /// shown the newer once. `None` is every account that has
    /// not read any - what one account read says nothing for another, the
    /// file being each account's own.
    pub(crate) notice_read: Option<u32>,
    /// The sensors marked as favourites on the sensors page, by identifier.
    ///
    /// A list and not a string, unlike `chart_lines`: there is one thing in
    /// it, a sensor's identifier, and nothing for a later build to shape
    /// differently - and a list reads in the file as what it is. Like
    /// `chart_lines` it is **not read here**: whether an identifier still
    /// names anything is a question about the hardware in front of the
    /// window. A name the machine no longer reports stays in the file and
    /// marks nothing, and comes back with the sensor.
    ///
    /// `None` is every first start and every file from before the page had
    /// stars, and means no favourites. Read and written through
    /// [`Preferences::sensor_marks`] together with the list below.
    pub(crate) sensor_favourites: Option<Vec<String>>,
    /// The sensors taken out of the sensors page's list, by identifier.
    /// As above; `None` means none is hidden.
    ///
    /// Hidden from that one list and from nothing else: a hidden sensor is
    /// still read, still drawn on its device's page, still what a curve
    /// follows. The page shows them again at a switch, so nothing stored
    /// here can put a sensor out of reach.
    pub(crate) sensor_hidden: Option<Vec<String>>,
    /// Which groups of the sensors page's tree were opened and which were
    /// folded by hand (ADR-0194): the favourites, a device, a kind under a
    /// device, each by the key the window gives it.
    ///
    /// Two lists and not one of the open groups, because what nobody has
    /// touched is not stored at all: it stands as the window first draws it -
    /// the favourites and the devices open, the kinds folded - and a device
    /// that appears later, a drive plugged in, comes in that way too.
    ///
    /// **Not read here**, like the marks above: whether a key still names a
    /// group is a question about the hardware in front of the window, and a
    /// key this machine no longer has stays in the file and folds nothing.
    /// `None` is every first start and every file from before the tree, and
    /// means nothing touched ([`SensorTree::default`]).
    pub(crate) sensor_tree: Option<SensorTree>,
    /// The band each wireless card's connection was last seen in
    /// (ADR-0280), against the card's own description - which the
    /// protocol carries (`NetworkInfo::adapter`) and the number of an
    /// interface does not, Microsoft saying itself that the number does
    /// not last.
    ///
    /// **One pair per card and nothing else:** the channel the search saw
    /// the connection on and the band it saw it in. No name of a network,
    /// no address, no count of anybody - the neighbourhood dies with the
    /// page that searched for it (ADR-0133). The band is shown beside the
    /// channel only while Windows reports that same channel, so a
    /// connection that moves loses it by itself.
    ///
    /// `None` is every first start and every file from before the page
    /// *Wifi*, and means no band is known for any card.
    pub(crate) wireless_bands: Option<Vec<SeenBand>>,
    /// The strip with the log at the foot of the window (ADR-0126): whether
    /// it was open, how high, and whether it followed.
    ///
    /// `None` is every first start and every file from before the strip, and
    /// means closed, at the height the window gives it, not following
    /// ([`LogStrip::default`]). Stored as it came: how high the strip may be
    /// depends on how high the window is at that moment, which the window
    /// knows and this file does not.
    pub(crate) log_strip: Option<LogStrip>,
    /// The span chosen for each chart, in minutes, by the chart's key
    /// (ADR-0293): `{"overview/temperature": 15}`.
    ///
    /// **The choice alone, never a reading**: the history stays in the
    /// service's memory (F-052). Only what somebody chose stands in it; a
    /// chart that is not in it opens on its starting span
    /// (`charts::spans::starting`). Like `chart_lines` it is **not read
    /// here**: which spans a key may take, and whether a key still names a
    /// chart, is the window's arithmetic - a key this build does not know
    /// stays in the map and is written back with it. A value that is no
    /// whole number of minutes is left out, and the rest of the map read as
    /// it stands.
    ///
    /// `None` is every first start and every file from before the spans
    /// could be chosen, and means none chosen.
    #[serde(default, deserialize_with = "minutes_or_none")]
    pub(crate) chart_spans: Option<BTreeMap<String, u32>>,
}

/// The spans of the charts as a file holds them: every entry that is a
/// whole number of minutes, the others left out; none where the field is
/// no map at all.
fn minutes_or_none<'de, D>(deserializer: D) -> Result<Option<BTreeMap<String, u32>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let held = serde_json::Value::deserialize(deserializer)?;
    Ok(held.as_object().map(|entries| {
        entries
            .iter()
            .filter_map(|(key, minutes)| {
                let minutes = u32::try_from(minutes.as_u64()?).ok()?;
                Some((key.clone(), minutes))
            })
            .collect()
    }))
}

/// The strip with the log at the foot of the window, as the window reads and
/// writes it (ADR-0126).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct LogStrip {
    /// Whether the strip was open when the window last said.
    pub(crate) open: bool,
    /// How high it was dragged, in points; `None` where nobody dragged
    /// it, and the window then draws it at its own height. A height that is
    /// no whole number of pixels - a file edited by hand, or written by a
    /// build that meant something else by the field - is none as well, and
    /// the rest of the file is read as it stands.
    #[serde(default, deserialize_with = "whole_or_none")]
    pub(crate) height: Option<u32>,
    /// Whether "Folgen" was on in it. The clock that switch stands for runs
    /// only while the strip is open (ADR-0126, with ADR-0034).
    pub(crate) follow: bool,
}

/// A whole number of pixels, or none for anything else a file may hold
/// there.
fn whole_or_none<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let held = serde_json::Value::deserialize(deserializer)?;
    Ok(held.as_u64().and_then(|height| u32::try_from(height).ok()))
}

/// The marks of the sensors page, as the window reads and writes them:
/// which sensors are favourites, and which are hidden from the list.
///
/// One value for both lists, as [`Notifications`] is one for its two
/// switches: the page asks once when it opens, and a write stores both as
/// they stand, so the file never holds one list from before a click and the
/// other from after it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SensorMarks {
    /// The identifiers of the favourites, in the order they were marked.
    pub(crate) favourites: Vec<String>,
    /// The identifiers of the hidden sensors, in the order they were hidden.
    pub(crate) hidden: Vec<String>,
}

/// What of the sensors page's tree was opened or folded by hand, as the
/// window reads and writes it (ADR-0194).
///
/// A key stands in one list at most: the window takes it out of the other
/// when it puts it in one. A key in neither is drawn as the window draws it
/// first. Both lists stored as given, the way [`SensorMarks`] are; a list
/// missing from the file is an empty one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SensorTree {
    /// The keys of the groups opened by hand.
    pub(crate) open: Vec<String>,
    /// The keys of the groups folded by hand.
    pub(crate) folded: Vec<String>,
}

/// Where one wireless card's connection was last seen (ADR-0280).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SeenBand {
    /// The card's own description, as the service reports it.
    pub(crate) adapter: String,
    /// The channel the search saw the connection on.
    pub(crate) channel: u32,
    /// The band it was seen in, by the code the protocol writes: `2.4`,
    /// `5`, `6`.
    pub(crate) band: String,
}

/// The band to put beside a card's channel, where a search saw this
/// connection on this channel and Windows still reports it (ADR-0280). Read
/// by the network page; written by the page Wifi.
///
/// Stored against the card's own description, because the protocol
/// carries that and not the digest the service recognises an interface
/// by - and the interface's number is the one thing Microsoft says does
/// not last (ADR-0295).
pub(crate) fn band_beside(
    stored: Option<&[SeenBand]>,
    adapter: &str,
    channel_now: Option<u32>,
) -> Option<String> {
    use hwcockpit_ui_core::wireless::{Band, Remembered};

    let seen = stored?.iter().find(|seen| seen.adapter == adapter)?;
    let band = Band::of_code(&seen.band)?;
    Remembered {
        channel: seen.channel,
        band,
    }
    .band_for(channel_now)
    .map(|band| band.code().to_owned())
}

/// The two switches of ADR-0106, as the window and the tray read them.
///
/// A property of this user's window and not of the machine, so they live
/// here and not in the service's configuration (ADR-0106; `data-model.md`,
/// section 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Notifications {
    /// A notification when the emergency rule takes hold, and when the
    /// service raises a high-priority alarm (ADR-0114).
    pub(crate) emergency: bool,
    /// A notification when the service has been gone for more than ten
    /// seconds.
    pub(crate) service_lost: bool,
}

/// Both on, as on a first start: an emergency nobody hears of at night is
/// the case the switches are for (ADR-0106).
impl Default for Notifications {
    fn default() -> Self {
        Self {
            emergency: true,
            service_lost: true,
        }
    }
}

impl Preferences {
    /// The two switches, with what nobody has set taken as on.
    pub(crate) fn notifications(&self) -> Notifications {
        Notifications {
            emergency: self.notify_emergency.unwrap_or(true),
            service_lost: self.notify_service_lost.unwrap_or(true),
        }
    }

    /// Stores both switches as given.
    pub(crate) fn set_notifications(&mut self, wanted: Notifications) {
        self.notify_emergency = Some(wanted.emergency);
        self.notify_service_lost = Some(wanted.service_lost);
    }

    /// The marks of the sensors page, with what nobody has set taken as
    /// none.
    pub(crate) fn sensor_marks(&self) -> SensorMarks {
        SensorMarks {
            favourites: self.sensor_favourites.clone().unwrap_or_default(),
            hidden: self.sensor_hidden.clone().unwrap_or_default(),
        }
    }

    /// Stores both lists as given, an empty one included: a list somebody
    /// emptied is a choice, and it is written down as one.
    pub(crate) fn set_sensor_marks(&mut self, marks: SensorMarks) {
        self.sensor_favourites = Some(marks.favourites);
        self.sensor_hidden = Some(marks.hidden);
    }
}

/// The file a window against the made-up service keeps its preferences in,
/// in place of the person's own: set once, before anything reads them
/// ([`keep_in`]).
#[cfg(feature = "mock")]
static MADE_UP: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keeps the preferences in `folder` for the rest of the process - the
/// made-up service's own folder (`own_folder` in `mock.rs`), so that a run
/// with `--mock` neither reads nor writes the installed window's `ui.json`.
/// Called before anything reads them; a second call changes nothing.
#[cfg(feature = "mock")]
pub(crate) fn keep_in(folder: &Path) {
    let _ = MADE_UP.set(file_in(folder));
}

/// The preferences' file in a folder that holds them.
#[cfg(feature = "mock")]
pub(crate) fn file_in(folder: &Path) -> PathBuf {
    folder.join("ui.json")
}

/// The file the preferences live in - where the command line looks for the
/// language as well (`hwcockpit_platform::desktop::language::preferences_file`,
/// ADR-0240) -, or the made-up service's own (`keep_in`).
fn path() -> Option<PathBuf> {
    #[cfg(feature = "mock")]
    if let Some(file) = MADE_UP.get() {
        return Some(file.clone());
    }
    hwcockpit_platform::desktop::language::preferences_file()
}

/// The window in the theme that was chosen: `light`, `dark`, or the
/// system's for `system`, nothing stored and anything this build does not
/// know (`theme` above).
pub(crate) fn frame_theme(choice: Option<&str>) -> Option<egui::Theme> {
    match choice {
        Some("light") => Some(egui::Theme::Light),
        Some("dark") => Some(egui::Theme::Dark),
        _ => None,
    }
}

/// Reads the preferences, or returns none of them.
///
/// Every failure is the same answer: a file that cannot be read tells
/// nothing about where the window was, and the default place is a perfectly
/// good answer to that. Reading leaves the file alone whatever it holds; a
/// broken one is set aside by the next write ([`update`]).
pub(crate) fn load() -> Preferences {
    match path().map(|file| stored(&file)) {
        Some(Stored::Read(preferences)) => *preferences,
        _ => Preferences::default(),
    }
}

/// What the file's text says, or none of it where it cannot be read.
#[cfg(test)]
fn read(text: &str) -> Preferences {
    serde_json::from_str(text).unwrap_or_default()
}

/// What stands in `ui.json`.
enum Stored {
    /// Its preferences, boxed: they are large beside the other answers.
    Read(Box<Preferences>),
    /// No file yet.
    Missing,
    /// A file whose text is no preferences of this program's: cut off,
    /// edited by hand, or written by a build that meant something else by a
    /// field.
    Broken,
    /// A file that could not be opened - held by another program for a
    /// moment, or refused.
    Unreadable(std::io::Error),
}

/// What stands in `file`.
fn stored(file: &Path) -> Stored {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            serde_json::from_str(&text).map_or(Stored::Broken, |read| Stored::Read(Box::new(read)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Stored::Missing,
        // Bytes that are no text are as broken as text that is no JSON.
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => Stored::Broken,
        Err(error) => Stored::Unreadable(error),
    }
}

/// Changes one thing and writes them all back.
///
/// The only way to save, and that is the point. What stood here was a plain
/// `save` that took a whole `Preferences`, and its one caller built that with
/// a struct literal - so the moment a second preference was added, every
/// window move would have written a record without it and silently thrown the
/// other one away. A closure over what was loaded cannot do that: whatever it
/// does not touch is still there when it returns.
///
/// One at a time. The window's place is saved on the thread that
/// runs the window and a preference of a page on another, and two of these
/// reading the same file and writing it back would lose whichever finished
/// first.
pub(crate) fn update(change: impl FnOnce(&mut Preferences)) {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(file) = path() {
        update_at(&file, change);
    }
}

/// [`update`] on the file at `file`.
///
/// **A broken file is set aside, not written over**.
/// Until 2026-11-11 it was read as none of the preferences and the first
/// change wrote that back, so a file a newer build had written, or one cut
/// off by a power cut before writes were flushed, cost every preference
/// silently. It is moved to `ui.json.broken-<seconds since 1970>` beside
/// the new one and the log says so: it is the only record of what was
/// there. Where it cannot be moved, nothing is written.
///
/// **A file that cannot be opened is not written either**: held by another
/// program for a moment, it still holds every preference, and losing this
/// one change is the smaller loss.
fn update_at(file: &Path, change: impl FnOnce(&mut Preferences)) {
    let mut preferences = match stored(file) {
        Stored::Read(preferences) => *preferences,
        Stored::Missing => Preferences::default(),
        Stored::Broken => match set_aside(file) {
            Ok(aside) => {
                tracing::warn!(
                    file = %file.display(),
                    kept = %aside.display(),
                    "the preferences could not be read - the file is set aside and the defaults stored"
                );
                Preferences::default()
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    file = %file.display(),
                    "the preferences could not be read nor the file set aside - nothing is stored"
                );
                return;
            }
        },
        Stored::Unreadable(error) => {
            tracing::warn!(
                %error,
                file = %file.display(),
                "the preferences could not be opened - nothing is stored"
            );
            return;
        }
    };
    change(&mut preferences);
    save(file, &preferences);
}

/// Moves a broken `file` to `<file>.broken-<seconds since 1970>`, a name
/// that is taken not overwritten, as the service sets aside a configuration
/// it cannot read (`Store::set_aside` in `crates/hwcockpitd/src/settings.rs`).
fn set_aside(file: &Path) -> std::io::Result<PathBuf> {
    let when = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let named = |suffix: &str| {
        let mut name = file.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    let mut aside = named(&format!(".broken-{when}"));
    for attempt in 1..100u32 {
        if !aside.exists() {
            break;
        }
        aside = named(&format!(".broken-{when}-{attempt}"));
    }
    std::fs::rename(file, &aside)?;
    Ok(aside)
}

/// Stores the language chosen in the installer as the window's, where no
/// language is stored yet (decided on 2026-10-09).
///
/// Asked once at start, before the tray says its first word and before the
/// window asks for the stored language (`restore`), so both speak the
/// language somebody picked in the installer rather than the one Windows
/// happens to show. A language stored already - chosen in Settings, or taken
/// over at an earlier start - stays: a later installation in another language
/// changes nothing somebody chose since.
pub(crate) fn adopt_installer_language(ask: impl FnOnce() -> Option<u16>) {
    let Some(language) = installer_choice(load().language.as_deref(), ask) else {
        return;
    };
    update(|preferences| {
        preferences
            .language
            .get_or_insert_with(|| language.to_owned());
    });
}

/// The language to store from the installer's choice: none where one is
/// stored (and then the registry is not asked), `de` for any form of German,
/// `en` for the other language the installer offers.
fn installer_choice(
    stored: Option<&str>,
    ask: impl FnOnce() -> Option<u16>,
) -> Option<&'static str> {
    if stored.is_some() {
        return None;
    }
    ask().map(|id| hwcockpit_platform::desktop::language::Language::of_id(id).code())
}

/// Writes the preferences to `file`.
///
/// Best effort: a window position that could not be saved is not worth
/// bothering anybody about, and there is nothing sensible to do about it
/// but say it in the log.
fn save(file: &Path, preferences: &Preferences) {
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| serde_json::to_string_pretty(preferences).map_err(std::io::Error::other))
        .and_then(|text| replace(file, &text));
    if let Err(error) = written {
        tracing::warn!(%error, file = %file.display(), "the preferences could not be stored");
    }
}

/// Writes `text` beside `file`, flushed to the disk, and moves it into its
/// place with a move that waits for the disk as well.
///
/// A write cut off halfway - the session ending, the power going - left a
/// `ui.json` that did not parse, and every preference with it; the rename
/// either happens or does not. The rename alone was not enough: without the
/// flush the disk may have the new name before the bytes behind it, and a
/// power cut in between left the name over an empty file. Both halves as
/// the service writes its configuration (`write_fresh` in
/// `crates/hwcockpitd/src/folders.rs`,
/// `hwcockpit_platform::folder::replace_through`).
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;

    let fresh = file.with_extension("json.new");
    let mut out = std::fs::File::create(&fresh)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    hwcockpit_platform::folder::replace_through(&fresh, file).map_err(std::io::Error::other)
}

/// A rectangle of the desktop, as a monitor reports it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Area {
    /// Left edge.
    pub(crate) x: i32,
    /// Top edge.
    pub(crate) y: i32,
    /// Width.
    pub(crate) width: u32,
    /// Height.
    pub(crate) height: u32,
}

/// How much of the window's top edge has to be on a monitor to count.
///
/// Enough to grab with the pointer. A window whose title bar is off every
/// screen cannot be moved back by anyone who does not know the keyboard way of
/// doing it.
const GRABBABLE: i32 = 80;

/// Whether a remembered place can still be reached on this desktop.
///
/// The case this exists for: the window was closed on a second monitor that is
/// no longer there, or the screen arrangement changed. Restoring it then would
/// open the window where nobody can see it, and a program that appears not to
/// start is worse than one that forgot where it was.
pub(crate) fn is_reachable(place: &Place, monitors: &[Area]) -> bool {
    if place.width == 0 || place.height == 0 {
        return false;
    }

    // In 64 bits: every value here fits in 32, and no sum of two of them can
    // leave 64. The place comes from `ui.json`, which anybody can edit, and a
    // sum in 32 bits overflowed on numbers near the edge of the type - a
    // panic on the thread that opens the window, in a debug build.
    let grabbable = i64::from(GRABBABLE);
    let (x, y) = (i64::from(place.x), i64::from(place.y));
    let window_right = x + i64::from(place.width);
    monitors.iter().any(|monitor| {
        let right = i64::from(monitor.x) + i64::from(monitor.width);
        let bottom = i64::from(monitor.y) + i64::from(monitor.height);

        // The title bar strip: from the top edge down a little, across enough
        // of the width to be caught by the pointer.
        let overlaps_horizontally =
            window_right - grabbable > i64::from(monitor.x) && x + grabbable < right;
        let overlaps_vertically = y + grabbable > i64::from(monitor.y) && y < bottom;
        overlaps_horizontally && overlaps_vertically
    })
}

/// The zoom a ratio of device pixels stands for on a screen of this scale;
/// the mock reckons its `--mock-zoom` with it (`mock.rs`).
///
/// `None` where the quotient is outside 0.25 to 5 or not a number at all: a
/// zoom stored as zero would open the next window at nothing.
pub(crate) fn zoom_of(ratio: f64, scale: f64) -> Option<f64> {
    let factor = ratio / scale;
    (factor.is_finite() && (0.25..=5.0).contains(&factor)).then_some(factor)
}
/// What to remember of a window that is closed maximised.
///
/// `standing` is what the window reports while it fills a screen: that
/// screen's rectangle, more or less. `known` is the place remembered before,
/// and its size is the one worth keeping - the size the window had before it
/// was maximised, which is what it should go back to when it is restored.
///
/// So the known place stays and only the flag is set - **as long as it lies
/// on the screen the window fills.** The window is put back at the remembered
/// place first and maximised there (`settle` in `tray.rs`), so a place on
/// another screen would maximise it on that other screen: closed filling one
/// panel, opened filling the monitor beside it. Then the size is kept and
/// moved to the middle of the screen it was closed on, cut to that screen
/// where it is larger.
///
/// "Lies on" is asked of the middle of the place, which is close to how
/// Windows chooses the screen to maximise a window on: the one that holds
/// most of it. Without a known place there is nothing better than what the
/// window reports, and without a screen - where none can be named -
/// nothing to compare with; both keep what they kept before this rule.
pub(crate) fn when_maximised(known: Option<Place>, standing: Place, screen: Option<Area>) -> Place {
    let Some(known) = known.filter(|place| place.width > 0 && place.height > 0) else {
        return Place {
            maximized: true,
            ..standing
        };
    };
    let Some(screen) = screen.filter(|area| area.width > 0 && area.height > 0) else {
        return Place {
            maximized: true,
            ..known
        };
    };

    // In 64 bits, for the reason `is_reachable` gives: the place comes from a
    // file anybody can edit.
    let (left, top) = (i64::from(screen.x), i64::from(screen.y));
    let (across, down) = (i64::from(screen.width), i64::from(screen.height));
    let middle_x = i64::from(known.x) + i64::from(known.width) / 2;
    let middle_y = i64::from(known.y) + i64::from(known.height) / 2;
    let on_it = (left..left + across).contains(&middle_x) && (top..top + down).contains(&middle_y);
    if on_it {
        return Place {
            maximized: true,
            ..known
        };
    }

    let width = known.width.min(screen.width);
    let height = known.height.min(screen.height);
    let x = left + (across - i64::from(width)) / 2;
    let y = top + (down - i64::from(height)) / 2;
    Place {
        // Within the screen, and the screen's corner fits the type: it came
        // out of one.
        x: i32::try_from(x).unwrap_or(screen.x),
        y: i32::try_from(y).unwrap_or(screen.y),
        width,
        height,
        maximized: true,
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// "stands open where the stored choice cannot be read": a fold that is
    /// no boolean leaves the file unread, as one that is no JSON does, and
    /// the side bar stands open - what it draws before anything is read in
    /// any case.
    #[test]
    fn the_side_bar_stands_open_where_the_stored_choice_cannot_be_read() {
        for text in [r#"{"sidebar_folded":"ja"}"#, "{", ""] {
            let state = crate::shell::State::from_preferences(&read(text));
            assert!(!state.folded, "{text}");
        }
        let stored = read(r#"{"sidebar_folded":true}"#);
        assert!(crate::shell::State::from_preferences(&stored).folded);
    }

    fn screen() -> Area {
        Area {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }
    }

    fn place(x: i32, y: i32) -> Place {
        Place {
            x,
            y,
            width: 1100,
            height: 720,
            maximized: false,
        }
    }

    #[test]
    fn a_window_in_the_middle_of_a_screen_is_reachable() {
        assert!(is_reachable(&place(400, 200), &[screen()]));
    }

    #[test]
    fn a_window_on_a_monitor_that_is_gone_is_not() {
        // The case this exists for: closed on a second screen, opened after it
        // was unplugged. Restoring it there would look like a program that
        // does not start.
        assert!(!is_reachable(&place(2400, 300), &[screen()]));
    }

    #[test]
    fn a_window_above_the_desktop_is_not_reachable() {
        // Its title bar is off the top, so it cannot be dragged back.
        assert!(!is_reachable(&place(400, -400), &[screen()]));
    }

    #[test]
    fn a_window_hanging_off_the_edge_is_still_reachable() {
        // Most of it is off screen, but enough of the title bar is left to
        // grab. Moving it for the person would be tidying up after them.
        assert!(is_reachable(&place(1800, 100), &[screen()]));
        assert!(is_reachable(&place(-980, 100), &[screen()]));
    }

    #[test]
    fn a_second_monitor_counts() {
        let second = Area {
            x: 1920,
            y: -200,
            width: 2560,
            height: 1440,
        };
        assert!(is_reachable(&place(2400, 300), &[screen(), second]));
    }

    /// A panel at 200 % left of the main monitor.
    fn panel() -> Area {
        Area {
            x: -3200,
            y: 0,
            width: 3200,
            height: 2000,
        }
    }

    /// What a window reports while it fills that panel.
    fn filling_the_panel() -> Place {
        Place {
            x: -3216,
            y: -16,
            width: 3200,
            height: 1900,
            maximized: true,
        }
    }

    #[test]
    fn a_maximised_window_keeps_the_size_it_goes_back_to() {
        // Closed maximised on the screen it was last closed on unmaximised:
        // the place stays, and only the flag is set.
        let known = place(400, 200);
        let filling = Place {
            x: -8,
            y: -8,
            width: 1920,
            height: 1040,
            maximized: true,
        };
        assert_eq!(
            when_maximised(Some(known), filling, Some(screen())),
            Place {
                maximized: true,
                ..known
            }
        );
    }

    #[test]
    fn a_window_maximised_on_another_screen_is_remembered_on_that_screen() {
        // The place known is on the main monitor, the window fills the panel
        // beside it. Kept as it was, the window would open maximised on the
        // main monitor.
        let kept = when_maximised(Some(place(400, 200)), filling_the_panel(), Some(panel()));

        assert!(kept.maximized);
        // The size it goes back to is the one known ...
        assert_eq!((kept.width, kept.height), (1100, 720));
        // ... in the middle of the panel,
        assert_eq!(
            (kept.x, kept.y),
            (-3200 + (3200 - 1100) / 2, (2000 - 720) / 2)
        );
        // which is a place the window can be put back at.
        assert!(is_reachable(&kept, &[panel(), screen()]));
        // And a second close on the same screen changes nothing more.
        assert_eq!(
            when_maximised(Some(kept), filling_the_panel(), Some(panel())),
            kept
        );
    }

    #[test]
    fn a_size_larger_than_the_screen_it_moves_to_is_cut_to_it() {
        let large = Place {
            x: -3000,
            y: 100,
            width: 2800,
            height: 1800,
            maximized: false,
        };
        let filling = Place {
            x: -8,
            y: -8,
            width: 1920,
            height: 1040,
            maximized: true,
        };

        let kept = when_maximised(Some(large), filling, Some(screen()));

        assert_eq!(
            (kept.x, kept.y, kept.width, kept.height),
            (0, 0, 1920, 1080)
        );
    }

    #[test]
    fn a_first_close_maximised_remembers_what_the_window_reports() {
        // Nothing known: the screen's own rectangle is all there is, as it
        // was before the rule above.
        assert_eq!(
            when_maximised(None, filling_the_panel(), Some(panel())),
            filling_the_panel()
        );
    }

    #[test]
    fn a_maximised_window_on_a_screen_nobody_can_name_keeps_the_known_place() {
        let known = place(400, 200);
        assert_eq!(
            when_maximised(Some(known), filling_the_panel(), None),
            Place {
                maximized: true,
                ..known
            }
        );
    }

    #[test]
    fn a_maximised_place_from_an_edited_file_does_not_overflow() {
        // The sums are made in 64 bits: numbers at the edge of the
        // type are a place on no screen, and nothing more.
        let far = Place {
            x: i32::MAX,
            y: i32::MIN,
            width: u32::MAX,
            height: u32::MAX,
            maximized: false,
        };
        let edge = Area {
            x: i32::MAX,
            y: i32::MAX,
            width: u32::MAX,
            height: u32::MAX,
        };

        assert!(when_maximised(Some(far), filling_the_panel(), Some(panel())).maximized);
        assert!(when_maximised(Some(far), filling_the_panel(), Some(edge)).maximized);
    }
    #[test]
    fn the_zoom_is_the_ratio_over_the_screen_s_scale() {
        // 110 % on a screen at 100 %, and the same zoom on one at 200 %: the
        // page sees 1.1 and 2.2, and both are one zoom.
        assert_eq!(zoom_of(1.1, 1.0), Some(1.1));
        assert_eq!(zoom_of(2.2, 2.0), Some(1.1));
        // No zoom at all on a screen at 150 %.
        assert_eq!(zoom_of(1.5, 1.5), Some(1.0));
    }

    #[test]
    fn a_ratio_that_is_no_zoom_is_dropped() {
        // Outside 0.25 to 5, on either side.
        assert_eq!(zoom_of(0.2, 1.0), None);
        assert_eq!(zoom_of(5.5, 1.0), None);
        // The bounds themselves are zooms.
        assert_eq!(zoom_of(0.25, 1.0), Some(0.25));
        assert_eq!(zoom_of(5.0, 1.0), Some(5.0));
        // And what is no number: a ratio the page could not read, a scale of
        // nothing.
        assert_eq!(zoom_of(f64::NAN, 1.0), None);
        assert_eq!(zoom_of(1.0, 0.0), None);
        assert_eq!(zoom_of(0.0, 0.0), None);
    }
    #[test]
    fn a_place_with_no_size_is_refused() {
        // From a file somebody edited, or an older build. A window of nothing
        // is not a window.
        let empty = Place {
            x: 100,
            y: 100,
            width: 0,
            height: 0,
            maximized: false,
        };
        assert!(!is_reachable(&empty, &[screen()]));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "every field of the file, written and read back"
    )]
    fn preferences_survive_the_round_trip() {
        let preferences = Preferences {
            window: Some(place(120, 80)),
            processor_groups: Some("bands".to_owned()),
            chart_lines: Some(r#"{"temperature":["cpu/0/temp/package"]}"#.to_owned()),
            theme: Some("light".to_owned()),
            zoom: Some(1.5),
            sidebar_folded: Some(true),
            last_page: Some("#/sensors?q=cpu&group=device".to_owned()),
            notify_emergency: Some(true),
            notify_service_lost: Some(false),
            language: Some("de".to_owned()),
            temperature_unit: Some("fahrenheit".to_owned()),
            close_hint_shown: Some(true),
            notice_read: Some(1),
            sensor_favourites: Some(vec!["cpu/0/temp/package".to_owned()]),
            sensor_hidden: Some(vec![
                "lpc/nct6798d/voltage/7".to_owned(),
                "lpc/nct6798d/fan/5".to_owned(),
            ]),
            sensor_tree: Some(SensorTree {
                open: vec!["kind:cpu/0|voltage".to_owned()],
                folded: vec!["favourites".to_owned(), "device:lpc/nct6798d".to_owned()],
            }),
            wireless_bands: Some(vec![SeenBand {
                adapter: "Intel(R) Wi-Fi 6E AX211 160MHz".to_owned(),
                channel: 116,
                band: "5".to_owned(),
            }]),
            log_strip: Some(LogStrip {
                open: true,
                height: Some(180),
                follow: true,
            }),
            chart_spans: Some(BTreeMap::from([
                ("overview/temperature".to_owned(), 15),
                ("processor/history".to_owned(), 360),
            ])),
        };
        let text = serde_json::to_string(&preferences).expect("serialise");
        let read: Preferences = serde_json::from_str(&text).expect("parse");
        assert_eq!(read.window, preferences.window);
        assert_eq!(read.processor_groups.as_deref(), Some("bands"));
        assert_eq!(
            read.chart_lines.as_deref(),
            Some(r#"{"temperature":["cpu/0/temp/package"]}"#),
            "the window gets back exactly what it wrote, braces and all"
        );
        assert_eq!(read.theme.as_deref(), Some("light"));
        assert_eq!(read.zoom, Some(1.5));
        assert_eq!(read.sidebar_folded, Some(true));
        assert_eq!(
            read.last_page.as_deref(),
            Some("#/sensors?q=cpu&group=device"),
            "the address comes back as it was written, settings and all"
        );
        assert_eq!(
            read.notifications(),
            Notifications {
                emergency: true,
                service_lost: false,
            },
            "each switch comes back as it was set"
        );
        assert_eq!(read.language.as_deref(), Some("de"));
        assert_eq!(read.temperature_unit.as_deref(), Some("fahrenheit"));
        assert_eq!(
            read.log_strip,
            Some(LogStrip {
                open: true,
                height: Some(180),
                follow: true,
            }),
            "the strip comes back open, as high and following as it was left"
        );
        assert_eq!(
            read.close_hint_shown,
            Some(true),
            "a hint told once stays told"
        );
        assert_eq!(
            read.notice_read,
            Some(1),
            "nor is a notice read shown again"
        );
        assert_eq!(
            read.sensor_marks(),
            SensorMarks {
                favourites: vec!["cpu/0/temp/package".to_owned()],
                hidden: vec![
                    "lpc/nct6798d/voltage/7".to_owned(),
                    "lpc/nct6798d/fan/5".to_owned(),
                ],
            },
            "the marks of the sensors page come back, each list in its order"
        );
        assert_eq!(
            read.sensor_tree,
            Some(SensorTree {
                open: vec!["kind:cpu/0|voltage".to_owned()],
                folded: vec!["favourites".to_owned(), "device:lpc/nct6798d".to_owned()],
            }),
            "what was opened and folded in the tree comes back, each list in its order"
        );
        assert_eq!(
            read.chart_spans,
            Some(BTreeMap::from([
                ("overview/temperature".to_owned(), 15),
                ("processor/history".to_owned(), 360),
            ])),
            "the span chosen for each chart comes back, and nothing else of the charts"
        );
    }

    /// No span was chosen until somebody chooses one (ADR-0293): on a first
    /// start and in a file from before the spans; and in a file edited by
    /// hand, an entry that is no whole number of minutes is left out and the
    /// rest read as it stands.
    #[test]
    fn the_spans_are_read_as_far_as_they_are_minutes() {
        assert!(Preferences::default().chart_spans.is_none());
        let older: Preferences = serde_json::from_str(r#"{"theme":"dark"}"#).expect("parse");
        assert!(older.chart_spans.is_none());

        let edited: Preferences = serde_json::from_str(
            r#"{"theme":"dark","chart_spans":{"overview/speed":15,"memory/hour":"lang","network/hour":-5,"later/chart":360}}"#,
        )
        .expect("a file with an entry that is no number");
        assert_eq!(
            edited.chart_spans,
            Some(BTreeMap::from([
                ("later/chart".to_owned(), 360),
                ("overview/speed".to_owned(), 15),
            ]))
        );
        assert_eq!(edited.theme.as_deref(), Some("dark"), "the rest is read");

        let wrong: Preferences =
            serde_json::from_str(r#"{"chart_spans":[5,15]}"#).expect("a list where a map belongs");
        assert!(wrong.chart_spans.is_none());
    }

    /// Nothing in the tree was opened or folded by hand until somebody does
    /// (ADR-0194) - on a first start, in a file from before the tree, and in
    /// a file a later build wrote with a list this one does not know.
    #[test]
    fn nothing_in_the_tree_is_touched_by_default() {
        assert!(Preferences::default().sensor_tree.is_none());
        let older: Preferences = serde_json::from_str(r#"{"theme":"dark"}"#).expect("parse");
        assert!(older.sensor_tree.is_none());
        assert_eq!(older.sensor_tree.unwrap_or_default(), SensorTree::default());

        let half: Preferences =
            serde_json::from_str(r#"{"sensor_tree":{"folded":["favourites"],"wider":[1]}}"#)
                .expect("a list missing and one unknown");
        assert_eq!(
            half.sensor_tree,
            Some(SensorTree {
                open: Vec::new(),
                folded: vec!["favourites".to_owned()],
            }),
            "a missing list is an empty one, and an unknown one is passed over"
        );
    }

    /// Both lists are stored as given, an emptied one included, and the
    /// shape the window hands over is the shape the command reads.
    #[test]
    fn the_tree_is_stored_as_given() {
        let preferences = Preferences {
            sensor_tree: Some(SensorTree {
                open: vec!["kind:storage/0|temperature".to_owned()],
                folded: Vec::new(),
            }),
            ..Preferences::default()
        };
        let text = serde_json::to_string(&preferences).expect("serialise");
        assert!(
            text.contains(r#""sensor_tree":{"open":["kind:storage/0|temperature"],"folded":[]}"#),
            "{text}"
        );
        let tree: SensorTree = serde_json::from_str(r#"{"open":["a"],"folded":["b","c"]}"#)
            .expect("the window's own shape");
        assert_eq!(tree.open, ["a"]);
        assert_eq!(tree.folded, ["b", "c"]);
    }

    /// No sensor is a favourite and none is hidden until somebody says so -
    /// on a first start, and in a file from before the page had
    /// stars.
    #[test]
    fn no_sensor_is_marked_by_default() {
        assert_eq!(
            Preferences::default().sensor_marks(),
            SensorMarks::default()
        );
        let older: Preferences = serde_json::from_str(r#"{"theme":"dark"}"#).expect("parse");
        assert!(older.sensor_favourites.is_none() && older.sensor_hidden.is_none());
        assert_eq!(older.sensor_marks(), SensorMarks::default());
    }

    /// Both lists are stored as given, and one that was emptied is stored
    /// empty rather than left out: taking the last star off is a choice.
    #[test]
    fn the_marks_are_stored_as_given() {
        let mut preferences = Preferences::default();
        preferences.set_sensor_marks(SensorMarks {
            favourites: vec!["cpu/0/temp/package".to_owned()],
            hidden: Vec::new(),
        });
        let text = serde_json::to_string(&preferences).expect("serialise");
        assert!(
            text.contains(r#""sensor_favourites":["cpu/0/temp/package"]"#),
            "{text}"
        );
        assert!(text.contains(r#""sensor_hidden":[]"#), "{text}");
        let read: Preferences = serde_json::from_str(&text).expect("parse");
        assert_eq!(
            read.sensor_favourites,
            Some(vec!["cpu/0/temp/package".to_owned()])
        );
        assert_eq!(read.sensor_hidden, Some(Vec::new()));

        // What the window hands over is what the command reads: the type it
        // carries takes the names the window writes.
        let marks: SensorMarks =
            serde_json::from_str(r#"{"favourites":["a/b"],"hidden":["c/d","e/f"]}"#)
                .expect("the window's own shape");
        assert_eq!(marks.favourites, ["a/b"]);
        assert_eq!(marks.hidden, ["c/d", "e/f"]);
    }

    /// Both notifications are on until somebody switches one off (ADR-0106).
    #[test]
    fn the_notifications_are_on_by_default() {
        let fresh = Preferences::default();
        assert_eq!(
            fresh.notifications(),
            Notifications {
                emergency: true,
                service_lost: true,
            }
        );
        let older: Preferences = serde_json::from_str(r#"{"theme":"dark"}"#).expect("parse");
        assert!(
            older.notifications().emergency && older.notifications().service_lost,
            "a file from before the switches existed means both on"
        );
    }

    /// Switching one off is stored as a choice and survives the file.
    #[test]
    fn a_switched_off_notification_stays_off() {
        let mut preferences = Preferences::default();
        preferences.set_notifications(Notifications {
            emergency: false,
            service_lost: true,
        });
        let text = serde_json::to_string(&preferences).expect("serialise");
        let read: Preferences = serde_json::from_str(&text).expect("parse");
        assert_eq!(read.notify_emergency, Some(false));
        assert_eq!(read.notify_service_lost, Some(true));
        assert_eq!(
            read.notifications(),
            Notifications {
                emergency: false,
                service_lost: true,
            }
        );
    }

    /// Changing one preference leaves the others where they were.
    ///
    /// The whole reason `update` takes a closure. Written as a struct
    /// literal - which is what stood here before there was a second
    /// preference - every window move would have written a record without
    /// the other one and thrown it silently away.
    #[test]
    fn changing_one_preference_keeps_the_rest() {
        let mut preferences = Preferences {
            window: Some(place(120, 80)),
            processor_groups: Some("bands".to_owned()),
            chart_lines: Some("{}".to_owned()),
            theme: Some("system".to_owned()),
            zoom: None,
            sidebar_folded: Some(true),
            last_page: Some("#/curves".to_owned()),
            notify_emergency: Some(false),
            notify_service_lost: None,
            language: Some("de".to_owned()),
            temperature_unit: Some("fahrenheit".to_owned()),
            close_hint_shown: Some(true),
            notice_read: Some(1),
            sensor_favourites: Some(vec!["cpu/0/temp/package".to_owned()]),
            sensor_hidden: Some(vec!["lpc/nct6798d/fan/5".to_owned()]),
            sensor_tree: Some(SensorTree {
                open: Vec::new(),
                folded: vec!["device:cpu/0".to_owned()],
            }),
            wireless_bands: None,
            log_strip: Some(LogStrip {
                open: true,
                height: None,
                follow: false,
            }),
            chart_spans: Some(BTreeMap::from([("overview/speed".to_owned(), 60)])),
        };

        // What `update` does to what it loaded, without touching the disk.
        let change = |preferences: &mut Preferences| {
            preferences.window = Some(place(300, 200));
        };
        change(&mut preferences);

        assert_eq!(preferences.window, Some(place(300, 200)));
        assert_eq!(
            preferences.processor_groups.as_deref(),
            Some("bands"),
            "the shape of the groups is not the window's to forget"
        );
        assert_eq!(
            preferences.chart_lines.as_deref(),
            Some("{}"),
            "nor are the lines of the charts"
        );
        assert_eq!(
            preferences.sidebar_folded,
            Some(true),
            "nor whether the side bar was folded"
        );
        assert_eq!(
            preferences.last_page.as_deref(),
            Some("#/curves"),
            "nor the page it was showing"
        );
        assert_eq!(
            preferences.notify_emergency,
            Some(false),
            "nor a notification somebody switched off"
        );
        assert_eq!(
            (
                preferences.language.as_deref(),
                preferences.temperature_unit.as_deref()
            ),
            (Some("de"), Some("fahrenheit")),
            "nor the language and the unit"
        );
        assert_eq!(
            preferences.close_hint_shown,
            Some(true),
            "nor that the hint on closing has gone out"
        );
        assert_eq!(
            preferences.notice_read,
            Some(1),
            "nor which notice was read"
        );
        assert_eq!(
            preferences.sensor_marks(),
            SensorMarks {
                favourites: vec!["cpu/0/temp/package".to_owned()],
                hidden: vec!["lpc/nct6798d/fan/5".to_owned()],
            },
            "nor the favourites and the hidden sensors"
        );
        assert_eq!(
            preferences.sensor_tree,
            Some(SensorTree {
                open: Vec::new(),
                folded: vec!["device:cpu/0".to_owned()],
            }),
            "nor what was folded in the sensors' tree"
        );
    }

    #[test]
    fn a_file_from_an_older_build_still_loads() {
        // Unknown fields are ignored and missing ones default, so a file
        // written before a field existed does not cost the person their
        // window position.
        let read: Preferences =
            serde_json::from_str(r#"{"window":null,"theme":"dark"}"#).expect("parse");
        assert!(read.window.is_none());
        assert!(
            read.last_page.is_none(),
            "a file from before the page was remembered opens on the overview"
        );
        assert!(
            read.language.is_none() && read.temperature_unit.is_none(),
            "a file from before the language was stored follows Windows, in °C"
        );
        assert!(
            read.close_hint_shown.is_none(),
            "a file from before the hint existed has not had it"
        );
        assert!(
            read.notice_read.is_none(),
            "a file from before the notice existed has read none"
        );
        assert!(
            read.sensor_favourites.is_none() && read.sensor_hidden.is_none(),
            "a file from before the sensors page had stars marks no sensor"
        );
        assert!(
            read.sensor_tree.is_none(),
            "a file from before the tree has nothing in it opened or folded"
        );
    }

    /// A place written by hand at the edge of the type is answered, not a
    /// panic.
    #[test]
    fn a_place_at_the_edge_of_the_numbers_is_simply_unreachable() {
        let far = Place {
            x: i32::MAX,
            y: i32::MAX,
            width: u32::MAX,
            height: u32::MAX,
            maximized: false,
        };
        assert!(!is_reachable(&far, &[screen()]));
        let before = Place {
            x: i32::MIN,
            y: i32::MIN,
            ..far
        };
        assert!(!is_reachable(&before, &[screen()]));
    }

    /// The installer's choice becomes the stored language on a first start,
    /// as the window's word for it.
    #[test]
    fn the_installer_s_language_is_taken_where_none_is_stored() {
        // German in any region, and English, as the installer writes them.
        assert_eq!(installer_choice(None, || Some(1031)), Some("de"));
        assert_eq!(installer_choice(None, || Some(2055)), Some("de"));
        assert_eq!(installer_choice(None, || Some(1033)), Some("en"));
        // Nothing chosen in the installer: nothing stored, the window keeps
        // following Windows.
        assert_eq!(installer_choice(None, || None), None);
    }

    /// A language chosen since - in Settings or at an earlier start - is
    /// never replaced, and the registry is not even asked.
    #[test]
    fn a_stored_language_outranks_the_installer() {
        for stored in ["de", "en", "fr"] {
            let choice = installer_choice(Some(stored), || {
                panic!("the installer is asked only where nothing is stored")
            });
            assert_eq!(choice, None, "{stored}");
        }
    }

    /// The file is replaced whole, and nothing is left beside it.
    #[test]
    fn the_file_is_replaced_whole() {
        let folder = std::env::temp_dir().join(format!("hwcockpit-ui-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = folder.join("ui.json");
        std::fs::write(&file, "the old one, longer than the new").expect("written");

        replace(&file, "{}").expect("replaced");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "{}");
        assert!(
            !folder.join("ui.json.new").exists(),
            "nothing left beside it"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A folder of a test's own, removed again when it is done.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!(
                "hwcockpit-ui-preferences-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }

        /// The files in it, by name, sorted.
        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .expect("the folder")
                .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                .collect();
            names.sort_unstable();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A file that is no preferences - cut off, or no text at all - is set
    /// aside under `ui.json.broken-<seconds>` with what it held, and the
    /// change is stored over the defaults beside it.
    #[test]
    fn a_broken_file_is_set_aside_and_not_written_over() {
        for (name, broken) in [
            ("cut", b"{\"theme\": \"li".as_slice()),
            ("bytes", b"\xff\xfe\x00 not text".as_slice()),
        ] {
            let scratch = Scratch::new(name);
            let file = scratch.0.join("ui.json");
            std::fs::write(&file, broken).expect("written");

            update_at(&file, |preferences| {
                preferences.theme = Some("dark".to_owned());
            });

            let names = scratch.names();
            assert_eq!(names.len(), 2, "{name}: {names:?}");
            assert_eq!(names[0], "ui.json", "{name}");
            assert!(names[1].starts_with("ui.json.broken-"), "{name}: {names:?}");
            assert_eq!(
                std::fs::read(scratch.0.join(&names[1])).expect("the file set aside"),
                broken,
                "{name}: kept as it was"
            );
            let Stored::Read(stored) = stored(&file) else {
                panic!("{name}: the new file reads");
            };
            assert_eq!(stored.theme.as_deref(), Some("dark"), "{name}");
        }
    }

    /// A file that reads is changed in place and nothing is set aside; no
    /// file yet is the defaults with the change.
    #[test]
    fn a_file_that_reads_is_changed_in_place() {
        let scratch = Scratch::new("reads");
        let file = scratch.0.join("ui.json");
        update_at(&file, |preferences| preferences.zoom = Some(1.25));
        update_at(&file, |preferences| {
            preferences.theme = Some("light".to_owned());
        });
        assert_eq!(scratch.names(), ["ui.json"]);
        let Stored::Read(stored) = stored(&file) else {
            panic!("the file reads");
        };
        assert_eq!(stored.zoom, Some(1.25), "the first change kept");
        assert_eq!(stored.theme.as_deref(), Some("light"));
    }

    /// Set aside twice in the same second, the second file takes a name of
    /// its own rather than the first one's.
    #[test]
    fn a_name_set_aside_already_is_not_taken() {
        let scratch = Scratch::new("twice");
        let file = scratch.0.join("ui.json");
        for text in ["first", "second"] {
            std::fs::write(&file, text).expect("written");
            set_aside(&file).expect("set aside");
        }
        let names = scratch.names();
        assert_eq!(names.len(), 2, "{names:?}");
        let texts: Vec<String> = names
            .iter()
            .map(|name| std::fs::read_to_string(scratch.0.join(name)).expect("read"))
            .collect();
        assert!(texts.contains(&"first".to_owned()), "{texts:?}");
        assert!(texts.contains(&"second".to_owned()), "{texts:?}");
    }

    /// "takes a stored height of %s for no height at all": nought, a
    /// negative, what a NaN is written as and a figure in quotes - a file
    /// edited by hand, or written by a build that meant something else by the
    /// field. The strip comes back as it was left, at its own height, and the
    /// rest of the file is read as it stands.
    #[test]
    fn a_stored_height_that_is_no_whole_number_of_pixels_is_no_height() {
        for height in ["0", "-40", "null", "\"233\"", "1.5", "99999999999"] {
            let text = format!(
                r#"{{"theme":"dark","log_strip":{{"open":true,"height":{height},"follow":true}}}}"#
            );
            let read: Preferences = serde_json::from_str(&text).expect("parse");
            assert_eq!(read.theme.as_deref(), Some("dark"), "{height}");
            let stored = read.log_strip.expect("the strip as it was left");
            assert!(stored.open && stored.follow, "{height}");
            let mut strip = crate::shell::strip::Strip::from_stored(Some(stored));
            strip.measure(egui::vec2(1240.0, 760.0));
            assert_eq!(
                strip.drawn(),
                crate::shell::strip::DEFAULT_HEIGHT,
                "{height}"
            );
        }
        let read: Preferences =
            serde_json::from_str(r#"{"log_strip":{"open":false,"follow":false}}"#).expect("parse");
        assert_eq!(read.log_strip.map(|strip| strip.height), Some(None));
    }
}
