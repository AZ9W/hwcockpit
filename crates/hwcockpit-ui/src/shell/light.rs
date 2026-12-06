// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the machine stands, for the light in the header and the status bar:
//! the tally of the outputs, the safeguards and the light.

use std::collections::BTreeSet;

use super::icons::Icon;
use crate::alarms::{active, seen, unacknowledged};
use crate::model::Model;
use crate::words::{Safeguards, Words};

/// Why a frame says an output is held by HardwareCockpit (`HELD`).
const HELD: [&str; 5] = ["curve", "manual", "emergency", "calibration", "proof"];

/// Why a frame says a writable output is with its board against its profile
/// (`UNHELD`): the tray's list, which is the same (`standing.rs`).
pub(crate) use crate::standing::UNHELD;

/// How many writable outputs HardwareCockpit holds this cycle, of how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tally {
    pub(crate) held: usize,
    pub(crate) of: usize,
}

/// The tally: none before a frame of the current layout has said what each
/// output got.
pub(crate) fn tally_of(model: &Model) -> Option<Tally> {
    let layout = model.layout.as_ref()?;
    let controls = model.controls.as_ref()?;
    let mut tally = Tally { held: 0, of: 0 };
    for (at, control) in layout.controls.iter().enumerate() {
        if !control.writable {
            continue;
        }
        tally.of += 1;
        let why = controls.get(at).map(|(_, why)| why.as_str());
        if why.is_some_and(|why| HELD.contains(&why)) {
            tally.held += 1;
        }
    }
    Some(tally)
}

/// The safeguards.
pub(crate) fn safeguards_of(model: &Model) -> Safeguards {
    let Some(status) = &model.status else {
        return Safeguards::Unknown;
    };
    let warned = model
        .info
        .as_ref()
        .is_some_and(|info| info.warnings.iter().any(|code| code == "unguarded"));
    if status.holding.as_deref() == Some("unguarded") || warned {
        Safeguards::Missing
    } else {
        Safeguards::Active
    }
}

/// The light's colour (`Light["tone"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Neutral,
    Good,
    Warn,
    Bad,
}

/// What the light says (`Light`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Light {
    pub(crate) word: String,
    pub(crate) tone: Tone,
    pub(crate) icon: Icon,
    /// Red outlined rather than filled: an alarm, not the emergency.
    pub(crate) outline: bool,
}

impl Light {
    fn new(word: impl Into<String>, tone: Tone, icon: Icon) -> Self {
        Self {
            word: word.into(),
            tone,
            icon,
            outline: false,
        }
    }

    /// Whether it says the emergency: the one row with the emergency's
    /// glyph. The status bar's "Regelung" says the emergency's word then
    /// (`status_bar.rs`).
    pub(crate) fn emergency(&self) -> bool {
        self.icon == Icon::Emergency
    }
}

/// The light, from the first row that matches: the alarms with what this
/// window acknowledged before the service's list says so, and the frames
/// overdue while the connection stands (`Model::overdue_since`).
///
/// It shows the highest open priority (ADR-0105): an alarm nobody
/// acknowledged counts on the light whatever its priority, red and outlined
/// while one of them is high, amber where all of them are medium - a fan of
/// another role that stopped, a curve without its reading, a foreign writer
/// is no emergency of the machine's. A lost connection is amber as well:
/// whether anything is regulated is not known, which is a warning and not a
/// rest.
pub(crate) fn light_of(model: &Model, acknowledged: &BTreeSet<u64>, words: &dyn Words) -> Light {
    if !model.connected {
        return Light::new(words.state_disconnected(), Tone::Warn, Icon::Disconnected);
    }
    let status = model.status.as_ref();
    if status.is_some_and(|status| status.emergency) {
        return Light::new(words.state_emergency(), Tone::Bad, Icon::Emergency);
    }
    let alarms = seen(
        status.map_or(&[][..], |status| status.alarms.as_slice()),
        acknowledged,
    );
    let waiting: Vec<_> = alarms
        .iter()
        .filter(|alarm| unacknowledged(alarm))
        .collect();
    if !waiting.is_empty() {
        let word = words.alarms_unacknowledged(waiting.len());
        if waiting.iter().any(|alarm| alarm.priority == "high") {
            return Light {
                outline: true,
                ..Light::new(word, Tone::Bad, Icon::Warning)
            };
        }
        return Light::new(word, Tone::Warn, Icon::Warning);
    }
    // The pipe answers and the readings have stopped: every row under this
    // one is read from a frame that is no longer current.
    if model.overdue_since().is_some() {
        return Light::new(words.state_overdue(), Tone::Warn, Icon::Warning);
    }
    if status.is_some_and(|status| status.holding.as_deref() == Some("released")) {
        return Light::new(words.state_released(), Tone::Warn, Icon::Control);
    }
    let open = alarms.iter().filter(|alarm| active(alarm)).count();
    if open > 0 {
        return Light::new(words.alarms_open(open), Tone::Warn, Icon::Warning);
    }

    let tally = tally_of(model);
    let warnings = model
        .info
        .as_ref()
        .is_some_and(|info| !info.warnings.is_empty());
    if any_unheld(model) || status.is_some_and(crate::standing::limited_by) || warnings {
        let word = match tally {
            Some(tally) if tally.of > 0 => words.regulated_of(tally.held, tally.of),
            _ => words.state_limited().to_owned(),
        };
        return Light::new(word, Tone::Warn, Icon::Warning);
    }
    if model
        .layout
        .as_ref()
        .is_some_and(|layout| !layout.controls.iter().any(|control| control.writable))
    {
        return Light::new(words.state_readings_only(), Tone::Neutral, Icon::Sensor);
    }
    match tally {
        None => Light::new(words.loading(), Tone::Neutral, Icon::Waiting),
        Some(tally) => Light::new(
            words.regulated_of(tally.held, tally.of),
            Tone::Good,
            Icon::Check,
        ),
    }
}

/// Whether any output is unheld: a writable output with its board against its profile.
fn any_unheld(model: &Model) -> bool {
    let (Some(layout), Some(controls)) = (&model.layout, &model.controls) else {
        return false;
    };
    layout
        .controls
        .iter()
        .zip(controls)
        .any(|(control, (_, why))| control.writable && UNHELD.contains(&why.as_str()))
}

#[cfg(test)]
mod tests {
    use hwcockpit_ipc::{ControlInfo, Layout};

    use super::*;
    use crate::words::Speech;

    /// The light in German, as the window speaks by default.
    fn light(model: &Model) -> Light {
        light_of(model, &BTreeSet::new(), &*Speech::default())
    }

    fn control(writable: bool) -> ControlInfo {
        ControlInfo {
            id: "c".to_owned(),
            name: "c".to_owned(),
            min_duty: 20.0,
            supports_zero: true,
            stopping_needs_release: false,
            no_firmware_automatic: false,
            writable,
            trust: None,
            writing: None,
            tachometer: None,
        }
    }

    fn model(reasons: &[&str], writable: &[bool]) -> Model {
        Model {
            connected: true,
            layout: Some(Layout {
                layout: 1,
                sensors: vec![],
                controls: writable.iter().map(|w| control(*w)).collect(),
            }),
            controls: Some(
                reasons
                    .iter()
                    .map(|why| (None, (*why).to_owned()))
                    .collect(),
            ),
            ..Model::default()
        }
    }

    #[test]
    fn the_count_leaves_out_what_cannot_be_written() {
        let model = model(
            &["curve", "hardware", "curve", "manual"],
            &[true, true, false, true],
        );
        assert_eq!(tally_of(&model), Some(Tally { held: 2, of: 3 }));
        let light = light(&model);
        assert_eq!(light.word, "2 von 3 geregelt");
        assert_eq!(light.tone, Tone::Good);
    }

    #[test]
    fn a_blind_output_makes_the_count_a_warning() {
        let light = light(&model(&["curve", "blind"], &[true, true]));
        assert_eq!(light.word, "1 von 2 geregelt");
        assert_eq!(light.tone, Tone::Warn);
    }

    #[test]
    fn without_a_connection_nothing_else_is_read() {
        let mut model = model(&["curve"], &[true]);
        model.connected = false;
        assert_eq!(light(&model).word, "Keine Verbindung");
    }

    /// "Counts the alarms nobody acknowledged on
    /// the light": red and outlined while one waits; once this window has
    /// acknowledged it, amber and counted as open, before the service's
    /// list says so (`seen`).
    #[test]
    fn an_alarm_nobody_acknowledged_is_red_and_one_acknowledged_here_is_open() {
        let mut model = model(&["curve"], &[true]);
        let mut status: hwcockpit_ipc::SystemStatus = serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": false, "emergency_state": "armed",
            "uptime_s": 1, "cycles": 1,
        }))
        .expect("a status");
        status.alarms = vec![crate::alarms::tests::an_alarm(
            7,
            "pump_stopped",
            "high",
            "active_unacknowledged",
            0,
        )];
        model.status = Some(status);
        let waiting = light(&model);
        assert_eq!(
            (waiting.word.as_str(), waiting.tone, waiting.outline),
            ("1 Alarm", Tone::Bad, true)
        );
        let seen = light_of(&model, &BTreeSet::from([7]), &*Speech::default());
        assert_eq!(
            (seen.word.as_str(), seen.tone),
            ("1 Alarm offen", Tone::Warn)
        );
    }

    /// Readings that stopped while the connection stands say so on the
    /// light, under an alarm and over the count.
    #[test]
    fn readings_that_stopped_say_so_over_the_count() {
        let mut model = model(&["curve"], &[true]);
        model.heard_at = Some(0);
        model.clock = crate::model::Clock::of(|| 3_000);
        let light = light(&model);
        assert_eq!(
            (light.word.as_str(), light.tone),
            ("Messwerte veraltet", Tone::Warn)
        );
        model.clock = crate::model::Clock::of(|| 2_999);
        assert_eq!(
            light_of(&model, &BTreeSet::new(), &*Speech::default()).tone,
            Tone::Good
        );
    }

    #[test]
    fn before_a_frame_the_light_waits() {
        let mut model = model(&[], &[true]);
        model.controls = None;
        assert_eq!(light(&model).word, "Wird geladen …");
    }
}

#[cfg(test)]
mod cases {
    //! The cases the tests above did not hold, on common grounds: three
    //! writable outputs on their curves, nothing amiss (`calm`), and what
    //! each case lays over that. The grounds are the model: the status with
    //! its alarms, the layout, the frame's reasons,
    //! the description's warnings, and readings overdue as the clock reads
    //! them (`Model::overdue_since`).

    use hwcockpit_ipc::{Alarm, ControlInfo, Layout, SystemStatus};
    use serde_json::{Value, json};

    use super::*;
    use crate::curves::fixtures::a_control;
    use crate::words::Speech;

    /// A status, with `parts` over it.
    fn status(parts: Value) -> SystemStatus {
        let mut base = json!({
            "regulating": true, "emergency": false, "emergency_state": "armed",
            "uptime_s": 60, "cycles": 60,
        });
        if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
            base.extend(parts);
        }
        serde_json::from_value(base).expect("a status")
    }

    /// An alarm: a case fan that stopped and nobody
    /// acknowledged, with `parts` over it.
    fn an_alarm(parts: Value) -> Alarm {
        let mut base = json!({
            "id": 1, "code": "fan_stopped", "priority": "medium",
            "state": "active_unacknowledged", "since": 0, "source": "mock/control/1",
        });
        if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
            base.extend(parts);
        }
        serde_json::from_value(base).expect("an alarm")
    }

    /// Outputs, writable unless the name starts with `ro` (`outputs`).
    fn outputs(ids: &[&str]) -> Vec<ControlInfo> {
        ids.iter()
            .map(|id| a_control(id, json!({ "writable": !id.starts_with("ro") })))
            .collect()
    }

    /// A frame whose outputs got these reasons, in layout order
    /// (`reasons`).
    fn reasons(why: &[&str]) -> Vec<(Option<f32>, String)> {
        why.iter()
            .map(|why| {
                let duty = (!matches!(*why, "hardware" | "blind" | "foreign")).then_some(50.0);
                (duty, (*why).to_owned())
            })
            .collect()
    }

    /// What the light is told (`Grounds`).
    struct Grounds {
        connected: bool,
        status: Option<SystemStatus>,
        layout: Option<Vec<ControlInfo>>,
        frame: Option<Vec<(Option<f32>, String)>>,
        warnings: Vec<&'static str>,
        alarms: Vec<Alarm>,
        overdue: bool,
    }

    /// Three writable outputs, all regulated by a curve, nothing amiss
    /// (`calm`).
    fn calm() -> Grounds {
        Grounds {
            connected: true,
            status: Some(status(json!({}))),
            layout: Some(outputs(&["a", "b", "c"])),
            frame: Some(reasons(&["curve", "curve", "curve"])),
            warnings: Vec::new(),
            alarms: Vec::new(),
            overdue: false,
        }
    }

    impl Grounds {
        fn model(self) -> Model {
            let mut model = Model {
                connected: self.connected,
                status: self.status.map(|status| SystemStatus {
                    alarms: self.alarms,
                    ..status
                }),
                layout: self.layout.map(|controls| Layout {
                    layout: 1,
                    sensors: Vec::new(),
                    controls,
                }),
                controls: self.frame,
                info: Some(
                    serde_json::from_value(json!({
                        "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
                        "chips": [], "warnings": self.warnings,
                    }))
                    .expect("a description"),
                ),
                ..Model::default()
            };
            if self.overdue {
                // The last frame three seconds ago, as long as the window
                // waits before it says so.
                model.heard_at = Some(0);
                model.clock = crate::model::Clock::of(|| 3_000);
            }
            model
        }

        /// The light, in German, as the window speaks by default.
        fn light(self) -> Light {
            light_of(&self.model(), &BTreeSet::new(), &*Speech::default())
        }
    }

    fn lit(word: impl Into<String>, tone: Tone, icon: Icon) -> Light {
        Light::new(word, tone, icon)
    }

    fn tally(layout: &[&str], frame: &[&str]) -> Option<Tally> {
        tally_of(
            &Grounds {
                layout: Some(outputs(layout)),
                frame: Some(reasons(frame)),
                ..calm()
            }
            .model(),
        )
    }

    /// "the count": "counts writable outputs whose reason HardwareCockpit
    /// decided".
    #[test]
    fn counts_writable_outputs_whose_reason_hwcockpit_decided() {
        assert_eq!(
            tally(
                &["a", "b", "c", "d", "e"],
                &["curve", "manual", "emergency", "calibration", "hardware"]
            ),
            Some(Tally { held: 4, of: 5 })
        );
    }

    /// "counts blind and foreign outputs as not held".
    #[test]
    fn counts_blind_and_foreign_outputs_as_not_held() {
        assert_eq!(
            tally(&["a", "b", "c"], &["curve", "blind", "foreign"]),
            Some(Tally { held: 1, of: 3 })
        );
    }

    /// "counts an output whose sensor reads what no sensor can as not held"
    /// (ADR-0206).
    #[test]
    fn counts_an_output_whose_sensor_reads_what_no_sensor_can_as_not_held() {
        assert_eq!(
            tally(&["a", "b"], &["curve", "implausible"]),
            Some(Tally { held: 1, of: 2 })
        );
    }

    /// "counts an output the frame says nothing about as not held".
    #[test]
    fn counts_an_output_the_frame_says_nothing_about_as_not_held() {
        assert_eq!(
            tally(&["a", "b"], &["curve"]),
            Some(Tally { held: 1, of: 2 })
        );
    }

    /// "the light": "says there is no connection, and reads nothing left
    /// from before it" - in amber: whether anything is regulated is not
    /// known.
    #[test]
    fn says_there_is_no_connection_and_reads_nothing_left_from_before_it() {
        let speech = Speech::default();
        let light = Grounds {
            connected: false,
            status: Some(status(json!({ "emergency": true }))),
            frame: Some(reasons(&["curve", "blind", "curve"])),
            warnings: vec!["driver_missing"],
            alarms: vec![an_alarm(json!({}))],
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.state_disconnected(), Tone::Warn, Icon::Disconnected)
        );
        assert!(!light.emergency());
    }

    /// "shows the highest open priority" (ADR-0105): an alarm nobody
    /// acknowledged is counted whatever its priority, red and outlined
    /// while one of them is high, amber where all are medium; acknowledged,
    /// either is amber and open.
    #[test]
    fn shows_the_highest_open_priority() {
        let speech = Speech::default();
        let medium = an_alarm(json!({}));
        let high = an_alarm(json!({ "id": 2, "code": "pump_stopped", "priority": "high" }));
        assert_eq!(
            Grounds {
                alarms: vec![medium.clone()],
                ..calm()
            }
            .light(),
            lit(speech.alarms_unacknowledged(1), Tone::Warn, Icon::Warning)
        );
        assert_eq!(
            Grounds {
                alarms: vec![medium.clone(), high.clone()],
                ..calm()
            }
            .light(),
            Light {
                outline: true,
                ..lit(speech.alarms_unacknowledged(2), Tone::Bad, Icon::Warning)
            }
        );
        // A medium one over: still waiting for somebody to see it, and
        // still amber.
        assert_eq!(
            Grounds {
                alarms: vec![an_alarm(json!({ "state": "cleared_unacknowledged" }))],
                ..calm()
            }
            .light()
            .tone,
            Tone::Warn
        );
        // Acknowledged, a high one is open in amber, as a medium one is.
        for acknowledged in [medium, high] {
            let light = Grounds {
                alarms: vec![Alarm {
                    state: "active_acknowledged".to_owned(),
                    ..acknowledged
                }],
                ..calm()
            }
            .light();
            assert_eq!(light, lit(speech.alarms_open(1), Tone::Warn, Icon::Warning));
        }
    }

    /// "a medium alarm nobody acknowledged keeps its place over stale
    /// readings and the hand-over" - amber, where a high one is red.
    #[test]
    fn a_medium_alarm_keeps_its_place_over_stale_readings_and_the_hand_over() {
        let speech = Speech::default();
        let light = Grounds {
            overdue: true,
            status: Some(status(
                json!({ "regulating": false, "holding": "released" }),
            )),
            alarms: vec![an_alarm(json!({}))],
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.alarms_unacknowledged(1), Tone::Warn, Icon::Warning)
        );
    }

    /// "says the emergency while it holds, over the alarms nobody
    /// acknowledged".
    #[test]
    fn says_the_emergency_while_it_holds_over_the_alarms_nobody_acknowledged() {
        let speech = Speech::default();
        let light = Grounds {
            status: Some(status(json!({ "emergency": true }))),
            alarms: vec![an_alarm(json!({ "code": "emergency", "priority": "high" }))],
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.state_emergency(), Tone::Bad, Icon::Emergency)
        );
        assert!(light.emergency());
    }

    /// "does not go to alarm for a rule that holds with nothing to move"
    /// (ADR-0139).
    #[test]
    fn does_not_go_to_alarm_for_a_rule_that_holds_with_nothing_to_move() {
        let speech = Speech::default();
        let quiet = |holding: &str| {
            status(json!({
                "regulating": false, "holding": holding, "emergency": false,
                "emergency_state": "active", "emergency_controls": 0,
            }))
        };
        let boards = || Some(reasons(&["hardware", "hardware", "hardware"]));
        // A machine without an output to regulate: readings only.
        assert_eq!(
            Grounds {
                status: Some(quiet("no_control")),
                layout: Some(Vec::new()),
                frame: Some(Vec::new()),
                ..calm()
            }
            .light(),
            lit(speech.state_readings_only(), Tone::Neutral, Icon::Sensor)
        );
        // Outputs, and none with a curve: the count, all well.
        let unassigned = Grounds {
            status: Some(quiet("nothing_assigned")),
            frame: boards(),
            ..calm()
        }
        .light();
        assert_eq!(unassigned.tone, Tone::Good);
        assert_eq!(unassigned.word, speech.regulated_of(0, 3));
        // All handed to the BIOS: the decision's own amber.
        assert_eq!(
            Grounds {
                status: Some(quiet("released")),
                frame: boards(),
                ..calm()
            }
            .light(),
            lit(speech.state_released(), Tone::Warn, Icon::Control)
        );
        for holding in ["no_control", "nothing_assigned", "released"] {
            let light = Grounds {
                status: Some(quiet(holding)),
                frame: boards(),
                ..calm()
            }
            .light();
            assert_ne!(light.tone, Tone::Bad, "{holding}");
            assert_ne!(light.word, speech.state_emergency(), "{holding}");
        }
    }

    /// "goes to alarm the moment the rule holds an output again" (ADR-0139).
    #[test]
    fn goes_to_alarm_the_moment_the_rule_holds_an_output_again() {
        let speech = Speech::default();
        let light = Grounds {
            status: Some(status(json!({
                "emergency": true, "emergency_state": "active", "emergency_controls": 1,
            }))),
            frame: Some(reasons(&["emergency", "hardware", "hardware"])),
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.state_emergency(), Tone::Bad, Icon::Emergency)
        );
    }

    /// "puts an unacknowledged alarm over a hand-over to the board".
    #[test]
    fn puts_an_unacknowledged_alarm_over_a_hand_over_to_the_board() {
        let speech = Speech::default();
        let light = Grounds {
            status: Some(status(
                json!({ "regulating": false, "holding": "released" }),
            )),
            alarms: vec![an_alarm(json!({}))],
            ..calm()
        }
        .light();
        assert_eq!(light.word, speech.alarms_unacknowledged(1));
    }

    /// "says the readings are stale while frames stop and the pipe stands":
    /// over the hand-over and a blind output.
    #[test]
    fn says_the_readings_are_stale_while_frames_stop_and_the_pipe_stands() {
        let speech = Speech::default();
        let light = Grounds {
            overdue: true,
            status: Some(status(
                json!({ "regulating": false, "holding": "released" }),
            )),
            frame: Some(reasons(&["curve", "blind", "curve"])),
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.state_overdue(), Tone::Warn, Icon::Warning)
        );
    }

    /// "puts the emergency, and an alarm nobody acknowledged, over stale
    /// readings".
    #[test]
    fn puts_the_emergency_and_an_alarm_nobody_acknowledged_over_stale_readings() {
        let speech = Speech::default();
        assert_eq!(
            Grounds {
                overdue: true,
                status: Some(status(json!({ "emergency": true }))),
                ..calm()
            }
            .light(),
            lit(speech.state_emergency(), Tone::Bad, Icon::Emergency)
        );
        assert_eq!(
            Grounds {
                overdue: true,
                alarms: vec![an_alarm(json!({ "priority": "high" }))],
                ..calm()
            }
            .light(),
            Light {
                outline: true,
                ..lit(speech.alarms_unacknowledged(1), Tone::Bad, Icon::Warning)
            }
        );
    }

    /// "says no connection rather than stale readings once the pipe is
    /// gone". Without a connection the model reads no frame as overdue
    /// (`overdue_since`), so the case's two grounds are both here.
    #[test]
    fn says_no_connection_rather_than_stale_readings_once_the_pipe_is_gone() {
        let speech = Speech::default();
        let light = Grounds {
            connected: false,
            overdue: true,
            ..calm()
        }
        .light();
        assert_eq!(light.word, speech.state_disconnected());
    }

    /// "says the BIOS controls every fan once regulation is handed over" -
    /// over the warnings.
    #[test]
    fn says_the_bios_controls_every_fan_once_regulation_is_handed_over() {
        let speech = Speech::default();
        let light = Grounds {
            status: Some(status(
                json!({ "regulating": false, "holding": "released" }),
            )),
            frame: Some(reasons(&["hardware", "hardware", "hardware"])),
            warnings: vec!["driver_missing"],
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.state_released(), Tone::Warn, Icon::Control)
        );
    }

    /// The count in amber: what the light says of three outputs on their
    /// curves with something amiss.
    fn amber() -> Light {
        lit(
            Speech::default().regulated_of(3, 3),
            Tone::Warn,
            Icon::Warning,
        )
    }

    /// "counts in amber while another program writes to an output".
    #[test]
    fn counts_in_amber_while_another_program_writes_to_an_output() {
        let speech = Speech::default();
        let light = Grounds {
            frame: Some(reasons(&["foreign", "curve", "curve"])),
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.regulated_of(2, 3), Tone::Warn, Icon::Warning)
        );
    }

    /// "does not warn about a read-only output with its board".
    #[test]
    fn does_not_warn_about_a_read_only_output_with_its_board() {
        let speech = Speech::default();
        let light = Grounds {
            layout: Some(outputs(&["a", "ro-b"])),
            frame: Some(reasons(&["curve", "blind"])),
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.regulated_of(1, 1), Tone::Good, Icon::Check)
        );
    }

    /// "counts in amber while the emergency rule has lost its source".
    #[test]
    fn counts_in_amber_while_the_emergency_rule_has_lost_its_source() {
        let light = Grounds {
            status: Some(status(json!({ "emergency_state": "source_lost" }))),
            ..calm()
        }
        .light();
        assert_eq!(light, amber());
    }

    /// "counts in amber while another program holds the bus".
    #[test]
    fn counts_in_amber_while_another_program_holds_the_bus() {
        let light = Grounds {
            status: Some(status(json!({ "busy": ["lpc/nct6798d"] }))),
            ..calm()
        }
        .light();
        assert_eq!(light, amber());
    }

    /// "counts in amber while the service lists a warning".
    #[test]
    fn counts_in_amber_while_the_service_lists_a_warning() {
        let light = Grounds {
            warnings: vec!["driver_missing"],
            ..calm()
        }
        .light();
        assert_eq!(light, amber());
    }

    /// "says it is limited where something is amiss and nothing can be
    /// counted": no writable output, and a warning before the first frame.
    #[test]
    fn says_it_is_limited_where_something_is_amiss_and_nothing_can_be_counted() {
        let speech = Speech::default();
        let limited = lit(speech.state_limited(), Tone::Warn, Icon::Warning);
        assert_eq!(
            Grounds {
                layout: Some(outputs(&["ro-a"])),
                frame: Some(reasons(&["hardware"])),
                warnings: vec!["driver_missing"],
                ..calm()
            }
            .light(),
            limited
        );
        assert_eq!(
            Grounds {
                frame: None,
                warnings: vec!["driver_missing"],
                ..calm()
            }
            .light(),
            limited
        );
    }

    /// "says only readings are taken where no output is writable" - and on
    /// a machine with no output at all.
    #[test]
    fn says_only_readings_are_taken_where_no_output_is_writable() {
        let speech = Speech::default();
        let readings = lit(speech.state_readings_only(), Tone::Neutral, Icon::Sensor);
        assert_eq!(
            Grounds {
                layout: Some(outputs(&["ro-a", "ro-b"])),
                frame: Some(reasons(&["hardware", "hardware"])),
                ..calm()
            }
            .light(),
            readings
        );
        assert_eq!(
            Grounds {
                layout: Some(Vec::new()),
                frame: Some(Vec::new()),
                ..calm()
            }
            .light(),
            readings
        );
    }

    /// "counts the emergency's and the calibration's outputs as held".
    #[test]
    fn counts_the_emergency_s_and_the_calibration_s_outputs_as_held() {
        let speech = Speech::default();
        let light = Grounds {
            frame: Some(reasons(&["emergency", "calibration", "manual"])),
            ..calm()
        }
        .light();
        assert_eq!(
            light,
            lit(speech.regulated_of(3, 3), Tone::Good, Icon::Check)
        );
    }

    /// The safeguards of a model with this status and these warnings
    /// ([`safeguards_of`]); no warnings is a description
    /// that names none, `None` no description at all.
    fn guarded(status: Option<SystemStatus>, warnings: Option<&[&str]>) -> Safeguards {
        let model = Model {
            status,
            info: warnings.map(|warnings| {
                serde_json::from_value(json!({
                    "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
                    "chips": [], "warnings": warnings,
                }))
                .expect("a description")
            }),
            ..Model::default()
        };
        safeguards_of(&model)
    }

    /// "the service's safeguards": "are active where the service is
    /// connected and says neither is missing".
    #[test]
    fn are_active_where_the_service_is_connected_and_says_neither_is_missing() {
        let calm = || Some(status(json!({})));
        assert_eq!(guarded(calm(), Some(&[])), Safeguards::Active);
        assert_eq!(guarded(calm(), None), Safeguards::Active);
        assert_eq!(
            guarded(calm(), Some(&["emergency_unarmed", "driver_outdated"])),
            Safeguards::Active
        );
        // A machine with nothing to drive has them running all the same.
        assert_eq!(
            guarded(
                Some(status(
                    json!({ "regulating": false, "holding": "no_control" })
                )),
                Some(&[])
            ),
            Safeguards::Active
        );
    }

    /// "are missing where the service says `unguarded`, as a warning or as
    /// its reason".
    #[test]
    fn are_missing_where_the_service_says_unguarded_as_a_warning_or_as_its_reason() {
        assert_eq!(
            guarded(Some(status(json!({}))), Some(&["unguarded"])),
            Safeguards::Missing
        );
        assert_eq!(
            guarded(
                Some(status(
                    json!({ "regulating": false, "holding": "unguarded" })
                )),
                None
            ),
            Safeguards::Missing
        );
    }

    /// A data directory the service could not secure (ADR-0221) takes
    /// nothing over, as `unguarded` does - but the watchdog and the standby
    /// message run, and the safeguards say what is true of them. Why
    /// nothing is regulated is the holding line's and the warning's to say.
    #[test]
    fn stay_active_where_only_the_data_directory_is_unsafe() {
        assert_eq!(
            guarded(
                Some(status(
                    json!({ "regulating": false, "holding": "data_directory_unsafe" })
                )),
                Some(&["data_directory_unsafe"])
            ),
            Safeguards::Active
        );
    }

    /// "are unknown without a status, whatever a description from before
    /// said".
    #[test]
    fn are_unknown_without_a_status_whatever_a_description_from_before_said() {
        assert_eq!(guarded(None, None), Safeguards::Unknown);
        assert_eq!(guarded(None, Some(&["unguarded"])), Safeguards::Unknown);
        assert_eq!(guarded(None, Some(&[])), Safeguards::Unknown);
    }
}
