// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which language the window speaks, how it writes numbers and dates, and in
//! which unit it shows a temperature (NF-012, ADR-0107).
//!
//! # Chosen from what `ui.json` holds
//!
//! - **The language** stored (`language`); where nobody has chosen, the
//!   Windows display language - German where it is German, English otherwise
//!   (ADR-0107, [`wanted_language`]), asked of Windows
//!   (`GetUserDefaultUILanguage`, [`display_tag`]). Every [`Language`] has a
//!   catalogue - the type says so -, so a stored language always has one.
//! - **The tag** numbers and dates are written for: the display language
//!   itself where it is a form of the language spoken (`de-AT` for German on
//!   an Austrian Windows), the language's own tag otherwise ([`tag_for`]).
//! - **The unit** temperatures are shown in (`temperature_unit`): °C unless
//!   °F was chosen ([`Unit::from_stored`]).
//!
//! # Numbers and dates as ICU writes them
//!
//! A [`Form`] per tag holds how ICU's locale data writes numbers and dates
//! for that tag - the separators, the grouping and the pattern of each
//! shape of a moment the catalogue asks for -, for every German and English
//! display language Windows has, and [`Locale::figure`] and
//! [`Locale::moment`] write by it. A number is rounded half away from zero
//! on its shortest decimal form, as ICU rounds it: 1.005 to two places is
//! "1,01", where `format!` would say "1,00".
//!
//! # Temperatures
//!
//! Carried in °C everywhere - in the protocol, the configuration, the data a
//! chart draws. Only the window's edge converts, through the functions of
//! [`Locale`], and no sentence writes "°C" itself (the test
//! `no_source_writes_a_unit_or_a_tag_of_its_own` below). One unit for
//! everything a person reads and types (ADR-0115).
//!
//! - **Shown** (`temperature`, `temperature_delta`, `to_shown`,
//!   `to_shown_delta`, `temperature_symbol`, `delta_symbol`): a reading, a
//!   threshold, a curve's point, a difference - in the unit chosen.
//! - **Entered** (`from_shown`, `from_shown_delta`, `to_field`,
//!   `to_field_delta`): the way back. Nothing is rounded on the way in: a
//!   point typed as 130 °F is stored as 54.44… °C and reads back as 130 °F. A
//!   difference is converted by the factor alone, without the 32 °F offset.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_platform::LocalMoment;

use crate::preferences::Preferences;

/// A language the window may be set to (`ui.json`, `language`): the one
/// every part of HardwareCockpit speaks, the command line among them (ADR-0240), so
/// it is `hwcockpit_platform`'s.
pub(crate) use hwcockpit_platform::desktop::language::Language;

/// The languages that can be chosen, in the order a row offers them
/// (`LANGUAGES`; the settings page's row "Sprache").
pub(crate) const LANGUAGES: [Language; 2] = [Language::German, Language::English];

/// A unit a temperature may be shown in (`ui.json`, `temperature_unit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Unit {
    /// Degrees Celsius, which is what every temperature is carried in.
    #[default]
    Celsius,
    /// Degrees Fahrenheit, converted for showing and for nothing else.
    Fahrenheit,
}

/// The units, in the order the settings page offers them
/// (`TEMPERATURE_UNITS`).
pub(crate) const TEMPERATURE_UNITS: [Unit; 2] = [Unit::Celsius, Unit::Fahrenheit];

impl Unit {
    /// The unit a stored word names: °F where it says so, °C for
    /// anything else - nothing stored is every first start, and a word this
    /// build does not know comes from a later one; the word itself stays in
    /// the file.
    pub(crate) fn from_stored(word: Option<&str>) -> Self {
        if word == Some("fahrenheit") {
            Self::Fahrenheit
        } else {
            Self::Celsius
        }
    }

    /// The word it is stored under.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Celsius => "celsius",
            Self::Fahrenheit => "fahrenheit",
        }
    }

    /// Its symbol: "°C" or "°F".
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Celsius => "°C",
            Self::Fahrenheit => "°F",
        }
    }
}

/// The language somebody wants: the stored choice where there is one this
/// build recognises, otherwise the display language - German where it is
/// German, English otherwise (ADR-0107).
///
/// The chain every part of HardwareCockpit follows
/// (`hwcockpit_platform::desktop::language::account_language`), with nothing
/// to ask of the installer: its choice was stored before the window asks
/// (`adopt_installer_language` in `preferences.rs`).
pub(crate) fn wanted_language(stored: Option<&str>, display: &str) -> Language {
    hwcockpit_platform::desktop::language::account_language(
        stored,
        || None,
        || {
            if display.to_lowercase().starts_with("de") {
                Language::German
            } else {
                Language::English
            }
        },
    )
}

/// A display language written as a BCP 47 tag, canonical in its case:
/// "de-AT", "en-029". `None` for what is no tag: an empty string, a word
/// with a space.
fn canonical(display: &str) -> Option<String> {
    let mut parts = display.split('-');
    let primary = parts.next()?;
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut tag = primary.to_ascii_lowercase();
    for part in parts {
        if !(2..=8).contains(&part.len()) || !part.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        tag.push('-');
        // A region is written in capitals, as BCP 47 writes it; a region of
        // digits ("029") has none.
        if part.len() == 2 {
            tag.push_str(&part.to_ascii_uppercase());
        } else {
            tag.push_str(&part.to_ascii_lowercase());
        }
    }
    Some(tag)
}

/// The tag numbers and dates are written for, as the form this
/// build holds for it.
///
/// The display language itself where it is a form of the language spoken -
/// an Austrian Windows keeps its own dates in a German window - and the
/// language's tag otherwise: a German window on an English Windows writes
/// "1.200,5", not "1,200.5". A display language that is no tag is no form of
/// anything, and neither is one this build holds no form for: ICU knows
/// more tags than Windows has display languages, and those are not asked for.
pub(crate) fn tag_for(language: Language, display: &str) -> &'static Form {
    let own = || {
        FORMS
            .iter()
            .find(|form| form.tag == own_tag(language))
            .unwrap_or(&FORMS[0])
    };
    let Some(tag) = canonical(display) else {
        return own();
    };
    if tag.split('-').next() != Some(language.code()) {
        return own();
    }
    FORMS
        .iter()
        .find(|form| form.tag == tag)
        .unwrap_or_else(own)
}

/// The tag a language writes numbers and dates for where the display
/// language is another one (`TAGS`): German as in Germany, English as in
/// Britain - the spelling the project's own documents use (`README.md`).
fn own_tag(language: Language) -> &'static str {
    match language {
        Language::German => "de-DE",
        Language::English => "en-GB",
    }
}

/// The display language Windows reports, as a tag: the form of German or
/// English it names, "de" or "en" for one of either this build holds no
/// form for, and nothing for any other language - which [`wanted_language`]
/// and [`tag_for`] both read as no German.
pub(crate) fn display_tag(id: Option<u16>) -> &'static str {
    let Some(id) = id else {
        return "";
    };
    if let Some(form) = FORMS.iter().find(|form| form.windows == id) {
        return form.tag;
    }
    match id & 0x03ff {
        0x07 => "de",
        0x09 => "en",
        _ => "",
    }
}

/// The display language a test reads in place of the one Windows reports,
/// so that a test reads the same words on every Windows - an English one
/// included, such as the CI's.
#[cfg(test)]
pub(crate) const TEST_DISPLAY: &str = "de-DE";

/// The display language of this Windows, as a tag ([`display_tag`]); in a
/// test, `TEST_DISPLAY`, which only a test build holds.
pub(crate) fn windows_display() -> &'static str {
    #[cfg(not(test))]
    {
        display_tag(hwcockpit_platform::desktop::language::display_language())
    }
    #[cfg(test)]
    {
        TEST_DISPLAY
    }
}

/// What a shown temperature is rounded to (`Places`): whole by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Places {
    /// The places after the decimal separator, at most.
    pub(crate) places: usize,
    /// All of them written, trailing noughts as well.
    pub(crate) fixed: bool,
}

impl Places {
    /// So many places at most: `{ places: n }`.
    pub(crate) const fn to(places: usize) -> Self {
        Self {
            places,
            fixed: false,
        }
    }

    /// So many places, always: `{ places: n, fixed: true }`.
    pub(crate) const fn fixed(places: usize) -> Self {
        Self {
            places,
            fixed: true,
        }
    }

    /// The digits a reading is written with, the minus only below nought
    /// ([`Sign::Negative`]), because a reading of -0.3 °C rounded to whole
    /// degrees is "0" and not "-0".
    fn digits(self) -> Digits {
        Digits {
            least: if self.fixed { self.places } else { 0 },
            most: self.places,
            grouping: true,
            sign: Sign::Negative,
        }
    }
}

/// When a minus is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sign {
    /// For every negative number, a negative nought as well: ICU's
    /// default, "-0" for -0.3 rounded to whole.
    Auto,
    /// Only where the number rounded is below nought.
    Negative,
}

/// How a number is written, as far as the window asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Digits {
    /// At least so many places after the separator.
    pub(crate) least: usize,
    /// At most so many places after the separator.
    pub(crate) most: usize,
    /// Separators between the thousands.
    pub(crate) grouping: bool,
    /// When a minus is written.
    pub(crate) sign: Sign,
}

impl Default for Digits {
    /// What ICU does unasked: up to three places, grouped.
    fn default() -> Self {
        Self {
            least: 0,
            most: 3,
            grouping: true,
            sign: Sign::Auto,
        }
    }
}

impl Digits {
    /// Up to so many places.
    pub(crate) fn most(most: usize) -> Self {
        Self {
            most,
            ..Self::default()
        }
    }

    /// Exactly so many places.
    pub(crate) fn exactly(places: usize) -> Self {
        Self {
            least: places,
            most: places,
            ..Self::default()
        }
    }

    /// Without separators between the thousands.
    pub(crate) fn ungrouped(self) -> Self {
        Self {
            grouping: false,
            ..self
        }
    }
}

/// What of a moment is written - the shapes the catalogue asks for, each
/// with two digits for all but the year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moment {
    /// Hours, minutes and seconds: "09:06:04" (`moment`).
    Time,
    /// Hours and minutes: "09:06".
    ShortTime,
    /// The day and the month with the time to the second: "12.10., 09:06:04"
    /// (`moment_with_day`).
    DayTime,
    /// The day and the month with hours and minutes: "12.10., 09:06".
    DayShortTime,
    /// The whole date with hours and minutes: "12.10.2026, 09:06"
    /// (`backup_taken`).
    DateTime,
    /// The whole date: "12.10.2026".
    Date,
}

/// How one tag writes the shapes of a moment: a pattern each, `{y}` the
/// year, `{M}` the month, `{d}` the day, `{h}` `{m}` `{s}` the time and
/// `{a}` the half of the day.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Moments {
    time: &'static str,
    short_time: &'static str,
    day_time: &'static str,
    day_short_time: &'static str,
    date_time: &'static str,
    date: &'static str,
    /// The words for before and after noon, where the clock counts twelve
    /// hours; none where it counts twenty-four.
    periods: Option<[&'static str; 2]>,
}

/// How a tag writes numbers and moments, as ICU wrote them for it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Form {
    /// The tag (`locale.tag`).
    pub(crate) tag: &'static str,
    /// The Windows language identifier of the display language it is.
    windows: u16,
    /// Between the thousands.
    group: &'static str,
    /// Before the fraction.
    decimal: char,
    /// Grouped in threes and then in twos, as India groups: "12,34,567".
    indian: bool,
    moments: &'static Moments,
}

/// The German forms: the 24-hour clock, the day first, points between.
const GERMAN_MOMENTS: Moments = Moments {
    time: "{h}:{m}:{s}",
    short_time: "{h}:{m}",
    day_time: "{d}.{M}., {h}:{m}:{s}",
    day_short_time: "{d}.{M}., {h}:{m}",
    date_time: "{d}.{M}.{y}, {h}:{m}",
    date: "{d}.{M}.{y}",
    periods: None,
};

/// Britain's: the 24-hour clock, the day first, strokes between.
const BRITISH_MOMENTS: Moments = Moments {
    time: "{h}:{m}:{s}",
    short_time: "{h}:{m}",
    day_time: "{d}/{M}, {h}:{m}:{s}",
    day_short_time: "{d}/{M}, {h}:{m}",
    date_time: "{d}/{M}/{y}, {h}:{m}",
    date: "{d}/{M}/{y}",
    periods: None,
};

/// South Africa's: Britain's with the year first in a whole date.
const SOUTH_AFRICAN_MOMENTS: Moments = Moments {
    date_time: "{y}/{M}/{d}, {h}:{m}",
    date: "{y}/{M}/{d}",
    ..BRITISH_MOMENTS
};

/// Indonesia's English: Britain's with points in the time.
const INDONESIAN_MOMENTS: Moments = Moments {
    time: "{h}.{m}.{s}",
    short_time: "{h}.{m}",
    day_time: "{d}/{M}, {h}.{m}.{s}",
    day_short_time: "{d}/{M}, {h}.{m}",
    date_time: "{d}/{M}/{y}, {h}.{m}",
    ..BRITISH_MOMENTS
};

/// The twelve-hour clock with the day first, "am" and "pm".
const TWELVE_DAY_FIRST: Moments = Moments {
    time: "{h}:{m}:{s} {a}",
    short_time: "{h}:{m} {a}",
    day_time: "{d}/{M}, {h}:{m}:{s} {a}",
    day_short_time: "{d}/{M}, {h}:{m} {a}",
    date_time: "{d}/{M}/{y}, {h}:{m} {a}",
    date: "{d}/{M}/{y}",
    periods: Some(["am", "pm"]),
};

/// The United States': the twelve-hour clock, the month first, "AM" and
/// "PM".
const AMERICAN_MOMENTS: Moments = Moments {
    time: "{h}:{m}:{s} {a}",
    short_time: "{h}:{m} {a}",
    day_time: "{M}/{d}, {h}:{m}:{s} {a}",
    day_short_time: "{M}/{d}, {h}:{m} {a}",
    date_time: "{M}/{d}/{y}, {h}:{m} {a}",
    date: "{M}/{d}/{y}",
    periods: Some(["AM", "PM"]),
};

/// Canada's English: the twelve-hour clock, the year first, "a.m." and
/// "p.m.".
const CANADIAN_MOMENTS: Moments = Moments {
    time: "{h}:{m}:{s} {a}",
    short_time: "{h}:{m} {a}",
    day_time: "{M}-{d}, {h}:{m}:{s} {a}",
    day_short_time: "{M}-{d}, {h}:{m} {a}",
    date_time: "{y}-{M}-{d}, {h}:{m} {a}",
    date: "{y}-{M}-{d}",
    periods: Some(["a.m.", "p.m."]),
};

/// A form grouped in threes.
const fn form(
    tag: &'static str,
    windows: u16,
    group: &'static str,
    decimal: char,
    moments: &'static Moments,
) -> Form {
    Form {
        tag,
        windows,
        group,
        decimal,
        indian: false,
        moments,
    }
}

/// The forms of every German and English display language of Windows, read
/// off ICU's formatting on 2026-10-30: 1234567.5 written for each tag for the
/// separators and the grouping, and each [`Moment`] taken apart for the
/// patterns, the narrow space ICU puts before "AM" written as a plain space.
/// The first is the default.
static FORMS: [Form; 23] = [
    form("de-DE", 0x0407, ".", ',', &GERMAN_MOMENTS),
    form("de-CH", 0x0807, "\u{2019}", '.', &GERMAN_MOMENTS),
    form("de-AT", 0x0c07, "\u{a0}", ',', &GERMAN_MOMENTS),
    form("de-LU", 0x1007, ".", ',', &GERMAN_MOMENTS),
    form("de-LI", 0x1407, "\u{2019}", '.', &GERMAN_MOMENTS),
    form("en-US", 0x0409, ",", '.', &AMERICAN_MOMENTS),
    form("en-GB", 0x0809, ",", '.', &BRITISH_MOMENTS),
    form("en-AU", 0x0c09, ",", '.', &TWELVE_DAY_FIRST),
    form("en-CA", 0x1009, ",", '.', &CANADIAN_MOMENTS),
    form("en-NZ", 0x1409, ",", '.', &TWELVE_DAY_FIRST),
    form("en-IE", 0x1809, ",", '.', &BRITISH_MOMENTS),
    form("en-ZA", 0x1c09, "\u{a0}", ',', &SOUTH_AFRICAN_MOMENTS),
    form("en-JM", 0x2009, ",", '.', &TWELVE_DAY_FIRST),
    form("en-029", 0x2409, ",", '.', &AMERICAN_MOMENTS),
    form("en-BZ", 0x2809, ",", '.', &BRITISH_MOMENTS),
    form("en-TT", 0x2c09, ",", '.', &TWELVE_DAY_FIRST),
    form("en-ZW", 0x3009, ",", '.', &BRITISH_MOMENTS),
    form("en-PH", 0x3409, ",", '.', &AMERICAN_MOMENTS),
    form("en-ID", 0x3809, ".", ',', &INDONESIAN_MOMENTS),
    form("en-HK", 0x3c09, ",", '.', &TWELVE_DAY_FIRST),
    Form {
        indian: true,
        ..form("en-IN", 0x4009, ",", '.', &TWELVE_DAY_FIRST)
    },
    form("en-MY", 0x4409, ",", '.', &TWELVE_DAY_FIRST),
    form("en-SG", 0x4809, ",", '.', &TWELVE_DAY_FIRST),
];

/// The window's language, tag and unit (`Locale`). Its catalogue is
/// `Speech` (`words.rs`), which carries one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Locale {
    /// The language spoken.
    pub(crate) language: Language,
    /// How numbers and dates are written.
    form: &'static Form,
    /// The unit a temperature is shown in.
    pub(crate) unit: Unit,
}

impl Default for Locale {
    fn default() -> Self {
        Self::GERMAN
    }
}

impl Locale {
    /// German in °C for `de-DE`, as the window stands before anything was
    /// read - and as the tests read it.
    pub(crate) const GERMAN: Self = Self {
        language: Language::German,
        form: &FORMS[0],
        unit: Unit::Celsius,
    };

    /// The locale for what is stored and the display language (`restore`
    /// with `use`): the language wanted, the tag for it, the unit.
    pub(crate) fn restore(language: Option<&str>, unit: Option<&str>, display: &str) -> Self {
        let language = wanted_language(language, display);
        Self {
            language,
            form: tag_for(language, display),
            unit: Unit::from_stored(unit),
        }
    }

    /// The locale these preferences ask for, on this Windows.
    pub(crate) fn of(preferences: &Preferences) -> Self {
        Self::restore(
            preferences.language.as_deref(),
            preferences.temperature_unit.as_deref(),
            windows_display(),
        )
    }

    /// The same, speaking another language: the tag follows it, as it does
    /// for `restore` (`choose_language`, whose reload read it anew).
    pub(crate) fn speaking(self, language: Language, display: &str) -> Self {
        Self {
            language,
            form: tag_for(language, display),
            ..self
        }
    }

    /// The same, in another unit.
    pub(crate) fn in_unit(self, unit: Unit) -> Self {
        Self { unit, ..self }
    }

    /// The tag numbers and dates are written for: `de-DE`.
    pub(crate) fn tag(&self) -> &'static str {
        self.form.tag
    }

    /// A number written for the tag in force (`figure`): "1.200,5" in
    /// German.
    pub(crate) fn figure(&self, value: f64, digits: Digits) -> String {
        let negative = value.is_sign_negative();
        if value.is_nan() {
            return "NaN".to_owned();
        }
        if value.is_infinite() {
            return if negative { "-∞" } else { "∞" }.to_owned();
        }
        let most = digits.most.max(digits.least);
        let (whole, mut fraction) = rounded(value.abs(), most);
        while fraction.len() > digits.least && fraction.ends_with('0') {
            fraction.pop();
        }
        let nought = whole == "0" && fraction.bytes().all(|digit| digit == b'0');
        let sign = match digits.sign {
            Sign::Auto if negative => "-",
            Sign::Negative if negative && !nought => "-",
            _ => "",
        };
        let whole = if digits.grouping {
            self.grouped(&whole)
        } else {
            whole
        };
        if fraction.is_empty() {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}{}{fraction}", self.form.decimal)
        }
    }

    /// The digits of a whole number with the tag's separators between them.
    fn grouped(&self, digits: &str) -> String {
        let count = digits.len();
        // Where a separator goes before the digit at `index`, counted from
        // the right: every third, or in India the third and then every second.
        let before = |index: usize| {
            let right = count - index;
            if self.form.indian {
                right == 3 || (right > 3 && (right - 3).is_multiple_of(2))
            } else {
                right.is_multiple_of(3)
            }
        };
        let mut said = String::with_capacity(count * 2);
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && before(index) {
                said.push_str(self.form.group);
            }
            said.push(digit);
        }
        said
    }

    /// A whole number with a real minus sign where it is below nought: "−53"
    /// (`signed_whole`).
    ///
    /// For a quantity that is negative as a rule - a radio signal in dBm
    /// (ADR-0157) - and so stands with its sign on screen all the time.
    /// ICU writes the hyphen-minus for German and for British English,
    /// which is shorter than a digit and sits low; the window writes its
    /// other negatives with U+2212. Rounded before the sign is chosen, so
    /// that -0.4 is "0" and never "−0".
    pub(crate) fn signed_whole(&self, value: f64) -> String {
        let whole = value.round() + 0.0;
        let digits = self.figure(whole.abs(), Digits::most(0));
        if whole < 0.0 {
            format!("−{digits}")
        } else {
            digits
        }
    }

    /// The form a count takes, by the plural rules of the tag in force: `one`
    /// for exactly one, `other` for every other count - the two forms German
    /// and English have, the same for every tag of either.
    ///
    /// German writes its forms by hand where the sentence around the number
    /// changes with it; the English catalogue counts with this, as would a
    /// language with more forms.
    #[expect(
        clippy::unused_self,
        reason = "the rules are the tag's, and every tag of German and English has these"
    )]
    pub(crate) fn plural<T>(&self, count: f64, one: T, other: T) -> T {
        // Exactly one, and nothing within a margin of it: 0.9999999999999999
        // is not one to ICU either.
        if count.partial_cmp(&1.0) == Some(std::cmp::Ordering::Equal) {
            one
        } else {
            other
        }
    }

    /// The symbol a shown temperature carries: the unit chosen's.
    pub(crate) fn temperature_symbol(&self) -> &'static str {
        self.unit.symbol()
    }

    /// A temperature carried in °C, in the unit chosen - a number, for a
    /// place that writes the symbol elsewhere: a range, a chart's axis, a
    /// cell beside a column head that names the unit.
    pub(crate) fn to_shown(self, celsius: f64) -> f64 {
        match self.unit {
            Unit::Celsius => celsius,
            Unit::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        }
    }

    /// A temperature's number in the unit chosen, written for the tag:
    /// "47,5".
    pub(crate) fn temperature_figure(&self, celsius: f64, places: Places) -> String {
        self.figure(self.to_shown(celsius), places.digits())
    }

    /// A temperature with its symbol, in the unit chosen: "47,5 °C",
    /// "118 °F".
    pub(crate) fn temperature(&self, celsius: f64, places: Places) -> String {
        format!(
            "{} {}",
            self.temperature_figure(celsius, places),
            self.temperature_symbol()
        )
    }

    /// The symbol a difference between two temperatures carries: kelvin,
    /// which is a degree Celsius wide, or a degree Fahrenheit.
    pub(crate) fn delta_symbol(&self) -> &'static str {
        match self.unit {
            Unit::Celsius => "K",
            Unit::Fahrenheit => "°F",
        }
    }

    /// A difference carried in kelvin, in the unit chosen: no offset, only
    /// the scale.
    pub(crate) fn to_shown_delta(self, kelvin: f64) -> f64 {
        match self.unit {
            Unit::Celsius => kelvin,
            Unit::Fahrenheit => kelvin * 9.0 / 5.0,
        }
    }

    /// A difference with its symbol: "5 K", "9 °F".
    pub(crate) fn temperature_delta(&self, kelvin: f64, places: Places) -> String {
        format!(
            "{} {}",
            self.figure(self.to_shown_delta(kelvin), places.digits()),
            self.delta_symbol()
        )
    }

    /// A temperature typed in the unit chosen, in °C for the configuration:
    /// (°F − 32) × 5/9. Not rounded - a point typed as 130 °F is 54.44… °C,
    /// and that is what is stored, so that it reads back as 130 °F.
    #[expect(
        clippy::wrong_self_convention,
        reason = "the way back from `to_shown`, named beside it"
    )]
    pub(crate) fn from_shown(&self, value: f64) -> f64 {
        match self.unit {
            Unit::Celsius => value,
            Unit::Fahrenheit => (value - 32.0) * 5.0 / 9.0,
        }
    }

    /// A difference typed in the unit chosen, in kelvin: × 5/9 from degrees
    /// Fahrenheit, without the offset - a hysteresis of 9 °F is 5 K.
    #[expect(
        clippy::wrong_self_convention,
        reason = "the way back from `to_shown_delta`, named beside it"
    )]
    pub(crate) fn from_shown_delta(&self, value: f64) -> f64 {
        match self.unit {
            Unit::Celsius => value,
            Unit::Fahrenheit => value * 5.0 / 9.0,
        }
    }

    /// The number a field holds for a temperature carried in °C: in the unit
    /// chosen, to [`FIELD_PLACES`]. The symbol beside it is
    /// [`Locale::temperature_symbol`].
    pub(crate) fn to_field(self, celsius: f64) -> f64 {
        for_field(self.to_shown(celsius))
    }

    /// The number a field holds for a difference carried in kelvin: kelvin or
    /// degrees Fahrenheit, to [`FIELD_PLACES`]. The symbol beside it is
    /// [`Locale::delta_symbol`].
    pub(crate) fn to_field_delta(self, kelvin: f64) -> f64 {
        for_field(self.to_shown_delta(kelvin))
    }

    /// A moment as this machine's clock and calendar read it, written for the
    /// tag in this shape, with two digits for all but the year. In UTC
    /// where Windows cannot be asked, rather than not at all.
    pub(crate) fn moment(&self, unix_ms: u64, shape: Moment) -> String {
        let at = local_moment(unix_ms).unwrap_or_else(|| utc_moment(unix_ms));
        self.moment_of(at, shape)
    }

    /// A moment already read off the clock, written for the tag.
    pub(crate) fn moment_of(&self, at: LocalMoment, shape: Moment) -> String {
        let moments = self.form.moments;
        let pattern = match shape {
            Moment::Time => moments.time,
            Moment::ShortTime => moments.short_time,
            Moment::DayTime => moments.day_time,
            Moment::DayShortTime => moments.day_short_time,
            Moment::DateTime => moments.date_time,
            Moment::Date => moments.date,
        };
        let (hour, period) = match moments.periods {
            None => (at.hour, ""),
            // Twelve, not nought, at midnight and at noon.
            Some([before, after]) => (
                if at.hour.is_multiple_of(12) {
                    12
                } else {
                    at.hour % 12
                },
                if at.hour < 12 { before } else { after },
            ),
        };
        pattern
            .replace("{y}", &at.year.to_string())
            .replace("{M}", &format!("{:02}", at.month))
            .replace("{d}", &format!("{:02}", at.day))
            .replace("{h}", &format!("{hour:02}"))
            .replace("{m}", &format!("{:02}", at.minute))
            .replace("{s}", &format!("{:02}", at.second))
            .replace("{a}", period)
    }
}

/// How many places a field shows a temperature to.
///
/// Two, the places the sentences about the same values are written to. They
/// are there to take off the noise of the conversion - 54.44… °C comes back
/// as 130.00000000000003 °F - and not to round what is stored: showing a
/// value never writes it.
const FIELD_PLACES: i32 = 2;

/// A number rounded to the places a field shows.
fn for_field(value: f64) -> f64 {
    let scale = 10_f64.powi(FIELD_PLACES);
    // A half rounds up, towards positive infinity; and -0.004 comes out as
    // -0, which a field would write as "-0", so a nought is a plain one.
    let rounded = (value * scale + 0.5).floor() / scale;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// A magnitude rounded to so many places, half away from zero, on its
/// shortest decimal form - the digits before and after the separator.
fn rounded(magnitude: f64, places: usize) -> (String, String) {
    // Rust writes the shortest form that reads back as the same number, and
    // never in an exponent: 1e21 is twenty-two digits.
    let written = magnitude.to_string();
    let (whole, fraction) = written.split_once('.').unwrap_or((&written, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes()).collect();
    let point = whole.len();
    let keep = point + places;
    let up = digits.get(keep).is_some_and(|digit| *digit >= b'5');
    digits.truncate(keep);
    digits.resize(keep, b'0');
    let mut point = point;
    if up {
        let mut at = keep;
        loop {
            if at == 0 {
                digits.insert(0, b'1');
                point += 1;
                break;
            }
            at -= 1;
            if digits[at] == b'9' {
                digits[at] = b'0';
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    let fraction = String::from_utf8_lossy(&digits[point..]).into_owned();
    let mut whole = String::from_utf8_lossy(&digits[..point]).into_owned();
    // "0.5" keeps its nought, "007" from nothing has none to begin with.
    let trimmed = whole.trim_start_matches('0').len();
    if trimmed == 0 {
        whole.clear();
        whole.push('0');
    } else {
        whole.drain(..whole.len() - trimmed);
    }
    (whole, fraction)
}

/// A moment as this machine's clock and calendar read it
/// (`hwcockpit_platform::local_moment`).
///
/// The one door every day and time of day the window says goes through, so
/// that a test can say which zone it reads them in: the kept pictures are
/// drawn in a zone pinned to UTC+2, on a machine in any zone (`pin_zone`,
/// `pictures/kept.rs`).
pub(crate) fn local_moment(unix_ms: u64) -> Option<LocalMoment> {
    #[cfg(test)]
    if let Some(offset_ms) = PINNED.with(std::cell::Cell::get) {
        return unix_ms.checked_add_signed(offset_ms).map(utc_moment);
    }
    hwcockpit_platform::local_moment(unix_ms)
}

#[cfg(test)]
thread_local! {
    /// The zone pinned on this thread, as its offset from UTC in
    /// milliseconds; none for the machine's own.
    static PINNED: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// Reads every moment on this thread at `offset_ms` from UTC, in place of
/// the machine's zone, until the guard is dropped - a fixed offset, with no
/// change between summer and winter time.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn pin_zone(offset_ms: i64) -> PinnedZone {
    PinnedZone(PINNED.with(|pinned| pinned.replace(Some(offset_ms))))
}

/// The zone pinned by [`pin_zone`]; the one before it again when dropped.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) struct PinnedZone(Option<i64>);

#[cfg(test)]
#[cfg(feature = "mock")]
impl Drop for PinnedZone {
    fn drop(&mut self) {
        PINNED.with(|pinned| pinned.set(self.0));
    }
}

/// A moment in UTC, for a machine whose clock cannot be asked: the civil
/// date of the days since 1970-01-01, after Howard Hinnant's
/// `civil_from_days`.
fn utc_moment(unix_ms: u64) -> LocalMoment {
    let seconds = unix_ms / 1000;
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let of_day = seconds % 86_400;
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let small = |value: i64| u16::try_from(value).unwrap_or(0);
    let clock = |value: u64| u16::try_from(value).unwrap_or(0);
    LocalMoment {
        year: small(year),
        month: small(month),
        day: small(day),
        hour: clock(of_day / 3600),
        minute: clock(of_day / 60 % 60),
        second: clock(of_day % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// German in °C for `de-DE`, as the window stands by default.
    fn german() -> Locale {
        Locale::default()
    }

    fn in_fahrenheit() -> Locale {
        Locale {
            unit: Unit::Fahrenheit,
            ..Locale::default()
        }
    }

    fn for_tag(language: Language, display: &str) -> Locale {
        Locale::default().speaking(language, display)
    }

    // Which language is wanted.

    #[test]
    fn the_stored_choice_is_wanted_where_this_build_knows_it() {
        assert_eq!(wanted_language(Some("de"), "en-US"), Language::German);
        assert_eq!(wanted_language(Some("en"), "de-DE"), Language::English);
    }

    #[test]
    fn the_display_language_is_followed_where_nothing_is_stored() {
        assert_eq!(wanted_language(None, "de-DE"), Language::German);
        assert_eq!(wanted_language(None, "de-AT"), Language::German);
        assert_eq!(wanted_language(None, "DE"), Language::German);
        assert_eq!(wanted_language(None, "en-GB"), Language::English);
        // English for every other language (ADR-0107), not German.
        assert_eq!(wanted_language(None, "fr-FR"), Language::English);
        assert_eq!(wanted_language(None, ""), Language::English);
    }

    #[test]
    fn a_stored_word_of_a_later_build_is_nothing_stored() {
        assert_eq!(wanted_language(Some("tlh"), "de-CH"), Language::German);
        assert_eq!(wanted_language(Some("tlh"), "ja-JP"), Language::English);
    }

    #[test]
    fn german_and_english_can_be_chosen_by_their_codes() {
        assert_eq!(LANGUAGES, [Language::German, Language::English]);
        for language in LANGUAGES {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::from_code("fr"), None);
    }

    // The tag numbers and dates are written for.

    #[test]
    fn the_tag_is_the_display_language_where_it_is_a_form_of_the_language_spoken() {
        assert_eq!(tag_for(Language::German, "de-AT").tag, "de-AT");
        assert_eq!(tag_for(Language::German, "de-DE").tag, "de-DE");
        assert_eq!(tag_for(Language::English, "en-US").tag, "en-US");
        assert_eq!(tag_for(Language::English, "en-us").tag, "en-US");
    }

    #[test]
    fn the_tag_is_the_language_s_own_where_the_display_language_is_another() {
        // A German window on an English Windows writes German numbers.
        assert_eq!(tag_for(Language::German, "en-US").tag, "de-DE");
        assert_eq!(tag_for(Language::English, "de-DE").tag, "en-GB");
    }

    #[test]
    fn the_tag_is_the_language_s_own_where_the_display_language_is_no_tag() {
        assert_eq!(tag_for(Language::German, "").tag, "de-DE");
        assert_eq!(tag_for(Language::German, "not a tag!").tag, "de-DE");
        assert_eq!(tag_for(Language::German, "de").tag, "de-DE");
    }

    #[test]
    fn windows_names_its_display_language_by_its_identifier() {
        assert_eq!(display_tag(Some(0x0407)), "de-DE");
        assert_eq!(display_tag(Some(0x0c07)), "de-AT");
        assert_eq!(display_tag(Some(0x0409)), "en-US");
        assert_eq!(display_tag(Some(0x0809)), "en-GB");
        // A form of German this build has none for is still German.
        assert_eq!(display_tag(Some(0x7c07)), "de");
        assert_eq!(display_tag(Some(0x040c)), "", "French is no German");
        assert_eq!(display_tag(None), "");
        for form in &FORMS {
            assert_eq!(display_tag(Some(form.windows)), form.tag);
            assert_eq!(canonical(form.tag).as_deref(), Some(form.tag));
        }
    }

    // The unit.

    #[test]
    fn the_unit_is_fahrenheit_where_a_stored_word_says_so() {
        assert_eq!(Unit::from_stored(Some("fahrenheit")), Unit::Fahrenheit);
        assert_eq!(Unit::from_stored(Some("celsius")), Unit::Celsius);
        assert_eq!(Unit::from_stored(None), Unit::Celsius, "a first start");
        assert_eq!(Unit::from_stored(Some("kelvin")), Unit::Celsius);
        for unit in TEMPERATURE_UNITS {
            assert_eq!(Unit::from_stored(Some(unit.word())), unit);
        }
    }

    // Restore.

    #[test]
    fn the_stored_language_and_unit_are_read() {
        let locale = Locale::restore(Some("de"), Some("fahrenheit"), "en-US");
        assert_eq!(locale.language, Language::German);
        assert_eq!(locale.tag(), "de-DE");
        assert_eq!(locale.unit, Unit::Fahrenheit);
    }

    #[test]
    fn the_display_language_is_followed_with_its_dates() {
        let austria = Locale::restore(None, None, "de-AT");
        assert_eq!(austria.language, Language::German);
        assert_eq!(austria.tag(), "de-AT");
        assert_eq!(austria.unit, Unit::Celsius);
        let america = Locale::restore(None, None, "en-US");
        assert_eq!(america.language, Language::English);
        assert_eq!(america.tag(), "en-US");
        // Any other Windows: English, written as in Britain.
        assert_eq!(Locale::restore(None, None, "fr-FR").tag(), "en-GB");
        // The English stored, on a German Windows.
        let stored = Locale::restore(Some("en"), None, "de-DE");
        assert_eq!(stored.language, Language::English);
        assert_eq!(stored.tag(), "en-GB");
    }

    // Numbers and plurals.

    #[test]
    fn numbers_are_written_for_the_tag_in_force() {
        let german = german();
        assert_eq!(german.figure(1200.5, Digits::default()), "1.200,5");
        // A Swiss or an Austrian Windows keeps its own separators in a German
        // window.
        let swiss = for_tag(Language::German, "de-CH");
        assert_eq!(swiss.figure(1200.5, Digits::default()), "1\u{2019}200.5");
        let austrian = for_tag(Language::German, "de-AT");
        assert_eq!(austrian.figure(1200.5, Digits::default()), "1\u{a0}200,5");
        let indian = for_tag(Language::English, "en-IN");
        assert_eq!(
            indian.figure(123_456_789.5, Digits::default()),
            "12,34,56,789.5"
        );
        let british = for_tag(Language::English, "en-GB");
        assert_eq!(british.figure(3.333_333, Digits::most(2)), "3.33");
        assert_eq!(british.figure(47.0, Digits::exactly(1)), "47.0");
    }

    /// Each as ICU wrote it on 2026-10-30.
    #[test]
    fn numbers_are_rounded_as_icu_rounds_them() {
        let german = german();
        let negative = Digits {
            sign: Sign::Negative,
            ..Digits::most(0)
        };
        let cases = [
            (1.005, Digits::most(2), "1,01"),
            (2.45, Digits::most(1), "2,5"),
            (-0.3, Digits::most(0), "-0"),
            (-0.3, negative, "0"),
            (-2.6, negative, "-3"),
            (1234.5, Digits::default(), "1.234,5"),
            (0.1 + 0.2, Digits::default(), "0,3"),
            (1e21, Digits::default(), "1.000.000.000.000.000.000.000"),
            (123_456_789.125, Digits::most(2), "123.456.789,13"),
            (1500.0, Digits::default().ungrouped(), "1500"),
            (0.0004, Digits::most(3), "0"),
            (999.95, Digits::most(1), "1.000"),
            (11_524.0, Digits::default(), "11.524"),
            (f64::NAN, Digits::default(), "NaN"),
            (f64::NEG_INFINITY, Digits::default(), "-∞"),
        ];
        for (value, digits, said) in cases {
            assert_eq!(german.figure(value, digits), said, "{value}");
        }
    }

    #[test]
    fn a_signed_whole_has_a_real_minus() {
        let german = german();
        assert_eq!(german.signed_whole(-53.4), "−53");
        assert_eq!(german.signed_whole(-0.4), "0");
        assert_eq!(german.signed_whole(1234.0), "1.234");
    }

    #[test]
    fn the_plural_form_is_picked_by_the_tag_s_rules() {
        let german = german();
        assert_eq!(german.plural(1.0, "Kurve", "Kurven"), "Kurve");
        assert_eq!(german.plural(0.0, "Kurve", "Kurven"), "Kurven");
        assert_eq!(german.plural(2.0, "Kurve", "Kurven"), "Kurven");
        assert_eq!(german.plural(1.5, "Kurve", "Kurven"), "Kurven");
    }

    // A temperature as shown.

    #[test]
    fn a_temperature_is_celsius_as_carried_rounded_to_the_places_asked_for() {
        let german = german();
        assert_eq!(german.temperature_symbol(), "°C");
        assert_eq!(german.temperature(47.25, Places::default()), "47 °C");
        assert_eq!(german.temperature(47.25, Places::to(1)), "47,3 °C");
        assert_eq!(german.temperature_figure(47.0, Places::fixed(1)), "47,0");
        assert_eq!(german.temperature(-0.3, Places::default()), "0 °C");
        assert_eq!(german.temperature(66.5, Places::default()), "67 °C");
        assert!((german.to_shown(55.0) - 55.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_temperature_is_converted_in_fahrenheit_with_the_rounding_after() {
        let locale = in_fahrenheit();
        assert_eq!(locale.temperature_symbol(), "°F");
        assert!((locale.to_shown(100.0) - 212.0).abs() < 1e-9);
        assert!((locale.to_shown(-40.0) + 40.0).abs() < 1e-9);
        assert_eq!(locale.temperature(0.0, Places::default()), "32 °F");
        // 68 °C is 154.4 °F: the conversion comes first, the rounding after.
        assert_eq!(locale.temperature(68.0, Places::default()), "154 °F");
        assert_eq!(locale.temperature(37.5, Places::to(1)), "99,5 °F");
    }

    #[test]
    fn a_difference_is_kelvin_or_degrees_fahrenheit_without_the_offset() {
        let german = german();
        assert_eq!(german.temperature_delta(5.0, Places::default()), "5 K");
        assert_eq!(german.temperature_delta(2.25, Places::to(1)), "2,3 K");
        let locale = in_fahrenheit();
        assert_eq!(locale.temperature_delta(5.0, Places::default()), "9 °F");
        assert!((locale.to_shown_delta(10.0) - 18.0).abs() < 1e-9);
    }

    // A temperature as entered (ADR-0115).

    #[test]
    fn what_is_typed_in_celsius_is_carried_as_typed() {
        let german = german();
        assert!((german.from_shown(55.25) - 55.25).abs() < f64::EPSILON);
        assert!((german.from_shown_delta(3.0) - 3.0).abs() < f64::EPSILON);
        assert!((german.to_field(55.25) - 55.25).abs() < f64::EPSILON);
        assert!((german.to_field_delta(3.0) - 3.0).abs() < f64::EPSILON);
        assert_eq!(german.delta_symbol(), "K");
    }

    #[test]
    fn what_is_typed_in_fahrenheit_is_converted_back_with_the_offset() {
        let locale = in_fahrenheit();
        for (typed, celsius) in [
            (212.0, 100.0),
            (32.0, 0.0),
            (-40.0, -40.0),
            (203.0, 95.0),
            (68.0, 20.0),
        ] {
            assert!((locale.from_shown(typed) - celsius).abs() < 1e-9, "{typed}");
        }
    }

    #[test]
    fn what_is_typed_is_stored_unrounded_and_read_back_as_typed() {
        let locale = in_fahrenheit();
        // 130 °F is no whole °C: 54.44… is stored, not 54.
        assert!((locale.from_shown(130.0) - 54.444_444_444_4).abs() < 1e-9);
        assert!(locale.from_shown(130.0).fract().abs() > 0.1);
        for typed in [
            -58.0, 0.0, 68.0, 99.5, 129.0, 130.0, 131.0, 150.25, 203.0, 392.0,
        ] {
            let back = locale.to_field(locale.from_shown(typed));
            assert!((back - typed).abs() < 1e-12, "{typed}: {back}");
        }
        assert_eq!(
            locale.temperature(locale.from_shown(130.0), Places::default()),
            "130 °F"
        );
    }

    #[test]
    fn a_difference_is_converted_by_the_factor_alone() {
        let locale = in_fahrenheit();
        assert!((locale.from_shown_delta(9.0) - 5.0).abs() < 1e-12);
        assert!((locale.from_shown_delta(18.0) - 10.0).abs() < 1e-12);
        assert!(locale.from_shown_delta(0.0).abs() < 1e-12);
        assert!((locale.from_shown_delta(5.0) - 2.777_777_777_8).abs() < 1e-9);
        assert!((locale.to_field_delta(3.0) - 5.4).abs() < 1e-12);
        assert!((locale.to_field_delta(locale.from_shown_delta(5.0)) - 5.0).abs() < 1e-12);
        assert_eq!(locale.delta_symbol(), "°F");
    }

    #[test]
    fn a_field_shows_two_places_which_takes_off_only_the_noise() {
        let locale = in_fahrenheit();
        // The conversion lands a hair off the figure; the field shows it.
        assert!((locale.to_shown(3.7) - 38.66).abs() > 0.0);
        assert!((locale.to_field(3.7) - 38.66).abs() < 1e-12);
        assert!((locale.to_field(locale.from_shown(130.0)) - 130.0).abs() < 1e-12);
        assert!((locale.to_field(54.0) - 129.2).abs() < 1e-12);
        let nought = locale.to_field(-17.7778);
        assert!(nought == 0.0 && nought.is_sign_positive(), "no -0");
    }

    // Moments.

    /// Each as ICU wrote it on 2026-10-30.
    #[test]
    fn moments_are_written_as_icu_writes_them() {
        let at = |hour| LocalMoment {
            year: 2026,
            month: 1,
            day: 2,
            hour,
            minute: 5,
            second: 9,
        };
        let cases = [
            ("en-US", 0, "12:05:09 AM", "01/02/2026, 12:05 AM"),
            ("en-US", 12, "12:05:09 PM", "01/02/2026, 12:05 PM"),
            ("en-US", 23, "11:05:09 PM", "01/02/2026, 11:05 PM"),
            ("en-GB", 0, "00:05:09", "02/01/2026, 00:05"),
            ("en-GB", 23, "23:05:09", "02/01/2026, 23:05"),
            ("de-DE", 0, "00:05:09", "02.01.2026, 00:05"),
            ("de-DE", 23, "23:05:09", "02.01.2026, 23:05"),
            ("en-CA", 0, "12:05:09 a.m.", "2026-01-02, 12:05 a.m."),
            ("en-CA", 23, "11:05:09 p.m.", "2026-01-02, 11:05 p.m."),
        ];
        for (tag, hour, time, date_time) in cases {
            let language = if tag.starts_with("de") {
                Language::German
            } else {
                Language::English
            };
            let locale = for_tag(language, tag);
            assert_eq!(locale.moment_of(at(hour), Moment::Time), time, "{tag}");
            assert_eq!(
                locale.moment_of(at(hour), Moment::DateTime),
                date_time,
                "{tag}"
            );
        }
        let german = german();
        let morning = LocalMoment {
            year: 2026,
            month: 10,
            day: 12,
            hour: 9,
            minute: 6,
            second: 4,
        };
        assert_eq!(german.moment_of(morning, Moment::ShortTime), "09:06");
        assert_eq!(
            german.moment_of(morning, Moment::DayTime),
            "12.10., 09:06:04"
        );
        assert_eq!(
            german.moment_of(morning, Moment::DayShortTime),
            "12.10., 09:06"
        );
        assert_eq!(german.moment_of(morning, Moment::Date), "12.10.2026");
    }

    #[test]
    fn a_moment_without_a_clock_to_ask_is_read_in_utc() {
        // 2026-10-12T07:06:04Z, and the first of March of a leap year.
        assert_eq!(
            utc_moment(1_791_788_764_000),
            LocalMoment {
                year: 2026,
                month: 10,
                day: 12,
                hour: 7,
                minute: 6,
                second: 4,
            }
        );
        assert_eq!(
            utc_moment(951_868_800_000),
            LocalMoment {
                year: 2000,
                month: 3,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
            }
        );
    }
}
