// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The page "Ausgänge" pressed through: what
//! the page does when it is pressed, and above all what it does when it may
//! not - and its landmarks with an output.
//!
//! Each case runs on the tests' window (`testing.rs`) against the made-up
//! service, with what the fixtures build put where the bridge would have
//! delivered it: a configuration of its own over `a_config`
//! (`on_the_page::stored`), the machine's outputs replaced by the case's,
//! the frame's reasons, the status's lists, the description's
//! chips and the session's rights written by the case. [`Desk`] stores
//! what it is sent: it gives
//! the configuration it has stored, stores a `config.put` on top of it and
//! hands the new one to the window as the bridge would, refuses as the
//! case says, and keeps every question it was put.
//!
//! A row is reached by its line, the button as wide as the card that is
//! named by what the line shows, its name first; what stands in a row is
//! every node between its line and the next. A control is found by the
//! role and the name a screen reader is told; the sentence behind a mark
//! is read out of the sheet the mark opens; a number is typed over in its
//! field and taken with Enter.

use egui::Key;
use egui::accesskit::Role;
use hwcockpit_config::{Config, Issue};
use hwcockpit_ipc::{ControlInfo, Right, SystemStatus};
use serde_json::{Value, json};

use crate::bridge::{Failure, FailureCode};
use crate::contents::tests::{a_config, a_profile};
use crate::curves::fixtures::a_control;
use crate::outputs::Tuned;
use crate::pages::curve_editor::on_the_page::{outputs, says, stored};
use crate::requests::Answer;
use crate::shell::route::Page;
use crate::testing::{Opening, Widget, Window, is_mark, is_sheet};
use crate::words::Speech;
use crate::words::locale::Locale;

/// The page's address.
const PAGE: &str = "rules/outputs";

/// The one output most cases are about.
const PWM: &str = "lpc/nct6798d/pwm/0";

/// The German the window speaks in these cases.
fn locale() -> Locale {
    Locale::restore(Some("de"), None, crate::testing::DISPLAY)
}

fn speech() -> Speech {
    Speech::new(locale())
}

/// The window on the page, 1240 by 2600 so that every row and the opened
/// one stand in it, with `config` laid over `a_config` where the bridge
/// would have delivered it and `controls` as the machine's outputs, none of
/// them driven yet. The questions the window asks as it opens are not the
/// page's.
fn a_page(opening: Opening, config: Value, controls: Vec<ControlInfo>) -> Window {
    let mut window = opening.page(PAGE).size(1240.0, 2600.0).open();
    stored(&mut window, a_config(config));
    outputs(&mut window, controls);
    let _ = window.asked();
    window
}

/// A profile "Standard" that assigns the output nothing.
fn a_machine() -> Value {
    json!({
        "profiles": [a_profile("standard", json!({}), "Standard")],
        "active_profile": "standard",
    })
}

/// A PWM output, the machine's one output.
fn pwm() -> Vec<ControlInfo> {
    vec![a_control(PWM, json!({}))]
}

/// The session's rights made these (`serving`'s `rights`).
fn with_rights(window: &mut Window, rights: &[Right]) {
    if let Some(connection) = window.model.connection.as_mut() {
        connection.rights = rights.to_vec();
    }
    window.run(2);
}

/// The status changed as a case puts it in place (`live.status`).
fn with_status(window: &mut Window, change: impl FnOnce(&mut SystemStatus)) {
    if let Some(status) = window.model.status.as_mut() {
        change(status);
    }
    window.run(2);
}

/// What the frame says each output gets, and why.
fn with_frame(window: &mut Window, reasons: &[(Option<f32>, &str)]) {
    window.model.controls = Some(
        reasons
            .iter()
            .map(|(duty, why)| (*duty, (*why).to_owned()))
            .collect(),
    );
    window.run(2);
}

/// The description's chips made this one alone, or none.
fn with_chip(window: &mut Window, chip: Option<Value>) {
    if let Some(info) = window.model.info.as_mut() {
        info.chips = chip
            .into_iter()
            .map(|chip| serde_json::from_value(chip).expect("a chip"))
            .collect();
    }
    window.run(2);
}

/// The line of the row of the output named so: the button as wide as the
/// card, named by what the line shows, the output's name first.
fn line(window: &Window, name: &str) -> Widget {
    lines(window)
        .into_iter()
        .find(|each| each.name == name || each.name.starts_with(&format!("{name} ")))
        .unwrap_or_else(|| panic!("no row of {name}"))
}

/// Every row's line, in the order they stand.
fn lines(window: &Window) -> Vec<Widget> {
    window
        .find_all(Role::Button)
        .into_iter()
        .filter(|each| each.expanded.is_some() && each.rect.width() > 600.0)
        .collect()
}

/// The row of the output named so opened, or closed again, by a press on
/// its line.
fn open_row(window: &mut Window, name: &str) {
    let at = line(window, name).rect.center();
    window.press_at(at);
}

/// Every node that stands in the row of the output named so: from its line
/// to the next row's, or to the foot of the window - what is drawn under
/// the line opened included.
fn within(window: &Window, name: &str) -> Vec<Widget> {
    let top = line(window, name).rect.min.y;
    let foot = window
        .find_all(Role::ContentInfo)
        .first()
        .map_or(f32::INFINITY, |bar| bar.rect.min.y);
    let end = lines(window)
        .iter()
        .map(|each| each.rect.min.y)
        .filter(|y| *y > top + 1.0)
        .fold(foot, f32::min);
    window
        .widgets()
        .into_iter()
        .filter(|each| {
            let y = each.rect.center().y;
            y >= top && y < end
        })
        .collect()
}

/// Whether a node of this role and name stands in the row.
fn in_row(window: &Window, name: &str, role: Role, said: &str) -> Option<Widget> {
    within(window, name)
        .into_iter()
        .find(|each| each.role == role && each.name == said)
}

/// What the open sheet of a mark says, its lines joined: each line is read
/// as a label and its text, said once here.
fn sheet(window: &Window) -> String {
    let spoken = window.spoken();
    let speech = window.state.speech;
    let at = spoken
        .iter()
        .position(|(_, role, name)| *role == Role::Dialog && is_sheet(&*speech, name))
        .unwrap_or_else(|| panic!("an open sheet in {spoken:#?}"));
    let depth = spoken[at].0;
    let mut lines: Vec<&str> = spoken[at + 1..]
        .iter()
        .take_while(|(each, ..)| *each > depth)
        .map(|(_, _, name)| name.as_str())
        .collect();
    lines.dedup();
    lines.join(" ")
}

/// The sentence behind the mark beside `beside` (ADR-0051): the mark nearest
/// after it on its line pressed, and its sheet read.
fn explained(window: &mut Window, beside: &Widget) -> String {
    let speech = window.state.speech;
    let mark = window
        .find_all(Role::Button)
        .into_iter()
        .filter(|each| {
            is_mark(&*speech, &each.name)
                && each.rect.min.x >= beside.rect.max.x - 1.0
                && (each.rect.center().y - beside.rect.center().y).abs()
                    < beside.rect.height().max(each.rect.height())
        })
        .min_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x))
        .unwrap_or_else(|| panic!("a mark beside {beside:?}"));
    window.press_at(mark.rect.center());
    sheet(window)
}

/// The mark beside `beside` says this sentence behind it.
fn explains(window: &mut Window, beside: &Widget, sentence: &str) {
    let said = explained(window, beside);
    assert!(said.contains(sentence), "{said:?} says not {sentence:?}");
}

/// The question over the window, by the heading it is named after: the
/// one asked after a change (`dialogs/apply.rs`), not a mark's sheet.
fn question(window: &Window) -> Option<String> {
    let speech = window.state.speech;
    window
        .widgets()
        .into_iter()
        .find(|each| {
            matches!(each.role, Role::Dialog | Role::AlertDialog) && !is_sheet(&*speech, &each.name)
        })
        .map(|each| each.name)
}

/// What is said as an alert - a refusal in the band, or under the form.
fn alerts(window: &Window) -> Vec<String> {
    window
        .find_all(Role::Alert)
        .into_iter()
        .map(|each| each.name)
        .collect()
}

/// A number typed over in the field of this name and taken with Enter
/// (`page.commit`); an empty one cleared.
fn commit(window: &mut Window, field: &str, typed: &str) {
    window.press(Role::SpinButton, field);
    window.ctrl(Key::A);
    if typed.is_empty() {
        window.key(Key::Backspace);
    } else {
        window.type_text(typed);
    }
    window.key(Key::Enter);
    window.run(1);
}

/// A name chosen in the list of the select of this name.
fn pick(window: &mut Window, select: &str, name: &str) {
    window.press(Role::ComboBox, select);
    window.press(Role::ListBoxOption, name);
}

/// The methods of the questions the window put since it was last asked.
fn methods(window: &mut Window) -> Vec<&'static str> {
    window
        .asked()
        .into_iter()
        .map(|request| request.method)
        .collect()
}

/// A calibration of the fan that measured these.
fn calibration(start: u32, stop: u32) -> Value {
    json!({
        "start": start, "stop": stop, "rpm_min": 500, "rpm_max": 1500,
        "table": [[20, 500], [60, 1000], [100, 1500]],
    })
}

/// A graph from 20 % at 30 °C to 100 % at 80 °C on `sensor`.
fn a_graph(id: &str, profile: &str, name: &str, sensor: &str) -> Value {
    json!({
        "id": id, "profile": profile, "name": name, "type": "graph", "sensor": sensor,
        "points": [[30, 20], [80, 100]],
    })
}

/// How a `config.put` is refused, by what is stored and what was sent;
/// nothing where it is stored.
type Refusal = Box<dyn FnMut(&Config, &Value) -> Option<Failure>>;

/// The made-up service of a case, standing in for the bridge: it gives the
/// configuration it has stored, stores what a `config.put` sends on top of it -
/// one revision on - and hands that to the window as the bridge would,
/// refused where `refuse` says; it answers the other questions with nothing;
/// and it keeps every question it was put, with what was sent.
struct Desk {
    stored: Config,
    calls: Vec<(&'static str, Value)>,
    refuse: Refusal,
}

impl Desk {
    /// The service of the configuration the window was given.
    fn of(window: &Window) -> Self {
        let stored = window
            .model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.stored.as_ref())
            .map(|stored| stored.0.config.clone())
            .expect("a stored configuration");
        Self {
            stored,
            calls: Vec::new(),
            refuse: Box::new(|_, _| None),
        }
    }

    fn refusing(self, refuse: impl FnMut(&Config, &Value) -> Option<Failure> + 'static) -> Self {
        Self {
            refuse: Box::new(refuse),
            ..self
        }
    }

    /// What every `config.put` sent, oldest first.
    fn puts(&self) -> Vec<&Value> {
        self.calls
            .iter()
            .filter(|(method, _)| *method == "config.put")
            .map(|(_, params)| params)
            .collect()
    }

    /// What the output was stored with by the last `config.put`.
    fn sent(&self) -> Value {
        self.puts()
            .last()
            .map(|put| put["config"]["controls"][PWM].clone())
            .expect("a config.put")
    }

    /// Every question the window put answered, a frame after each, until
    /// it asks nothing more.
    fn serve(&mut self, window: &mut Window) {
        for _ in 0..8 {
            let asked = window.asked();
            if asked.is_empty() {
                break;
            }
            for request in asked {
                self.calls.push((request.method, request.params.clone()));
                let answer: Answer = match request.method {
                    "config.get" => Ok(json!({
                        "revision": self.stored.revision,
                        "config": self.stored,
                    })),
                    "config.put" => {
                        if let Some(failure) = (self.refuse)(&self.stored, &request.params) {
                            Err(failure)
                        } else {
                            let mut config: Config =
                                serde_json::from_value(request.params["config"].clone())
                                    .expect("a configuration");
                            config.revision = self.stored.revision + 1;
                            self.stored = config.clone();
                            stored(window, config);
                            Ok(json!({ "revision": self.stored.revision }))
                        }
                    }
                    _ => Ok(Value::Null),
                };
                window.answer(request.reply, &answer);
            }
        }
        window.run(2);
    }
}

/// "the page "Ausgänge" assigns nothing (ADR-0193)".
mod assigns_nothing {
    use super::*;

    /// A curve "CPU" in each of two profiles; "Leise" runs
    /// and its output follows its "CPU", "Leistung" does not run and holds
    /// the output on its own.
    fn two_profiles() -> Value {
        json!({
            "curves": [
                a_graph("cpu", "leise", "CPU", "cpu/0/temp/package"),
                a_graph("cpu-leistung", "leistung", "CPU", "cpu/0/temp/package"),
            ],
            "profiles": [
                a_profile("leise", json!({ PWM: { "mode": "curve", "curve": "cpu" } }), "Leise"),
                a_profile(
                    "leistung",
                    json!({ PWM: { "mode": "curve", "curve": "cpu-leistung" } }),
                    "Leistung",
                ),
            ],
            "active_profile": "leise",
        })
    }

    /// "says what the output follows in the running profile, and leads to
    /// that curve": the running profile's tab, and its curve on the
    /// workbench - not the curve of the same name in "Leistung".
    #[test]
    fn says_what_the_output_follows_in_the_running_profile_and_leads_to_that_curve() {
        let speech = speech();
        let mut window = a_page(Opening::default(), two_profiles(), pwm());
        open_row(&mut window, PWM);

        let (before, after) = speech.follows_in_running(Some("Leise"));
        let follows = format!("{before}CPU{after}");
        assert_eq!(follows, "folgt Kurve „CPU“ im laufenden Profil „Leise“");
        assert!(says(&window, &follows));
        let link = in_row(&window, PWM, Role::Link, "CPU").expect("the curve as a way there");
        window.press_at(link.rect.center());
        window.run(3);

        assert_eq!(window.state.route.page(), Page::Curves);
        let curve = window
            .state
            .curve_editor
            .curves
            .curve()
            .expect("a curve on the workbench");
        assert_eq!((curve.id(), curve.profile()), ("cpu", "leise"));
    }

    /// "draws the running profile's curves alone in the picture": one
    /// graph in the middle lane, the running profile's.
    #[test]
    fn draws_the_running_profile_s_curves_alone_in_the_picture() {
        let speech = speech();
        let mut window = a_page(Opening::default(), two_profiles(), pwm());
        open_row(&mut window, PWM);

        let spoken = window.spoken();
        let named = |name: &str| {
            spoken
                .iter()
                .position(|(_, role, each)| *role == Role::Label && each == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        let (from, to) = (named(speech.flow()), named(speech.control_rows()));
        let graphs: Vec<&String> = spoken[from..to]
            .iter()
            .filter(|(_, role, name)| *role == Role::Label && name.starts_with("Graph"))
            .map(|(_, _, name)| name)
            .collect();
        assert_eq!(graphs.len(), 1, "{graphs:?}");
    }

    /// "says BIOS for an output its profile gives no curve, with the way to
    /// give it one".
    #[test]
    fn says_bios_for_an_output_its_profile_gives_no_curve_with_the_way_to_give_it_one() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        open_row(&mut window, PWM);

        assert!(says(
            &window,
            &speech.board_in_running(PWM, Some("Standard"))
        ));
        let assign = in_row(&window, PWM, Role::Link, speech.assign_on_curves())
            .expect("the way to give it a curve");
        window.press_at(assign.rect.center());
        assert_eq!(window.state.route.page(), Page::Curves);
    }

    /// "draws nothing as refused that is not there, and keeps the bench
    /// without the right": the line is words and a link, whatever the
    /// session may do; the bench beside it is what the right locks.
    #[test]
    fn draws_nothing_as_refused_that_is_not_there_and_keeps_the_bench_without_the_right() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        with_rights(&mut window, &[Right::Read]);
        open_row(&mut window, PWM);

        assert!(says(
            &window,
            &speech.board_in_running(PWM, Some("Standard"))
        ));
        let calibrate =
            in_row(&window, PWM, Role::Button, speech.calibrate()).expect("Kalibrieren in the row");
        assert!(calibrate.disabled);
    }

    /// "says in the picture what holds an output whose line is dashed".
    #[test]
    fn says_in_the_picture_what_holds_an_output_whose_line_is_dashed() {
        let speech = speech();
        let mut window = a_page(Opening::default(), two_profiles(), pwm());
        with_frame(&mut window, &[(Some(100.0), "emergency")]);

        assert!(says(
            &window,
            &speech.flow_now(&speech.reason("emergency", Some(100.0), PWM))
        ));
    }
}

/// "handing everything to the BIOS (ADR-0037)".
mod handing_over {
    use super::*;

    /// "hands everything over at once, with no question" (ADR-0244): one
    /// press, the call sent, nothing over the page.
    #[test]
    fn hands_everything_over_at_once_with_no_question() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        window.press(Role::Button, speech.release_all());

        assert!(!window.state.focus.covered(), "no question first");
        assert_eq!(methods(&mut window), ["controls.release_all"]);
    }

    /// "says it with a receipt that carries the way back, which takes
    /// everything back" (ADR-0244): the receipt over the page, its "Regelung
    /// wieder aufnehmen" read inside it, pressed - the receipt gone and the
    /// outputs asked back.
    #[test]
    fn says_it_with_a_receipt_that_carries_the_way_back() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        window.press(Role::Button, speech.release_all());
        let asked = window.asked();
        assert_eq!(asked.len(), 1);
        window.answer(asked[0].reply, &Ok(json!({ "released": true })));

        let receipt = window
            .widgets()
            .into_iter()
            .find(|widget| {
                widget.role == Role::Status && widget.name.starts_with(speech.released_all())
            })
            .unwrap_or_else(|| panic!("the receipt"));
        let way_back = window.find(Role::Button, speech.resume_all());
        assert!(receipt.rect.contains_rect(way_back.rect));
        window.press(Role::Button, speech.resume_all());
        assert_eq!(methods(&mut window), ["controls.resume"]);
        assert_eq!(window.state.toasts.receipts().count(), 0);
    }

    /// "says a refusal of the hand-over, and no receipt".
    #[test]
    fn says_a_refusal_of_the_hand_over_and_no_receipt() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        window.press(Role::Button, speech.release_all());
        let asked = window.asked();
        window.answer(asked[0].reply, &Err(Failure::of(FailureCode::Unauthorized)));

        assert!(says(&window, speech.release_not_done()));
        assert!(!says(&window, speech.released_all()));
        assert!(window.try_find(Role::Button, speech.resume_all()).is_none());
    }

    /// "takes everything back without asking".
    #[test]
    fn takes_everything_back_without_asking() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        with_status(&mut window, |status| {
            status.regulating = false;
            status.holding = Some("released".to_owned());
        });
        window.press(Role::Button, speech.resume_all());

        assert_eq!(methods(&mut window), ["controls.resume"]);
        assert!(!window.state.focus.covered(), "no question first");
    }

    /// "draws no switch where the machine has no output to hand over
    /// (%s)": as on the overview and the service's page
    /// (`nothing_to_control`).
    #[test]
    fn draws_no_switch_where_the_machine_has_no_output_to_hand_over() {
        let speech = speech();
        for holding in ["no_control", "no_writable_control"] {
            let mut window = a_page(Opening::default(), a_machine(), pwm());
            with_status(&mut window, |status| {
                status.regulating = false;
                status.holding = Some(holding.to_owned());
            });

            let said: Vec<String> = window
                .find_all(Role::Button)
                .into_iter()
                .map(|button| button.name)
                .collect();
            assert!(
                !said.iter().any(|each| each == speech.release_all()),
                "{holding}"
            );
            assert!(
                !said.iter().any(|each| each == speech.resume_all()),
                "{holding}"
            );
            assert!(!says(&window, speech.release_all_why()), "{holding}");
        }
    }

    /// "says why there is no output by whether a chip was found (chip:
    /// %s)": "Ohne einen erkannten Chip …" stood until 2026-10-23 also where
    /// the service had found a chip and read it.
    #[test]
    fn says_why_there_is_no_output_by_whether_a_chip_was_found() {
        let speech = speech();
        for (chip, why) in [
            (true, "Der Chip auf dem Mainboard liefert nur Messwerte."),
            (
                false,
                "Ohne einen erkannten Chip gibt es nichts zuzuordnen.",
            ),
        ] {
            let mut window = a_page(Opening::default(), a_machine(), Vec::new());
            with_chip(
                &mut window,
                chip.then(|| {
                    json!({
                        "model": "NCT6798D", "prefix": "lpc/nct6798d", "writable": false,
                        "trust": "read-verified", "writing": "never",
                    })
                }),
            );
            with_status(&mut window, |status| {
                status.regulating = false;
                status.holding = Some("no_control".to_owned());
            });

            assert!(says(&window, speech.no_controls(chip)), "{chip}");
            assert!(speech.no_controls(chip).contains(why), "{chip}");
            assert!(!says(&window, speech.no_controls(!chip)), "{chip}");
        }
    }
}

/// "an output's name and role on its card".
mod naming {
    use super::*;
    use crate::mock::address::{Address, RightsWord};
    use hwcockpit_config::FanRole;

    /// "does not offer the pump role, which only the setup gives".
    #[test]
    fn does_not_offer_the_pump_role_which_only_the_setup_gives() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        open_row(&mut window, PWM);
        window.press(Role::Button, speech.control_identity());
        window.press(Role::ComboBox, speech.role_label());

        let roles: Vec<String> = window
            .find_all(Role::ListBoxOption)
            .into_iter()
            .map(|option| option.name)
            .collect();
        assert_eq!(
            roles,
            [
                speech.role_none(),
                speech.role_name("cpu"),
                speech.role_name("case"),
                speech.role_name("radiator"),
            ]
        );
    }

    /// "is locked without the right to operate, and says why": the
    /// sentence behind the mark beside the button.
    #[test]
    fn is_locked_without_the_right_to_operate_and_says_why() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), pwm());
        with_rights(&mut window, &[Right::Read]);
        open_row(&mut window, PWM);

        let button = window.find(Role::Button, speech.control_identity());
        assert!(button.disabled);
        window.press_at(button.rect.center());
        assert_eq!(window.find_all(Role::TextInput), Vec::<Widget>::new());
        explains(&mut window, &button, speech.needs_operate_identity());
    }

    /// The made-up machine's processor fan, "CPU-Lüfter": the role "CPU",
    /// and nobody decided whether it may stand still (`mock/config.rs`).
    const PROCESSOR: &str = "lpc/nct6779d/control/0";

    /// What the configuration the window holds says of one output.
    fn entry_of(window: &Window, control: &str) -> hwcockpit_config::ControlConfig {
        window
            .model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.stored.as_ref())
            .and_then(|stored| stored.0.config.controls.get(control).cloned())
            .unwrap_or_else(|| panic!("an entry for {control}"))
    }

    /// Whether the hint stands under the role, painted and said as it
    /// appears.
    fn hinted(window: &Window, speech: &Speech) -> bool {
        let said = window
            .find_all(Role::Status)
            .iter()
            .any(|status| status.name == speech.role_cpu_keeps_turning());
        let painted = says(window, speech.role_cpu_keeps_turning());
        assert_eq!(said, painted, "said as it is painted");
        painted
    }

    /// The role "CPU" taken off the made-up machine's processor fan through
    /// the form, on the made-up service at these rights, which judges a
    /// `config.put` as the service does (`hwcockpit_config::takes_a_floor_away`
    /// in `mock/service.rs`): the hint under the role only while another is
    /// chosen; stored at once, no errand, no refusal, the form closed; the
    /// entry with the new role and "may not stand still".
    fn processor_role_taken_off(address: Address) {
        let speech = speech();
        let mut window = Opening::default()
            .address(address)
            .page(PAGE)
            .size(1240.0, 2600.0)
            .open();
        let _ = window.answer_from_mock();
        assert_eq!(entry_of(&window, PROCESSOR).zero_rpm_allowed, None);
        open_row(&mut window, "CPU-Lüfter");
        window.press(Role::Button, speech.control_identity());
        assert!(!hinted(&window, &speech), "not while it is a processor fan");
        pick(&mut window, speech.role_label(), speech.role_name("case"));
        assert!(hinted(&window, &speech));
        pick(&mut window, speech.role_label(), speech.role_name("cpu"));
        assert!(!hinted(&window, &speech), "gone with the role chosen back");
        pick(&mut window, speech.role_label(), speech.role_none());
        assert!(hinted(&window, &speech), "no role takes it off as well");
        pick(&mut window, speech.role_label(), speech.role_name("case"));

        window.press(Role::Button, speech.control_identity_save());
        let answered = window.answer_from_mock();
        assert!(
            answered.iter().any(|each| each == "config.put"),
            "{answered:?}"
        );
        assert!(
            answered.iter().all(|each| !each.starts_with("Floor")),
            "no command line: {answered:?}"
        );
        assert_eq!(alerts(&window), Vec::<String>::new());
        assert_eq!(window.find_all(Role::TextInput), Vec::<Widget>::new());
        let entry = entry_of(&window, PROCESSOR);
        assert_eq!(entry.role, Some(FanRole::Case));
        assert_eq!(entry.zero_rpm_allowed, Some(false));
    }

    /// ADR-0271: a session that may only operate takes the role "CPU" off an
    /// output nobody decided about, with no prompt and no refusal - the window
    /// writes "may not stand still" beside the new role, which takes no floor
    /// away.
    #[test]
    fn takes_the_processor_s_role_off_without_manage_and_keeps_the_fan_turning() {
        processor_role_taken_off(Address::PLAIN);
    }

    /// ADR-0271: a session that may manage gets the same, not the undecided
    /// standstill.
    #[test]
    fn with_manage_the_processor_s_role_is_taken_off_the_same() {
        processor_role_taken_off(Address {
            rights: RightsWord::Manage,
            ..Address::PLAIN
        });
    }

    /// ADR-0271: an output allowed or forbidden to stand still keeps that when
    /// the role "CPU" is taken off, and one with another role keeps its
    /// undecided standstill - and the form says nothing of a fan that keeps
    /// turning.
    #[test]
    fn keeps_a_decided_standstill_and_says_nothing_of_one() {
        let speech = speech();
        for (entry, kept) in [
            (
                json!({ "role": "cpu", "zero_rpm_allowed": true }),
                json!(true),
            ),
            (
                json!({ "role": "cpu", "zero_rpm_allowed": false }),
                json!(false),
            ),
            (json!({ "role": "case" }), Value::Null),
        ] {
            let mut window = a_page(
                Opening::default(),
                json!({
                    "revision": 4,
                    "controls": { PWM: entry },
                    "profiles": [a_profile("standard", json!({}), "Standard")],
                    "active_profile": "standard",
                }),
                pwm(),
            );
            open_row(&mut window, PWM);
            let mut desk = Desk::of(&window);
            window.press(Role::Button, speech.control_identity());
            pick(
                &mut window,
                speech.role_label(),
                speech.role_name("radiator"),
            );
            assert!(!hinted(&window, &speech), "{entry}");
            window.press(Role::Button, speech.control_identity_save());
            desk.serve(&mut window);

            let sent = desk.sent();
            assert_eq!(sent["role"], "radiator", "{entry}");
            assert_eq!(sent["zero_rpm_allowed"], kept, "{entry}");
        }
    }
}

/// ADR-0263: a minimum, or the stop threshold of a measurement taken over, that
/// lowers the floor an output is held at (ADR-0251).
mod floors {
    use super::*;
    use crate::requests::{Errand, Reply};
    use hwcockpit_config::FloorChange;

    /// The page with the output stored as `entry` and its row open, for a
    /// session with these rights; nothing follows a curve, so that a change
    /// is said by a receipt.
    fn held(entry: &Value, rights: &[Right]) -> Window {
        let mut window = a_page(
            Opening::default(),
            json!({
                "revision": 4,
                "controls": { PWM: entry },
                "profiles": [a_profile("standard", json!({}), "Standard")],
                "active_profile": "standard",
            }),
            pwm(),
        );
        with_rights(&mut window, rights);
        open_row(&mut window, PWM);
        let _ = (window.errands(), window.asked());
        window
    }

    const OPERATE: [Right; 2] = [Right::Read, Right::Operate];

    /// Without the right to manage, a pump's minimum typed lower is the
    /// command line's `floor <output> minimum <percent>` run elevated - one
    /// errand, nothing asked of the service here; a declined prompt leaves
    /// the field as stored and says so; given, it is done, and nothing more
    /// is stored here.
    #[test]
    fn without_manage_a_pump_s_minimum_lowered_is_the_command_line_s() {
        let speech = speech();
        let pump = json!({ "role": "pump", "params": { "minimum": 70 } });
        let mut window = held(&pump, &OPERATE);

        commit(&mut window, speech.control_minimum(), "60");
        let errands = window.errands();
        let [(errand, reply)] = errands.as_slice() else {
            panic!("one errand: {errands:?}");
        };
        assert_eq!(
            *errand,
            Errand::Floor {
                control: PWM.to_owned(),
                change: FloorChange::Minimum(60.0),
            }
        );
        assert!(matches!(reply, Reply::FloorTuned(_)), "{reply:?}");
        assert_eq!(methods(&mut window), Vec::<&str>::new());

        window.answer(*reply, &Err(Failure::of(FailureCode::Declined)));
        window.run(2);
        assert_eq!(alerts(&window), [speech.floor_refusal("declined", "")]);
        assert_eq!(
            window
                .find(Role::SpinButton, speech.control_minimum())
                .value
                .as_deref(),
            Some("70"),
            "as stored"
        );

        commit(&mut window, speech.control_minimum(), "60");
        let [(_, reply)] = window.errands()[..] else {
            panic!("one errand");
        };
        window.answer(reply, &Ok(Value::Null));
        window.run(2);
        assert_eq!(alerts(&window), Vec::<String>::new());
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }

    /// A minimum raised, or one lowered on an output nothing holds, stays a
    /// change stored here, as ever (ADR-0251).
    #[test]
    fn a_floor_raised_or_one_not_held_is_stored_here() {
        let speech = speech();
        let pump = json!({ "role": "pump", "params": { "minimum": 70 } });
        let mut window = held(&pump, &OPERATE);
        commit(&mut window, speech.control_minimum(), "80");
        assert_eq!(window.errands(), Vec::new());
        assert_eq!(methods(&mut window), ["config.get"]);

        let free = json!({ "params": { "minimum": 70 } });
        let mut window = held(&free, &OPERATE);
        commit(&mut window, speech.control_minimum(), "20");
        assert_eq!(window.errands(), Vec::new());
        assert_eq!(methods(&mut window), ["config.get"]);
    }

    /// ADR-0263: a session with the right to manage stores a pump's minimum
    /// lowered itself, with no errand.
    #[test]
    fn with_manage_a_pump_s_minimum_lowered_is_stored_here() {
        let speech = speech();
        let pump = json!({ "role": "pump", "params": { "minimum": 70 } });
        let mut window = held(&pump, &[Right::Read, Right::Operate, Right::Manage]);
        commit(&mut window, speech.control_minimum(), "60");
        assert_eq!(window.errands(), Vec::new());
        assert_eq!(methods(&mut window), ["config.get"]);
    }

    /// A measurement taken over whose stop threshold lowers the floor of a
    /// processor fan nobody allowed to stand (ADR-0225): the stop through the
    /// command line run elevated, then the start stored here as every change,
    /// and "Zurücknehmen" would put back what stood before the command line -
    /// the start and the stop both.
    #[test]
    fn a_measurement_taken_over_lowers_its_stop_through_the_command_line() {
        let speech = speech();
        let processor = json!({
            "role": "cpu",
            "params": { "start": 45, "stop": 35 },
            "calibration": calibration(40, 25),
        });
        let mut window = held(&processor, &OPERATE);
        window.press(Role::Button, speech.measured_take());
        let errands = window.errands();
        let [(errand, reply)] = errands.as_slice() else {
            panic!("one errand: {errands:?}");
        };
        assert_eq!(
            *errand,
            Errand::Floor {
                control: PWM.to_owned(),
                change: FloorChange::Stop(Some(25.0)),
            }
        );
        assert_eq!(methods(&mut window), Vec::<&str>::new());
        window.answer(*reply, &Ok(Value::Null));
        let read = window.asked();
        assert_eq!(read[0].method, "config.get");
        // What the command line stored, read: the stop already lowered.
        let mut document = serde_json::to_value(a_config(json!({
            "revision": 5,
            "controls": { PWM: {
                "role": "cpu",
                "params": { "start": 45, "stop": 25 },
                "calibration": calibration(40, 25),
            } },
            "profiles": [a_profile("standard", json!({}), "Standard")],
            "active_profile": "standard",
        })))
        .expect("a document");
        document["revision"] = json!(5);
        window.answer(
            read[0].reply,
            &Ok(json!({ "revision": 5, "config": document })),
        );
        let put = window.asked();
        assert_eq!(put[0].method, "config.put");
        assert_eq!(put[0].params["base_revision"], 5);
        let params = &put[0].params["config"]["controls"][PWM]["params"];
        assert_eq!(params["start"], 40.0);
        assert_eq!(params["stop"], 25.0);
        let control = std::mem::take(&mut window.state.control);
        let back = control.writing_before();
        assert_eq!(
            back,
            vec![
                crate::outputs::ParamPatch {
                    key: crate::outputs::Tunable::Start,
                    value: Some(45.0),
                },
                crate::outputs::ParamPatch {
                    key: crate::outputs::Tunable::Stop,
                    value: Some(35.0),
                },
            ]
        );
    }
}

/// "an output's behaviour on its card (ADR-0108)".
mod behaviour {
    use super::*;

    /// `tuning`: the output stored with `entry`, followed by the running
    /// profile's curve, so that a change is heard; revision 7.
    fn tuning(entry: &Value) -> Value {
        json!({
            "revision": 7,
            "controls": { PWM: entry },
            "profiles": [a_profile("standard", json!({ PWM: { "mode": "curve", "curve": "c" } }), "Standard")],
            "active_profile": "standard",
        })
    }

    /// "locks the take-over without the right to operate, and stores
    /// nothing".
    #[test]
    fn locks_the_take_over_without_the_right_to_operate_and_stores_nothing() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            tuning(&json!({ "calibration": calibration(31, 22) })),
            pwm(),
        );
        with_rights(&mut window, &[Right::Read]);
        open_row(&mut window, PWM);

        let button = window.find(Role::Button, speech.measured_take());
        assert!(button.disabled);
        window.press_at(button.rect.center());
        window.run(2);
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }

    /// "writes nothing for a field somebody only passed through": 3 % a
    /// second is 33.3 s on screen; committing what stands is no change,
    /// and the stored 3 must not become 100 / 33.3.
    #[test]
    fn writes_nothing_for_a_field_somebody_only_passed_through() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            tuning(&json!({ "params": { "step_up": 3 } })),
            pwm(),
        );
        open_row(&mut window, PWM);
        let field = format!("{} {}", speech.control_rise(), speech.ramp_in());

        assert_eq!(
            window.find(Role::SpinButton, &field).value.as_deref(),
            Some("33.3")
        );
        commit(&mut window, &field, "33.3");
        window.run(2);
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }

    /// "is locked without the right to operate, says why, and stores
    /// nothing": pressed anyway, the guard that matters is the page's.
    #[test]
    fn is_locked_without_the_right_to_operate_says_why_and_stores_nothing() {
        let speech = speech();
        let mut window = a_page(Opening::default(), tuning(&json!({})), pwm());
        with_rights(&mut window, &[Right::Read]);
        open_row(&mut window, PWM);

        assert!(window.find(Role::ComboBox, speech.control_fall()).disabled);
        assert!(
            window
                .find(Role::SpinButton, speech.control_minimum())
                .disabled
        );
        window.press(Role::ComboBox, speech.control_fall());
        assert!(
            window
                .try_find(Role::ListBoxOption, speech.ramp_limited())
                .is_none()
        );
        assert_eq!(methods(&mut window), Vec::<&str>::new());

        let heading = window.find(Role::Label, &speech.control_behaviour().to_uppercase());
        explains(&mut window, &heading, speech.needs_operate_behaviour());
    }

    /// "shows the default hold time where the file sets none, and stores a
    /// typed one" (ADR-0205): absent is the default of 30 s, shown and not
    /// written.
    #[test]
    fn shows_the_default_hold_time_where_the_file_sets_none_and_stores_a_typed_one() {
        let speech = speech();
        let mut window = a_page(Opening::default(), tuning(&json!({})), pwm());
        let mut desk = Desk::of(&window);
        open_row(&mut window, PWM);

        let field = window.find(Role::SpinButton, speech.control_hold());
        assert_eq!(field.value.as_deref(), Some(""));
        assert_eq!(field.range, (Some(0.0), Some(300.0)));
        // The placeholder, the default's figure, read right after the
        // field.
        let spoken = window.spoken();
        let at = spoken
            .iter()
            .position(|(_, role, name)| *role == Role::SpinButton && name == speech.control_hold())
            .expect("the field");
        let after = spoken[at + 1..]
            .iter()
            .find(|(_, role, _)| *role == Role::Label)
            .map(|(_, _, name)| name.as_str());
        assert_eq!(after, Some("30"));
        assert!(says(&window, &speech.hold_default(30.0)));

        commit(&mut window, speech.control_hold(), "10");
        desk.serve(&mut window);
        assert_eq!(desk.puts()[0]["base_revision"], 7);
        assert_eq!(desk.sent()["params"]["hold_s"], 10.0);
        assert_eq!(
            question(&window),
            Some(speech.tuned_heading(PWM, &Tuned::Hold(Some(10.0))))
        );
    }

    /// "takes a cleared hold time back to the default, and bounds a typed
    /// one": above what the service accepts is lowered to it.
    #[test]
    fn takes_a_cleared_hold_time_back_to_the_default_and_bounds_a_typed_one() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            tuning(&json!({ "params": { "hold_s": 45 } })),
            pwm(),
        );
        let mut desk = Desk::of(&window);
        open_row(&mut window, PWM);

        assert_eq!(
            window
                .find(Role::SpinButton, speech.control_hold())
                .value
                .as_deref(),
            Some("45")
        );
        assert!(!says(&window, &speech.hold_default(30.0)));

        commit(&mut window, speech.control_hold(), "");
        desk.serve(&mut window);
        assert_eq!(desk.puts().len(), 1);
        assert!(
            desk.sent()["params"].get("hold_s").is_none(),
            "{}",
            desk.sent()
        );
        assert_eq!(
            question(&window),
            Some(speech.tuned_heading(PWM, &Tuned::Hold(None)))
        );
        window.press(Role::Button, speech.keep());

        commit(&mut window, speech.control_hold(), "900");
        desk.serve(&mut window);
        assert_eq!(desk.puts().len(), 2);
        assert_eq!(desk.sent()["params"]["hold_s"], 300.0);
    }

    /// "writes no hold time for a field left as it stood": nought is
    /// stored and shown as such, not as the default.
    #[test]
    fn writes_no_hold_time_for_a_field_left_as_it_stood() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            tuning(&json!({ "params": { "hold_s": 0 } })),
            pwm(),
        );
        open_row(&mut window, PWM);

        commit(&mut window, speech.control_hold(), "0");
        window.run(2);
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }

    /// "writes nothing for a hold time cleared where the default already
    /// holds".
    #[test]
    fn writes_nothing_for_a_hold_time_cleared_where_the_default_already_holds() {
        let speech = speech();
        let mut window = a_page(Opening::default(), tuning(&json!({})), pwm());
        open_row(&mut window, PWM);

        commit(&mut window, speech.control_hold(), "");
        window.run(2);
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }
}

/// "a stored configuration that carries a warning (ADR-0146)": the service
/// asks only about the warnings a change brings, so a stored curve with a
/// warning stands in nobody's way here, and a change that brings one is
/// refused in its words; the way back accepts (ADR-0147).
mod warnings {
    use super::*;

    /// A curve that turns its fan down as it gets warmer.
    fn falling() -> Value {
        json!({
            "type": "graph", "id": "falling", "name": "Fallend", "profile": "standard",
            "sensor": "lpc/nct6798d/temp/0", "points": [[30, 60], [60, 30]],
            "hysteresis": { "celsius": 2, "ignore_at_limits": false },
        })
    }

    /// A curve that asks for little where a drive gets hot; the output
    /// follows it.
    fn timid() -> Value {
        json!({
            "type": "graph", "id": "timid", "name": "Zaghaft", "profile": "standard",
            "sensor": "storage/0/temp/0", "points": [[30, 10], [70, 20]],
            "hysteresis": { "celsius": 2, "ignore_at_limits": false },
        })
    }

    /// What the service finds in the falling curve. Its English beside the
    /// code is not what the window says, and stands shorter here.
    fn falls() -> Value {
        json!({
            "path": "curves[0].points",
            "message": "the curve falls as it gets hotter: 60 %, but 30 % further up",
            "level": "warn", "code": "curve_falls",
            "params": { "cooler": 60, "hotter": 30, "unit": "percent" },
        })
    }

    /// What it finds in the timid one once nothing lifts its duty.
    fn too_low() -> Value {
        json!({
            "path": "curves[1].points",
            "message": "the curve gives 20 % where a drive needs at least 40 %",
            "level": "warn", "code": "curve_too_low_hot",
            "params": { "celsius": 70, "found": 20, "minimum": 40, "limit": "assumed", "what": "drive" },
        })
    }

    /// The minimum below which the timid curve is too timid.
    const ENOUGH: f64 = 40.0;

    /// What the made-up check finds in a document, as the service's would.
    fn found(config: &Value) -> Vec<Value> {
        let mut issues = vec![falls()];
        if config["controls"][PWM]["params"]["minimum"]
            .as_f64()
            .unwrap_or(0.0)
            < ENOUGH
        {
            issues.push(too_low());
        }
        issues
    }

    /// The configuration of `asking`: both curves, the output's minimum,
    /// and the running profile driving it with the timid curve; revision 4.
    fn asked_about(minimum: f64) -> Value {
        json!({
            "revision": 4,
            "curves": [falling(), timid()],
            "controls": { PWM: { "params": { "minimum": minimum } } },
            "profiles": [a_profile("standard", json!({ PWM: { "mode": "curve", "curve": "timid" } }), "Standard")],
            "active_profile": "standard",
        })
    }

    /// `asking`: refused with `needs_confirmation` for the warnings a
    /// document carries and the stored one does not, worded as `says`
    /// words them, and those `brings` adds; stored where they were
    /// accepted.
    fn asking(
        says: fn(Vec<Value>) -> Vec<Value>,
        brings: fn(&Value) -> Vec<Value>,
    ) -> impl FnMut(&Config, &Value) -> Option<Failure> {
        move |stored, params| {
            let standing = found(&serde_json::to_value(stored).expect("a document"));
            let sent = &params["config"];
            let mut brought: Vec<Value> = found(sent)
                .into_iter()
                .filter(|issue| !standing.contains(issue))
                .collect();
            brought.extend(brings(sent));
            (!brought.is_empty() && params.get("accept_warnings") != Some(&json!(true))).then(
                || {
                    Failure::with(
                        FailureCode::NeedsConfirmation,
                        json!({ "issues": says(brought) }),
                    )
                },
            )
        }
    }

    fn as_they_are(brought: Vec<Value>) -> Vec<Value> {
        brought
    }

    fn nothing(_: &Value) -> Vec<Value> {
        Vec::new()
    }

    /// A finding as the window says it.
    fn said(issue: Value) -> String {
        let issue: Issue = serde_json::from_value(issue).expect("an issue");
        crate::words::issues::issue_said(&issue, &locale())
    }

    /// The page with the output's row open on the service of `asking`.
    fn a_page_asking(minimum: f64) -> Window {
        let mut window = a_page(Opening::default(), asked_about(minimum), pwm());
        open_row(&mut window, PWM);
        window
    }

    /// "stores a name and a role at the first ask although a curve carries
    /// a warning": what somebody sees is an ordinary store - the new name
    /// on the row, the form closed, nothing refused and nothing asked; one
    /// ask, and it says nothing of warnings.
    #[test]
    fn stores_a_name_and_a_role_at_the_first_ask_although_a_curve_carries_a_warning() {
        let speech = speech();
        let mut window = a_page_asking(60.0);
        let mut desk = Desk::of(&window).refusing(asking(as_they_are, nothing));
        let curves = serde_json::to_value(&desk.stored.curves).expect("the curves");

        window.press(Role::Button, speech.control_identity());
        window.type_text("Heck");
        pick(&mut window, speech.role_label(), speech.role_name("case"));
        window.press(Role::Button, speech.control_identity_save());
        desk.serve(&mut window);

        assert!(line(&window, "Heck").name.starts_with("Heck "));
        assert_eq!(window.find_all(Role::TextInput), Vec::<Widget>::new());
        assert_eq!(alerts(&window), Vec::<String>::new());
        assert_eq!(question(&window), None);
        let puts = desk.puts();
        assert_eq!(puts.len(), 1);
        assert!(puts[0].get("accept_warnings").is_none());
        let entry = &puts[0]["config"]["controls"][PWM];
        assert_eq!(entry["name"], "Heck");
        assert_eq!(entry["role"], "case");
        assert_eq!(entry["params"]["minimum"], 60.0);
        // The curves went along as they were stored.
        assert_eq!(puts[0]["config"]["curves"], curves);
    }

    /// "says several warnings one after another".
    #[test]
    fn says_several_warnings_one_after_another() {
        let speech = speech();
        let mut window = a_page_asking(60.0);
        let mut desk = Desk::of(&window).refusing(asking(
            |mut brought| {
                let mut again = falls();
                again["path"] = json!("curves[2].points");
                brought.push(again);
                brought
            },
            nothing,
        ));

        commit(&mut window, speech.control_minimum(), "0");
        desk.serve(&mut window);

        assert_eq!(
            alerts(&window),
            [format!(
                "Der Dienst warnt vor dieser Änderung: {} {} Hier lässt sie sich nicht bestätigen.",
                said(too_low()),
                said(falls())
            )]
        );
        assert!(
            said(too_low())
                .contains("nur 20 % – für einen Datenträger sind dort mindestens 40 % vorgesehen.")
        );
    }

    /// "says it without a warning where the service names none by a code":
    /// an older service, with sentences in English and no code to say them
    /// by.
    #[test]
    fn says_it_without_a_warning_where_the_service_names_none_by_a_code() {
        let speech = speech();
        let mut window = a_page_asking(60.0);
        let mut desk = Desk::of(&window).refusing(asking(
            |brought| {
                brought
                    .into_iter()
                    .map(|issue| {
                        json!({ "path": issue["path"], "message": issue["message"], "level": "warn" })
                    })
                    .collect()
            },
            nothing,
        ));

        commit(&mut window, speech.control_minimum(), "0");
        desk.serve(&mut window);

        assert_eq!(
            alerts(&window),
            ["Der Dienst warnt vor dieser Änderung. Hier lässt sie sich nicht bestätigen."]
        );
    }

    /// "refuses a name that brings a warning, and says so under the form":
    /// one with a code this build does not know is said in the service's
    /// own English; asked once, what was typed stays, and the row keeps
    /// the name it had.
    #[test]
    fn refuses_a_name_that_brings_a_warning_and_says_so_under_the_form() {
        let speech = speech();
        let mut window = a_page_asking(60.0);
        let mut desk = Desk::of(&window).refusing(asking(as_they_are, |_| {
            vec![json!({
                "path": format!("controls[{PWM}].name"),
                "message": "another output carries the same name",
                "level": "warn", "code": "name_twice",
            })]
        }));

        window.press(Role::Button, speech.control_identity());
        window.type_text("Heck");
        window.press(Role::Button, speech.control_identity_save());
        desk.serve(&mut window);

        assert_eq!(
            alerts(&window),
            [
                "Der Dienst warnt vor dieser Änderung: another output carries the same name. Hier lässt sie sich nicht bestätigen."
            ]
        );
        let puts = desk.puts();
        assert_eq!(puts.len(), 1);
        assert!(puts[0].get("accept_warnings").is_none());
        let field = window.find(Role::TextInput, speech.name_label());
        assert_eq!(field.value.as_deref(), Some("Heck"));
        assert!(line(&window, PWM).name.starts_with(&format!("{PWM} ")));
    }

    /// "still says that taking back failed where the service refuses the
    /// way back": ADR-0147 changes what a take-back accepts, not what
    /// becomes of one refused for another reason.
    #[test]
    fn still_says_that_taking_back_failed_where_the_service_refuses_the_way_back() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            json!({
                "revision": 4,
                "curves": [timid()],
                "controls": { PWM: { "params": { "minimum": 20 } } },
                "profiles": [a_profile("standard", json!({ PWM: { "mode": "curve", "curve": "timid" } }), "Standard")],
                "active_profile": "standard",
            }),
            pwm(),
        );
        open_row(&mut window, PWM);
        let mut refuse = false;
        let mut desk = Desk::of(&window).refusing(move |_, _| {
            let refused = refuse.then(|| Failure::of(FailureCode::Unauthorized));
            refuse = true;
            refused
        });

        commit(&mut window, speech.control_minimum(), "60");
        desk.serve(&mut window);
        assert!(question(&window).is_some());
        window.press(Role::Button, speech.take_back());
        desk.serve(&mut window);

        assert_eq!(alerts(&window), [speech.revert_failed()]);
        assert_eq!(desk.puts().len(), 2);
    }
}

/// "the outputs as rows (ADR-0163)".
mod rows {
    use super::*;

    /// "names the board output's duty sensor as its hour, and says why a
    /// device's cooler has none": the made-up board's first three outputs
    /// with their fans and their duty sensors, and a card's cooler with
    /// neither, read only.
    #[test]
    fn names_the_board_output_s_duty_sensor_as_its_hour_and_says_why_a_device_s_cooler_has_none() {
        let speech = speech();
        let mut window = a_page(Opening::default(), a_machine(), Vec::new());
        let machine = Opening::default().open();
        let mut controls: Vec<ControlInfo> = machine
            .model
            .layout
            .as_ref()
            .map(|layout| layout.controls.iter().take(3).cloned().collect())
            .expect("the made-up board's outputs");
        controls.push(a_control(
            "gpu/nvidia/0/cooler/0",
            json!({ "name": "GPU Fan 1", "writable": false }),
        ));
        let one = controls[0].name.clone();
        outputs(&mut window, controls);

        // A board output has both hours, and no sentence about a missing
        // one: two charts, each a slider along its time axis.
        open_row(&mut window, &one);
        assert!(!says(&window, speech.control_no_duty_hour()));
        assert!(!says(&window, speech.control_no_tacho()));
        assert_eq!(window.find_all(Role::Slider).len(), 2);

        // The cooler has neither: its row says so in a word, and opened in
        // a sentence for each, with no chart.
        assert!(in_row(&window, "GPU Fan 1", Role::Button, speech.control_no_hour()).is_some());
        open_row(&mut window, "GPU Fan 1");
        assert!(says(&window, speech.control_no_duty_hour()));
        assert!(says(&window, speech.control_no_tacho()));
        assert_eq!(window.find_all(Role::Slider), Vec::<Widget>::new());
    }

    /// "marks the source of an output's curve that stands still, in its
    /// row and its opened row (ADR-0212)": one output follows a curve on
    /// the processor, one a curve on the board's input, which the status
    /// lists in `frozen`; a status without the list marks nothing.
    #[test]
    fn marks_the_source_of_an_output_s_curve_that_stands_still_in_its_row_and_its_opened_row() {
        let speech = speech();
        let (one, two) = ("lpc/nct6779d/control/0", "lpc/nct6779d/control/1");
        let page = |frozen: Vec<String>| {
            let mut window = a_page(Opening::default(), Value::Null, Vec::new());
            let id_of = |name: &str| {
                window
                    .model
                    .sensors
                    .iter()
                    .position(|sensor| sensor.name == name)
                    .unwrap_or_else(|| panic!("no {name}"))
            };
            let (cpu, board) = (id_of("CPU Package"), id_of("SYSTIN"));
            let board_id = window.model.sensors[board].id.clone();
            let cpu_id = window.model.sensors[cpu].id.clone();
            stored(
                &mut window,
                a_config(json!({
                    "curves": [
                        a_graph("cpu", "standard", "Prozessor", &cpu_id),
                        a_graph("board", "standard", "Board", &board_id),
                    ],
                    "profiles": [a_profile("standard", json!({
                        one: { "mode": "curve", "curve": "cpu" },
                        two: { "mode": "curve", "curve": "board" },
                    }), "Standard")],
                    "active_profile": "standard",
                })),
            );
            outputs(
                &mut window,
                vec![a_control(one, json!({})), a_control(two, json!({}))],
            );
            window.model.now[cpu] = Some(61.5);
            window.model.now[board] = Some(34.0);
            with_frame(&mut window, &[(Some(40.0), "curve"), (Some(35.0), "curve")]);
            let frozen = frozen
                .into_iter()
                .map(|sensor| {
                    if sensor == "SYSTIN" {
                        board_id.clone()
                    } else {
                        sensor
                    }
                })
                .collect();
            with_status(&mut window, |status| status.frozen = frozen);
            window
        };
        let mark = speech.source_still_mark();
        assert_eq!(mark, "steht still");
        assert_eq!(
            speech.source_still(),
            "steht seit 10 min, obwohl die Last schwankte"
        );

        let mut window = page(vec!["SYSTIN".to_owned()]);
        // The row: the reading keeps its place, the word stands beside it.
        let reading = speech.reading(Some(34.0), "temperature");
        assert!(line(&window, two).name.contains(&reading));
        assert!(in_row(&window, two, Role::Button, mark).is_some());
        assert!(in_row(&window, one, Role::Button, mark).is_none());
        // The opened row: the sensor's name, and the sentence after it.
        open_row(&mut window, two);
        assert!(says(
            &window,
            &format!("SYSTIN · {}", speech.source_still())
        ));
        open_row(&mut window, one);
        assert!(!says(&window, speech.source_still()));

        // A status without the list - a service before that decision.
        let mut before = page(Vec::new());
        assert!(before.try_find(Role::Button, mark).is_none());
        open_row(&mut before, two);
        assert!(in_row(&before, two, Role::Label, "SYSTIN").is_some());
        assert!(!says(&before, speech.source_still()));
    }
}

/// "the calibration in an opened row (ADR-0164)": only for an output this
/// build may write, never for a stored pump, locked without the right to
/// operate, and the mark "kalibriert" where the fan was measured.
mod calibrating {
    use super::*;

    /// `measuring`: the one output stored with `entry`.
    fn measuring(entry: &Value) -> Value {
        json!({
            "controls": { PWM: entry },
            "profiles": [a_profile("standard", json!({}), "Standard")],
            "active_profile": "standard",
        })
    }

    /// "opens the calibration dialog for the output whose row it stands
    /// in": not measured yet, no mark that says it was.
    #[test]
    fn opens_the_calibration_dialog_for_the_output_whose_row_it_stands_in() {
        let speech = speech();
        let mut window = a_page(Opening::default(), measuring(&json!({})), pwm());
        open_row(&mut window, PWM);

        let button = in_row(&window, PWM, Role::Button, speech.calibrate()).expect("Kalibrieren");
        assert!(!button.disabled);
        assert!(in_row(&window, PWM, Role::Button, speech.calibrated()).is_none());
        window.press_at(button.rect.center());
        assert_eq!(window.state.calibrations.open.as_deref(), Some(PWM));
    }

    /// "is not offered for an output this build only reads".
    #[test]
    fn is_not_offered_for_an_output_this_build_only_reads() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            measuring(&json!({})),
            vec![a_control(PWM, json!({ "writable": false }))],
        );
        open_row(&mut window, PWM);

        assert!(in_row(&window, PWM, Role::Button, speech.control_identity()).is_some());
        assert!(!window.texts().iter().any(|text| text == speech.calibrate()));
    }

    /// "is locked without the right to operate, and says why".
    #[test]
    fn is_locked_without_the_right_to_operate_and_says_why() {
        let speech = speech();
        let mut window = a_page(Opening::default(), measuring(&json!({})), pwm());
        with_rights(&mut window, &[Right::Read]);
        open_row(&mut window, PWM);

        let button = window.find(Role::Button, speech.calibrate());
        assert!(button.disabled);
        explains(&mut window, &button, speech.needs_operate());
    }

    /// "is locked for a stored pump, whatever the session may do".
    #[test]
    fn is_locked_for_a_stored_pump_whatever_the_session_may_do() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            measuring(&json!({ "role": "pump" })),
            pwm(),
        );
        open_row(&mut window, PWM);

        let button = window.find(Role::Button, speech.calibrate());
        assert!(button.disabled);
        explains(&mut window, &button, speech.pump_not_measured());
    }

    /// "marks a fan that was measured".
    #[test]
    fn marks_a_fan_that_was_measured() {
        let speech = speech();
        let mut window = a_page(
            Opening::default(),
            measuring(&json!({ "calibration": calibration(30, 20) })),
            pwm(),
        );
        open_row(&mut window, PWM);

        let calibrate = window.find(Role::Button, speech.calibrate());
        let tag = in_row(&window, PWM, Role::Button, speech.calibrated()).expect("the mark");
        assert!(tag.rect.min.x > calibrate.rect.max.x);
        assert!((tag.rect.center().y - calibrate.rect.center().y).abs() < 4.0);
    }
}

/// "an output of an unproven chip (ADR-0173)".
mod unproven_chip {
    use super::*;

    /// The page with the output marked, a profile holding it by hand at
    /// 40 % and - where `waits` - the output in the status's list.
    fn a_chip_page(waits: bool) -> Window {
        let mut window = a_page(
            Opening::default(),
            json!({
                "controls": { PWM: { "pump_ruled_out": true } },
                "profiles": [a_profile("standard", json!({ PWM: { "mode": "manual", "percent": 40 } }), "Standard")],
                "active_profile": "standard",
            }),
            vec![a_control(PWM, json!({ "writing": "unproven" }))],
        );
        with_status(&mut window, |status| {
            status.unchecked = if waits {
                vec![PWM.to_owned()]
            } else {
                Vec::new()
            };
        });
        with_frame(
            &mut window,
            &[if waits {
                (None, "hardware")
            } else {
                (Some(40.0), "manual")
            }],
        );
        window
    }

    /// "carries the mark on its row, without opening it (S3)": in the
    /// picture's box as well, where the trust marking stands.
    #[test]
    fn carries_the_mark_on_its_row_without_opening_it() {
        let speech = speech();
        let window = a_chip_page(false);
        let mark = speech.writing_mark(Some("unproven"), Some(PWM));
        assert_eq!(mark, "Chip ungeprüft");

        assert!(in_row(&window, PWM, Role::Button, mark).is_some());
        let first = line(&window, PWM).rect.min.y;
        assert!(
            window
                .find_all(Role::Button)
                .iter()
                .any(|each| each.name == mark && each.rect.max.y < first)
        );
    }

    /// "says under its row that it waits for its calibration, with the
    /// button beside it (S2)": opened, the row has that one button and not
    /// a second under "Bedienen", and what it follows says what it waits
    /// for.
    #[test]
    fn says_under_its_row_that_it_waits_for_its_calibration_with_the_button_beside_it() {
        let speech = speech();
        let mut window = a_chip_page(true);

        let waiting = in_row(&window, PWM, Role::Button, speech.calibrate_first())
            .expect("the wait under the row");
        assert!(speech.calibrate_first_why().contains("Mainboard"));
        let button = in_row(&window, PWM, Role::Button, speech.calibrate()).expect("its button");
        assert!((button.rect.center().y - waiting.rect.center().y).abs() < 6.0);
        window.press_at(button.rect.center());
        assert_eq!(window.state.calibrations.open.as_deref(), Some(PWM));
        // The dialog is the window's; this page's case lets go of it.
        window.state.calibrations.open = None;
        window.run(2);

        open_row(&mut window, PWM);
        assert!(says(&window, &format!("· {}", speech.calibrate_first())));
        assert_eq!(
            window
                .find_all(Role::Button)
                .iter()
                .filter(|each| each.name == speech.calibrate())
                .count(),
            1
        );
    }

    /// "says nothing of a wait the status does not list, and keeps the
    /// button in its place".
    #[test]
    fn says_nothing_of_a_wait_the_status_does_not_list_and_keeps_the_button_in_its_place() {
        let speech = speech();
        let mut window = a_chip_page(false);

        assert!(!says(&window, speech.calibrate_first()));
        assert!(window.try_find(Role::Button, speech.calibrate()).is_none());
        open_row(&mut window, PWM);
        assert!(in_row(&window, PWM, Role::Button, speech.calibrate()).is_some());
    }
}

/// "an output of a USB device that waits for its proof run (ADR-0182)".
mod usb_device {
    use super::*;

    /// The cooler's pump, as the service names it.
    const PUMP: &str = "hid/kraken-x/0/control/0";

    /// The page with the pump marked while `marked`, and - where `waits` -
    /// in the status's list of the outputs that wait for their device's
    /// proof; the frame says `hardware` while it waits. Unless `assigned`,
    /// the profile gives the pump nothing.
    fn a_device_page(waits: bool, marked: bool, assigned: bool) -> Window {
        let assignments = if assigned {
            json!({ PUMP: { "mode": "manual", "percent": 60 } })
        } else {
            json!({})
        };
        let mut window = a_page(
            Opening::default(),
            json!({
                "profiles": [a_profile("standard", assignments, "Standard")],
                "active_profile": "standard",
            }),
            vec![a_control(
                PUMP,
                if marked {
                    json!({ "writing": "unproven" })
                } else {
                    json!({})
                },
            )],
        );
        with_status(&mut window, |status| {
            status.unproven = if waits {
                vec![PUMP.to_owned()]
            } else {
                Vec::new()
            };
        });
        with_frame(
            &mut window,
            &[if waits || !assigned {
                (None, "hardware")
            } else {
                (Some(60.0), "manual")
            }],
        );
        window
    }

    /// "says under its row that it waits for its proof, with the proof's
    /// button beside it": not the calibration's, which is refused before
    /// the proof; opened, the row has that one button and not a second
    /// under "Bedienen", where "Kalibrieren" stays.
    #[test]
    fn says_under_its_row_that_it_waits_for_its_proof_with_the_proof_s_button_beside_it() {
        let speech = speech();
        let mut window = a_device_page(true, true, true);

        let waiting = in_row(&window, PUMP, Role::Button, speech.prove_first()).expect("the wait");
        assert_eq!(speech.prove_first(), "Erst nachweisen");
        assert!(!says(&window, speech.calibrate_first()));
        let prove = in_row(&window, PUMP, Role::Button, speech.prove()).expect("its button");
        assert!((prove.rect.center().y - waiting.rect.center().y).abs() < 6.0);
        window.press_at(prove.rect.center());
        assert_eq!(window.state.proofs.open.as_deref(), Some(PUMP));
        window.state.proofs.open = None;
        window.run(2);

        open_row(&mut window, PUMP);
        let proves = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|each| each.name == speech.prove())
            .count();
        assert_eq!(proves, 1);
        assert!(in_row(&window, PUMP, Role::Button, speech.calibrate()).is_some());
    }

    /// "says the wait over the duty's hour too, and not that no profile
    /// asks for it".
    #[test]
    fn says_the_wait_over_the_duty_s_hour_too_and_not_that_no_profile_asks_for_it() {
        let speech = speech();
        let mut window = a_device_page(true, true, true);
        open_row(&mut window, PUMP);

        let spoken = window.spoken();
        let duty = spoken
            .iter()
            .position(|(_, role, name)| *role == Role::Label && name == speech.control_duty())
            .expect("the duty's hour");
        let note = spoken[duty + 1..]
            .iter()
            .find(|(_, role, _)| *role == Role::Button)
            .map(|(_, _, name)| name.as_str());
        assert_eq!(note, Some(speech.prove_first()));
        assert_ne!(note, Some(speech.reason("hardware", None, PUMP).as_str()));
    }

    /// "speaks of the device and its proof run behind the mark, not of a
    /// chip".
    #[test]
    fn speaks_of_the_device_and_its_proof_run_behind_the_mark_not_of_a_chip() {
        let speech = speech();
        let window = a_device_page(true, true, true);

        let mark = in_row(
            &window,
            PUMP,
            Role::Button,
            speech.writing_mark(Some("unproven"), Some(PUMP)),
        )
        .expect("the mark");
        let why = speech.writing_why(Some("unproven"), Some(PUMP));
        assert_eq!(mark.description.as_deref(), Some(why));
        assert!(why.contains("dieses Gerät"));
        assert!(why.contains(&format!("„{}“", speech.prove())));
        assert_ne!(why, speech.writing_why(Some("unproven"), Some(PWM)));
    }

    /// "says nothing of a wait once the proof has passed, and offers no
    /// proof any more": a proof that passes takes the output off the list
    /// and the mark off it.
    #[test]
    fn says_nothing_of_a_wait_once_the_proof_has_passed_and_offers_no_proof_any_more() {
        let speech = speech();
        let mut window = a_device_page(false, false, true);

        assert!(!says(&window, speech.prove_first()));
        assert!(!says(
            &window,
            speech.writing_mark(Some("unproven"), Some(PUMP))
        ));
        open_row(&mut window, PUMP);
        assert!(window.try_find(Role::Button, speech.prove()).is_none());
    }

    /// "keeps the proof's button in its place for a marked output the
    /// status does not list": the service lists only the outputs a profile
    /// drives.
    #[test]
    fn keeps_the_proof_s_button_in_its_place_for_a_marked_output_the_status_does_not_list() {
        let speech = speech();
        let mut window = a_device_page(false, true, true);

        assert!(!says(&window, speech.prove_first()));
        open_row(&mut window, PUMP);
        assert!(in_row(&window, PUMP, Role::Button, speech.prove()).is_some());
    }

    /// "locks "Kalibrieren" and "Erkennen" with the reason before the
    /// click, %s": listed in the status, and marked and not listed - the
    /// lock is the device's and not the list's; the proof is the way out,
    /// and stays open.
    #[test]
    fn locks_kalibrieren_and_erkennen_with_the_reason_before_the_click() {
        let speech = speech();
        for listed in [true, false] {
            let mut window = a_device_page(listed, true, true);
            open_row(&mut window, PUMP);

            let calibrate =
                in_row(&window, PUMP, Role::Button, speech.calibrate()).expect("Kalibrieren");
            assert!(calibrate.disabled, "{listed}");
            let identify =
                in_row(&window, PUMP, Role::Button, speech.identify()).expect("Erkennen");
            assert!(identify.disabled, "{listed}");
            let prove = in_row(&window, PUMP, Role::Button, speech.prove()).expect("the proof");
            assert!(!prove.disabled, "{listed}");
            explains(&mut window, &calibrate, speech.unproven_why());
        }
    }

    /// "leaves both open once the device is proven".
    #[test]
    fn leaves_both_open_once_the_device_is_proven() {
        let speech = speech();
        let mut window = a_device_page(false, false, true);
        open_row(&mut window, PUMP);

        assert!(!window.find(Role::Button, speech.calibrate()).disabled);
        assert!(!window.find(Role::Button, speech.identify()).disabled);
    }
}

/// "a graphics card's cooler that waits for its proof (ADR-0188)".
mod card_cooler {
    use super::*;

    /// The GTX 1650's cooler on the newer interface, and its own fan.
    const COOLER: &str = "gpu/nvidia/0/cooler/0";
    const COOLER_FAN: &str = "gpu/nvidia/0/fan/0";

    /// The cooler before its proof: marked, not writable, at 41 % at least.
    fn unproven() -> ControlInfo {
        a_control(
            COOLER,
            json!({
                "writable": false, "writing": "unproven", "min_duty": 41,
                "supports_zero": false, "tachometer": COOLER_FAN,
            }),
        )
    }

    /// The page with these outputs, none of them driven by the profile.
    fn a_card_page(controls: Vec<ControlInfo>) -> Window {
        let reasons = vec![(None, "hardware"); controls.len()];
        let mut window = a_page(Opening::default(), a_machine(), controls);
        with_frame(&mut window, &reasons);
        window
    }

    /// "offers “Schreiben nachweisen” on it, and nothing else of the
    /// bench": an output this build does not write is calibrated and
    /// identified by nobody, and given no curve before its proof; in the
    /// two buttons' place, why it needs neither.
    #[test]
    fn offers_schreiben_nachweisen_on_it_and_nothing_else_of_the_bench() {
        let speech = speech();
        let mut window = a_card_page(vec![unproven()]);
        open_row(&mut window, COOLER);

        let proves: Vec<Widget> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|each| each.name == speech.prove())
            .collect();
        assert_eq!(proves.len(), 1);
        assert!(!proves[0].disabled);
        window.press_at(proves[0].rect.center());
        assert_eq!(window.state.proofs.open.as_deref(), Some(COOLER));
        window.state.proofs.open = None;
        window.run(2);

        let texts = window.texts();
        assert!(!texts.iter().any(|text| text == speech.calibrate()));
        assert!(!texts.iter().any(|text| text == speech.identify()));
        assert!(
            window
                .try_find(Role::Link, speech.assign_on_curves())
                .is_none()
        );
        assert!(says(&window, &speech.card_port_why(41.0)));
    }

    /// "names the device in its mark, and says no wait under its row".
    #[test]
    fn names_the_device_in_its_mark_and_says_no_wait_under_its_row() {
        let speech = speech();
        let window = a_card_page(vec![unproven()]);

        assert_eq!(
            speech.writing_mark(Some("unproven"), Some(COOLER)),
            "Gerät ungeprüft"
        );
        assert!(in_row(&window, COOLER, Role::Button, "Gerät ungeprüft").is_some());
        assert!(!says(&window, speech.prove_first()));
    }

    /// "locks the button with the reason where the session may not
    /// operate".
    #[test]
    fn locks_the_button_with_the_reason_where_the_session_may_not_operate() {
        let speech = speech();
        let mut window = a_card_page(vec![unproven()]);
        with_rights(&mut window, &[Right::Read]);
        open_row(&mut window, COOLER);

        let prove = window.find(Role::Button, speech.prove());
        assert!(prove.disabled);
        explains(&mut window, &prove, speech.needs_operate_proof());
    }

    /// "offers it on no other output that is not writable": a card's cooler
    /// read through the older interface carries no mark; a chip's output
    /// this build does not write is offered no proof either.
    #[test]
    fn offers_it_on_no_other_output_that_is_not_writable() {
        let speech = speech();
        let older = "gpu/nvidia/1/cooler/0";
        let mut window = a_card_page(vec![
            a_control(older, json!({ "writable": false, "min_duty": 30 })),
            a_control(PWM, json!({ "writable": false, "writing": "unproven" })),
        ]);
        for id in [older, PWM] {
            open_row(&mut window, id);
            assert!(
                in_row(&window, id, Role::Button, speech.control_identity()).is_some(),
                "{id}"
            );
            assert!(
                window.try_find(Role::Button, speech.prove()).is_none(),
                "{id}"
            );
            assert!(
                !window.texts().iter().any(|text| text == speech.prove()),
                "{id}"
            );
        }
    }

    /// "offers what every writable output has once its model is proven,
    /// and no proof": given a curve on "Profile & Kurven" like any other,
    /// neither identified nor calibrated - the service refuses both with
    /// `card`, and the line says why instead.
    #[test]
    fn offers_what_every_writable_output_has_once_its_model_is_proven_and_no_proof() {
        let speech = speech();
        let mut window = a_card_page(vec![a_control(
            COOLER,
            json!({ "min_duty": 41, "supports_zero": false, "tachometer": COOLER_FAN }),
        )]);
        open_row(&mut window, COOLER);

        assert!(window.try_find(Role::Button, speech.prove()).is_none());
        assert!(!says(
            &window,
            speech.writing_mark(Some("unproven"), Some(COOLER))
        ));
        assert!(in_row(&window, COOLER, Role::Link, speech.assign_on_curves()).is_some());
        let texts = window.texts();
        assert!(!texts.iter().any(|text| text == speech.calibrate()));
        assert!(!texts.iter().any(|text| text == speech.identify()));
        assert!(says(&window, &speech.card_port_why(41.0)));
        let card = json!({ "reason": "card" });
        let refused = "Den Lüfter einer Grafikkarte kalibriert und erkennt HardwareCockpit nicht: Die Karte regelt ihn selbst, hält ihn über ihrem eigenen Minimum und kann ihn nicht anhalten.";
        assert_eq!(
            speech.calibration_refusal("unsupported", Some(&card)),
            refused
        );
        assert_eq!(speech.identify_refusal("unsupported", Some(&card)), refused);
    }
}

/// "a chip behind an EC window that waits for consent (ADR-0173)".
mod consent {
    use super::*;

    /// The chip, by the prefix of the one output.
    const CHIP: &str = "lpc/nct6798d";

    /// The page with the output's chip described as `consent`, and - where
    /// `waits` - the output in the status's list of those that wait for it.
    fn a_consent_page(consent: &str, waits: bool) -> Window {
        let mut window = a_page(
            Opening::default(),
            json!({
                "controls": { PWM: { "pump_ruled_out": true } },
                "profiles": [a_profile("standard", json!({ PWM: { "mode": "manual", "percent": 40 } }), "Standard")],
                "active_profile": "standard",
            }),
            vec![a_control(PWM, json!({ "writing": "unproven" }))],
        );
        with_chip(
            &mut window,
            Some(json!({
                "model": "NCT6798D", "prefix": CHIP, "writable": true,
                "trust": "read-verified", "writing": "unproven", "consent": consent,
            })),
        );
        with_status(&mut window, |status| {
            status.awaiting_consent = if waits {
                vec![PWM.to_owned()]
            } else {
                Vec::new()
            };
        });
        with_frame(
            &mut window,
            &[if waits {
                (None, "hardware")
            } else {
                (Some(40.0), "manual")
            }],
        );
        window
    }

    /// How many bands ask for the consent: one button to answer each.
    fn asked(window: &Window, speech: &Speech) -> usize {
        window
            .find_all(Role::Button)
            .iter()
            .filter(|each| each.name == speech.consent_give())
            .count()
    }

    /// "asks once over the outputs, names the chip, and answers for it".
    /// The chip's name stands in the band's heading, painted in capitals as
    /// the window's headings are.
    #[test]
    fn asks_once_over_the_outputs_names_the_chip_and_answers_for_it() {
        let speech = speech();
        let mut window = a_consent_page("awaiting", true);

        assert_eq!(asked(&window, &speech), 1);
        assert!(says(&window, speech.consent_question()));
        assert!(
            window
                .texts()
                .contains(&speech.consent_chip("NCT6798D").to_uppercase())
        );
        assert!(says(&window, speech.consent_given_why()));
        assert_eq!(
            speech.consent_question(),
            "Dieser Chip wird über seinen Embedded Controller angesteuert und ist auf keinem Gerät geprüft. Übernehmen?"
        );

        // A session that may manage asks the service itself (ADR-0262).
        with_rights(&mut window, &[Right::Read, Right::Operate, Right::Manage]);
        assert!(!says(&window, speech.needs_manage_consent()));
        window.press(Role::Button, speech.consent_give());
        let asked = window.asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].method, "controls.consent");
        assert_eq!(asked[0].params, json!({ "chip": CHIP }));
        assert_eq!(window.errands(), Vec::new());
    }

    /// ADR-0262: without the right to manage the band keeps its answer and says
    /// that Windows asks once; a press is the command line's `consent <chip>`
    /// run elevated - one errand, nothing asked of the service -, a declined
    /// prompt is said in the band and the answer offered again, and a consent
    /// given asks nothing more.
    #[test]
    fn without_manage_a_new_consent_is_the_command_line_s() {
        use crate::requests::{Errand, Reply};
        let speech = speech();
        let mut window = a_consent_page("awaiting", true);
        with_rights(&mut window, &[Right::Read, Right::Operate]);
        assert!(says(&window, speech.needs_manage_consent()));
        assert!(says(&window, speech.consent_given_why()));
        let _ = (window.asked(), window.errands());

        window.press(Role::Button, speech.consent_give());
        let errands = window.errands();
        assert_eq!(
            errands,
            [(
                Errand::Consent {
                    chip: CHIP.to_owned(),
                    control: None,
                },
                Reply::ConsentElevated
            )]
        );
        assert_eq!(methods(&mut window), Vec::<&str>::new());

        window.answer(
            Reply::ConsentElevated,
            &Err(Failure::of(FailureCode::Declined)),
        );
        window.run(2);
        assert_eq!(
            alerts(&window),
            [speech.consent_elevated_refusal("declined")]
        );
        assert!(!window.find(Role::Button, speech.consent_give()).disabled);

        window.press(Role::Button, speech.consent_give());
        let [(_, reply)] = window.errands()[..] else {
            panic!("one errand");
        };
        window.answer(reply, &Ok(Value::Null));
        window.run(2);
        assert_eq!(alerts(&window), Vec::<String>::new());
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }

    /// The words of the elevated consent's ends, in German and in English
    /// (NF-012), and a direct refusal for the right to manage said as the
    /// one prompt it takes.
    #[test]
    fn a_consent_s_ends_through_the_command_line_are_said() {
        let de = speech();
        assert_eq!(
            de.consent_elevated_refusal("declined"),
            "Die Nachfrage von Windows wurde abgelehnt. Der Chip wartet weiter auf die Zustimmung."
        );
        assert!(
            de.consent_elevated_refusal("unauthorized")
                .starts_with("Auch mit Administratorrechten")
        );
        assert!(
            de.consent_elevated_refusal("elevated_failed")
                .contains("„hwcockpit consent“")
        );
        assert_eq!(
            de.consent_refusal("needs_manage"),
            de.needs_manage_consent()
        );
        let en = Speech::new(Locale::restore(Some("en"), None, crate::testing::DISPLAY));
        assert_eq!(
            en.consent_elevated_refusal("declined"),
            "The Windows prompt was declined. The chip goes on waiting for the consent."
        );
        assert_eq!(
            en.needs_manage_consent(),
            "Agreeing needs the right “Manage”: Windows asks once for administrator rights."
        );
    }

    /// "says on the output's row that it waits, before its calibration, and
    /// locks the bench": opened, every job on the bench is locked with the
    /// reason, and "Kalibrieren" stays in its place under "Bedienen".
    #[test]
    fn says_on_the_output_s_row_that_it_waits_before_its_calibration_and_locks_the_bench() {
        let speech = speech();
        let mut window = a_consent_page("awaiting", true);

        assert!(in_row(&window, PWM, Role::Button, speech.consent_waiting()).is_some());
        assert!(!says(&window, speech.calibrate_first()));

        open_row(&mut window, PWM);
        let calibrate =
            in_row(&window, PWM, Role::Button, speech.calibrate()).expect("Kalibrieren");
        assert!(calibrate.disabled);
        assert!(window.find(Role::Button, speech.identify()).disabled);
        explains(&mut window, &calibrate, speech.consent_first());
    }

    /// "locks the answer without the right to operate, and says why".
    #[test]
    fn locks_the_answer_without_the_right_to_operate_and_says_why() {
        let speech = speech();
        let mut window = a_consent_page("awaiting", true);
        with_rights(&mut window, &[Right::Read]);

        let give = window.find(Role::Button, speech.consent_give());
        assert!(give.disabled);
        window.press_at(give.rect.center());
        assert_eq!(methods(&mut window), Vec::<&str>::new());
        explains(&mut window, &give, speech.needs_operate_consent());
    }

    /// "asks nothing once the consent is given".
    #[test]
    fn asks_nothing_once_the_consent_is_given() {
        let speech = speech();
        let window = a_consent_page("given", false);

        assert_eq!(asked(&window, &speech), 0);
        assert!(!says(&window, speech.consent_waiting()));
    }

    /// "asks all the same where no output of the chip waits, and locks the
    /// bench without the mark": the service refuses every write to such a
    /// chip until somebody agreed (decided 2026-10-18).
    #[test]
    fn asks_all_the_same_where_no_output_of_the_chip_waits_and_locks_the_bench_without_the_mark() {
        let speech = speech();
        let mut window = a_consent_page("awaiting", false);

        assert_eq!(asked(&window, &speech), 1);
        assert!(!says(&window, speech.consent_waiting()));
        open_row(&mut window, PWM);
        assert!(window.find(Role::Button, speech.calibrate()).disabled);
        assert!(window.find(Role::Button, speech.identify()).disabled);
    }
}

/// "an output nothing can check beforehand, which waits for a consent of its
/// own (ADR-0252)".
mod output_consent {
    use super::*;
    use crate::requests::{Errand, Reply};

    /// The chip, unproven and not behind an EC window.
    const CHIP: &str = "lpc/nct6798d";
    /// The output asked about: a pump, or a header without a speed signal.
    const OUTPUT: &str = "lpc/nct6798d/pwm/3";
    /// A fan output of the same chip with its speed signal.
    const FAN: &str = PWM;

    /// The page with `OUTPUT` given a fixed duty - named a pump where
    /// `pump`, else without a speed sensor - and, where `fan`, the chip's
    /// fan output with its speed sensor beside it; the chip unproven, and
    /// `OUTPUT` in the status's list of those that wait for a consent of
    /// their own where `waits`, with its board meanwhile.
    fn a_page_of(opening: Opening, pump: bool, fan: bool, waits: bool) -> Window {
        let mut controls = vec![a_control(OUTPUT, json!({ "writing": "unproven" }))];
        if fan {
            controls.push(a_control(
                FAN,
                json!({ "writing": "unproven", "tachometer": "lpc/nct6798d/fan/0" }),
            ));
        }
        let entry = if pump {
            json!({ "role": "pump" })
        } else {
            json!({})
        };
        let mut window = a_page(
            opening,
            json!({
                "controls": { OUTPUT: entry },
                "profiles": [a_profile("standard", json!({ OUTPUT: { "mode": "manual", "percent": 60 } }), "Standard")],
                "active_profile": "standard",
            }),
            controls,
        );
        with_chip(
            &mut window,
            Some(json!({
                "model": "NCT6798D", "prefix": CHIP, "writable": true,
                "trust": "read-verified", "writing": "unproven",
            })),
        );
        with_status(&mut window, |status| {
            status.uncheckable = if waits {
                vec![OUTPUT.to_owned()]
            } else {
                Vec::new()
            };
        });
        let frame: Vec<(Option<f32>, &str)> = std::iter::once(if waits {
            (None, "hardware")
        } else {
            (Some(60.0), "manual")
        })
        .chain(fan.then_some((None, "hardware")))
        .collect();
        with_frame(&mut window, &frame);
        window
    }

    /// How many bands ask: one answer each.
    fn asked(window: &Window, speech: &Speech) -> usize {
        window
            .find_all(Role::Button)
            .iter()
            .filter(|each| each.name == speech.consent_give())
            .count()
    }

    /// "asks once about the output, says why it cannot be checked, and
    /// answers for it": a pump's question with "Pumpe" in its bracket, the
    /// output's name in the band's heading, what follows a yes under the
    /// answer; a session that may manage asks the service itself, the
    /// output beside its chip.
    #[test]
    fn asks_once_about_a_pump_says_why_and_answers_for_it() {
        let speech = speech();
        let mut window = a_page_of(Opening::default(), true, false, true);

        assert_eq!(asked(&window, &speech), 1);
        assert!(says(&window, &speech.output_consent_question(true)));
        assert!(!says(&window, &speech.output_consent_question(false)));
        assert!(
            window
                .texts()
                .contains(&speech.consent_output(OUTPUT).to_uppercase())
        );
        assert!(says(&window, speech.output_consent_given_why()));
        assert!(!says(&window, speech.consent_question()), "not a chip's");

        with_rights(&mut window, &[Right::Read, Right::Operate, Right::Manage]);
        assert!(!says(&window, speech.needs_manage_consent()));
        window.press(Role::Button, speech.consent_give());
        let asked = window.asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].method, "controls.consent");
        assert_eq!(asked[0].params, json!({ "chip": CHIP, "control": OUTPUT }));
        assert_eq!(window.errands(), Vec::new());

        // Refused, it is said of the output.
        window.answer(asked[0].reply, &Err(Failure::of(FailureCode::NotFound)));
        window.run(2);
        assert_eq!(
            alerts(&window),
            [speech.output_consent_refusal("not_found")]
        );
    }

    /// "says “kein Drehzahlsignal” for an output without a speed sensor",
    /// in the band and under its row - and in English "no speed signal"
    /// (NF-012).
    #[test]
    fn says_kein_drehzahlsignal_for_an_output_without_a_speed_sensor() {
        let speech = speech();
        let window = a_page_of(Opening::default(), false, false, true);
        assert!(says(&window, &speech.output_consent_question(false)));
        assert!(!says(&window, &speech.output_consent_question(true)));
        let waiting = in_row(&window, OUTPUT, Role::Button, speech.consent_waiting())
            .expect("the wait under its row");
        assert_eq!(
            waiting.description.as_deref(),
            Some(speech.output_consent_waiting_why(false).as_str())
        );

        let english = a_page_of(Opening::default().english(), false, false, true);
        let en = english.state.speech;
        assert_eq!(
            en.output_consent_question(false),
            "This chip has not been checked on any device, and this output cannot be checked beforehand (no speed signal). Take it over?"
        );
        assert!(says(&english, &en.output_consent_question(false)));
    }

    /// ADR-0252, as ADR-0262 for a chip: without the right to manage the band
    /// says that Windows asks once; a press is the command line's
    /// `consent <chip> <output>` run elevated - one errand, nothing asked of
    /// the service -, and a declined prompt is said of the output, the answer
    /// offered again.
    #[test]
    fn without_manage_the_consent_is_the_command_line_s() {
        let speech = speech();
        let mut window = a_page_of(Opening::default(), true, false, true);
        with_rights(&mut window, &[Right::Read, Right::Operate]);
        assert!(says(&window, speech.needs_manage_consent()));
        let _ = (window.asked(), window.errands());

        window.press(Role::Button, speech.consent_give());
        assert_eq!(
            window.errands(),
            [(
                Errand::Consent {
                    chip: CHIP.to_owned(),
                    control: Some(OUTPUT.to_owned()),
                },
                Reply::OutputConsentElevated
            )]
        );
        assert_eq!(methods(&mut window), Vec::<&str>::new());

        window.answer(
            Reply::OutputConsentElevated,
            &Err(Failure::of(FailureCode::Declined)),
        );
        window.run(2);
        assert_eq!(
            alerts(&window),
            [speech.output_consent_elevated_refusal("declined")]
        );
        assert!(!window.find(Role::Button, speech.consent_give()).disabled);
    }

    /// "offers the proof run beside the answer where the chip has a fan
    /// output with a speed signal": "Schreiben nachweisen" opens the proof
    /// run's dialog on that fan output; without one, the answer stands
    /// alone.
    #[test]
    fn offers_the_proof_run_beside_the_answer_where_the_chip_has_a_fan_output() {
        let speech = speech();
        let mut window = a_page_of(Opening::default(), true, true, true);
        let proves: Vec<Widget> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|each| each.name == speech.prove())
            .collect();
        assert_eq!(proves.len(), 1, "beside the answer");
        let give = window.find(Role::Button, speech.consent_give());
        assert!((proves[0].rect.center().y - give.rect.center().y).abs() < 2.0);
        assert!(!proves[0].disabled);
        window.press_at(proves[0].rect.center());
        assert_eq!(window.state.proofs.open.as_deref(), Some(FAN));

        let alone = a_page_of(Opening::default(), true, false, true);
        assert!(alone.try_find(Role::Button, speech.prove()).is_none());
    }

    /// "locks the answer and the proof without the right to operate, and
    /// says why".
    #[test]
    fn locks_the_answer_without_the_right_to_operate_and_says_why() {
        let speech = speech();
        let mut window = a_page_of(Opening::default(), true, true, true);
        with_rights(&mut window, &[Right::Read]);

        let give = window.find(Role::Button, speech.consent_give());
        assert!(give.disabled);
        assert!(window.find(Role::Button, speech.prove()).disabled);
        window.press_at(give.rect.center());
        assert_eq!(methods(&mut window), Vec::<&str>::new());
        explains(&mut window, &give, speech.needs_operate_consent());
    }

    /// "asks nothing once the status lists it no more": agreed to, or a
    /// proof passed on the chip.
    #[test]
    fn asks_nothing_once_the_status_lists_it_no_more() {
        let speech = speech();
        let window = a_page_of(Opening::default(), true, true, false);
        assert_eq!(asked(&window, &speech), 0);
        assert!(!says(&window, speech.consent_waiting()));
        assert!(!says(&window, &speech.output_consent_question(true)));
    }
}

/// An opened row's button points at what it opened, a region named by the
/// output's name; a closed one at nothing.
#[test]
fn an_open_row_s_button_points_at_the_region_it_opened() {
    let mut window = a_page(Opening::default(), a_machine(), pwm());
    let closed = line(&window, PWM).name;
    assert_eq!(window.controlled(&closed), []);
    open_row(&mut window, PWM);
    let open = line(&window, PWM).name;
    let name = open
        .split(' ')
        .next()
        .map(str::to_owned)
        .unwrap_or_default();
    assert_eq!(window.controlled(&open), [(Role::Region, name.clone())]);
    assert!(window.try_find(Role::Region, &name).is_some());
}

/// No landmark is named like the page, with an output: with an output there is a card of
/// outputs, named "Ausgänge" like the page since ADR-0193 renamed it,
/// which made it a second landmark of that name until it was made none.
#[test]
fn no_region_inside_the_page_is_named_like_the_page_with_an_output() {
    let speech = speech();
    let window = a_page(Opening::default(), a_machine(), pwm());
    let page = speech.control_rows();

    assert!(lines(&window).len() == 1, "an output's row on the page");
    let named: Vec<Widget> = window
        .widgets()
        .into_iter()
        .filter(|each| {
            each.name == page
                && matches!(
                    each.role,
                    Role::Region
                        | Role::Group
                        | Role::Form
                        | Role::Navigation
                        | Role::Complementary
                        | Role::Article
                        | Role::Section
                )
        })
        .collect();
    assert_eq!(named, Vec::<Widget>::new());
}

/// The made-up service's states for this page that only a case's own
/// status reached before 2026-11-21, each from its switch alone, the
/// window asking the made-up service: an output given up on that nothing
/// reached, one left with another program after a refused hand-back, and
/// the bench refusing an output that waits for a consent of its own.
mod made_up_states {
    use super::*;
    use crate::mock::address::{Address, Scenario, WritingWord};

    /// The header's light, as a screen reader is told it.
    const LIGHT: &str = "Meldungen anzeigen";

    /// The rear case fan, the output of both scenarios.
    const REAR: &str = "Gehäuse hinten";

    /// The page against the made-up service switched as `address` says,
    /// every question answered by it.
    fn at(address: Address) -> Window {
        let mut window = Opening::default()
            .address(address)
            .page(PAGE)
            .size(1240.0, 2600.0)
            .open();
        window.answer_from_mock();
        window.run(2);
        window
    }

    fn scenario(scenario: Scenario) -> Address {
        Address {
            scenario,
            ..Address::PLAIN
        }
    }

    /// Everything the window tells a screen reader and paints, one space
    /// between.
    fn told(window: &Window) -> String {
        let mut said: Vec<String> = window.widgets().into_iter().map(|each| each.name).collect();
        said.extend(window.texts());
        said.join(" ")
    }

    /// What the list under the header's light says, opened.
    fn listed(window: &mut Window) -> String {
        window.press(Role::Button, LIGHT);
        window.run(2);
        told(window)
    }

    /// `--mock-scenario=unreached` (decided on 2026-11-18): the rear case
    /// fan's row says it is reached by nothing, and its alarm in the list
    /// under the light says so in place of a hand-back; under `undriveable`
    /// neither.
    #[test]
    fn an_output_given_up_on_that_nothing_reached_is_said_so() {
        let speech = speech();
        let mut window = at(scenario(Scenario::Unreached));
        assert!(
            told(&window).contains("nicht steuerbar – nicht erreicht"),
            "{}",
            told(&window)
        );
        let list = listed(&mut window);
        assert!(
            list.contains(speech.undriveable_unreached_action()),
            "{list}"
        );

        let mut handed_back = at(scenario(Scenario::Undriveable));
        assert!(!told(&handed_back).contains("nicht erreicht"));
        let list = listed(&mut handed_back);
        assert!(
            !list.contains(speech.undriveable_unreached_action()),
            "{list}"
        );
    }

    /// `--mock-scenario=unreturned` (ADR-0272): the band says that the other
    /// program alone controls the rear case fan, not that it went to the
    /// BIOS; its row says it was not handed back; its alarm in the list
    /// under the light says so; and the band's button asks to take it back.
    #[test]
    fn an_output_left_with_another_program_is_said_so_on_the_band_and_in_the_list() {
        let speech = speech();
        let mut window = at(scenario(Scenario::Unreturned));
        let said = told(&window);
        assert!(
            said.contains(
                "HardwareCockpit konnte diesen Ausgang nicht ans BIOS zurückgeben, nachdem ein anderes Programm auf ihn geschrieben hat."
            ),
            "{said}"
        );
        assert!(!said.contains(&speech.foreign_write_why()), "{said}");
        assert!(
            said.contains("fremd angesteuert – nicht ans BIOS zurückgegeben"),
            "{said}"
        );
        assert!(line(&window, REAR).name.starts_with(REAR));

        window.press(Role::Button, speech.foreign_write_reclaim());
        let answered = window.answer_from_mock();
        assert!(
            answered.iter().any(|method| method == "controls.reclaim"),
            "{answered:?}"
        );

        let list = listed(&mut window);
        assert!(list.contains(speech.foreign_unreturned_action()), "{list}");
    }

    /// `--mock-writing=unproven` (ADR-0252): the pump of "Leise" waits for a
    /// consent of its own, and "Erkennen" on it is refused by the made-up
    /// service as by the service - `uncheckable`, said in the row.
    #[test]
    fn identifying_the_pump_that_waits_for_its_consent_is_refused_as_uncheckable() {
        let speech = speech();
        let mut window = at(Address {
            writing: WritingWord::Unproven,
            ..Address::PLAIN
        });
        open_row(&mut window, "Pumpe");
        window.run(2);
        let identify = in_row(&window, "Pumpe", Role::Button, speech.identify()).expect("Erkennen");
        assert!(!identify.disabled);
        window.press_at(identify.rect.center());
        let answered = window.answer_from_mock();
        assert!(
            answered.iter().any(|method| method == "identify.start"),
            "{answered:?}"
        );
        window.run(2);
        let refused = speech.identify_refusal(
            "unsupported",
            Some(&json!({ "control": "lpc/nct6779d/control/3", "reason": "uncheckable" })),
        );
        let said = told(&window);
        assert!(said.contains(&refused), "{said}");
    }
}
