// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The status bar.
//!
//! What the service is doing, term beside value on one baseline, the
//! cycles and the sampling rate pushed to the right end, and after them the
//! zoom's button while the zoom is not 100 % (`status_zoom.rs`) and the
//! button of the strip with the log, which opens and closes the strip
//! (`log_strip.rs`). The safeguards, the sampling rate and the strip's
//! button say in a tip what they mean (`components/tip.rs`).
//!
//! **"Regelung" agrees with the header's light** (`light_of` in
//! `light.rs`), read from the same model with the same alarms acknowledged:
//! in the good colour only where the light is normal and the loop
//! regulates, in the warning's or the alarm's colour where the light has
//! one, and during the emergency the emergency's word in the alarm's colour
//! rather than a count of outputs the rule holds at full ([`doing`],
//! [`doing_ink`]). **"Profil" without a connection** is the name last
//! known, said to be that ("Leise (zuletzt)"): the service may have
//! switched since, or ended ([`in_force`]).

use egui::{Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::access::Told;
use super::focus::{Ring, activated};
use super::header::tip_line;
use super::icons::{self, Icon};
use super::light::{Light, Tone, light_of, safeguards_of, tally_of};
use super::state::State;
use super::status_zoom;
use super::text::{Face, Text, line_height};
use super::{dotted, gaps, snapped};
use crate::components::tip::Side;
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::words::locale::Digits;
use crate::words::{Safeguards, Words, shared};

/// One term and its value (`dl > div`).
struct Fact {
    term: Text,
    value: Text,
    /// The sentence behind the value, where it has one, with the dotted
    /// line under it.
    tip: Option<String>,
}

/// Which of the facts are drawn at a width of the bar's content - the
/// safeguards, the running time, the cycles and the sampling rate - from
/// the bar's thresholds: later while the strip's button takes room beside
/// them, later while the zoom's does, and later still while both do.
fn shown(width: f32, stripped: bool, zoomed: bool) -> [bool; 4] {
    let least = match (stripped, zoomed) {
        (false, false) => [400.0, 480.0, 640.0, 760.0],
        (true, false) => [490.0, 570.0, 730.0, 850.0],
        (false, true) => [510.0, 590.0, 750.0, 870.0],
        (true, true) => [600.0, 680.0, 840.0, 960.0],
    };
    least.map(|least| width >= least)
}

/// Draws the status bar into its rectangle. The words with a sentence
/// behind them, the zoom's button and the strip's are stops for Tab, in the
/// order the document has them, and say their sentences in tips.
pub(super) fn show(ui: &Ui, rect: Rect, model: &Model, palette: &Palette, state: &mut State) {
    let painter = ui.painter().clone();
    painter.rect_filled(snapped(ui, rect), CornerRadius::ZERO, palette.bg_panel);
    let border = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + 1.0));
    painter.rect_filled(snapped(ui, border), CornerRadius::ZERO, palette.line);

    let content = Rect::from_min_max(
        pos2(rect.min.x + look::SPACE[6], rect.min.y + 1.0),
        pos2(rect.max.x - look::SPACE[6], rect.max.y),
    );
    // Drawn wherever the strip is offered and nowhere else.
    let stripped = state.strip.offered(state.route.page());

    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let zoomed = state.zoom.away();
    if zoomed.is_none() {
        status_zoom::gone(ui, state);
    }
    // The header's light, read as the header reads it: what the loop is
    // doing takes its colour from it.
    let light = light_of(model, state.messages.acknowledged(), words);
    let (left, right) = facts(
        &painter,
        model,
        &light,
        palette,
        words,
        shown(content.width(), stripped, zoomed.is_some()),
    );

    // The strip's button at the right end, 8 px after the list or the
    // zoom's button, which keeps 16 px from the list; both drawn after the
    // list, which comes before them in the reading order.
    let mut list_right = content.max.x;
    if stripped {
        list_right = content.max.x - strip_width(&painter, palette, words) - look::SPACE[3];
    }
    let zoom_right = list_right;
    if let Some(percent) = zoomed {
        list_right = zoom_right
            - status_zoom::width(&painter, words, percent, palette)
            - status_zoom::MARGIN;
    }

    // One baseline for all of them, the list
    // centred in the bar.
    let small = line_height(size::SMALL);
    let text = line_height(size::TEXT);
    let mut above: f32 = 0.0;
    let mut below: f32 = 0.0;
    for fact in left.iter().chain(&right) {
        let term_base = fact.term.baseline_in(small);
        let value_base = fact.value.baseline_in(text);
        above = above.max(term_base).max(value_base);
        below = below
            .max(small - term_base)
            .max(text - value_base + if fact.tip.is_some() { 1.0 } else { 0.0 });
    }
    let baseline = content.min.y + (content.height() - above - below) / 2.0 + above;

    let gap = look::SPACE[3];
    let mut x = content.min.x;
    for fact in &left {
        x = fact_at(ui, fact, x, baseline, text, palette, state) + look::SPACE[7];
    }
    let width: f32 = right
        .iter()
        .map(|fact| fact.term.width() + gap + fact.value.width())
        .sum::<f32>()
        + gaps(right.len(), look::SPACE[7]);
    let mut x = list_right - width;
    for fact in &right {
        x = fact_at(ui, fact, x, baseline, text, palette, state) + look::SPACE[7];
    }
    if let Some(percent) = zoomed {
        status_zoom::show(ui, content, zoom_right, percent, palette, state);
    }
    if stripped {
        strip_button(ui, content, palette, state);
    }
}

/// What the loop is doing (`doing`): the emergency's word while the light
/// says the emergency; else the count while it regulates and a frame has
/// given one, why not while it does not.
fn doing(model: &Model, light: &Light, words: &dyn Words) -> String {
    if light.emergency() {
        return words.state_emergency().to_owned();
    }
    match &model.status {
        None => words.not_known().to_owned(),
        Some(status) if status.regulating => tally_of(model).map_or_else(
            || words.regulating().to_owned(),
            |tally| words.regulating_of(tally.held, tally.of),
        ),
        Some(status) => words.holding(status.holding.as_deref()),
    }
}

/// The ink of what the loop is doing, from the header's light, so that the
/// two never disagree: the good colour only where the light is normal and
/// the loop regulates; the warning's and the alarm's colour where the light
/// has them - the emergency, an alarm nobody acknowledged, a limited state,
/// stale readings, a lost connection -; the dim ink otherwise.
fn doing_ink(light: &Light, regulating: bool, palette: &Palette) -> Color32 {
    match light.tone {
        Tone::Good if regulating => palette.good,
        Tone::Good | Tone::Neutral => palette.ink_dim,
        Tone::Warn => palette.warn,
        Tone::Bad => palette.bad,
    }
}

/// The profile in force: its name as stored, else the service's
/// word for it; without a connection the name last known, said to be that.
fn in_force(model: &Model, words: &dyn Words) -> String {
    let named = model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.active_name())
        .or_else(|| {
            model
                .status
                .as_ref()
                .and_then(|status| status.active_profile.as_deref())
        });
    match named {
        Some(name) if !model.connected => words.profile_last_known(name),
        Some(name) => name.to_owned(),
        None => shared::MISSING.to_owned(),
    }
}

/// The facts, those before the gap and those after it, as many as the
/// width lets be drawn; what the loop is doing told by the header's light.
fn facts(
    painter: &egui::Painter,
    model: &Model,
    light: &Light,
    palette: &Palette,
    words: &dyn Words,
    [safeguards, uptime, cycles, sampling]: [bool; 4],
) -> (Vec<Fact>, Vec<Fact>) {
    let status = model.status.as_ref();
    let term = |word: &str| {
        Text::new(
            painter,
            word,
            Face::Body,
            size::SMALL,
            0.04 * size::SMALL,
            palette.ink_faint,
        )
    };
    let mono =
        |word: &str, colour: Color32| Text::new(painter, word, Face::Mono, size::TEXT, 0.0, colour);

    let doing = doing(model, light, words);
    let regulating = status.is_some_and(|status| status.regulating);
    let profile = in_force(model, words);
    let guarded = safeguards_of(model);
    let cycle = model
        .profiles
        .as_ref()
        .map(|profiles| profiles.cycle_ms)
        .filter(|cycle| *cycle > 0);

    let mut left = vec![
        Fact {
            term: term(words.regulation()),
            value: mono(&doing, doing_ink(light, regulating, palette)),
            tip: None,
        },
        Fact {
            term: term(words.profile()),
            // A name somebody chose, in the body font.
            value: Text::new(
                painter,
                &profile,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            ),
            tip: None,
        },
    ];
    if safeguards {
        left.push(Fact {
            term: term(words.status_safeguards()),
            value: mono(
                words.safeguards_word(guarded),
                if guarded == Safeguards::Missing {
                    palette.warn
                } else {
                    palette.ink_dim
                },
            ),
            tip: Some(words.safeguards_why(guarded).to_owned()),
        });
    }
    if uptime {
        let said = status.map_or_else(
            || shared::MISSING.to_owned(),
            |s| words.duration(s.uptime_s),
        );
        left.push(Fact {
            term: term(words.status_uptime()),
            value: mono(&said, palette.ink_dim),
            tip: None,
        });
    }
    let mut right = Vec::new();
    if cycles {
        let said = status.map_or_else(
            || shared::MISSING.to_owned(),
            |s| cycles_said(words, s.cycles),
        );
        right.push(Fact {
            term: term(words.status_cycles()),
            value: mono(&said, palette.ink_dim),
            tip: None,
        });
    }
    if sampling {
        right.push(Fact {
            term: term(words.status_sampling()),
            value: mono(
                &cycle.map_or_else(
                    || shared::MISSING.to_owned(),
                    |cycle| words.sampling_rate(cycle),
                ),
                palette.ink_dim,
            ),
            tip: cycle.map(|cycle| words.sampling_why(cycle)),
        });
    }

    (left, right)
}

/// The cycles counted, written for the tag (`figure(status.cycles)`).
fn cycles_said(words: &dyn Words, cycles: u64) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of cycles is far below 2^53"
    )]
    let cycles = cycles as f64;
    words.locale().figure(cycles, Digits::default())
}

/// Paints a term and its value from `x` on, and says where the value ends.
/// A value with a sentence behind it is a button: a stop for
/// Tab, its dotted line darker under the pointer.
fn fact_at(
    ui: &Ui,
    fact: &Fact,
    x: f32,
    baseline: f32,
    line: f32,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    fact.term.paint_on_baseline(painter, x, baseline);
    let value_x = x + fact.term.width() + look::SPACE[3];
    fact.value.paint_on_baseline(painter, value_x, baseline);
    let end = value_x + fact.value.width();
    if let Some(says) = &fact.tip {
        let top = baseline - fact.value.baseline_in(line);
        let word = Rect::from_min_max(pos2(value_x, top), pos2(end, top + line + 1.0));
        let response = ui
            .interact(
                word,
                ui.scope_id().with(("tip", fact.term.text())),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::Help);
        state.focus.stop(ui, &response, Ring::around(word, 0.0));
        // The value, the sentence behind it its description.
        Told::button(fact.value.text())
            .described(says)
            .on(ui, &response);
        let keyboard = state.focus.visible(true);
        state
            .tips
            .show(ui, &response, Some(says), Side::Top, palette, keyboard);
        dotted(
            ui,
            value_x,
            end,
            top + line,
            tip_line(palette, response.hovered()),
        );
    }
    end
}

/// The strip's button's word, in the ink it has at rest.
fn strip_word(painter: &egui::Painter, ink: Color32, words: &dyn Words) -> Text {
    Text::new(
        painter,
        words.log_strip_button(),
        Face::Body,
        size::SMALL,
        0.04 * size::SMALL,
        ink,
    )
}

/// How wide the strip's button is: its border, padding, glyph and word.
fn strip_width(painter: &egui::Painter, palette: &Palette, words: &dyn Words) -> f32 {
    let word = strip_word(painter, palette.ink_faint, words);
    2.0 * (1.0 + look::SPACE[3]) + size::TEXT + look::SPACE[1] + word.width()
}

/// The strip's button at the right end of the bar: a press, Enter
/// or Space opens the strip or closes it again, and keeps the focus on the
/// button. Open, it says so once more: its frame in the accent, its glyph
/// and word in the full ink.
fn strip_button(ui: &Ui, content: Rect, palette: &Palette, state: &mut State) {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let word = strip_word(painter, palette.ink_faint, words);
    let glyph = size::TEXT;
    let width = strip_width(painter, palette, words);
    let height = look::TARGET;
    let rect = Rect::from_min_size(
        pos2(
            content.max.x - width,
            content.min.y + (content.height() - height) / 2.0,
        ),
        vec2(width, height),
    );
    let response = ui
        .interact(rect, ui.scope_id().with("strip"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    // The ring against the button, as the zoom's lies: two and a half
    // pixels are left to the window's lower edge.
    state.focus.stop(ui, &response, Ring::flush(rect, 4.0));
    // Named with its key, open or not said as its expanded state, the strip
    // what it changes while it stands.
    let mut told = Told::button(&words.with_key(words.log_strip_button(), words.log_strip_key()))
        .expanded(state.strip.open(state.route.page()));
    if state.strip.open(state.route.page()) {
        told = told.controls(crate::shell::strip_id());
    }
    told.on(ui, &response);
    // What a press does, for a pointer, with the key.
    let says = words.with_key(
        if state.strip.open(state.route.page()) {
            words.log_strip_hide()
        } else {
            words.log_strip_show()
        },
        words.log_strip_key(),
    );
    let keyboard = state.focus.visible(true);
    state
        .tips
        .show(ui, &response, Some(&says), Side::Top, palette, keyboard);
    if std::mem::take(&mut state.strip.to_button) {
        // The strip closed round the keyboard: it comes here, right under
        // where the strip was.
        state.focus.hand(ui, response.id);
    }
    if activated(ui, &response, false) {
        if state.strip.open(state.route.page()) {
            state.strip.close_from(ui);
        } else {
            state.strip.toggle();
        }
    }
    let open = state.strip.open(state.route.page());
    let (edge, ink) = if response.hovered() {
        painter.rect_filled(snapped(ui, rect), CornerRadius::same(4), palette.bg_row_hot);
        (
            if open {
                palette.accent
            } else {
                palette.ink_faint
            },
            palette.ink,
        )
    } else if open {
        (palette.accent, palette.ink)
    } else {
        (palette.line, palette.ink_dim)
    };
    painter.rect_stroke(
        snapped(ui, rect),
        CornerRadius::same(4),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let inner_left = rect.min.x + 1.0 + look::SPACE[3];
    icons::paint(
        ui,
        Icon::Strip,
        Rect::from_min_size(
            pos2(inner_left, rect.min.y + (height - glyph) / 2.0),
            vec2(glyph, glyph),
        ),
        ink,
    );
    let line = line_height(size::SMALL);
    let word = if response.hovered() || open {
        strip_word(painter, palette.ink, words)
    } else {
        word
    };
    word.paint_in_line(
        painter,
        pos2(
            inner_left + glyph + look::SPACE[1],
            rect.min.y + (height - line) / 2.0,
        ),
        line,
    );
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests {
    //! The safeguards, "Regelung" and "Profil", and the strip's button, on
    //! the made-up machine in a window of 1240 by 760: a service that
    //! regulates with both safeguards, the configuration read, the strip
    //! offered.

    use egui::accesskit::Role;
    use egui::{Key, Modifiers};

    use crate::mock::address::{Address, Scenario};
    use crate::shell::zoom::Zoom;
    use crate::testing::{Opening, Widget, Window};
    use crate::words::Safeguards;

    /// The bar's buttons, in the order they are read: the words with a
    /// sentence behind them, the zoom's and the strip's.
    fn buttons(window: &Window) -> Vec<Widget> {
        let bar = window.find(Role::ContentInfo, "Zustand des Dienstes").rect;
        window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| bar.contains_rect(button.rect))
            .collect()
    }

    /// The value under the safeguards' term, as a screen reader is told
    /// it: a button named by its word and described by its sentence.
    fn safeguards(window: &Window) -> Widget {
        let speech = window.state.speech;
        let words = [Safeguards::Active, Safeguards::Missing, Safeguards::Unknown]
            .map(|guarded| speech.safeguards_word(guarded));
        buttons(window)
            .into_iter()
            .find(|button| words.contains(&button.name.as_str()))
            .unwrap_or_else(|| panic!("the safeguards' word in the bar"))
    }

    /// The service's description naming these warnings.
    fn warning(window: &mut Window, warnings: &[&str]) {
        if let Some(info) = window.model.info.as_mut() {
            info.warnings = warnings.iter().map(|code| (*code).to_owned()).collect();
        }
        window.run(1);
    }

    /// Whether the warning's ink is painted in a box.
    fn warns(window: &Window, rect: egui::Rect) -> bool {
        let palette = window.state.palette();
        window.colours_in(rect).contains(&palette.warn)
    }

    /// The keyboard brought to the strip's button with Shift+Tab from
    /// where nothing has it: the last stop of the window.
    fn reached(window: &mut Window) {
        for _ in 0..6 {
            if window
                .focused()
                .is_some_and(|widget| widget.name == "Protokoll (Strg+J)")
            {
                return;
            }
            window.key_with(Modifiers::SHIFT, Key::Tab);
        }
        panic!("the strip's button is reached from the end of the window");
    }

    /// Whether a text is painted, after the time a tip takes to open.
    fn painted(window: &mut Window, text: &str) -> bool {
        window.run(5);
        window.texts().iter().any(|painted| painted == text)
    }

    // The safeguards in the status bar.

    /// "say "aktiv" while the service runs with both".
    #[test]
    fn the_safeguards_say_aktiv_while_the_service_runs_with_both() {
        let window = Opening::default().open();
        let value = safeguards(&window);
        assert_eq!(value.name, "aktiv");
        assert_eq!(
            value.name,
            window.state.speech.safeguards_word(Safeguards::Active)
        );
        assert!(!warns(&window, value.rect));
        assert_eq!(
            value.description.as_deref(),
            Some(window.state.speech.safeguards_why(Safeguards::Active))
        );
    }

    /// "say "fehlt" in the warning's ink where the service says one did
    /// not start".
    #[test]
    fn the_safeguards_say_fehlt_in_the_warning_s_ink_where_one_did_not_start() {
        let mut window = Opening::default().open();
        warning(&mut window, &["unguarded"]);
        let value = safeguards(&window);
        assert_eq!(value.name, "fehlt");
        assert!(warns(&window, value.rect));
        assert_eq!(
            value.description.as_deref(),
            Some(window.state.speech.safeguards_why(Safeguards::Missing))
        );
    }

    /// "say "fehlt" also from the status alone, before the description has
    /// come".
    #[test]
    fn the_safeguards_say_fehlt_from_the_status_alone() {
        let mut window = Opening::default().open();
        window.model.info = None;
        if let Some(status) = window.model.status.as_mut() {
            status.regulating = false;
            status.holding = Some("unguarded".to_owned());
        }
        window.run(1);
        assert_eq!(safeguards(&window).name, "fehlt");
    }

    /// "say "unbekannt" without a status, whatever an older description
    /// warned of".
    #[test]
    fn the_safeguards_say_unbekannt_without_a_status() {
        let mut window = Opening::default().open();
        warning(&mut window, &["unguarded"]);
        window.model.status = None;
        window.run(1);
        let value = safeguards(&window);
        assert_eq!(value.name, "unbekannt");
        assert!(!warns(&window, value.rect));
        assert_eq!(
            value.description.as_deref(),
            Some(window.state.speech.safeguards_why(Safeguards::Unknown))
        );
    }

    /// "follow the status as it comes and goes".
    #[test]
    fn the_safeguards_follow_the_status_as_it_comes_and_goes() {
        let mut window = Opening::default().open();
        let status = window.model.status.take();
        window.run(1);
        assert_eq!(safeguards(&window).name, "unbekannt");
        window.model.status = status;
        window.run(1);
        assert_eq!(safeguards(&window).name, "aktiv");
    }

    // "Regelung" and "Profil" in the status bar, held to the header's light.

    /// The value painted after a term in the bar, and its ink.
    fn value_of(window: &Window, term: &str) -> (String, Option<egui::Color32>) {
        let bar = window.find(Role::ContentInfo, "Zustand des Dienstes").rect;
        let drawn: Vec<_> = window
            .drawn()
            .into_iter()
            .filter(|drawn| drawn.text.is_some() && bar.contains(drawn.rect.center()))
            .collect();
        let at = drawn
            .iter()
            .position(|drawn| drawn.text.as_deref() == Some(term))
            .unwrap_or_else(|| panic!("the term {term:?} in the bar"));
        let value = drawn
            .get(at + 1)
            .unwrap_or_else(|| panic!("a value after {term:?}"));
        (value.text.clone().unwrap_or_default(), value.ink)
    }

    fn regulation(window: &Window) -> (String, Option<egui::Color32>) {
        value_of(window, window.state.speech.regulation())
    }

    /// An alarm nobody has acknowledged, of this priority.
    fn alarmed(window: &mut Window, priority: &str) {
        if let Some(status) = window.model.status.as_mut() {
            status.alarms = vec![crate::alarms::tests::an_alarm(
                7,
                "pump_stopped",
                priority,
                "active_unacknowledged",
                0,
            )];
        }
        window.run(1);
    }

    /// "Regelung": "counts in the good colour only where the light is
    /// normal".
    #[test]
    fn the_regulation_counts_in_the_good_colour_only_where_the_light_is_normal() {
        let window = Opening::default().open();
        let palette = window.state.palette();
        let (said, ink) = regulation(&window);
        assert!(said.starts_with("regelt "), "{said}");
        assert_eq!(ink, Some(palette.good));
    }

    /// "says the emergency's word in the colour of alarm while the light
    /// says the emergency" - and no count of outputs held at full.
    #[test]
    fn the_regulation_says_the_emergency_in_the_colour_of_alarm() {
        let window = Opening::default()
            .address(Address {
                scenario: Scenario::Emergency,
                ..Address::PLAIN
            })
            .open();
        let palette = window.state.palette();
        assert_eq!(
            regulation(&window),
            (
                window.state.speech.state_emergency().to_owned(),
                Some(palette.bad)
            )
        );
    }

    /// "keeps the count in the warning's or the alarm's colour, as the
    /// light has it": a warning of the service's and a medium alarm amber,
    /// a high alarm nobody acknowledged red - and the count still there.
    #[test]
    fn the_regulation_keeps_the_count_in_the_light_s_colour() {
        let mut window = Opening::default().open();
        let palette = window.state.palette();
        let (counted, _) = regulation(&window);
        warning(&mut window, &["driver_missing"]);
        assert_eq!(regulation(&window), (counted.clone(), Some(palette.warn)));
        warning(&mut window, &[]);
        alarmed(&mut window, "medium");
        assert_eq!(regulation(&window), (counted.clone(), Some(palette.warn)));
        alarmed(&mut window, "high");
        assert_eq!(regulation(&window), (counted, Some(palette.bad)));
    }

    /// "Profil": "says without a connection that the name is the last one
    /// known", and "Regelung" what the light says of the connection.
    #[test]
    fn the_profile_is_the_last_known_without_a_connection() {
        let mut window = Opening::default().open();
        let speech = window.state.speech;
        let palette = window.state.palette();
        let (name, _) = value_of(&window, speech.profile());
        assert!(!name.is_empty() && name != "–", "{name}");
        window.model.connected = false;
        window.model.status = None;
        window.run(1);
        assert_eq!(
            value_of(&window, speech.profile()).0,
            speech.profile_last_known(&name)
        );
        assert_eq!(speech.profile_last_known("Leise"), "Leise (zuletzt)");
        assert_eq!(
            regulation(&window),
            (speech.not_known().to_owned(), Some(palette.warn))
        );
    }

    // The sampling rate in the status bar.

    /// "is a dash without a tip while the configuration has not been
    /// read".
    #[test]
    fn the_sampling_rate_is_a_dash_without_a_tip_before_the_configuration() {
        let mut window = Opening::default().open();
        assert!(buttons(&window).iter().any(|button| button.name == "1 Hz"));
        window.model.profiles = None;
        window.run(1);
        let texts = window.texts();
        let term = texts
            .iter()
            .position(|text| text == window.state.speech.status_sampling())
            .unwrap_or_else(|| panic!("the term is painted: {texts:?}"));
        assert_eq!(texts.get(term + 1).map(String::as_str), Some("–"));
        assert!(
            buttons(&window)
                .iter()
                .all(|button| !button.name.ends_with("Hz") && button.name != "–")
        );
    }

    // The strip's button in the status bar.

    /// "carries its word and the key as its name, whichever way the strip
    /// stands".
    #[test]
    fn the_strip_s_button_carries_its_word_and_key_either_way() {
        let mut window = Opening::default().open();
        let button = window.find(Role::Button, "Protokoll (Strg+J)");
        assert!(button.name.contains(window.state.speech.log_strip_key()));
        window.press(Role::Button, "Protokoll (Strg+J)");
        assert!(window.state.strip.open(window.state.route.page()));
        assert!(
            window
                .try_find(Role::Button, "Protokoll (Strg+J)")
                .is_some()
        );
    }

    /// "says whether the strip is open, and which element it discloses":
    /// its expanded state follows each press, and while the strip stands the
    /// button points at its region.
    #[test]
    fn the_strip_s_button_says_whether_the_strip_is_open() {
        let mut window = Opening::default().open();
        let expanded = |window: &Window| window.find(Role::Button, "Protokoll (Strg+J)").expanded;
        assert_eq!(expanded(&window), Some(false));
        assert_eq!(window.controlled("Protokoll (Strg+J)"), []);
        window.press(Role::Button, "Protokoll (Strg+J)");
        assert_eq!(expanded(&window), Some(true));
        assert_eq!(
            window.controlled("Protokoll (Strg+J)"),
            [(Role::Region, window.state.speech.log_strip().to_owned())]
        );
        // And the strip's edge, which changes its height.
        assert_eq!(
            window.controlled(window.state.speech.log_strip_height()),
            [(Role::Region, window.state.speech.log_strip().to_owned())]
        );
        window.press(Role::Button, "Protokoll (Strg+J)");
        assert_eq!(expanded(&window), Some(false));
    }

    /// "says what a press does in a tip the keyboard reaches, not in a
    /// title", and the other way round once it is open.
    #[test]
    fn the_strip_s_button_says_what_a_press_does_in_a_tip_the_keyboard_reaches() {
        let mut window = Opening::default().open();
        reached(&mut window);
        assert!(painted(
            &mut window,
            "Protokoll unter der Seite einblenden (Strg+J)"
        ));
        window.key(Key::Enter);
        assert!(window.state.strip.open(window.state.route.page()));
        let hide = {
            let speech = window.state.speech;
            speech.with_key(speech.log_strip_hide(), speech.log_strip_key())
        };
        assert!(painted(&mut window, &hide));
    }

    /// "is not drawn while the setup holds the window".
    #[test]
    fn the_strip_s_button_is_not_drawn_while_the_setup_holds_the_window() {
        let mut window = Opening::default().open();
        assert!(
            window
                .try_find(Role::Button, "Protokoll (Strg+J)")
                .is_some()
        );
        window.state.open_setup();
        window.run(2);
        assert!(
            window
                .try_find(Role::Button, "Protokoll (Strg+J)")
                .is_none()
        );
    }

    /// "stands after the zoom's button where both are drawn", the last
    /// thing in the bar, and alone once the zoom is 100 % again.
    #[test]
    fn the_strip_s_button_stands_after_the_zoom_s() {
        let mut window = Opening::default().zoom(1.25).open();
        let named: Vec<String> = buttons(&window)
            .into_iter()
            .map(|button| button.name)
            .collect();
        assert_eq!(
            named.get(named.len().saturating_sub(2)..),
            Some(
                &[
                    "Zoom 125 %, ändern".to_owned(),
                    "Protokoll (Strg+J)".to_owned()
                ][..]
            )
        );
        window.state.zoom = Zoom::from_stored(Some(1.0));
        window.run(2);
        let named: Vec<String> = buttons(&window)
            .into_iter()
            .map(|button| button.name)
            .collect();
        assert_eq!(named.last().map(String::as_str), Some("Protokoll (Strg+J)"));
        assert!(!named.iter().any(|name| name.starts_with("Zoom")));
    }
}

/// The status bar's boxes: the probes that measure the strip's button and
/// the zoom's in the bar, on the window against the made-up service
/// (`testing.rs`); and [`shown`]'s thresholds.
#[cfg(test)]
#[cfg(feature = "mock")]
mod measured {
    use egui::accesskit::{HasPopup, Role};
    use egui::{Key, Modifiers, Rect};

    use super::shown;
    use crate::testing::{Opening, Window};

    const STRIP: &str = "Protokoll (Strg+J)";

    /// How far two edges may be apart and still be one edge: close to one
    /// place.
    const CLOSE: f32 = 0.05;

    fn bar(window: &Window) -> Rect {
        window.find(Role::ContentInfo, "Zustand des Dienstes").rect
    }

    fn strip(window: &Window) -> Option<Rect> {
        window
            .try_find(Role::Button, STRIP)
            .map(|button| button.rect)
    }

    fn zoom(window: &Window) -> Option<Rect> {
        window
            .find_all(Role::Button)
            .into_iter()
            .find(|button| {
                button.popup == Some(HasPopup::Dialog) && button.name.starts_with("Zoom")
            })
            .map(|button| button.rect)
    }

    /// The right edges of the facts the bar shows: every word it holds that is neither of its two
    /// buttons.
    fn facts(window: &Window) -> Vec<f32> {
        window
            .under(Role::ContentInfo, "Zustand des Dienstes")
            .into_iter()
            .filter(|widget| {
                matches!(widget.role, Role::Label | Role::Button)
                    && widget.name != STRIP
                    && !(widget.popup == Some(HasPopup::Dialog) && widget.name.starts_with("Zoom"))
            })
            .map(|widget| widget.rect.max.x)
            .collect()
    }

    /// Nothing the window paints or tells of reaches past its right edge.
    fn fits(window: &Window) -> bool {
        let edge = window.size().x + 0.5;
        window.drawn().iter().all(|drawn| drawn.rect.max.x <= edge)
            && window
                .widgets()
                .iter()
                .all(|widget| widget.rect.max.x <= edge)
    }

    /// The ring the keyboard gives a box: the shapes painted round it, no
    /// more than six points out.
    fn ring_round(window: &Window, rect: Rect) -> Rect {
        window
            .drawn()
            .into_iter()
            .filter(|drawn| drawn.text.is_none())
            .map(|drawn| drawn.rect)
            .filter(|drawn| drawn.contains_rect(rect) && rect.expand(6.0).contains_rect(*drawn))
            .fold(rect, Rect::union)
    }

    /// "at 1240/760/600 px the strip's button is the last thing in the
    /// status bar, and the bar is the bar it was": named "Protokoll", the
    /// bar 30 high, the button 14 from the window's edge, 24 high with air
    /// above and below, no wider than the 90 the bar's thresholds were
    /// moved by less its margin; the facts ending a margin before it,
    /// nothing past the edge; and the ring the keyboard gives it wholly on
    /// screen.
    #[test]
    fn the_strip_s_button_is_the_last_thing_in_the_status_bar() {
        let mut window = Window::open(crate::mock::address::Address::PLAIN);
        for width in [1240.0, 760.0, 600.0] {
            window.resize(width, 760.0);
            let bars = bar(&window);
            let it = strip(&window).unwrap_or_else(|| panic!("{width}: the strip's button"));
            assert!(
                window.texts().iter().any(|text| text == "Protokoll"),
                "{width}"
            );
            assert!((bars.height() - 30.0).abs() < 0.01, "{width}: {bars:?}");
            assert!(
                (it.max.x - (width - 14.0)).abs() <= CLOSE,
                "{width}: {it:?}"
            );
            assert!((it.height() - 24.0).abs() <= CLOSE, "{width}: {it:?}");
            assert!(
                it.min.y > bars.min.y + 1.0 && it.max.y < bars.max.y,
                "{width}"
            );
            assert!(it.width() + 8.0 <= 90.0, "{width}: {it:?}");
            let facts = facts(&window);
            assert!(facts.len() >= 2, "{width}: {facts:?}");
            for right in facts {
                assert!(right <= it.min.x - 8.0 + 0.5, "{width}: {right}");
            }
            assert!(fits(&window), "{width}");
            for _ in 0..8 {
                if window.focused().is_some_and(|on| on.name == STRIP) {
                    break;
                }
                window.key_with(Modifiers::SHIFT, Key::Tab);
            }
            assert!(
                window.focused().is_some_and(|on| on.name == STRIP),
                "{width}"
            );
            let ring = ring_round(&window, it);
            assert!(ring.width() > it.width(), "{width}: no ring round {it:?}");
            assert!(
                ring.max.y <= 760.0 && ring.max.x <= width,
                "{width}: {ring:?}"
            );
            window.key(Key::Escape);
        }
    }

    /// "at 1240/760 px a zoomed window has both buttons in the status bar,
    /// on one line": at 125 %, the bar 30 high, the two at one height and
    /// as high, the zoom's half a margin before the strip's and the strip's
    /// at the bar's end; the facts ending a margin before the zoom's,
    /// nothing past the edge; and with the zoom put back by its field's
    /// "100 %", the strip's button where it was in a bar of 30.
    #[test]
    fn a_zoomed_window_has_both_buttons_in_the_status_bar_on_one_line() {
        for width in [1240.0, 760.0] {
            let mut window = Opening::default().zoom(1.25).size(width, 760.0).open();
            let bars = bar(&window);
            let first = zoom(&window).unwrap_or_else(|| panic!("{width}: the zoom's button"));
            let second = strip(&window).unwrap_or_else(|| panic!("{width}: the strip's button"));
            assert!((bars.height() - 30.0).abs() < 0.01, "{width}");
            assert!((first.min.y - second.min.y).abs() <= CLOSE, "{width}");
            assert!((first.height() - second.height()).abs() <= CLOSE, "{width}");
            assert!((second.min.x - first.max.x - 8.0).abs() <= CLOSE, "{width}");
            assert!((second.max.x - (width - 14.0)).abs() <= CLOSE, "{width}");
            let facts = facts(&window);
            assert!(facts.len() >= 2, "{width}: {facts:?}");
            for right in facts {
                assert!(right <= first.min.x - 16.0 + 0.5, "{width}: {right}");
            }
            assert!(fits(&window), "{width}");
            window.press_at(first.center());
            window.press(Role::Button, "Zoom auf 100 % zurücksetzen (Strg+0)");
            window.run(2);
            assert_eq!(zoom(&window), None, "{width}");
            assert_eq!(strip(&window), Some(second), "{width}");
            assert!((bar(&window).height() - 30.0).abs() < 0.01, "{width}");
        }
    }

    /// "at 380 px, which is 760 at 200 %, the strip is not offered and the
    /// zoom has the bar's end": no strip's button, the zoom's 14 from the
    /// window's edge, Ctrl+J opening nothing, nothing past the edge.
    #[test]
    fn at_380_the_strip_is_not_offered_and_the_zoom_has_the_bar_s_end() {
        let mut window = Opening::default().zoom(2.0).size(380.0, 760.0).open();
        let it = zoom(&window).unwrap_or_else(|| panic!("the zoom's button"));
        assert_eq!(strip(&window), None);
        assert!((it.max.x - (380.0 - 14.0)).abs() <= CLOSE, "{it:?}");
        window.ctrl(Key::J);
        assert!(window.try_find(Role::Region, "Protokollleiste").is_none());
        assert!(!window.state.strip.open(window.state.route.page()));
        assert!(fits(&window));
    }

    /// The bar's thresholds: the safeguards, the running time,
    /// the cycles and the sampling rate from 400, 480, 640 and 760 of the
    /// bar's content; 90 later while the strip's button takes room beside
    /// them, 110 while the zoom's does, 200 with both - each fact there at
    /// its threshold and not a point under it.
    #[test]
    fn the_facts_give_way_at_the_bar_s_thresholds() {
        for (stripped, zoomed, least) in [
            (false, false, [400.0, 480.0, 640.0, 760.0]),
            (true, false, [490.0, 570.0, 730.0, 850.0]),
            (false, true, [510.0, 590.0, 750.0, 870.0]),
            (true, true, [600.0, 680.0, 840.0, 960.0]),
        ] {
            for (at, threshold) in least.iter().enumerate() {
                let there = shown(*threshold, stripped, zoomed);
                let under = shown(threshold - 1.0, stripped, zoomed);
                assert!(there[at], "{stripped} {zoomed}: fact {at} at {threshold}");
                assert!(
                    !under[at],
                    "{stripped} {zoomed}: fact {at} under {threshold}"
                );
            }
            assert_eq!(shown(399.0, stripped, zoomed), [false; 4]);
            assert_eq!(shown(2000.0, stripped, zoomed), [true; 4]);
        }
    }
}
