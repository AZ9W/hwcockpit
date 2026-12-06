// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's own card of the settings page: theme, language, zoom, unit
//! and starting with Windows (ADR-0107, F-053; the zoom
//! decided on 2026-10-11).
//!
//! It needs neither the service nor a right, and that is why it stands
//! first: a window that cannot reach the service still has something on
//! this page that works.
//!
//! **What it changes is the frame's own** (`shell/state.rs`): the theme
//! (`choose_theme`), the language and the unit (`choose_language`,
//! `choose_unit`) and the zoom (`Zoom::set_to`), each stored in `ui.json` in
//! (`Keep`). The window draws its next frame in the new language, on this
//! page, so nothing waits and nothing is refused - the store is a file of the
//! window's own, written by a thread that says in the log where it fails
//! (`Keeper` in `app.rs`). The zoom's list shows the zoom in force and, where
//! it is between two steps - a factor stored by an earlier build -, that zoom
//! as an entry of its own at its place.
//!
//! **Starting with Windows** is the account's own registry entry, asked of
//! Windows as an errand (`control::Control::autostart`): read once when the
//! page opens, written on a press and read back afterwards; the box shows
//! neither state until the first answer, and is locked while a change is on
//! its way. A change that failed is a toast in red, and
//! the box then shows what the registry holds. The box is ticked only where
//! Windows will start this program: an entry Windows' list of startup apps
//! switched off is shown unticked, with a line under it that says so, and
//! ticking the box marks it on there again (`control::Autostart`); an entry
//! that starts another installation's program is shown unticked, and ticking
//! the box writes this one's in its place.

use egui::{Id, Ui, pos2};

use super::tick::{self, Tick};
use crate::components::choice::{self, Row};
use crate::components::select::{self, Look, Select};
use crate::components::settings_row::{self, Hint, Shape, Words as RowWords};
use crate::control::Autostart;
use crate::look::{Palette, size};
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::shell::State;
use crate::shell::theme::ThemeChoice;
use crate::shell::toasts::{ToastKind, Toasts};
use crate::shell::zoom::{STEPS, percent_of};
use crate::words::Words;
use crate::words::locale::{LANGUAGES, TEMPERATURE_UNITS};

/// What the card keeps from frame to frame: the registry's entry as last
/// read, and the questions about it.
#[derive(Debug, Default)]
pub(super) struct Window {
    /// Counts the readings of the entry, so that an answer a later reading
    /// overtook lands nowhere.
    asks: u64,
    /// Whether Windows will start HardwareCockpit - as last read, or as just
    /// switched while the write is on its way: the box ticked where it is
    /// on, and a line under it where Windows' list of startup apps switched
    /// the entry off.
    starts: Option<Autostart>,
    /// Whether the last reading failed - said, not guessed.
    unread: bool,
    /// Whether a change is being written and read back.
    busy: bool,
    /// The reading after a write, which lets the wait go.
    after_write: Option<u64>,
    /// Whether the page has asked since it opened.
    recalled: bool,
}

impl Window {
    /// Asks Windows once when the page opens.
    pub(super) fn follow(&mut self, requests: &mut Requests) {
        if !self.recalled {
            self.recalled = true;
            self.read(requests);
        }
    }

    /// One reading of the entry.
    fn read(&mut self, requests: &mut Requests) -> u64 {
        self.asks += 1;
        requests.run(Errand::Autostart, Reply::Autostart(self.asks));
        self.asks
    }

    /// Whether a change is being written.
    pub(super) fn busy(&self) -> bool {
        self.busy
    }

    /// Locked while the first reading is on its way and while a change is.
    fn locked(&self) -> bool {
        self.busy || (self.starts.is_none() && !self.unread)
    }

    /// Writes the entry, then reads it back: the new
    /// state is taken first, so the box shows the change while it is
    /// written.
    fn change(&mut self, wanted: bool, requests: &mut Requests) {
        if self.locked() {
            return;
        }
        // Ticked, the entry is marked on in Windows' list as well, and its
        // line goes; the reading after the write says whether it took.
        self.starts = Some(if wanted {
            Autostart::On
        } else {
            Autostart::Off
        });
        self.busy = true;
        requests.run(Errand::SetAutostart(wanted), Reply::AutostartSet);
    }

    /// Takes what Windows answered.
    pub(super) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        match reply {
            Reply::Autostart(number) => {
                if number == self.asks {
                    // A rejection is the errand itself failing - and then the
                    // box shows neither state rather than a guess.
                    self.starts = answer
                        .as_ref()
                        .ok()
                        .and_then(|value| serde_json::from_value::<Autostart>(value.clone()).ok());
                    self.unread = self.starts.is_none();
                }
                if self.after_write == Some(number) {
                    self.after_write = None;
                    self.busy = false;
                }
            }
            Reply::AutostartSet => {
                // No receipt on success: the box is the receipt.
                if let Err(failure) = answer {
                    toasts.show(
                        ToastKind::Crit,
                        words.autostart_not_changed(),
                        Some(words.autostart_problem(&failure.code.to_string())),
                        now,
                    );
                }
                let number = self.read(requests);
                self.after_write = Some(number);
            }
            _ => {}
        }
    }
}

/// The steps the zoom's list offers, in whole per cent, and among them the
/// zoom in force where it is none of them, at its place.
pub(super) fn zoom_options(shown: u32) -> Vec<u32> {
    let mut steps: Vec<u32> = STEPS.iter().map(|step| percent_of(*step)).collect();
    if !steps.contains(&shown) {
        steps.push(shown);
        steps.sort_unstable();
    }
    steps
}

/// Draws the card's rows from `top` - under its head -, `width` wide; says
/// where they end.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's rows in the document's order, and the frame's state"
)]
pub(super) fn rows(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    card: &mut Window,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    card.follow(&mut state.requests);
    let mut y = top;

    // The theme: a single control, its three buttons ending at the row's
    // right edge (decided 2026-10-11).
    let themes: Vec<String> = ThemeChoice::ALL
        .iter()
        .map(|theme| words.theme_name(theme.word()).to_owned())
        .collect();
    let (_, whole) = choice::placed(ui.painter(), pos2(0.0, 0.0), f32::INFINITY, &themes);
    let about = [Hint::of(words.appearance_theme_why())];
    let row = settings_row::lay_shaped(
        ui,
        left,
        y,
        width,
        true,
        &RowWords {
            label: words.appearance_theme(),
            tag: None,
            about: &about,
            below: None,
            more: 0.0,
        },
        &[],
        Shape::Single {
            width: whole.width(),
            foot: false,
        },
        choice::height(),
        palette,
    );
    settings_row::paint(ui, &row, palette);
    let chosen = ThemeChoice::ALL
        .iter()
        .position(|theme| *theme == state.theme)
        .unwrap_or(0);
    let (picked, _) = choice::show_held(
        ui,
        id.with("theme"),
        row.control.min,
        row.control.width(),
        &themes,
        &Row::chosen(chosen),
        palette,
        &mut state.focus,
    );
    // The row is named by its label (`says={APPEARANCE_THEME}`).
    choice::name(ui, id.with("theme"), words.appearance_theme());
    if let Some(picked) = picked.and_then(|at| ThemeChoice::ALL.get(at)) {
        state.choose_theme(*picked);
    }
    y += row.height;

    let look_of = Look {
        font: size::BODY,
        behind: Some(palette.bg_panel),
    };

    // The language, where this build has more than one catalogue: a list,
    // each language by its own name.
    if LANGUAGES.len() > 1 {
        let about = [Hint::of(words.appearance_language_why())];
        let row = settings_row::lay(
            ui,
            left,
            y,
            width,
            false,
            &RowWords {
                label: words.appearance_language(),
                tag: None,
                about: &about,
                below: None,
                more: 0.0,
            },
            select::SETTINGS_HEIGHT,
            palette,
        );
        settings_row::paint(ui, &row, palette);
        let names: Vec<String> = LANGUAGES
            .iter()
            .map(|language| words.language_name(language.code()))
            .collect();
        let spoken = state.speech.locale().language;
        let chosen = LANGUAGES
            .iter()
            .position(|language| *language == spoken)
            .unwrap_or(0);
        if let Some(picked) = select::show_kept_as(
            ui,
            id.with("language"),
            row.control,
            &Select {
                names: &names,
                chosen,
                enabled: true,
                groups: &[],
            },
            palette,
            &mut state.focus,
            look_of,
        ) && let Some(language) = LANGUAGES.get(picked)
        {
            state.choose_language(*language);
        }
        // Named by its label and pointing at its hint.
        crate::shell::access::named(ui, id.with("language"), words.appearance_language());
        crate::shell::access::pointed(
            ui,
            id.with("language"),
            false,
            &[words.appearance_language_why().to_owned()],
        );
        y += row.height;
    }

    // The zoom: the steps the keys take, and the zoom in force among them.
    let about = [Hint::of(words.appearance_zoom_why())];
    let row = settings_row::lay(
        ui,
        left,
        y,
        width,
        false,
        &RowWords {
            label: words.zoom(),
            tag: None,
            about: &about,
            below: None,
            more: 0.0,
        },
        select::SETTINGS_HEIGHT,
        palette,
    );
    settings_row::paint(ui, &row, palette);
    let shown = state.zoom.percent();
    let options = zoom_options(shown);
    let names: Vec<String> = options
        .iter()
        .map(|percent| words.zoom_percent(*percent))
        .collect();
    let chosen = options
        .iter()
        .position(|percent| *percent == shown)
        .unwrap_or(0);
    if let Some(picked) = select::show_kept_as(
        ui,
        id.with("zoom"),
        row.control,
        &Select {
            names: &names,
            chosen,
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
        look_of,
    ) && let Some(percent) = options.get(picked)
        // Looked up among the steps: an entry that is no step - the zoom in
        // force between two of them - asks for nothing.
        && let Some(step) = STEPS.iter().find(|step| percent_of(**step) == *percent)
        && *percent != shown
    {
        let now = ui.input(|input| input.time);
        state.zoom.set_to(*step, now);
    }
    crate::shell::access::named(ui, id.with("zoom"), words.zoom());
    crate::shell::access::pointed(
        ui,
        id.with("zoom"),
        false,
        &[words.appearance_zoom_why().to_owned()],
    );
    y += row.height;

    // The unit: °C and °F by their symbols, a single control.
    let units: Vec<String> = TEMPERATURE_UNITS
        .iter()
        .map(|unit| words.temperature_unit_name(*unit).to_owned())
        .collect();
    let (_, whole) = choice::placed(ui.painter(), pos2(0.0, 0.0), f32::INFINITY, &units);
    let about = [Hint::of(words.appearance_unit_why())];
    let row = settings_row::lay_shaped(
        ui,
        left,
        y,
        width,
        false,
        &RowWords {
            label: words.appearance_unit(),
            tag: None,
            about: &about,
            below: None,
            more: 0.0,
        },
        &[],
        Shape::Single {
            width: whole.width(),
            foot: false,
        },
        choice::height(),
        palette,
    );
    settings_row::paint(ui, &row, palette);
    let unit = state.speech.locale().unit;
    let chosen = TEMPERATURE_UNITS
        .iter()
        .position(|offered| *offered == unit)
        .unwrap_or(0);
    let (picked, _) = choice::show_held(
        ui,
        id.with("unit"),
        row.control.min,
        row.control.width(),
        &units,
        &Row::chosen(chosen),
        palette,
        &mut state.focus,
    );
    choice::name(ui, id.with("unit"), words.appearance_unit());
    if let Some(unit) = picked.and_then(|at| TEMPERATURE_UNITS.get(at)) {
        state.choose_unit(*unit);
    }
    y += row.height;

    // Starting with Windows: a box, in force the moment it is ticked.
    let about = [Hint::of(words.autostart_hint())];
    let below: Vec<Hint<'_>> = [
        card.unread.then(|| Hint::of(words.autostart_not_read())),
        (card.starts == Some(Autostart::SwitchedOffInWindows))
            .then(|| Hint::of(words.autostart_switched_off())),
    ]
    .into_iter()
    .flatten()
    .collect();
    let row = settings_row::lay_shaped(
        ui,
        left,
        y,
        width,
        false,
        &RowWords {
            label: words.autostart(),
            tag: None,
            about: &about,
            below: None,
            more: 0.0,
        },
        &below,
        Shape::Single {
            width: tick::SIDE,
            foot: false,
        },
        tick::SIDE,
        palette,
    );
    settings_row::paint(ui, &row, palette);
    if let Some(wanted) = tick::show(
        ui,
        id.with("autostart"),
        row.control.min,
        row.label_box(),
        Tick {
            checked: card.starts == Some(Autostart::On),
            unknown: card.starts.is_none(),
            locked: card.locked(),
            busy: card.busy,
        },
        palette,
        state,
    ) {
        card.change(wanted, &mut state.requests);
    }
    y + row.height
}

#[cfg(test)]
mod tests {
    //! Starting with Windows on the settings page, and the zoom.

    use serde_json::json;

    use super::*;
    use crate::bridge::{Failure, FailureCode};
    use crate::words::Speech;

    fn errands(requests: &mut Requests) -> Vec<(Errand, Reply)> {
        requests.take_errands()
    }

    #[test]
    fn the_entry_is_read_once_written_on_a_press_and_read_back() {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let mut requests = Requests::default();
        let mut card = Window::default();
        card.follow(&mut requests);
        card.follow(&mut requests);
        let asked = errands(&mut requests);
        assert_eq!(asked, [(Errand::Autostart, Reply::Autostart(1))]);
        // Locked while nothing is read.
        assert!(card.locked());
        card.answered(
            asked[0].1,
            &Ok(json!("on")),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(card.starts, Some(Autostart::On));
        assert!(!card.locked());
        // A press: shown at once, written, and read back.
        card.change(false, &mut requests);
        assert_eq!(card.starts, Some(Autostart::Off));
        assert!(card.locked());
        // A second press while the first is written is swallowed.
        card.change(true, &mut requests);
        let written = errands(&mut requests);
        assert_eq!(
            written,
            [(Errand::SetAutostart(false), Reply::AutostartSet)]
        );
        card.answered(
            Reply::AutostartSet,
            &Ok(json!(null)),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        let again = errands(&mut requests);
        assert_eq!(again, [(Errand::Autostart, Reply::Autostart(2))]);
        assert!(card.busy);
        card.answered(
            again[0].1,
            &Ok(json!("off")),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert!(!card.busy);
        assert_eq!(toasts.receipts().count(), 0, "the box is the receipt");
    }

    #[test]
    fn a_refused_write_is_said_and_the_box_shows_what_the_registry_holds() {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let mut requests = Requests::default();
        let mut card = Window::default();
        card.follow(&mut requests);
        let _ = errands(&mut requests);
        card.answered(
            Reply::Autostart(1),
            &Ok(json!("off")),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        card.change(true, &mut requests);
        let _ = errands(&mut requests);
        card.answered(
            Reply::AutostartSet,
            &Err(Failure::of(FailureCode::WriteFailed)),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        let failure: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(failure[0].title, "Start mit Windows nicht geändert.");
        assert_eq!(
            failure[0].hint.as_deref(),
            Some(
                "Windows hat den Eintrag in der Registrierung nicht angenommen. Der Schalter zeigt, was dort jetzt steht."
            )
        );
        card.answered(
            Reply::Autostart(2),
            &Ok(json!("off")),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(card.starts, Some(Autostart::Off));
        // A reading that failed shows neither state, says so, and leaves
        // the box usable.
        card.read(&mut requests);
        card.answered(
            Reply::Autostart(3),
            &Err(Failure::of(FailureCode::InternalError)),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(card.starts, None);
        assert!(card.unread && !card.locked());
    }

    /// An entry Windows' list of startup apps switched off reads as off,
    /// with its line; a press ticks the box and lets the line go at once,
    /// the reading after the write saying what stands; an entry read as
    /// off, none or another installation's, has no line.
    #[test]
    fn an_entry_switched_off_in_windows_is_off_with_its_line_until_ticked() {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let mut requests = Requests::default();
        let mut card = Window::default();
        card.follow(&mut requests);
        let _ = errands(&mut requests);
        card.answered(
            Reply::Autostart(1),
            &Ok(json!("switched_off_in_windows")),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(card.starts, Some(Autostart::SwitchedOffInWindows));
        assert!(!card.unread && !card.locked());
        card.change(true, &mut requests);
        assert_eq!(card.starts, Some(Autostart::On));
        assert!(card.busy);
        assert_eq!(
            errands(&mut requests),
            [(Errand::SetAutostart(true), Reply::AutostartSet)]
        );
        card.answered(
            Reply::AutostartSet,
            &Ok(json!(null)),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        let _ = errands(&mut requests);
        // Windows kept it switched off: said again.
        card.answered(
            Reply::Autostart(2),
            &Ok(json!("switched_off_in_windows")),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(card.starts, Some(Autostart::SwitchedOffInWindows));
        assert!(!card.busy);
        card.read(&mut requests);
        card.answered(
            Reply::Autostart(3),
            &Ok(json!("off")),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(card.starts, Some(Autostart::Off));
        assert!(!card.unread);
    }

    #[test]
    fn the_zoom_list_offers_the_steps_and_the_zoom_between_two_of_them() {
        let steps = zoom_options(100);
        assert_eq!(steps.len(), 17);
        assert_eq!(steps.first(), Some(&25));
        assert_eq!(steps.last(), Some(&500));
        let between = zoom_options(105);
        assert_eq!(between.len(), 18);
        let at = between.iter().position(|percent| *percent == 105);
        assert_eq!(
            at.map(|at| (between[at - 1], between[at + 1])),
            Some((100, 110))
        );
    }
}

/// On the window against the made-up service (`testing.rs`): the language
/// and the unit chosen on the settings page, the way somebody chooses them,
/// and the window read in them on that page and the next. The window draws
/// its next frame in the other catalogue, so it is read a frame later.
#[cfg(test)]
#[cfg(feature = "mock")]
mod chosen_through_the_page {
    use egui::accesskit::{Role, Toggled};

    use crate::mock::address::Address;
    use crate::shell::route::Page;
    use crate::testing::{Opening, Window};

    fn settings() -> Window {
        let mut window = Opening::default().page("settings").open();
        window.answer_from_mock();
        window
    }

    /// The language picked from its list, by the list's name and the
    /// language's.
    fn pick(window: &mut Window, list: &str, language: &str) {
        window.press(Role::ComboBox, list);
        window.press(Role::ListBoxOption, language);
        window.run(2);
    }

    /// The links of the side bar named so.
    /// The side bar's links, each by its name and its description - the
    /// reading it carries, where it carries one.
    fn side_bar(window: &Window, named: &str) -> Vec<(String, String)> {
        let bar = window.find(Role::Navigation, named).rect;
        window
            .find_all(Role::Link)
            .into_iter()
            .filter(|link| bar.contains_rect(link.rect))
            .map(|link| (link.name, link.description.unwrap_or_default()))
            .collect()
    }

    /// "the window reads English once English is chosen, on the page it was
    /// on and on the next": the settings page again, its heading and its
    /// list in English, the list showing English; the side bar named in
    /// English with the processor's reading; the sensors page reached from
    /// it in English, with the skip link's English name and no German one.
    /// (That the tree's root names the language is held by the
    /// accessibility sweep, `testing/sweeps/accessibility.rs`.)
    #[test]
    fn the_window_reads_english_once_english_is_chosen() {
        let mut window = settings();
        assert!(window.try_find(Role::Heading, "Einstellungen").is_some());
        pick(&mut window, "Sprache", "English");
        assert_eq!(window.state.route.page(), Page::Settings);
        assert_eq!(window.find(Role::Heading, "Settings").level, Some(1));
        assert_eq!(
            window.find(Role::ComboBox, "Language").value.as_deref(),
            Some("English")
        );
        let entries = side_bar(&window, "Main navigation");
        assert!(
            entries
                .iter()
                .any(|(name, reading)| name == "Processor" && reading.ends_with(" °C")),
            "{entries:?}"
        );
        window.press(Role::Link, "Sensors");
        window.answer_from_mock();
        assert_eq!(window.find(Role::Heading, "Sensors").level, Some(1));
        assert!(
            window
                .try_find(Role::Navigation, "Hauptnavigation")
                .is_none()
        );
        assert!(window.try_find(Role::Link, "Zum Inhalt").is_none());
        assert!(window.try_find(Role::Link, "Skip to content").is_some());
    }

    /// "German comes back when it is chosen again".
    #[test]
    fn german_comes_back_when_it_is_chosen_again() {
        let mut window = settings();
        pick(&mut window, "Sprache", "English");
        assert!(window.try_find(Role::Heading, "Settings").is_some());
        pick(&mut window, "Language", "Deutsch");
        assert_eq!(window.find(Role::Heading, "Einstellungen").level, Some(1));
        assert!(window.try_find(Role::Heading, "Settings").is_none());
    }

    /// "the curve editor's axis and its points read °F once °F is chosen":
    /// °F chosen on the settings page, the side bar reads the processor in
    /// °F; on the curve "CPU" the plot's axis says "Temperatur in °F" and
    /// nothing in the window says °C, and the point stored at 62 °C reads 144 °F -
    /// 143.6, rounded after the conversion.
    #[test]
    fn the_curve_editor_reads_fahrenheit_once_it_is_chosen() {
        let mut window = Opening::default()
            .address(Address::PLAIN)
            .page("settings")
            .size(1240.0, 1200.0)
            .open();
        window.answer_from_mock();
        let unit = window.under(Role::RadioGroup, "Temperatur in");
        let checked = |name: &str, unit: &[crate::testing::Widget]| {
            unit.iter()
                .find(|radio| radio.role == Role::RadioButton && radio.name == name)
                .and_then(|radio| radio.toggled)
        };
        assert_eq!(checked("°C", &unit), Some(Toggled::True));
        let fahrenheit = unit
            .iter()
            .find(|radio| radio.name == "°F")
            .unwrap_or_else(|| panic!("°F in {unit:#?}"))
            .rect;
        window.press_at(fahrenheit.center());
        window.run(2);
        let unit = window.under(Role::RadioGroup, "Temperatur in");
        assert_eq!(checked("°F", &unit), Some(Toggled::True));
        let entries = side_bar(&window, "Hauptnavigation");
        assert!(
            entries
                .iter()
                .any(|(name, reading)| name == "Prozessor" && reading.ends_with(" °F")),
            "{entries:?}"
        );

        window.press(Role::Link, "Profile & Kurven");
        window.answer_from_mock();
        window.press(Role::Button, "CPU");
        assert!(
            window
                .find_all(Role::Application)
                .iter()
                .any(|plot| plot.name.starts_with("Lüfterleistung über Temperatur"))
        );
        // The axis's title stands under the plot's box: read off the whole
        // window, where nothing says °C either.
        let painted = window.texts();
        assert!(
            painted.iter().any(|text| text == "Temperatur in °F"),
            "{painted:?}"
        );
        assert!(
            !painted.iter().any(|text| text.contains("°C")),
            "{painted:?}"
        );
        assert_eq!(
            window
                .find(Role::Slider, "Stützpunkt 3 von 5")
                .value
                .as_deref(),
            Some("144 °F, 38 Prozent")
        );
    }
}
