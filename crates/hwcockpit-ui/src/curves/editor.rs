// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The curve editor's state.
//!
//! The configuration as the service has it, the one being edited, what is
//! chosen, and the stack that makes a change undoable. The page reads it and
//! calls it; nothing keeps a second copy, because two copies of an unsaved
//! document is how an editor loses a change.
//!
//! **The documents are the configuration's own types** (`Config`), so every
//! kind of curve, every output's settings and every custom sensor goes out
//! with `config.put` as it came in with `config.get`, whichever part of the
//! page edits it - the parameters of each kind and the custom sensors
//! change this draft through [`Curves::replace`] like the plot does.
//!
//! **What is stored comes from the bridge**, not from an ask of the page's
//! own: the bridge reads the configuration as it connects, after every
//! `config.changed` and after every store of this window
//! (`STORES_A_CONFIGURATION` in `bridge.rs`), and the model keeps it whole
//! (`Profiles::stored`). [`Curves::follow`] takes it up: a revision this
//! editor stored is passed over, and every other one is merged into the
//! draft part by part (`merging.rs`, ADR-0243) - what the draft did not
//! change taken from it, what it changed kept, a part both changed a
//! conflict of that curve, output, custom sensor or profile, kept as the
//! draft has it until somebody decides ([`Curves::keep_mine`],
//! [`Curves::take_stored`]); "Übernehmen" waits for that alone. The draft
//! then stands on the new revision, and so do the documents on the undo
//! and redo stacks and the one a take-back puts back: a step back never
//! takes back what was stored elsewhere. Where the revision came from is
//! the bridge's word (`Model::stored_here`): one this window stored on
//! another page - the page "Ausgänge", a profile put in force from the
//! tray, the overview, the tabs or the palette - is merged without a word;
//! one from another window, the command line or the file is said
//! ([`Curves::elsewhere`]) where something was unsaved. "Neu laden" puts
//! what is stored in place of the draft as one step ([`Curves::reload`]),
//! asked first by the page.
//!
//! **Asked through the bridge's desk** (`requests.rs`): `config.put` with
//! its question of ADR-0039 and the take-back after it, and the running
//! check `config.validate`, four tenths of a second after the draft last
//! changed (`CHECK_MS`), whose answer a newer ask overtakes. A store empties
//! both stacks; a take-back that went through leaves the edit it took back
//! on the redo stack, one "Wiederholen" away (ADR-0242).
//!
//! The parameters' column (part B) changes the outputs' settings through
//! [`Curves::allow_standing`] and [`Curves::set_fallback`] - save allowing an
//! output to stand still where only the right to manage may and the session
//! lacks it: that is carried out at once by the command line run elevated,
//! one prompt, and not kept in the draft ([`Curves::allow_standing_elevated`],
//! ADR-0263); the revision it stores comes into the draft by
//! the merge as any other client's, without a word that it came from
//! elsewhere. "Lüfter dieser
//! Kurve" (part C) which outputs follow a curve through [`Curves::assign`]
//! and [`Curves::release`]; the custom sensors (part C) are chosen, made,
//! changed and taken out through [`Curves::choose_sensor`],
//! [`Curves::add_sensor`], [`Curves::replace_sensor`] and
//! [`Curves::remove_sensor`]. The list's menus and the tabs' make, copy and
//! delete curves and profiles through [`Curves::add`],
//! [`Curves::add_from`], [`Curves::duplicate`], [`Curves::copy_to`],
//! [`Curves::remove`], [`Curves::add_profile`], [`Curves::rename_profile`]
//! and [`Curves::remove_profile`] (ADR-0192, ADR-0193). Each is one
//! [`Curves::remember`] of a changed document: held in the draft until
//! "Übernehmen" sends it with `config.put`, undone with Ctrl+Z.

use hwcockpit_ipc::methods;
use std::collections::BTreeMap;

use hwcockpit_config::{Config, CurveDef, CustomSensor, FloorChange, Issue, Level, Mode};
use hwcockpit_ipc::ConfigResult;
use serde_json::Value;

use super::copying::{
    change_count, curves_in, fans_in, mixes_taking, released, with_curve_copy, without_curve,
};
use super::derivations::{carried_warnings, curve_warnings, with_brought};
use super::making::{MAX_ID, SUFFIX_ROOM, Template, blank, fresh, slug, template_shape};
use super::merging::{Part, Subject, differs, merge, taken};
use super::names::free_name;
use super::profiles::{
    MAX_PROFILES, delete_refusal, name_refusal, profile_id, with_profile, with_profile_name,
    without_profile,
};
use super::steps::{Step, What, step_of};
use crate::bridge::{Failure, FailureCode};
use crate::requests::{Answer, Reply, Requests};
use crate::words::locale::Locale;

/// How many steps back the editor remembers (`UNDO_DEPTH`).
const UNDO_DEPTH: usize = 50;

/// How long the draft has to stand still before it is checked, in seconds
/// (`CHECK_MS`, ADR-0039).
pub(crate) const CHECK_S: f64 = 0.4;

/// One document on the undo or redo stack, and what the step to it did.
#[derive(Debug, Clone)]
struct Done {
    doc: Config,
    step: Step,
}

/// What became of an ask to store (`Applied`), and of a take-back.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outcome {
    /// Stored: what stood before is [`Curves::before`], what stands now
    /// [`Curves::saved`], and the page reads off the two whether the store
    /// is heard (`store_heard` in `crate::outputs`, ADR-0242).
    Stored,
    /// The service asks about warnings first (ADR-0039).
    Warned,
    /// Refused or failed; `trouble` says why.
    Refused,
    /// The take-back went through, or did not.
    Reverted(bool),
}

/// What is out with the service and not answered yet.
#[derive(Debug, Clone)]
enum Sending {
    /// A store of this draft.
    Apply { draft: Config },
    /// A take-back of this document.
    Revert { document: Config },
}

/// The editor's state (`Curves`).
#[derive(Debug, Default)]
pub(crate) struct Curves {
    /// The configuration as the service has it, its revision the answer's.
    saved: Option<Config>,
    /// The one being edited: a separate copy, never an alias of `saved`.
    draft: Option<Config>,
    /// Identifier of the curve on the workbench.
    pub(crate) chosen: Option<String>,
    /// Identifier of the custom sensor on the workbench (ADR-0022): at
    /// most one of the two is set, because the workbench shows one thing at a
    /// time.
    pub(crate) chosen_sensor: Option<String>,
    /// The selected support point.
    pub(crate) point: Option<usize>,
    /// Why the last request did not go through.
    pub(crate) trouble: Option<Failure>,
    /// A revision another window, the command line or the file stored
    /// while something here was unsaved, merged into the draft (ADR-0243);
    /// or the one a store collided with, until it has come.
    pub(crate) elsewhere: Option<u64>,
    /// The parts the draft and a store elsewhere both changed, differently,
    /// not decided yet (ADR-0243): the draft holds its own for each, and
    /// "Übernehmen" waits.
    conflicts: Vec<Part>,
    past: Vec<Done>,
    future: Vec<Done>,
    /// What was stored before the last store, for the take-back.
    before: Option<Config>,
    /// The document the service last refused, for the places of its issues.
    refused: Option<Config>,
    /// The warnings the last store was answered with, until answered.
    pub(crate) warnings_to_accept: Option<Vec<Issue>>,
    /// The document the running check was last answered for, and what came
    /// back.
    checked: Option<Config>,
    checked_issues: Vec<Issue>,
    /// Which check is the newest, and the draft it was asked about.
    checking: u64,
    asked: Option<Config>,
    /// When the draft last changed, in the window's seconds, while a check
    /// for it is still to be asked.
    check_due: Option<f64>,
    /// Whether a run of continuing changes is still going.
    running: bool,
    /// What is out with the service.
    sending: Option<Sending>,
    /// The revisions this window stored, which come back through the bridge
    /// and are not somebody else's.
    own: Vec<u64>,
    /// An output being allowed to stand still by the command line run
    /// elevated (ADR-0263), by the number of the errand, while Windows asks
    /// or the answer has not come.
    pub(crate) elevating: Option<(u64, String)>,
    elevated: u64,
    /// Why the last such change did not happen, by the output, until the
    /// next try there.
    pub(crate) elevation_refused: Option<(String, FailureCode)>,
    /// The change the command line was asked for and whose revision has not
    /// come: the revision that brings it is this window's doing, merged
    /// without a word that it came from elsewhere.
    expected: Option<(String, FloorChange)>,
}

impl Curves {
    /// Whether the configuration has arrived (`ready`).
    pub(crate) fn ready(&self) -> bool {
        self.draft.is_some()
    }

    /// Whether a request is in flight (`busy`).
    pub(crate) fn busy(&self) -> bool {
        self.sending.is_some()
    }

    /// The draft.
    pub(crate) fn draft(&self) -> Option<&Config> {
        self.draft.as_ref()
    }

    /// What is stored.
    pub(crate) fn saved(&self) -> Option<&Config> {
        self.saved.as_ref()
    }

    /// What was stored before the last store, until it is taken back: what
    /// the take-back puts back, and what the page reads off whether the
    /// store is heard (ADR-0242).
    pub(crate) fn before(&self) -> Option<&Config> {
        self.before.as_ref()
    }

    /// Whether the draft differs from what is stored (`dirty`).
    pub(crate) fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// How many changes the draft holds (`changes`).
    pub(crate) fn changes(&self) -> usize {
        if self.dirty() {
            change_count(self.saved.as_ref(), self.draft.as_ref())
        } else {
            0
        }
    }

    /// The chosen curve of the draft (`curve`).
    pub(crate) fn curve(&self) -> Option<&CurveDef> {
        let chosen = self.chosen.as_deref()?;
        self.draft
            .as_ref()?
            .curves
            .iter()
            .find(|curve| curve.id() == chosen)
    }

    /// The same curve as it is stored, for the ghost line (`ghost`).
    pub(crate) fn ghost(&self) -> Option<&CurveDef> {
        let chosen = self.chosen.as_deref()?;
        self.saved
            .as_ref()?
            .curves
            .iter()
            .find(|curve| curve.id() == chosen)
    }

    /// What the next undo takes back, and the next redo does again.
    pub(crate) fn undo_step(&self) -> Option<&Step> {
        self.past.last().map(|done| &done.step)
    }

    pub(crate) fn redo_step(&self) -> Option<&Step> {
        self.future.last().map(|done| &done.step)
    }

    /// What the running check warned about each curve, by its identifier.
    pub(crate) fn warnings_by_curve(&self) -> BTreeMap<String, Vec<Issue>> {
        curve_warnings(
            &self.checked_issues,
            self.checked.as_ref().map_or(&[], |checked| &checked.curves),
        )
    }

    /// The controls following that curve in the profile it belongs to
    /// (`follows`), read from the draft.
    pub(crate) fn follows(&self, id: &str) -> Vec<String> {
        let config = self.draft.as_ref().or(self.saved.as_ref());
        let Some(curve) =
            config.and_then(|config| config.curves.iter().find(|each| each.id() == id))
        else {
            return Vec::new();
        };
        fans_in(config, Some(curve.profile()), id)
    }

    /// Follows what the bridge has stored: the first document taken whole;
    /// a revision this editor stored passed over; every other one merged
    /// into the draft part by part (`rebase`, ADR-0243). `here`
    /// are the revisions this window stored, as the bridge told them
    /// (`Model::stored_here`): a revision among them is merged without a
    /// word. `now` is the window's clock, for the check of what was taken.
    pub(crate) fn follow(&mut self, stored: Option<&ConfigResult>, here: &[u64], now: f64) {
        let Some(stored) = stored else {
            return;
        };
        let Some(saved) = &self.saved else {
            self.take(stored, now);
            return;
        };
        if stored.revision == saved.revision || self.own.contains(&stored.revision) {
            return;
        }
        // A store of this editor's is on its way, and what is stored now may
        // be that store, read again before its answer came back
        // (`serve_the_window` in `bridge.rs`): looked at again once the
        // answer is in, by when its revision is this editor's own.
        if self.sending.is_some() {
            return;
        }
        let foreign = !here.contains(&stored.revision) && !self.brought_expected(stored);
        self.rebase(stored, foreign, now);
    }

    /// Whether `stored` brings the change the command line was asked for
    /// (ADR-0263): then the revision is this window's doing, and nothing
    /// more is expected.
    fn brought_expected(&mut self, stored: &ConfigResult) -> bool {
        let Some((control, change)) = &self.expected else {
            return false;
        };
        let entry = stored
            .config
            .controls
            .get(control)
            .cloned()
            .unwrap_or_default();
        let brought = change.applied(&entry) == entry;
        if brought {
            self.expected = None;
        }
        brought
    }

    /// Carries the draft onto a revision stored elsewhere (ADR-0243): the
    /// draft merged with it part by part, its conflicts kept to be decided,
    /// and the documents on both stacks and the one a take-back puts back
    /// merged the same way - a step back takes back what was done here,
    /// never what was stored elsewhere. A `foreign` revision - another
    /// window's, the command line's, the file's - is said where something
    /// was unsaved; a conflict a store ran into is over, since the draft
    /// stands on what is stored now.
    fn rebase(&mut self, stored: &ConfigResult, foreign: bool, now: f64) {
        let (Some(base), Some(draft)) = (self.saved.take(), self.draft.take()) else {
            return;
        };
        let mut theirs = stored.config.clone();
        theirs.revision = stored.revision;
        let unsaved = draft != base;
        let merged = merge(&base, &draft, &theirs);
        let onto = |doc: &Config| merge(&base, doc, &theirs).config;
        for done in self.past.iter_mut().chain(self.future.iter_mut()) {
            done.doc = onto(&done.doc);
        }
        self.before = self.before.as_ref().map(onto);
        for part in merged.conflicts {
            if !self.conflicts.contains(&part) {
                self.conflicts.push(part);
            }
        }
        self.draft = Some(merged.config);
        self.saved = Some(theirs);
        if foreign && unsaved {
            self.elsewhere = Some(stored.revision);
        } else if self.elsewhere == Some(stored.revision) {
            // Named by a store that collided with it, and this window's own.
            self.elsewhere = None;
        }
        if self
            .trouble
            .as_ref()
            .is_some_and(|trouble| trouble.code == FailureCode::Conflict)
        {
            self.trouble = None;
        }
        self.changed(now);
        self.settle();
    }

    /// "Neu laden" (ADR-0243): what is stored in place of the draft, as
    /// one step that can be undone - Ctrl+Z brings the draft back. The page
    /// asks first. Nothing while a request is out: what is stored is about
    /// to change.
    pub(crate) fn reload(&mut self, now: f64) {
        let Some(saved) = self.saved.clone() else {
            return;
        };
        if self.draft.is_none() || self.sending.is_some() {
            return;
        }
        if self.dirty() {
            self.remember(saved, false, Some(Step::of(What::Reloaded)), now);
        }
        self.conflicts.clear();
        self.elsewhere = None;
        self.trouble = None;
        self.warnings_to_accept = None;
    }

    /// The curves, outputs, custom sensors and profiles in conflict, each
    /// once, in the order their parts came (ADR-0243).
    pub(crate) fn subjects(&self) -> Vec<Subject> {
        let mut subjects: Vec<Subject> = Vec::new();
        for part in &self.conflicts {
            let subject = part.subject();
            if !subjects.contains(&subject) {
                subjects.push(subject);
            }
        }
        subjects
    }

    /// "Meine behalten": the draft's own version of what was changed here
    /// and elsewhere stands, and "Übernehmen" stores it over what is
    /// stored. Nothing in the draft changes, so it is no step.
    pub(crate) fn keep_mine(&mut self, subject: &Subject) {
        self.conflicts.retain(|part| part.subject() != *subject);
    }

    /// "Gespeicherte übernehmen": what is stored of it in place of the
    /// draft's - only the parts both changed, an output's other settings as
    /// the draft has them -, as one step of undo.
    pub(crate) fn take_stored(&mut self, subject: &Subject, now: f64) {
        let (Some(saved), Some(draft)) = (&self.saved, &self.draft) else {
            return;
        };
        let mut next = draft.clone();
        for part in self
            .conflicts
            .iter()
            .filter(|part| part.subject() == *subject)
        {
            next = taken(&next, saved, part);
        }
        self.conflicts.retain(|part| part.subject() != *subject);
        if next != *draft {
            self.remember(next, false, None, now);
        }
    }

    /// Starts over from what is stored: the first read, the stacks empty.
    pub(crate) fn take(&mut self, stored: &ConfigResult, now: f64) {
        let mut saved = stored.config.clone();
        saved.revision = stored.revision;
        self.draft = Some(saved.clone());
        self.saved = Some(saved);
        self.past.clear();
        self.future.clear();
        self.before = None;
        self.elsewhere = None;
        self.conflicts.clear();
        self.trouble = None;
        self.warnings_to_accept = None;
        // Checked on opening as well: a curve stored by the command line is
        // warned about the moment somebody looks at it. At once rather than
        // after the pause an edit waits, since nobody is editing.
        self.check_due = Some(now - CHECK_S);
        self.settle();
    }

    /// Puts a curve on the workbench, or clears it (`choose`).
    pub(crate) fn choose(&mut self, id: Option<String>) {
        if id == self.chosen && self.chosen_sensor.is_none() {
            return;
        }
        self.chosen = id;
        self.chosen_sensor = None;
        self.point = None;
    }

    /// Puts a custom sensor on the workbench, in place of whatever was there.
    pub(crate) fn choose_sensor(&mut self, id: Option<String>) {
        if id == self.chosen_sensor && self.chosen.is_none() {
            return;
        }
        self.chosen_sensor = id;
        self.chosen = None;
        self.point = None;
    }

    /// The custom sensors of the draft, in stored order.
    pub(crate) fn custom_sensors(&self) -> &[CustomSensor] {
        self.draft
            .as_ref()
            .map_or(&[], |draft| &draft.sensors.custom)
    }

    /// The chosen custom sensor of the draft.
    pub(crate) fn custom_sensor(&self) -> Option<&CustomSensor> {
        let chosen = self.chosen_sensor.as_deref()?;
        self.custom_sensors()
            .iter()
            .find(|sensor| sensor.id() == chosen)
    }

    /// The same sensor as it is stored, if it is: what the
    /// service computes, and so what the value on screen belongs to.
    pub(crate) fn stored_sensor(&self) -> Option<&CustomSensor> {
        let chosen = self.chosen_sensor.as_deref()?;
        self.saved
            .as_ref()?
            .sensors
            .custom
            .iter()
            .find(|sensor| sensor.id() == chosen)
    }

    /// The identifier a new custom sensor of that name would get:
    /// clear of the draft's and of what is stored, so that a sensor removed
    /// in the draft and a new one of its name are two sensors.
    pub(crate) fn id_for(&self, name: &str) -> String {
        let taken: Vec<&str> = self
            .custom_sensors()
            .iter()
            .chain(
                self.saved
                    .as_ref()
                    .map_or(&[][..], |saved| &saved.sensors.custom[..]),
            )
            .map(CustomSensor::id)
            .collect();
        super::making::custom_id(name, &taken)
    }

    /// The draft with that list of custom sensors: an empty
    /// list leaves the section out of the document, as the service writes
    /// it.
    fn with_custom(draft: &Config, custom: Vec<CustomSensor>) -> Config {
        let mut next = draft.clone();
        next.sensors.custom = custom;
        next
    }

    /// A new custom sensor at the end of the list, as one step; says its
    /// identifier (ADR-0022). Nothing where the list holds as
    /// many as the service takes. `temperatures` are what it starts out
    /// reading, best first, from the layout.
    pub(crate) fn add_sensor(
        &mut self,
        kind: &str,
        name: &str,
        temperatures: &[String],
        now: f64,
    ) -> Option<String> {
        let draft = self.draft.as_ref()?;
        let custom = &draft.sensors.custom;
        if custom.len() >= crate::custom::MAX_CUSTOM_SENSORS {
            return None;
        }
        let id = self.id_for(name);
        let mut list = custom.clone();
        list.push(crate::custom::blank_sensor(kind, &id, name, temperatures));
        let next = Self::with_custom(draft, list);
        self.remember(next, false, None, now);
        Some(id)
    }

    /// A changed custom sensor into the draft, with undo;
    /// `continuing` keeps a name being typed to one step.
    pub(crate) fn replace_sensor(&mut self, sensor: CustomSensor, continuing: bool, now: f64) {
        let Some(draft) = &self.draft else {
            return;
        };
        let Some(at) = draft
            .sensors
            .custom
            .iter()
            .position(|each| each.id() == sensor.id())
        else {
            return;
        };
        let mut list = draft.sensors.custom.clone();
        if let Some(place) = list.get_mut(at) {
            *place = sensor;
        }
        let next = Self::with_custom(draft, list);
        self.remember(next, continuing, None, now);
    }

    /// Takes a custom sensor out, if nothing reads it; true if it went.
    /// Refused a second time here, because the draft may
    /// have changed between the button and the call.
    pub(crate) fn remove_sensor(&mut self, id: &str, now: f64) -> bool {
        let Some(draft) = &self.draft else {
            return false;
        };
        let users = crate::custom::users_of(draft, id);
        if !draft.sensors.custom.iter().any(|each| each.id() == id)
            || !users.curves.is_empty()
            || !users.sensors.is_empty()
        {
            return false;
        }
        let list = draft
            .sensors
            .custom
            .iter()
            .filter(|each| each.id() != id)
            .cloned()
            .collect();
        let next = Self::with_custom(draft, list);
        self.remember(next, false, None, now);
        true
    }

    /// What the service said about each custom sensor, by its identifier,
    /// for as long as the refusal stands.
    pub(crate) fn issues_by_sensor(
        &self,
        locale: &Locale,
    ) -> BTreeMap<String, Vec<crate::custom::SensorIssue>> {
        crate::custom::sensor_issues(
            &self.trouble.as_ref().map(issues_of).unwrap_or_default(),
            self.refused
                .as_ref()
                .map_or(&[], |refused| &refused.sensors.custom),
            locale,
        )
    }

    /// What the service said about the custom sensors as a whole,
    /// in `locale`'s language.
    pub(crate) fn list_problems(&self, locale: &Locale) -> Vec<String> {
        crate::custom::list_issues(
            &self.trouble.as_ref().map(issues_of).unwrap_or_default(),
            locale,
        )
    }

    /// The document the service last refused, which the places of its
    /// issues are named from (`refused`).
    pub(crate) fn refused(&self) -> Option<&Config> {
        self.refused.as_ref()
    }

    /// Puts outputs on a curve in one profile, as one step (`assign`,
    /// ADR-0190): an output that follows another curve there is moved, since
    /// a profile holds one mode per output. A curve or a profile the draft
    /// does not hold, a curve of another profile, and outputs already on this
    /// curve are passed over; nothing to do is no step.
    pub(crate) fn assign(&mut self, profile: &str, controls: &[String], curve: &str, now: f64) {
        let Some(draft) = &self.draft else {
            return;
        };
        let Some(at) = draft.profiles.iter().position(|each| each.id == profile) else {
            return;
        };
        if !draft
            .curves
            .iter()
            .any(|each| each.id() == curve && each.profile() == profile)
        {
            return;
        }
        let mut next = draft.clone();
        let Some(target) = next.profiles.get_mut(at) else {
            return;
        };
        let mut changed = false;
        for control in controls {
            let follows = matches!(
                target.assignments.get(control),
                Some(Mode::Curve { curve: followed }) if followed == curve
            );
            if follows {
                continue;
            }
            target.assignments.insert(
                control.clone(),
                Mode::Curve {
                    curve: curve.to_owned(),
                },
            );
            changed = true;
        }
        if changed {
            self.remember(next, false, None, now);
        }
    }

    /// Takes an output off whatever it follows in one profile and hands it
    /// back to its board (`release`, ADR-0190), written as the stored
    /// document has it: `auto` where the
    /// stored profile names the output, no entry where it does not.
    pub(crate) fn release(&mut self, profile: &str, control: &str, now: f64) {
        let Some(draft) = &self.draft else {
            return;
        };
        let Some(at) = draft.profiles.iter().position(|each| each.id == profile) else {
            return;
        };
        let mut next = draft.clone();
        let Some(target) = next.profiles.get_mut(at) else {
            return;
        };
        match target.assignments.get(control) {
            None | Some(Mode::Auto) => return,
            Some(_) => {}
        }
        let stored = self
            .saved
            .as_ref()
            .and_then(|saved| saved.profiles.iter().find(|each| each.id == profile));
        target.assignments = released(&target.assignments, control, stored);
        self.remember(next, false, None, now);
    }

    /// A changed curve into the draft, with undo (`replace`); `continuing`
    /// keeps a run - a drag, a run of arrow keys - to one step.
    pub(crate) fn replace(&mut self, curve: CurveDef, continuing: bool, now: f64) {
        let Some(draft) = &self.draft else {
            return;
        };
        let Some(at) = draft.curves.iter().position(|each| each.id() == curve.id()) else {
            return;
        };
        let mut next = draft.clone();
        if let Some(place) = next.curves.get_mut(at) {
            *place = curve;
        }
        self.remember(next, continuing, None, now);
    }

    /// Allows or forbids one output to stand still (F-031,
    /// F-032): a change of the output in the same document, one step of
    /// undo. Never a release for a pump (ADR-0019).
    pub(crate) fn allow_standing(&mut self, control: &str, allowed: bool, now: f64) {
        let Some(draft) = &self.draft else {
            return;
        };
        let before = draft.controls.get(control).cloned().unwrap_or_default();
        if allowed && before.role == Some(hwcockpit_config::FanRole::Pump) {
            return;
        }
        let mut next = draft.clone();
        next.controls.insert(
            control.to_owned(),
            hwcockpit_config::ControlConfig {
                zero_rpm_allowed: Some(allowed),
                ..before
            },
        );
        self.remember(next, false, None, now);
    }

    /// Whether allowing `control` to stand still takes away a floor the
    /// stored configuration holds (ADR-0225) - judged as the service
    /// judges it, against what is stored (`hwcockpit_config::takes_a_floor_away`).
    /// Only the right to manage may; a session without it hands the change
    /// to the command line ([`Curves::allow_standing_elevated`]).
    pub(crate) fn standing_takes_manage(&self, control: &str) -> bool {
        let before = self
            .saved
            .as_ref()
            .and_then(|saved| saved.controls.get(control));
        let after = FloorChange::MayStand.applied(&before.cloned().unwrap_or_default());
        hwcockpit_config::takes_a_floor_away(before, Some(&after))
    }

    /// Allows `control` to stand still through the command line run elevated -
    /// `floor <control> may-stand`, one prompt (ADR-0263) -, at once and not in
    /// the draft. What the draft holds for it goes back to what is stored
    /// first, as one step, so that the revision the command line stores comes
    /// into the draft by the merge without a conflict with an earlier tick
    /// here. One at a time: a second press while Windows asks would put a
    /// second prompt behind the first.
    pub(crate) fn allow_standing_elevated(
        &mut self,
        control: &str,
        requests: &mut Requests,
        now: f64,
    ) {
        if self.elevating.is_some() {
            return;
        }
        let (Some(saved), Some(draft)) = (&self.saved, &self.draft) else {
            return;
        };
        let stored = saved
            .controls
            .get(control)
            .and_then(|entry| entry.zero_rpm_allowed);
        if let Some(entry) = draft.controls.get(control)
            && entry.zero_rpm_allowed != stored
        {
            let mut next = draft.clone();
            if let Some(entry) = next.controls.get_mut(control) {
                entry.zero_rpm_allowed = stored;
            }
            self.remember(next, false, None, now);
        }
        self.elevated += 1;
        self.elevating = Some((self.elevated, control.to_owned()));
        self.elevation_refused = None;
        self.expected = Some((control.to_owned(), FloorChange::MayStand));
        requests.run(
            crate::requests::Errand::Floor {
                control: control.to_owned(),
                change: FloorChange::MayStand,
            },
            Reply::StandingAllowed(self.elevated),
        );
    }

    /// What came of it: done, the revision to come by the merge where it has
    /// not already; or why not, the draft as it was.
    pub(crate) fn standing_answered(&mut self, number: u64, answer: &Answer) {
        let Some((_, control)) = self.elevating.take_if(|(asked, _)| *asked == number) else {
            return;
        };
        match answer {
            Ok(_) => {
                // Come already, or never coming: nothing more to wait for.
                let held = self
                    .saved
                    .as_ref()
                    .and_then(|saved| saved.controls.get(&control))
                    .is_some_and(|entry| entry.zero_rpm_allowed == Some(true));
                if held {
                    self.expected = None;
                }
            }
            Err(failure) => {
                self.expected = None;
                self.elevation_refused = Some((control, failure.code));
            }
        }
    }

    /// Sets what one output does without a reading (ADR-0025): a fixed duty,
    /// already held to its floor, or nothing for the board's own control -
    /// written as the stored document has it, so that a switch to a fixed
    /// duty and back is no change at all.
    pub(crate) fn set_fallback(&mut self, control: &str, fixed: Option<f64>, now: f64) {
        let Some(draft) = &self.draft else {
            return;
        };
        let mut entry = draft.controls.get(control).cloned().unwrap_or_default();
        let stored = self
            .saved
            .as_ref()
            .and_then(|saved| saved.controls.get(control));
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a duty, stored as the configuration's f32"
        )]
        let fixed = fixed.map(|fixed| fixed as f32);
        entry.on_error = match fixed {
            Some(fixed) => Some(hwcockpit_config::OnError::Fixed(fixed)),
            None if stored.and_then(|stored| stored.on_error)
                == Some(hwcockpit_config::OnError::HardwareAuto) =>
            {
                Some(hwcockpit_config::OnError::HardwareAuto)
            }
            None => None,
        };
        let mut next = draft.clone();
        if entry == hwcockpit_config::ControlConfig::default() && stored.is_none() {
            next.controls.remove(control);
        } else {
            next.controls.insert(control.to_owned(), entry);
        }
        self.remember(next, false, None, now);
    }

    /// Whether a custom sensor exists only in the draft (`pending`).
    pub(crate) fn pending(&self, id: &str) -> bool {
        !self
            .saved
            .as_ref()
            .is_some_and(|saved| saved.sensors.custom.iter().any(|each| each.id() == id))
    }

    /// What the service refused about an output's error behaviour, by the
    /// output's identifier: the issues of the last
    /// refusal whose path is `controls[<id>].on_error`.
    pub(crate) fn fallback_issues(&self) -> BTreeMap<String, Vec<Issue>> {
        let mut placed: BTreeMap<String, Vec<Issue>> = BTreeMap::new();
        for issue in self.trouble.as_ref().map(issues_of).unwrap_or_default() {
            let Some(rest) = issue.path.strip_prefix("controls[") else {
                continue;
            };
            let Some((id, after)) = rest.split_once(']') else {
                continue;
            };
            if id.is_empty() || !(after == ".on_error" || after.starts_with(".on_error.")) {
                continue;
            }
            placed.entry(id.to_owned()).or_default().push(issue);
        }
        placed
    }

    /// A curve under a new name, its identifier kept (`rename`): an empty
    /// name or the same one is no change.
    pub(crate) fn rename(&mut self, id: &str, name: &str, now: f64) {
        let wanted = name.trim();
        let Some(curve) = self
            .draft
            .as_ref()
            .and_then(|draft| draft.curves.iter().find(|each| each.id() == id))
        else {
            return;
        };
        if wanted.is_empty() || wanted == curve.name() {
            return;
        }
        let mut renamed = curve.clone();
        renamed.set_name(wanted);
        self.replace(renamed, false, now);
    }

    /// A new curve of a kind in `profile`, as one step; says its identifier
    /// (`add`). `called` is what it should be called - what it reads or
    /// drives -, the kind's word where it says nothing; the name is numbered
    /// against the profile's curves as well as the identifier.
    /// Nothing for a profile the draft does not hold.
    #[expect(
        clippy::too_many_arguments,
        reason = "the kind, the profile, what it starts on, its name and the clock, as `add` takes them"
    )]
    pub(crate) fn add(
        &mut self,
        kind: &str,
        profile: &str,
        sensor: Option<&str>,
        control: Option<&str>,
        called: Option<&str>,
        fallback: &str,
        now: f64,
    ) -> Option<String> {
        self.insert(profile, called, fallback, now, |id, name| {
            blank(kind, id, name, profile, sensor, control)
        })
    }

    /// A new graph out of a template, as one step; says its identifier:
    /// a preset's points and hysteresis - the case's
    /// shape where `air` says the sensor reads the air in the case - or the
    /// plain shape. Named and numbered as [`Curves::add`] names a curve;
    /// `fallback` is the word of a graph.
    #[expect(
        clippy::too_many_arguments,
        reason = "the template, the profile, the sensor, its name and the clock"
    )]
    pub(crate) fn add_from(
        &mut self,
        template: Template,
        profile: &str,
        sensor: Option<&str>,
        called: Option<&str>,
        air: bool,
        fallback: &str,
        now: f64,
    ) -> Option<String> {
        self.insert(profile, called, fallback, now, |id, name| {
            let (points, hysteresis) = template_shape(template, air);
            Some(CurveDef::Graph {
                id: id.to_owned(),
                name: name.to_owned(),
                profile: profile.to_owned(),
                sensor: sensor.unwrap_or_default().to_owned(),
                points,
                hysteresis,
                output: hwcockpit_config::Output::Percent,
            })
        })
    }

    /// Puts a curve made by `build` at the end of the draft, under a name
    /// its profile has no other curve of and an identifier nothing else
    /// answers to. Nothing for a profile the draft does not hold:
    /// the service would refuse the curve.
    fn insert(
        &mut self,
        profile: &str,
        called: Option<&str>,
        fallback: &str,
        now: f64,
        build: impl FnOnce(&str, &str) -> Option<CurveDef>,
    ) -> Option<String> {
        let draft = self.draft.as_ref()?;
        if !draft.profiles.iter().any(|each| each.id == profile) {
            return None;
        }
        let wanted = called.map(str::trim).unwrap_or_default();
        let names: Vec<&str> = curves_in(Some(draft), Some(profile))
            .iter()
            .map(|curve| curve.name())
            .collect();
        let name = free_name(if wanted.is_empty() { fallback } else { wanted }, &names);
        let taken: Vec<&str> = draft.curves.iter().map(CurveDef::id).collect();
        let id = fresh(&slug(&name, "curve", MAX_ID - SUFFIX_ROOM), &taken, "-");
        let curve = build(&id, &name)?;
        let mut next = draft.clone();
        next.curves.push(curve);
        self.remember(next, false, None, now);
        Some(id)
    }

    /// Takes a curve out of the draft and hands the fans that follow it back
    /// to their board in its profile, as one step; true if it went
    /// (`remove`, ADR-0193). Refused while a mix takes it - which
    /// curve the mix combines instead is a decision of its own -, a second
    /// time here because the draft may have changed since the menu.
    pub(crate) fn remove(&mut self, id: &str, now: f64) -> bool {
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        if !draft.curves.iter().any(|each| each.id() == id)
            || !mixes_taking(Some(draft), id).is_empty()
        {
            return false;
        }
        let next = without_curve(draft, id, self.saved.as_ref());
        self.remember(next, false, None, now);
        true
    }

    /// A copy of a curve in a profile, as one step; says its identifier
    /// (ADR-0193): the curve alone, " (2)" on a name
    /// taken there, a combination with copies of its inputs.
    pub(crate) fn copy_to(&mut self, id: &str, profile: &str, now: f64) -> Option<String> {
        let draft = self.draft.as_ref()?;
        let stored: Vec<String> = self.saved.as_ref().map_or_else(Vec::new, |saved| {
            saved
                .curves
                .iter()
                .map(|curve| curve.id().to_owned())
                .collect()
        });
        let (next, made) = with_curve_copy(draft, id, profile, &stored)?;
        self.remember(next, false, None, now);
        Some(made)
    }

    /// A copy of a curve right after it in the list, as one step; says its
    /// identifier (`duplicate`). Everything of the original but who
    /// uses it - nothing follows the copy until somebody assigns it -, named
    /// `called` ("Kopie von …") with " (2)" where its profile has that name.
    pub(crate) fn duplicate(&mut self, id: &str, called: &str, now: f64) -> Option<String> {
        let draft = self.draft.as_ref()?;
        let at = draft.curves.iter().position(|each| each.id() == id)?;
        let original = draft.curves.get(at)?;
        let names: Vec<&str> = curves_in(Some(draft), Some(original.profile()))
            .iter()
            .map(|curve| curve.name())
            .collect();
        let name = free_name(called, &names);
        let taken: Vec<&str> = draft.curves.iter().map(CurveDef::id).collect();
        let copy_id = fresh(&slug(&name, "curve", MAX_ID - SUFFIX_ROOM), &taken, "-");
        let mut copy = original.clone();
        copy.set_id(copy_id.clone());
        copy.set_name(name);
        let mut next = draft.clone();
        next.curves.insert(at + 1, copy);
        self.remember(next, false, None, now);
        Some(copy_id)
    }

    /// A new profile at the end of the draft, as one step; says its
    /// identifier (ADR-0192): a copy of `from`'s, or every
    /// output with its board. Nothing where the name is refused or the
    /// document holds as many profiles as the service takes. The identifier
    /// is made from the name once, clear of the draft's and of what is
    /// stored.
    pub(crate) fn add_profile(
        &mut self,
        name: &str,
        from: Option<&str>,
        now: f64,
    ) -> Option<String> {
        let draft = self.draft.as_ref()?;
        if name_refusal(Some(draft), name, None).is_some() || draft.profiles.len() >= MAX_PROFILES {
            return None;
        }
        let taken: Vec<&str> = draft
            .profiles
            .iter()
            .chain(self.saved.iter().flat_map(|saved| saved.profiles.iter()))
            .map(|profile| profile.id.as_str())
            .collect();
        let id = profile_id(name, &taken);
        let next = with_profile(draft, &id, name, from);
        self.remember(next, false, None, now);
        Some(id)
    }

    /// Calls a profile something else, as one step; its identifier stays.
    /// False where the name is refused; the same name
    /// again is no step.
    pub(crate) fn rename_profile(&mut self, id: &str, name: &str, now: f64) -> bool {
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        let Some(profile) = draft.profiles.iter().find(|each| each.id == id) else {
            return false;
        };
        if name_refusal(Some(draft), name, Some(id)).is_some() {
            return false;
        }
        if profile.name == name.trim() {
            return true;
        }
        let next = with_profile_name(draft, id, name);
        self.remember(next, false, None, now);
        true
    }

    /// Deletes a profile and its curves from the draft, as one step
    /// (ADR-0192): never the running one, never the last.
    pub(crate) fn remove_profile(&mut self, id: &str, now: f64) -> bool {
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        if !draft.profiles.iter().any(|each| each.id == id)
            || delete_refusal(Some(draft), id).is_some()
        {
            return false;
        }
        let next = without_profile(draft, id);
        self.remember(next, false, None, now);
        true
    }

    /// Ends a run of continuing changes.
    pub(crate) fn end_step(&mut self) {
        self.running = false;
    }

    /// Calls off a run of continuing changes and puts back the document from
    /// before it.
    pub(crate) fn cancel_step(&mut self, now: f64) {
        if !self.running {
            return;
        }
        self.running = false;
        if let Some(before) = self.past.pop() {
            self.draft = Some(before.doc);
            self.changed(now);
            self.settle();
        }
    }

    /// Takes the last step back, and puts what it changed on the workbench
    /// (`undo`).
    pub(crate) fn undo(&mut self, now: f64) {
        let (Some(draft), Some(previous)) = (self.draft.take(), self.past.pop()) else {
            return;
        };
        self.running = false;
        self.future.push(Done {
            doc: draft,
            step: previous.step.clone(),
        });
        self.draft = Some(previous.doc);
        self.changed(now);
        self.settle();
        self.bring(&previous.step);
    }

    /// Does the last undone step again (`redo`).
    pub(crate) fn redo(&mut self, now: f64) {
        let (Some(draft), Some(next)) = (self.draft.take(), self.future.pop()) else {
            return;
        };
        self.running = false;
        self.past.push(Done {
            doc: draft,
            step: next.step.clone(),
        });
        self.draft = Some(next.doc);
        self.changed(now);
        self.settle();
        self.bring(&next.step);
    }

    /// Puts the curve a step changed on the workbench, where it still
    /// exists and is not there already.
    fn bring(&mut self, step: &Step) {
        let Some(draft) = &self.draft else {
            return;
        };
        if let Some(curve) = &step.curve
            && Some(curve) != self.chosen.as_ref()
            && draft.curves.iter().any(|each| each.id() == curve)
        {
            self.choose(Some(curve.clone()));
        } else if let Some(sensor) = &step.sensor
            && Some(sensor) != self.chosen_sensor.as_ref()
            && draft.sensors.custom.iter().any(|each| each.id() == sensor)
        {
            self.choose_sensor(Some(sensor.clone()));
        }
    }

    /// Goes back to what is stored, as one step that can be undone
    /// (`discard`).
    pub(crate) fn discard(&mut self, now: f64) {
        let Some(saved) = self.saved.clone() else {
            return;
        };
        if self.draft.is_none() || !self.dirty() {
            return;
        }
        self.remember(saved, false, Some(Step::of(What::Discarded)), now);
        self.trouble = None;
        self.warnings_to_accept = None;
    }

    /// Stores the draft (`apply`): `accepted` is the answer to the question
    /// of ADR-0039 and only ever true on a second ask. False where
    /// nothing was sent - also while a conflict is not decided (ADR-0243).
    pub(crate) fn apply(&mut self, accepted: bool, requests: &mut Requests) -> bool {
        let (Some(saved), Some(draft)) = (&self.saved, &self.draft) else {
            return false;
        };
        if self.sending.is_some() || !self.conflicts.is_empty() {
            return false;
        }
        let params = put_params(saved.revision, draft, accepted);
        self.sending = Some(Sending::Apply {
            draft: draft.clone(),
        });
        requests.ask::<methods::ConfigPutStored>(&params, Reply::CurvesStored);
        true
    }

    /// Puts back what was stored before the last store (`revert`), with the
    /// warnings accepted: it was in force a moment ago.
    pub(crate) fn revert(&mut self, requests: &mut Requests) -> bool {
        let (Some(before), Some(saved)) = (&self.before, &self.saved) else {
            return false;
        };
        if self.sending.is_some() {
            return false;
        }
        let params = put_params(saved.revision, before, true);
        self.sending = Some(Sending::Revert {
            document: before.clone(),
        });
        requests.ask::<methods::ConfigPutStored>(&params, Reply::CurvesReverted);
        true
    }

    /// Asks the running check where the draft has stood still long enough
    /// (ADR-0039); says when the next look is due, in seconds, where one is.
    pub(crate) fn check(&mut self, now: f64, requests: &mut Requests) -> Option<f64> {
        let due = self.check_due?;
        let Some(draft) = &self.draft else {
            self.check_due = None;
            return None;
        };
        if now - due < CHECK_S {
            return Some(due + CHECK_S - now);
        }
        self.check_due = None;
        self.checking += 1;
        self.asked = Some(draft.clone());
        requests.ask::<methods::ConfigValidate>(
            &hwcockpit_ipc::ConfigCheck {
                config: draft.clone(),
            },
            Reply::CurvesChecked(self.checking),
        );
        None
    }

    /// Takes the service's answer to one of the editor's questions; says
    /// what came of a store or a take-back.
    pub(crate) fn answered(&mut self, reply: Reply, answer: &Answer, now: f64) -> Option<Outcome> {
        match reply {
            Reply::CurvesChecked(number) => {
                // A check that failed claims nothing, and an overtaken one is
                // about a document nobody looks at any more.
                if number == self.checking
                    && let Ok(value) = answer
                    && let Some(issues) = value.get("issues").and_then(|issues| {
                        serde_json::from_value::<Vec<Issue>>(issues.clone()).ok()
                    })
                {
                    self.checked.clone_from(&self.asked);
                    self.checked_issues = issues;
                }
                None
            }
            Reply::CurvesStored => Some(self.stored(answer, now)),
            Reply::CurvesReverted => Some(self.reverted(answer, now)),
            _ => None,
        }
    }

    fn stored(&mut self, answer: &Answer, now: f64) -> Outcome {
        let Some(Sending::Apply { draft }) = self.sending.take() else {
            return Outcome::Refused;
        };
        match answer {
            Ok(value) => {
                let revision = value
                    .get("revision")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                self.before = self.saved.take();
                let mut next = draft;
                next.revision = revision;
                self.own.push(revision);
                self.draft = Some(next.clone());
                self.saved = Some(next);
                self.past.clear();
                self.future.clear();
                self.trouble = None;
                self.warnings_to_accept = None;
                self.elsewhere = None;
                self.conflicts.clear();
                Outcome::Stored
            }
            Err(failure) => {
                let issues = issues_of(failure);
                if failure.code == FailureCode::NeedsConfirmation
                    && issues.iter().all(|issue| issue.level == Level::Warn)
                {
                    self.warnings_to_accept = Some(issues.clone());
                    self.trouble = None;
                    let answered =
                        self.checked.as_ref() == Some(&draft) && self.check_due.is_none();
                    let standing = if answered {
                        self.checked_issues.clone()
                    } else {
                        carried_warnings(
                            &self.checked_issues,
                            self.checked.as_ref().map_or(&[], |checked| &checked.curves),
                            &draft.curves,
                        )
                    };
                    self.checked_issues = with_brought(standing, &issues);
                    self.checked = Some(draft);
                    if !answered {
                        self.check_due = Some(now - CHECK_S);
                    }
                    return Outcome::Warned;
                }
                self.warnings_to_accept = None;
                self.troubled(failure.clone());
                self.refused = Some(draft);
                Outcome::Refused
            }
        }
    }

    fn reverted(&mut self, answer: &Answer, now: f64) -> Outcome {
        let Some(Sending::Revert { document }) = self.sending.take() else {
            return Outcome::Reverted(false);
        };
        match answer {
            Ok(value) => {
                let revision = value
                    .get("revision")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let mut next = document;
                next.revision = revision;
                self.own.push(revision);
                // The edit taken back stays one step away (ADR-0242):
                // "Wiederholen" brings it back as a draft, not stored, to be
                // improved on and stored again. On the revision of what now
                // stands, as every document on the stacks is, so that only
                // what was edited tells the two apart.
                let edited = self.draft.take().map(|mut edited| {
                    edited.revision = revision;
                    edited
                });
                self.past.clear();
                self.future.clear();
                if let Some(edited) = edited.filter(|edited| *edited != next) {
                    let step = step_of(&next, &edited, self.chosen.as_deref());
                    self.future.push(Done { doc: edited, step });
                }
                self.draft = Some(next.clone());
                self.saved = Some(next);
                self.before = None;
                self.trouble = None;
                self.warnings_to_accept = None;
                self.elsewhere = None;
                self.changed(now);
                self.settle();
                Outcome::Reverted(true)
            }
            Err(failure) => {
                self.troubled(failure.clone());
                self.refused = Some(document);
                Outcome::Reverted(false)
            }
        }
    }

    /// Keeps why a request did not go through; a conflict names the
    /// revision it ran into, which raises the banner with "Neu laden" until
    /// that revision has come and been merged (`rebase`).
    fn troubled(&mut self, failure: Failure) {
        if failure.code == FailureCode::Conflict {
            let current = failure
                .data
                .as_ref()
                .and_then(|data| data.get("current_revision"))
                .and_then(Value::as_u64);
            self.elsewhere = current.or(self.elsewhere);
        }
        self.trouble = Some(failure);
    }

    /// Puts a new draft in place and the old one on the undo stack.
    pub(crate) fn remember(
        &mut self,
        next: Config,
        continuing: bool,
        step: Option<Step>,
        now: f64,
    ) {
        let Some(draft) = self.draft.take() else {
            return;
        };
        if continuing && self.running {
            self.draft = Some(next);
            self.changed(now);
            self.settle();
            return;
        }
        self.running = continuing;
        let step = step.unwrap_or_else(|| step_of(&draft, &next, self.chosen.as_deref()));
        self.past.push(Done { doc: draft, step });
        if self.past.len() > UNDO_DEPTH {
            let over = self.past.len() - UNDO_DEPTH;
            self.past.drain(..over);
        }
        self.future.clear();
        self.draft = Some(next);
        self.changed(now);
        self.settle();
    }

    /// The draft changed: the check is asked once it has stood still.
    fn changed(&mut self, now: f64) {
        self.check_due = Some(now);
    }

    /// Brings the selection back into a document that has changed under it.
    fn settle(&mut self) {
        let Some(draft) = &self.draft else {
            return;
        };
        if let Some(chosen) = &self.chosen
            && !draft.curves.iter().any(|curve| curve.id() == chosen)
        {
            self.chosen = None;
        }
        // The same for a custom sensor: undoing its creation takes it away.
        if let Some(chosen) = &self.chosen_sensor
            && !draft
                .sensors
                .custom
                .iter()
                .any(|sensor| sensor.id() == chosen)
        {
            self.chosen_sensor = None;
        }
        let count = match self.curve() {
            Some(CurveDef::Graph { points, .. }) => points.len(),
            _ => 0,
        };
        if self.point.is_some_and(|point| point >= count) {
            self.point = None;
        }
        // A conflict whose part the draft holds as it is stored has nothing
        // left to decide - an undo or "Verwerfen" settles it -, and with
        // nothing unsaved no change made elsewhere stands in a draft
        // (ADR-0243).
        if let (Some(draft), Some(saved)) = (&self.draft, &self.saved) {
            self.conflicts.retain(|part| differs(draft, saved, part));
            if draft == saved {
                self.elsewhere = None;
            }
        }
    }
}

/// What `config.put` is handed: the
/// configuration on the revision it was read at, the answer to the question
/// only where it is yes.
fn put_params(revision: u64, config: &Config, accepted: bool) -> hwcockpit_ipc::ConfigPut {
    hwcockpit_ipc::ConfigPut {
        base_revision: revision,
        config: config.clone(),
        accept_warnings: accepted,
    }
}

/// The issues a refusal names.
pub(crate) fn issues_of(failure: &Failure) -> Vec<Issue> {
    failure
        .data
        .as_ref()
        .and_then(|data| data.get("issues"))
        .and_then(|issues| serde_json::from_value(issues.clone()).ok())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A configuration of two profiles and three curves, for the tests of
    /// the editor and its modules.
    pub(crate) fn config() -> Config {
        let mut config = Config::default();
        let curves: Vec<CurveDef> = serde_json::from_value(json!([
            { "type": "graph", "id": "cpu", "name": "CPU", "profile": "quiet",
              "sensor": "cpu/0/temp/package", "points": [[30, 20], [60, 45], [80, 100]] },
            { "type": "graph", "id": "case", "name": "Gehäuse", "profile": "quiet",
              "sensor": "lpc/temp/1", "points": [[25, 20], [65, 100]] },
            { "type": "flat", "id": "loud-flat", "name": "Fest", "profile": "loud",
              "percent": 70 }
        ]))
        .expect("curves");
        config.curves = curves;
        config.profiles = serde_json::from_value(json!([
            { "id": "quiet", "name": "Leise",
              "assignments": { "fan/1": { "mode": "curve", "curve": "cpu" } } },
            { "id": "loud", "name": "Laut", "assignments": {} }
        ]))
        .expect("profiles");
        config.active_profile = Some("quiet".to_owned());
        config
    }

    fn stored() -> ConfigResult {
        serde_json::from_value(json!({ "revision": 23, "config": config() })).expect("stored")
    }

    fn opened() -> Curves {
        let mut curves = Curves::default();
        curves.follow(Some(&stored()), &[], 0.0);
        curves.choose(Some("cpu".to_owned()));
        curves
    }

    fn moved(curves: &Curves, by: f32) -> CurveDef {
        let mut curve = curves.curve().expect("a curve").clone();
        if let CurveDef::Graph { points, .. } = &mut curve
            && let Some(first) = points.first_mut()
        {
            first.percent += by;
        }
        curve
    }

    /// A drag is one step back, however
    /// many moves it took; undo puts the curve back on the workbench.
    #[test]
    fn a_drag_is_one_step_and_undo_brings_its_curve_back() {
        let mut curves = opened();
        assert!(!curves.dirty());
        for by in [1.0, 2.0, 3.0] {
            let next = moved(&curves, by);
            curves.replace(next, true, 1.0);
        }
        curves.end_step();
        assert!(curves.dirty());
        assert_eq!(curves.changes(), 1);
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::PointMoved)
        );
        curves.choose(Some("case".to_owned()));
        curves.undo(2.0);
        assert!(!curves.dirty());
        assert_eq!(curves.chosen.as_deref(), Some("cpu"));
        curves.redo(3.0);
        assert!(curves.dirty());
    }

    /// Escape during a drag puts back the document from before it.
    #[test]
    fn a_drag_called_off_leaves_nothing_behind() {
        let mut curves = opened();
        let next = moved(&curves, 5.0);
        curves.replace(next, true, 1.0);
        curves.cancel_step(1.5);
        assert!(!curves.dirty());
        assert!(curves.undo_step().is_none());
    }

    /// Verwerfen is a step that can be undone.
    #[test]
    fn a_discard_can_be_undone() {
        let mut curves = opened();
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 1.0);
        curves.discard(2.0);
        assert!(!curves.dirty());
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::Discarded)
        );
        curves.undo(3.0);
        assert!(curves.dirty());
    }

    /// The three answers of a store (ADR-0039): stored, asked about, or
    /// refused - and the second ask carries the answer.
    #[test]
    fn a_store_is_answered_three_ways() {
        let mut curves = opened();
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 1.0);
        let mut requests = Requests::default();
        assert!(curves.apply(false, &mut requests));
        let asked = requests.take();
        assert_eq!(asked[0].params["base_revision"], 23);
        assert!(asked[0].params.get("accept_warnings").is_none());
        let warned = Err(Failure {
            code: FailureCode::NeedsConfirmation,
            data: Some(json!({ "issues": [{
                "path": "curves[0].points", "message": "falls", "level": "warn",
                "code": "curve_falls"
            }] })),
        });
        assert_eq!(
            curves.answered(Reply::CurvesStored, &warned, 2.0),
            Some(Outcome::Warned)
        );
        assert!(curves.dirty());
        assert_eq!(
            curves.warnings_by_curve().keys().collect::<Vec<_>>(),
            ["cpu"]
        );
        assert!(curves.apply(true, &mut requests));
        assert_eq!(requests.take()[0].params["accept_warnings"], true);
        assert_eq!(
            curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 24 })), 3.0),
            Some(Outcome::Stored)
        );
        assert!(!curves.dirty());
        // What the bridge reads again afterwards is this window's own.
        let mut again = stored();
        again.revision = 24;
        curves.follow(Some(&again), &[], 4.0);
        assert_eq!(curves.elsewhere, None);
        // And the take-back sends what was stored before, accepted.
        assert!(curves.revert(&mut requests));
        let back = requests.take();
        assert_eq!(back[0].params["base_revision"], 24);
        assert_eq!(back[0].params["accept_warnings"], true);
    }

    /// Standing still is a step of undo; a
    /// pump is never released, whoever asks; what the service refused about
    /// an output's error behaviour stands by that output.
    #[test]
    fn an_output_s_settings_are_steps_of_the_draft() {
        let mut curves = opened();
        curves.allow_standing("fan/1", true, 1.0);
        assert!(curves.dirty());
        assert_eq!(curves.undo_step().map(|step| step.what), Some(What::Output));
        curves.undo(2.0);
        assert!(!curves.dirty());
        let mut pumped = config();
        pumped.controls.insert(
            "fan/9".to_owned(),
            hwcockpit_config::ControlConfig {
                role: Some(hwcockpit_config::FanRole::Pump),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        let mut curves = Curves::default();
        curves.follow(
            Some(
                &serde_json::from_value(json!({ "revision": 3, "config": pumped }))
                    .expect("stored"),
            ),
            &[],
            0.0,
        );
        curves.allow_standing("fan/9", true, 1.0);
        assert!(!curves.dirty());
        curves.trouble = Some(Failure {
            code: FailureCode::ValidationFailed,
            data: Some(json!({ "issues": [
                { "path": "controls[fan/1].on_error.fixed", "message": "below", "level": "deny" },
                { "path": "controls[fan/1].params.minimum", "message": "other", "level": "deny" },
                { "path": "curves[0].points", "message": "falls", "level": "deny" }
            ] })),
        });
        let placed = curves.fallback_issues();
        assert_eq!(placed.keys().collect::<Vec<_>>(), ["fan/1"]);
        assert_eq!(placed["fan/1"].len(), 1);
        assert!(curves.pending("custom/new"));
    }

    /// A store by somebody else is taken where nothing is unsaved, and
    /// merged into the draft and said where something is (ADR-0243).
    #[test]
    fn a_store_elsewhere_is_taken_or_merged_and_said() {
        let mut curves = opened();
        let mut other = stored();
        other.revision = 30;
        curves.follow(Some(&other), &[], 1.0);
        assert_eq!(curves.saved().map(|saved| saved.revision), Some(30));
        assert_eq!(curves.elsewhere, None);
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 2.0);
        other.revision = 31;
        curves.follow(Some(&other), &[], 3.0);
        assert_eq!(curves.elsewhere, Some(31));
        assert_eq!(curves.saved().map(|saved| saved.revision), Some(31));
        assert!(curves.dirty());
    }

    /// What is stored at `revision`: the fixture, `change`d.
    fn stored_at(revision: u64, change: impl FnOnce(&mut Config)) -> ConfigResult {
        let mut config = config();
        change(&mut config);
        serde_json::from_value(json!({ "revision": revision, "config": config })).expect("stored")
    }

    fn renamed(config: &mut Config, id: &str, name: &str) {
        if let Some(curve) = config.curves.iter_mut().find(|each| each.id() == id) {
            curve.set_name(name);
        }
    }

    /// ADR-0243: a revision stored elsewhere comes into the draft part by
    /// part - the profile put in force and a curve renamed there, the point
    /// moved here kept -, the draft stands on it, and "Übernehmen" stores
    /// the whole on that revision. Said where it came from somebody else,
    /// not where this window stored it.
    #[test]
    fn a_revision_stored_elsewhere_is_merged_into_the_draft() {
        for (here, said) in [(&[][..], Some(30)), (&[30][..], None)] {
            let mut curves = opened();
            let next = moved(&curves, 5.0);
            curves.replace(next, false, 1.0);
            let theirs = stored_at(30, |config| {
                config.active_profile = Some("loud".to_owned());
                renamed(config, "case", "Front");
            });
            curves.follow(Some(&theirs), here, 2.0);
            assert_eq!(curves.elsewhere, said, "here: {here:?}");
            assert_eq!(curves.subjects(), []);
            let draft = curves.draft().expect("a draft");
            assert_eq!(draft.revision, 30);
            assert_eq!(draft.active_profile.as_deref(), Some("loud"));
            assert_eq!(
                draft
                    .curves
                    .iter()
                    .find(|each| each.id() == "case")
                    .map(CurveDef::name),
                Some("Front")
            );
            assert_eq!(curves.changes(), 1, "the moved point alone is unsaved");
            let mut requests = Requests::default();
            assert!(curves.apply(false, &mut requests));
            let put = requests.take();
            assert_eq!(put[0].params["base_revision"], 30);
            assert_eq!(put[0].params["config"]["active_profile"], "loud");
        }
    }

    /// ADR-0243: the undo and redo stacks stand on the new revision too -
    /// undoing the moved point leaves the profile switched elsewhere in
    /// force, and nothing unsaved.
    #[test]
    fn the_steps_back_stand_on_the_new_revision() {
        let mut curves = opened();
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 1.0);
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 2.0);
        curves.undo(3.0);
        let theirs = stored_at(30, |config| config.active_profile = Some("loud".to_owned()));
        curves.follow(Some(&theirs), &[30], 4.0);
        curves.undo(5.0);
        assert!(!curves.dirty(), "the step back took back the point alone");
        assert_eq!(
            curves
                .draft()
                .and_then(|draft| draft.active_profile.as_deref()),
            Some("loud")
        );
        curves.redo(6.0);
        curves.redo(7.0);
        assert_eq!(curves.changes(), 1);
        assert_eq!(
            curves
                .draft()
                .and_then(|draft| draft.active_profile.as_deref()),
            Some("loud")
        );
    }

    /// ADR-0243: the same curve changed here and elsewhere is a conflict of
    /// that curve: the draft keeps its own, "Übernehmen" waits; "Meine
    /// behalten" lets it store; "Gespeicherte übernehmen" puts the stored
    /// one in as a step that can be undone.
    #[test]
    fn a_conflict_waits_for_a_decision() {
        let conflicted = || {
            let mut curves = opened();
            curves.rename("cpu", "Prozessor", 1.0);
            let theirs = stored_at(30, |config| renamed(config, "cpu", "Kern"));
            curves.follow(Some(&theirs), &[], 2.0);
            curves
        };
        let mut curves = conflicted();
        let subject = Subject::Curve("cpu".to_owned());
        assert_eq!(curves.subjects(), std::slice::from_ref(&subject));
        assert_eq!(curves.curve().map(CurveDef::name), Some("Prozessor"));
        let mut requests = Requests::default();
        assert!(!curves.apply(false, &mut requests), "waits for a decision");
        curves.keep_mine(&subject);
        assert_eq!(curves.subjects(), []);
        assert!(curves.apply(false, &mut requests));
        assert_eq!(
            requests.take()[0].params["config"]["curves"][0]["name"],
            "Prozessor"
        );

        let mut curves = conflicted();
        curves.take_stored(&subject, 3.0);
        assert_eq!(curves.subjects(), []);
        assert_eq!(curves.curve().map(CurveDef::name), Some("Kern"));
        assert!(!curves.dirty());
        curves.undo(4.0);
        assert_eq!(curves.curve().map(CurveDef::name), Some("Prozessor"));
        assert_eq!(curves.subjects(), [], "decided, and not asked again");
    }

    /// ADR-0243: "Neu laden" puts what is stored in place of the draft as
    /// one step, Ctrl+Z away; nothing to put in place is no step.
    #[test]
    fn a_reload_is_a_step_that_can_be_undone() {
        let mut curves = opened();
        curves.reload(1.0);
        assert!(curves.undo_step().is_none());
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 2.0);
        curves.elsewhere = Some(30);
        curves.reload(3.0);
        assert!(!curves.dirty());
        assert_eq!(curves.elsewhere, None);
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::Reloaded)
        );
        curves.undo(4.0);
        assert!(curves.dirty());
        assert_eq!(curves.changes(), 1);
    }

    /// ADR-0243: while a store is out, what is stored is not merged - it may
    /// be that store read back before its answer -, and once the answer is
    /// in it is this editor's own.
    #[test]
    fn nothing_is_merged_while_a_store_is_out() {
        let mut curves = opened();
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 1.0);
        let sent = curves.draft().cloned().expect("a draft");
        let mut requests = Requests::default();
        assert!(curves.apply(false, &mut requests));
        let read_back: ConfigResult =
            serde_json::from_value(json!({ "revision": 24, "config": sent })).expect("stored");
        curves.follow(Some(&read_back), &[24], 2.0);
        assert_eq!(curves.saved().map(|saved| saved.revision), Some(23));
        assert_eq!(
            curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 24 })), 3.0),
            Some(Outcome::Stored)
        );
        curves.follow(Some(&read_back), &[24], 4.0);
        assert!(!curves.dirty());
        assert_eq!(
            curves.before().map(|before| before.revision),
            Some(23),
            "what the take-back puts back is what stood before"
        );
    }

    /// ADR-0243: what a take-back puts back stands on the new revision as
    /// well - a profile switched in the tray after a store stays in force
    /// when the store is taken back.
    #[test]
    fn a_take_back_stands_on_the_new_revision() {
        let mut curves = opened();
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 1.0);
        let mut requests = Requests::default();
        assert!(curves.apply(false, &mut requests));
        curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 24 })), 2.0);
        let mut switched = curves.saved().cloned().expect("stored");
        switched.active_profile = Some("loud".to_owned());
        let switched: ConfigResult =
            serde_json::from_value(json!({ "revision": 25, "config": switched })).expect("stored");
        curves.follow(Some(&switched), &[25], 3.0);
        let _ = requests.take();
        assert!(curves.revert(&mut requests));
        let back = requests.take();
        assert_eq!(back[0].params["base_revision"], 25);
        assert_eq!(back[0].params["config"]["active_profile"], "loud");
        assert_eq!(back[0].params["config"]["curves"][0]["points"][0][1], 20.0);
    }

    /// The running check waits until the draft has stood still, and an
    /// overtaken answer is dropped.
    #[test]
    fn the_check_waits_for_the_draft_to_stand_still() {
        let mut curves = opened();
        let mut requests = Requests::default();
        assert_eq!(curves.check(0.0, &mut requests), None);
        assert_eq!(requests.take()[0].method, "config.validate");
        let next = moved(&curves, 5.0);
        curves.replace(next, false, 1.0);
        assert!(curves.check(1.1, &mut requests).is_some());
        assert_eq!(requests.take().len(), 0);
        assert_eq!(curves.check(1.5, &mut requests), None);
        assert_eq!(requests.take().len(), 1);
        let late = Ok(json!({ "ok": false, "issues": [{
            "path": "curves[1].points", "message": "x", "level": "warn"
        }] }));
        curves.answered(Reply::CurvesChecked(1), &late, 1.6);
        assert_eq!(curves.warnings_by_curve().len(), 0);
        curves.answered(Reply::CurvesChecked(2), &late, 1.7);
        assert_eq!(
            curves.warnings_by_curve().keys().collect::<Vec<_>>(),
            ["case"]
        );
    }

    /// "Lüfter dieser Kurve": a fan put on a
    /// curve moves from the one it followed, in one step; handed back it is
    /// `auto` where the stored profile names it and gone where it did not,
    /// so that taking it off and putting it back is no change; a curve of
    /// another profile takes nothing.
    #[test]
    fn fans_are_put_on_a_curve_and_handed_back() {
        let mut curves = opened();
        curves.assign(
            "quiet",
            &["fan/2".to_owned(), "fan/1".to_owned()],
            "case",
            1.0,
        );
        let quiet = |curves: &Curves| {
            curves
                .draft()
                .and_then(|draft| draft.profiles.first())
                .map(|profile| profile.assignments.clone())
                .unwrap_or_default()
        };
        assert_eq!(curves.follows("case"), ["fan/1", "fan/2"]);
        assert_eq!(curves.follows("cpu").len(), 0);
        // One step, counted by output, as the bar counts it.
        assert_eq!(curves.changes(), 2);
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::Assigned)
        );
        curves.undo(2.0);
        assert!(!curves.dirty());
        // Already on it, or a curve of another profile: no step.
        curves.assign("quiet", &["fan/1".to_owned()], "cpu", 3.0);
        curves.assign("loud", &["fan/1".to_owned()], "cpu", 3.0);
        assert!(curves.undo_step().is_none());
        // Handed back: `auto` where the stored profile names it.
        curves.release("quiet", "fan/1", 4.0);
        assert_eq!(quiet(&curves).get("fan/1"), Some(&Mode::Auto));
        curves.release("quiet", "fan/1", 5.0);
        assert_eq!(curves.changes(), 1);
        // And gone where it did not: put on and off again is no change.
        curves.undo(6.0);
        curves.assign("quiet", &["fan/3".to_owned()], "cpu", 7.0);
        curves.release("quiet", "fan/3", 8.0);
        assert!(!quiet(&curves).contains_key("fan/3"));
        assert!(!curves.dirty());
        // The case of 2026-10-22 (ADR-0193): two fans put on a curve of a
        // profile that does not run touch that profile alone.
        curves.assign(
            "loud",
            &["fan/2".to_owned(), "fan/3".to_owned()],
            "loud-flat",
            9.0,
        );
        assert_eq!(quiet(&curves), quiet(&opened()));
        assert_eq!(curves.follows("loud-flat"), ["fan/2", "fan/3"]);
    }

    /// A custom sensor is made under an identifier of its name, put on the
    /// workbench in place of a curve, changed while its name is typed as one
    /// step, and taken out only while nothing reads it; undo brings it back
    /// to the workbench.
    #[test]
    fn a_custom_sensor_is_made_changed_and_taken_out() {
        let mut curves = opened();
        let temperatures = ["cpu/0/temp/package".to_owned()];
        let id = curves
            .add_sensor("offset", "Versatz", &temperatures, 1.0)
            .expect("made");
        assert_eq!(id, "custom/versatz");
        assert!(curves.pending(&id));
        assert_eq!(curves.id_for("Versatz"), "custom/versatz-2");
        curves.choose_sensor(Some(id.clone()));
        assert_eq!(curves.chosen, None);
        assert_eq!(
            curves.custom_sensor().map(CustomSensor::id),
            Some(id.as_str())
        );
        assert_eq!(curves.stored_sensor(), None);
        // A name typed letter by letter is one step back.
        for name in ["V", "Ve", "Ver"] {
            let mut sensor = curves.custom_sensor().cloned().expect("a sensor");
            if let CustomSensor::Offset { name: was, .. } = &mut sensor {
                name.clone_into(was);
            }
            curves.replace_sensor(sensor, true, 2.0);
        }
        curves.end_step();
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::SensorChanged)
        );
        curves.undo(3.0);
        assert_eq!(
            curves.custom_sensor().map(CustomSensor::name),
            Some("Versatz")
        );
        // Read by a curve, it stays.
        let mut cpu = curves
            .draft()
            .and_then(|draft| draft.curves.first().cloned())
            .expect("a curve");
        if let CurveDef::Graph { sensor, .. } = &mut cpu {
            sensor.clone_from(&id);
        }
        curves.replace(cpu, false, 4.0);
        assert!(!curves.remove_sensor(&id, 5.0));
        curves.undo(6.0);
        curves.choose_sensor(Some(id.clone()));
        assert!(curves.remove_sensor(&id, 7.0));
        assert_eq!(curves.chosen_sensor, None);
        curves.undo(8.0);
        assert_eq!(curves.chosen_sensor.as_deref(), Some(id.as_str()));
        // Choosing a curve takes the sensor off the workbench.
        curves.choose(Some("cpu".to_owned()));
        assert_eq!(curves.chosen_sensor, None);
    }

    /// What the service refused about a custom sensor finds it by the
    /// position in the document it was sent; what it said of the list stands
    /// apart.
    #[test]
    fn a_refusal_finds_its_custom_sensor() {
        let mut curves = opened();
        curves.add_sensor("time_average", "Mittel", &[], 1.0);
        let mut requests = Requests::default();
        assert!(curves.apply(false, &mut requests));
        let refused = Err(Failure {
            code: FailureCode::ValidationFailed,
            data: Some(json!({ "issues": [
                { "path": "sensors.custom[0].sensor", "message": "empty", "level": "deny" },
                { "path": "sensors.custom", "message": "too many", "level": "deny" }
            ] })),
        });
        assert_eq!(
            curves.answered(Reply::CurvesStored, &refused, 2.0),
            Some(Outcome::Refused)
        );
        let locale = Locale::restore(Some("de"), None, "de-DE");
        let issues = curves.issues_by_sensor(&locale);
        assert_eq!(issues.keys().collect::<Vec<_>>(), ["custom/mittel"]);
        assert_eq!(issues["custom/mittel"][0].at, "sensor");
        assert_eq!(curves.list_problems(&locale), ["too many"]);
    }

    /// The ids of the draft's curves, in order.
    fn ids(curves: &Curves) -> Vec<String> {
        curves
            .draft()
            .map(|draft| {
                draft
                    .curves
                    .iter()
                    .map(|curve| curve.id().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn named(curves: &Curves, id: Option<&str>) -> Option<String> {
        curves
            .draft()?
            .curves
            .iter()
            .find(|curve| Some(curve.id()) == id)
            .map(|curve| curve.name().to_owned())
    }

    /// The curves themselves: a new curve
    /// numbered in its name and its identifier, both within what the
    /// service takes, folded to an identifier it accepts; nothing made in a
    /// profile the draft does not hold.
    #[test]
    fn a_new_curve_is_numbered_in_its_name_and_its_identifier() {
        let mut curves = opened();
        let first = curves.add(
            "graph",
            "quiet",
            Some("temp/0"),
            None,
            Some("Lüfterkurve"),
            "Graph",
            1.0,
        );
        let second = curves.add(
            "graph",
            "quiet",
            Some("temp/0"),
            None,
            Some("Lüfterkurve"),
            "Graph",
            2.0,
        );
        assert_eq!(
            named(&curves, first.as_deref()).as_deref(),
            Some("Lüfterkurve")
        );
        assert_eq!(
            named(&curves, second.as_deref()).as_deref(),
            Some("Lüfterkurve (2)")
        );
        assert_ne!(first, second);
        let folded = curves.add(
            "graph",
            "quiet",
            Some("temp/0"),
            None,
            Some("Lüfter Groß"),
            "Graph",
            3.0,
        );
        assert_eq!(folded.as_deref(), Some("luefter-gross"));
        // Without a name, the kind's word.
        let plain = curves.add("flat", "quiet", None, None, None, "Fest", 4.0);
        assert_eq!(named(&curves, plain.as_deref()).as_deref(), Some("Fest"));

        let long = format!(
            "CPU Package {}",
            "x".repeat(crate::curves::MAX_CURVE_NAME - 12)
        );
        curves.add(
            "graph",
            "quiet",
            Some("temp/0"),
            None,
            Some(&long),
            "Graph",
            5.0,
        );
        let again = curves.add(
            "graph",
            "quiet",
            Some("temp/0"),
            None,
            Some(&long),
            "Graph",
            6.0,
        );
        let cut: String = long
            .chars()
            .take(crate::curves::MAX_CURVE_NAME - 4)
            .collect();
        assert_eq!(named(&curves, again.as_deref()), Some(format!("{cut} (2)")));
        for curve in &curves.draft().expect("a draft").curves {
            assert!(curve.name().chars().count() <= crate::curves::MAX_CURVE_NAME);
            assert!(curve.id().len() <= crate::curves::MAX_CURVE_NAME);
        }
        let before = ids(&curves);
        assert_eq!(
            curves.add("graph", "nowhere", Some("temp/0"), None, None, "Graph", 7.0),
            None
        );
        assert_eq!(curves.copy_to("cpu", "nowhere", 7.0), None);
        assert_eq!(ids(&curves), before);
    }

    /// Templates for a new curve:
    /// a preset's points and hysteresis, the case's shape for a sensor of
    /// the case's air, Ausgewogen's hysteresis for an empty one and for a
    /// plain graph, a second one numbered and one step back.
    #[test]
    fn a_template_gives_a_new_graph_its_shape() {
        use crate::presets::{Preset, case_points, preset_hysteresis, preset_points};
        let mut curves = opened();
        let shape_of = |curves: &Curves, id: Option<&str>| match curves
            .draft()
            .and_then(|draft| draft.curves.iter().find(|curve| Some(curve.id()) == id))
        {
            Some(CurveDef::Graph {
                points,
                hysteresis,
                sensor,
                ..
            }) => Some((
                points
                    .iter()
                    .map(|point| [point.celsius, point.percent])
                    .collect::<Vec<_>>(),
                *hysteresis,
                sensor.clone(),
            )),
            _ => None,
        };
        let quiet = curves.add_from(
            Template::Preset(Preset::Leise),
            "quiet",
            Some("cpu/0/temp/package"),
            Some("CPU Package"),
            false,
            "Graph",
            1.0,
        );
        let (made, hysteresis, sensor) = shape_of(&curves, quiet.as_deref()).expect("a graph");
        assert_eq!(made, preset_points(Preset::Leise));
        assert!((hysteresis.celsius - preset_hysteresis(Preset::Leise)).abs() < f32::EPSILON);
        assert!(!hysteresis.ignore_at_limits);
        assert_eq!(sensor, "cpu/0/temp/package");
        assert_eq!(
            named(&curves, quiet.as_deref()).as_deref(),
            Some("CPU Package")
        );
        let air = curves.add_from(
            Template::Preset(Preset::Leistung),
            "quiet",
            Some("lpc/x/temp/0"),
            None,
            true,
            "Graph",
            2.0,
        );
        assert_eq!(
            shape_of(&curves, air.as_deref()).expect("a graph").0,
            case_points(Preset::Leistung)
        );
        let empty = curves.add_from(
            Template::Empty,
            "quiet",
            Some("temp/0"),
            None,
            false,
            "Graph",
            3.0,
        );
        let plain = curves.add("graph", "quiet", Some("temp/0"), None, None, "Graph", 4.0);
        for id in [empty, plain] {
            let (_, hysteresis, _) = shape_of(&curves, id.as_deref()).expect("a graph");
            assert!(
                (hysteresis.celsius - preset_hysteresis(Preset::Ausgewogen)).abs() < f32::EPSILON
            );
            assert!(!hysteresis.ignore_at_limits);
        }
        let first = curves.add_from(
            Template::Preset(Preset::Ausgewogen),
            "quiet",
            Some("temp/0"),
            Some("Ausgewogen"),
            false,
            "Graph",
            5.0,
        );
        let second = curves.add_from(
            Template::Preset(Preset::Ausgewogen),
            "quiet",
            Some("temp/0"),
            Some("Ausgewogen"),
            false,
            "Graph",
            6.0,
        );
        assert_eq!(
            named(&curves, second.as_deref()).as_deref(),
            Some("Ausgewogen (2)")
        );
        curves.undo(7.0);
        assert!(named(&curves, second.as_deref()).is_none());
        assert!(named(&curves, first.as_deref()).is_some());
    }

    /// A curve a mix takes is not deleted; a
    /// curve fans follow is, its fans handed back to their board in its
    /// profile - "auto" for one stored, gone for one added in the draft -,
    /// and Ctrl+Z puts them back; the workbench is cleared of it.
    #[test]
    fn a_curve_is_deleted_with_its_fans_handed_back_unless_a_mix_takes_it() {
        let mut curves = opened();
        let mixed = curves
            .add("mix", "quiet", None, None, Some("Mix"), "Mix", 1.0)
            .expect("a mix");
        let mut mix = curves
            .draft()
            .and_then(|draft| draft.curves.iter().find(|curve| curve.id() == mixed))
            .cloned()
            .expect("the mix");
        if let CurveDef::Mix { curves: inputs, .. } = &mut mix {
            *inputs = vec!["case".to_owned(), "cpu".to_owned()];
        }
        curves.replace(mix, false, 2.0);
        assert!(!curves.remove("case", 3.0));
        assert!(!curves.remove("cpu", 3.0));
        curves.undo(4.0);
        curves.undo(4.0);
        assert!(!curves.dirty());

        curves.assign("quiet", &["fan/2".to_owned()], "cpu", 5.0);
        assert!(curves.remove("cpu", 6.0));
        assert!(!ids(&curves).contains(&"cpu".to_owned()));
        assert_eq!(curves.chosen, None);
        let quiet = &curves.draft().expect("a draft").profiles[0];
        assert_eq!(quiet.assignments.get("fan/1"), Some(&Mode::Auto));
        assert!(!quiet.assignments.contains_key("fan/2"));
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::CurveRemoved)
        );
        curves.undo(7.0);
        assert!(matches!(
            curves.draft().expect("a draft").profiles[0].assignments.get("fan/2"),
            Some(Mode::Curve { curve }) if curve == "cpu"
        ));
        assert_eq!(curves.chosen.as_deref(), Some("cpu"));
    }

    /// A copy into another profile is the
    /// curve alone at the end of that profile's curves, " (2)" on a name
    /// taken there; a duplicate stands right after the original under
    /// "Kopie von …", numbered on, nothing following it; each one step.
    #[test]
    fn a_curve_is_copied_and_duplicated_as_one_step_each() {
        let mut curves = opened();
        let id = curves.copy_to("case", "loud", 1.0).unwrap_or_default();
        let again = curves.copy_to("case", "loud", 2.0).unwrap_or_default();
        assert_eq!(named(&curves, Some(&id)).as_deref(), Some("Gehäuse"));
        assert_eq!(named(&curves, Some(&again)).as_deref(), Some("Gehäuse (2)"));
        let tail: Vec<String> = ids(&curves).into_iter().skip(2).collect();
        assert_eq!(tail, ["loud-flat".to_owned(), id, again]);
        assert_eq!(
            curves.draft().map(|draft| &draft.profiles),
            curves.saved().map(|saved| &saved.profiles)
        );
        curves.undo(3.0);
        curves.undo(3.0);
        assert!(!curves.dirty());

        let copy = curves.duplicate("case", "Kopie von Gehäuse", 4.0);
        assert_eq!(copy.as_deref(), Some("kopie-von-gehaeuse"));
        assert_eq!(
            ids(&curves),
            ["cpu", "case", "kopie-von-gehaeuse", "loud-flat"]
        );
        let second = curves.duplicate("case", "Kopie von Gehäuse", 5.0);
        assert_eq!(
            named(&curves, second.as_deref()).as_deref(),
            Some("Kopie von Gehäuse (2)")
        );
        assert_eq!(
            curves.draft().map(|draft| &draft.profiles),
            curves.saved().map(|saved| &saved.profiles)
        );
        curves.undo(6.0);
        curves.undo(6.0);
        assert!(!curves.dirty());
    }

    /// The profiles as tabs: a profile made
    /// as a copy or empty, renamed with its identifier kept, a name taken
    /// refused, deleted with its curves - never the running one -, each
    /// one step, nothing stored before "Übernehmen".
    #[test]
    fn profiles_are_made_renamed_and_deleted_in_the_draft() {
        let mut curves = opened();
        let made = curves.add_profile("Abend", Some("quiet"), 1.0);
        assert_eq!(made.as_deref(), Some("abend"));
        let own: Vec<String> = curves_in(curves.draft(), Some("abend"))
            .iter()
            .map(|curve| curve.name().to_owned())
            .collect();
        assert_eq!(own, ["CPU", "Gehäuse"]);
        assert_eq!(curves.add_profile(" abend ", None, 2.0), None);
        let empty = curves.add_profile("Leer", None, 2.0).expect("made");
        assert_eq!(curves_in(curves.draft(), Some(&empty)).len(), 0);
        assert!(curves.rename_profile("loud", "Ruhe", 3.0));
        assert!(!curves.rename_profile("loud", "Leise", 3.0));
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::ProfileRenamed)
        );
        assert!(!curves.remove_profile("quiet", 4.0));
        assert!(curves.remove_profile("loud", 4.0));
        assert!(!ids(&curves).contains(&"loud-flat".to_owned()));
        assert_eq!(
            curves.undo_step().map(|step| step.what),
            Some(What::ProfileRemoved)
        );
        for _ in 0..4 {
            curves.undo(5.0);
        }
        assert!(!curves.dirty());
    }

    /// The store's cases on two fixtures: `a_graph`, a graph of profile "p1"
    /// from 20 % at 30 °C to its duty at 70 °C, and `stored_as`, what the
    /// service answers `config.get` with - "p1" running.
    mod store {
        use super::*;
        use crate::curves::MAX_CURVE_NAME;

        /// A graph as the editor holds one.
        pub(super) fn a_graph(id: &str, name: &str, percent: f32) -> CurveDef {
            serde_json::from_value(json!({
                "type": "graph", "id": id, "name": name, "profile": "p1",
                "sensor": "temp/0", "points": [[30, 20], [70, percent]],
                "hysteresis": { "celsius": 0, "ignore_at_limits": true }
            }))
            .expect("a graph")
        }

        /// The same graph in another profile.
        fn in_profile(mut curve: CurveDef, profile: &str) -> CurveDef {
            if let CurveDef::Graph { profile: was, .. } = &mut curve {
                profile.clone_into(was);
            }
            curve
        }

        /// What the service answers `config.get` with: these
        /// curves, these profiles - "p1" with nothing assigned where none are
        /// given -, "p1" running.
        pub(super) fn stored_as(
            revision: u64,
            curves: Vec<CurveDef>,
            profiles: Option<Value>,
        ) -> ConfigResult {
            let config =
                Config {
                    curves,
                    profiles: serde_json::from_value(profiles.unwrap_or_else(
                        || json!([{ "id": "p1", "name": "p1", "assignments": {} }]),
                    ))
                    .expect("profiles"),
                    active_profile: Some("p1".to_owned()),
                    revision,
                    ..Config::default()
                };
            ConfigResult {
                revision,
                config,
                withheld: Vec::new(),
                board: None,
            }
        }

        /// The editor with what is stored read in (`opened`): one graph,
        /// "c1" called "Graph", at revision 5.
        fn opened() -> Curves {
            opened_on(&stored_as(5, vec![a_graph("c1", "Graph", 50.0)], None))
        }

        fn opened_on(stored: &ConfigResult) -> Curves {
            let mut curves = Curves::default();
            curves.follow(Some(stored), &[], 0.0);
            curves
        }

        /// The second point's duty of a curve, in the draft or in what is
        /// stored.
        fn second(config: Option<&Config>, id: &str) -> Option<f32> {
            match config?.curves.iter().find(|curve| curve.id() == id)? {
                CurveDef::Graph { points, .. } => points.get(1).map(|point| point.percent),
                _ => None,
            }
        }

        /// One ordinary change: the first curve, redrawn (`change`).
        fn change(curves: &mut Curves, percent: f32, now: f64) {
            let curve = curves
                .draft()
                .and_then(|draft| draft.curves.first())
                .cloned()
                .expect("a curve to change");
            curves.replace(a_graph(curve.id(), curve.name(), percent), false, now);
        }

        fn name_of(curves: &Curves, id: &str) -> Option<String> {
            named(curves, Some(id))
        }

        /// "leaves what is stored as the service gave it when the draft is
        /// edited".
        #[test]
        fn leaves_what_is_stored_as_the_service_gave_it_when_the_draft_is_edited() {
            let mut curves = opened();
            change(&mut curves, 80.0, 1.0);
            assert_eq!(second(curves.saved(), "c1"), Some(50.0));
            assert!(curves.dirty());
        }

        /// "does not throw away unsaved work when it is opened again": the
        /// bridge hands the page the same stored document on the next visit,
        /// and the draft stays.
        #[test]
        fn does_not_throw_away_unsaved_work_when_it_is_opened_again() {
            let stored = stored_as(5, vec![a_graph("c1", "Graph", 50.0)], None);
            let mut curves = opened_on(&stored);
            change(&mut curves, 80.0, 1.0);
            curves.follow(Some(&stored), &[], 2.0);
            assert!(curves.dirty());
            assert_eq!(second(curves.draft(), "c1"), Some(80.0));
            assert_eq!(curves.elsewhere, None);
        }

        /// "keeps what is known when the service could not be asked": the
        /// bridge's read that failed leaves nothing stored (`Model::unread`
        /// says why, `a_configuration_that_could_not_be_read_is_said_and_asked_for_again`
        /// in `pages/curve_editor.rs`), and the editor is not ready; one that
        /// had read keeps what it read.
        #[test]
        fn keeps_what_is_known_when_the_service_could_not_be_asked() {
            let mut fresh = Curves::default();
            fresh.follow(None, &[], 0.0);
            assert!(!fresh.ready());
            let mut curves = opened();
            change(&mut curves, 80.0, 1.0);
            curves.follow(None, &[], 2.0);
            assert!(curves.ready());
            assert_eq!(curves.saved().map(|saved| saved.revision), Some(5));
            assert_eq!(second(curves.draft(), "c1"), Some(80.0));
        }

        /// "starts a new step once the run has ended".
        #[test]
        fn starts_a_new_step_once_the_run_has_ended() {
            let mut curves = opened();
            curves.replace(a_graph("c1", "Graph", 60.0), true, 1.0);
            curves.end_step();
            curves.replace(a_graph("c1", "Graph", 70.0), true, 2.0);
            curves.end_step();
            curves.undo(3.0);
            assert_eq!(second(curves.draft(), "c1"), Some(60.0));
        }

        /// "forgets what was ahead once the document takes another road".
        #[test]
        fn forgets_what_was_ahead_once_the_document_takes_another_road() {
            let mut curves = opened();
            change(&mut curves, 80.0, 1.0);
            curves.undo(2.0);
            assert!(curves.redo_step().is_some());
            change(&mut curves, 90.0, 3.0);
            assert!(curves.redo_step().is_none());
        }

        /// "remembers fifty steps and no more".
        #[test]
        fn remembers_fifty_steps_and_no_more() {
            let mut curves = opened();
            for percent in 1..=60_u8 {
                curves.replace(
                    a_graph("c1", "Graph", f32::from(percent)),
                    false,
                    f64::from(percent),
                );
            }
            let mut steps = 0;
            while curves.undo_step().is_some() {
                curves.undo(100.0);
                steps += 1;
            }
            assert_eq!(steps, 50);
        }

        /// "lets go of a point that is no longer there".
        #[test]
        fn lets_go_of_a_point_that_is_no_longer_there() {
            let mut curves = opened();
            curves.choose(Some("c1".to_owned()));
            curves.point = Some(1);
            let flattened: CurveDef = serde_json::from_value(json!({
                "type": "graph", "id": "c1", "name": "Graph", "profile": "p1",
                "sensor": "temp/0", "points": [[30, 20]],
                "hysteresis": { "celsius": 0, "ignore_at_limits": true }
            }))
            .expect("a graph");
            curves.replace(flattened, false, 1.0);
            assert_eq!(curves.point, None);
        }

        /// "makes no step of a discard with nothing to discard".
        #[test]
        fn makes_no_step_of_a_discard_with_nothing_to_discard() {
            let mut curves = opened();
            curves.discard(1.0);
            assert!(curves.undo_step().is_none());
        }

        /// "calls off nothing when no drag is running".
        #[test]
        fn calls_off_nothing_when_no_drag_is_running() {
            let mut curves = opened();
            change(&mut curves, 70.0, 1.0);
            curves.cancel_step(2.0);
            assert_eq!(second(curves.draft(), "c1"), Some(70.0));
            assert!(curves.undo_step().is_some());
        }

        /// "Makes the move after an undo a step
        /// of its own": a run of arrow keys, Ctrl+Z while the run is still
        /// open, and the next press - one undo takes that press back alone.
        #[test]
        fn makes_the_move_after_an_undo_a_step_of_its_own() {
            let mut curves = opened();
            curves.choose(Some("c1".to_owned()));
            let up = |curves: &Curves| {
                let mut curve = curves.curve().cloned().expect("a curve");
                if let CurveDef::Graph { points, .. } = &mut curve
                    && let Some(first) = points.first_mut()
                {
                    first.percent += 1.0;
                }
                curve
            };
            let next = up(&curves);
            curves.replace(next, true, 1.0);
            curves.undo(1.1);
            let next = up(&curves);
            curves.replace(next, true, 1.2);
            assert!(curves.undo_step().is_some());
            curves.undo(1.3);
            let points = match curves.curve() {
                Some(CurveDef::Graph { points, .. }) => points
                    .iter()
                    .map(|point| [point.celsius, point.percent])
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            };
            assert_eq!(points, [[30.0, 20.0], [70.0, 50.0]]);
        }

        /// "leaves room in the identifier for its number where the name is
        /// free and the identifier is not".
        #[test]
        fn leaves_room_in_the_identifier_for_its_number_where_the_name_is_free_and_the_identifier_is_not()
         {
            let mut curves = opened();
            let long = "x".repeat(MAX_CURVE_NAME);
            let first = curves
                .add(
                    "graph",
                    "p1",
                    Some("temp/0"),
                    None,
                    Some(&long),
                    "Graph",
                    1.0,
                )
                .expect("made");
            curves.rename(&first, "Anders", 2.0);
            let second = curves
                .add(
                    "graph",
                    "p1",
                    Some("temp/0"),
                    None,
                    Some(&long),
                    "Graph",
                    3.0,
                )
                .expect("made");
            assert_eq!(name_of(&curves, &second), Some(long));
            assert_ne!(second, first);
            assert!(second.len() <= MAX_CURVE_NAME, "{}", second.len());
        }

        /// "keeps the identifier when a curve is renamed".
        #[test]
        fn keeps_the_identifier_when_a_curve_is_renamed() {
            let mut curves = opened();
            curves.rename("c1", "Ganz leise", 1.0);
            let first = curves.draft().and_then(|draft| draft.curves.first());
            assert_eq!(first.map(CurveDef::id), Some("c1"));
            assert_eq!(first.map(CurveDef::name), Some("Ganz leise"));
        }

        /// "keeps the old name rather than taking an empty one".
        #[test]
        fn keeps_the_old_name_rather_than_taking_an_empty_one() {
            let mut curves = opened();
            curves.rename("c1", "   ", 1.0);
            assert_eq!(name_of(&curves, "c1").as_deref(), Some("Graph"));
            assert!(!curves.dirty());
        }

        /// "takes a name another curve already has, because somebody chose
        /// it".
        #[test]
        fn takes_a_name_another_curve_already_has_because_somebody_chose_it() {
            let mut curves = opened();
            curves.add(
                "graph",
                "p1",
                Some("temp/0"),
                None,
                Some("Graph"),
                "Graph",
                1.0,
            );
            curves.rename("c1", "Graph (2)", 2.0);
            assert_eq!(name_of(&curves, "c1").as_deref(), Some("Graph (2)"));
        }

        /// A draft in which c1 is followed in p1 and mixed by m1, c4 is
        /// followed in p2 by a stored fan, and c3 is used by nothing
        /// (`used`).
        fn used() -> Curves {
            let mix: CurveDef = serde_json::from_value(json!({
                "type": "mix", "id": "m1", "name": "Mix", "profile": "p1",
                "operation": "max", "curves": ["c1", "c2"]
            }))
            .expect("a mix");
            opened_on(&stored_as(
                5,
                vec![
                    a_graph("c1", "c1", 50.0),
                    mix,
                    a_graph("c2", "c2", 50.0),
                    a_graph("c3", "Leise", 50.0),
                    in_profile(a_graph("c4", "Laut", 50.0), "p2"),
                ],
                Some(json!([
                    { "id": "p1", "name": "p1",
                      "assignments": { "pwm/0": { "mode": "curve", "curve": "c1" } } },
                    { "id": "p2", "name": "p2",
                      "assignments": { "pwm/1": { "mode": "curve", "curve": "c4" } } }
                ])),
            ))
        }

        /// "deletes a mix curve, and the curves it mixed are free of it".
        #[test]
        fn deletes_a_mix_curve_and_the_curves_it_mixed_are_free_of_it() {
            let mut curves = used();
            assert!(curves.remove("m1", 1.0));
            assert!(curves.remove("c2", 2.0));
        }

        /// "keeps a copy of a name at the limit within it, its number
        /// included": the page names the copy "Kopie von …"
        /// (`Asked::Duplicate` in `pages/curve_editor.rs`).
        #[test]
        fn keeps_a_copy_of_a_name_at_the_limit_within_it_its_number_included() {
            let mut curves = used();
            let long = "x".repeat(MAX_CURVE_NAME);
            curves.rename("c3", &long, 1.0);
            let copy = format!("Kopie von {long}");
            let first = curves.duplicate("c3", &copy, 2.0).expect("a copy");
            let second = curves.duplicate("c3", &copy, 3.0).expect("a copy");
            let cut = |room: usize| copy.chars().take(room).collect::<String>();
            assert_eq!(name_of(&curves, &first), Some(cut(MAX_CURVE_NAME)));
            assert_eq!(
                name_of(&curves, &second),
                Some(format!("{} (2)", cut(MAX_CURVE_NAME - 4)))
            );
        }

        /// Two profiles: in p1 pwm/0 follows c1 and pwm/1 follows c2; p2
        /// names nothing. p1 runs (`assigned`).
        fn assigned() -> Curves {
            let mut curves = opened_on(&stored_as(
                5,
                vec![
                    a_graph("c1", "Leise", 50.0),
                    a_graph("c2", "Laut", 50.0),
                    in_profile(a_graph("c5", "Anderswo", 50.0), "p2"),
                ],
                Some(json!([
                    { "id": "p1", "name": "p1", "assignments": {
                        "pwm/0": { "mode": "curve", "curve": "c1" },
                        "pwm/1": { "mode": "curve", "curve": "c2" } } },
                    { "id": "p2", "name": "p2", "assignments": {} }
                ])),
            ));
            curves.choose(Some("c1".to_owned()));
            curves
        }

        fn p1(curves: &Curves) -> Option<Mode> {
            curves
                .draft()?
                .profiles
                .iter()
                .find(|profile| profile.id == "p1")?
                .assignments
                .get("pwm/0")
                .cloned()
        }

        /// "is thrown away with the draft and brought back by undo".
        #[test]
        fn is_thrown_away_with_the_draft_and_brought_back_by_undo() {
            let mut curves = assigned();
            curves.release("p1", "pwm/0", 1.0);
            curves.discard(2.0);
            assert_eq!(
                p1(&curves),
                Some(Mode::Curve {
                    curve: "c1".to_owned()
                })
            );
            curves.undo(3.0);
            assert_eq!(p1(&curves), Some(Mode::Auto));
        }

        /// A refusal of `config.put`, as the bridge hands it on.
        fn refusal(code: FailureCode, data: Value) -> Answer {
            Err(Failure {
                code,
                data: Some(data),
            })
        }

        /// The editor with a change and its store asked for (`storing the
        /// draft`).
        fn stored_after_a_change() -> (Curves, Requests) {
            let mut curves = opened();
            change(&mut curves, 80.0, 1.0);
            let mut requests = Requests::default();
            assert!(curves.apply(false, &mut requests));
            assert_eq!(requests.take().len(), 1);
            (curves, requests)
        }

        /// "refuses when something denying came back with the warnings".
        #[test]
        fn refuses_when_something_denying_came_back_with_the_warnings() {
            let (mut curves, _) = stored_after_a_change();
            let answer = refusal(
                FailureCode::NeedsConfirmation,
                json!({ "issues": [
                    { "level": "warn", "code": "curve_falls", "path": "curves[0]", "message": "" },
                    { "level": "deny", "code": "curve_falls", "path": "x", "message": "" }
                ] }),
            );
            assert_eq!(
                curves.answered(Reply::CurvesStored, &answer, 2.0),
                Some(Outcome::Refused)
            );
            assert_eq!(curves.warnings_to_accept, None);
            assert_eq!(
                curves.trouble.as_ref().map(|trouble| trouble.code),
                Some(FailureCode::NeedsConfirmation)
            );
        }

        /// "offers to load what somebody else stored when the save collided".
        #[test]
        fn offers_to_load_what_somebody_else_stored_when_the_save_collided() {
            let (mut curves, _) = stored_after_a_change();
            let answer = refusal(FailureCode::Conflict, json!({ "current_revision": 12 }));
            assert_eq!(
                curves.answered(Reply::CurvesStored, &answer, 2.0),
                Some(Outcome::Refused)
            );
            assert_eq!(
                curves.trouble.as_ref().map(|trouble| trouble.code),
                Some(FailureCode::Conflict)
            );
            assert_eq!(curves.elsewhere, Some(12));
            assert!(curves.dirty());
        }

        /// "stores nothing while a save is already on its way": the second
        /// ask sends nothing, the first is answered as it would have been.
        #[test]
        fn stores_nothing_while_a_save_is_already_on_its_way() {
            let (mut curves, mut requests) = stored_after_a_change();
            assert!(!curves.apply(false, &mut requests));
            assert_eq!(requests.take().len(), 0);
            assert_eq!(
                curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 6 })), 2.0),
                Some(Outcome::Stored)
            );
        }

        /// "has nothing to take back before anything was stored".
        #[test]
        fn has_nothing_to_take_back_before_anything_was_stored() {
            let mut curves = opened();
            let mut requests = Requests::default();
            assert!(!curves.revert(&mut requests));
            assert_eq!(requests.take().len(), 0);
        }

        /// "is offered once, because what it put back is already in force".
        #[test]
        fn is_offered_once_because_what_it_put_back_is_already_in_force() {
            let (mut curves, mut requests) = stored_after_a_change();
            curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 6 })), 2.0);
            assert!(curves.revert(&mut requests));
            assert_eq!(
                curves.answered(Reply::CurvesReverted, &Ok(json!({ "revision": 7 })), 3.0),
                Some(Outcome::Reverted(true))
            );
            let _ = requests.take();
            assert!(!curves.revert(&mut requests));
            assert_eq!(requests.take().len(), 0);
        }

        /// "leaves the edit it took back one step away" (ADR-0242): what was
        /// stored and taken back is the redo step, named by what it did;
        /// "Wiederholen" brings it back as a draft, not stored, which
        /// "Übernehmen" can store again; and Ctrl+Z after it is back at what
        /// stands, with nothing unsaved.
        #[test]
        fn leaves_the_edit_it_took_back_one_step_away() {
            let (mut curves, mut requests) = stored_after_a_change();
            curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 6 })), 2.0);
            assert!(curves.redo_step().is_none());
            assert!(curves.revert(&mut requests));
            let _ = requests.take();
            curves.answered(Reply::CurvesReverted, &Ok(json!({ "revision": 7 })), 3.0);
            assert!(!curves.dirty());
            assert_eq!(second(curves.draft(), "c1"), Some(50.0));
            assert_eq!(
                curves
                    .redo_step()
                    .map(|step| (step.what, step.curve.as_deref())),
                Some((What::PointMoved, Some("c1")))
            );
            assert!(curves.undo_step().is_none());

            curves.redo(4.0);
            assert!(curves.dirty());
            assert_eq!(curves.changes(), 1);
            assert_eq!(second(curves.draft(), "c1"), Some(80.0));
            assert_eq!(second(curves.saved(), "c1"), Some(50.0));
            assert!(curves.apply(false, &mut requests));
            assert_eq!(requests.take()[0].params["base_revision"], 7);

            let (mut curves, mut requests) = stored_after_a_change();
            curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 6 })), 2.0);
            assert!(curves.revert(&mut requests));
            curves.answered(Reply::CurvesReverted, &Ok(json!({ "revision": 7 })), 3.0);
            curves.redo(4.0);
            curves.undo(5.0);
            assert!(!curves.dirty());
            assert_eq!(second(curves.draft(), "c1"), Some(50.0));
        }

        /// "Hands every other refusal to the caller
        /// and keeps what is known": a take-back refused for another reason
        /// than a conflict is put once, said, and changes nothing that was
        /// read - the stored document stays the one stored, the refused one
        /// is kept to be shown.
        #[test]
        fn a_take_back_refused_otherwise_keeps_what_is_known() {
            let (mut curves, mut requests) = stored_after_a_change();
            curves.answered(Reply::CurvesStored, &Ok(json!({ "revision": 6 })), 2.0);
            let saved = curves.saved().cloned();
            let _ = requests.take();
            assert!(curves.revert(&mut requests));
            assert_eq!(requests.take().len(), 1, "put once");
            let answer = refusal(FailureCode::Unauthorized, json!(null));
            assert_eq!(
                curves.answered(Reply::CurvesReverted, &answer, 3.0),
                Some(Outcome::Reverted(false))
            );
            assert_eq!(requests.take().len(), 0, "and not again");
            assert_eq!(
                curves.trouble.as_ref().map(|trouble| trouble.code),
                Some(FailureCode::Unauthorized)
            );
            assert_eq!(curves.saved().cloned(), saved);
            assert!(curves.refused.is_some());
        }

        /// "is passed over before the editor has read anything at all": an
        /// editor that has read nothing takes nothing and asks nothing - the
        /// configuration is the bridge's to read (`STORES_A_CONFIGURATION`
        /// in `bridge.rs`).
        #[test]
        fn is_passed_over_before_the_editor_has_read_anything_at_all() {
            let mut fresh = Curves::default();
            fresh.follow(None, &[], 1.0);
            let mut requests = Requests::default();
            assert_eq!(fresh.check(2.0, &mut requests), None);
            assert!(!fresh.ready());
            assert_eq!(requests.take().len(), 0);
        }

        /// "keeps the selected point when the curve is already open".
        #[test]
        fn keeps_the_selected_point_when_the_curve_is_already_open() {
            let mut curves = opened_on(&stored_as(
                5,
                vec![
                    a_graph("c1", "CPU leise", 50.0),
                    a_graph("c2", "Gehäuse", 50.0),
                ],
                None,
            ));
            curves.choose(Some("c1".to_owned()));
            curves.point = Some(0);
            curves.replace(a_graph("c1", "CPU leise", 80.0), false, 1.0);
            curves.undo(2.0);
            assert_eq!(curves.chosen.as_deref(), Some("c1"));
            assert_eq!(curves.point, Some(0));
        }
    }

    /// The marks while the
    /// service asks about a store (ADR-0146), against a made-up service
    /// that checks and asks as ADR-0146 has it (`serving`): `config.validate`
    /// names every warning of a document, `config.put` asks about those the
    /// stored one does not carry - held against each other by the curve and
    /// not by its place (ADR-0148).
    mod marks {
        use super::store::{a_graph, stored_as};
        use super::*;

        /// What the made-up service finds in a document (`findings`): every
        /// graph whose second duty is under its first, at its points.
        fn findings(config: &Config) -> Vec<Value> {
            config
                .curves
                .iter()
                .enumerate()
                .filter_map(|(at, curve)| {
                    let CurveDef::Graph { points, .. } = curve else {
                        return None;
                    };
                    let (cooler, hotter) = (points.first()?.percent, points.get(1)?.percent);
                    (hotter < cooler).then(|| {
                        json!({
                            "path": format!("curves[{at}].points"),
                            "message": format!(
                                "the curve falls as it gets hotter: {cooler} %, but {hotter} %"
                            ),
                            "level": "warn",
                            "code": "curve_falls",
                            "params": { "cooler": cooler, "hotter": hotter, "unit": "percent" }
                        })
                    })
                })
                .collect()
        }

        /// A finding as the service compares it (`compared`): the curve it
        /// is about by its identifier instead of its place in the list.
        fn compared(config: &Config, issue: &Value) -> String {
            let mut issue = issue.clone();
            let path = issue["path"].as_str().unwrap_or_default().to_owned();
            if let Some(rest) = path.strip_prefix("curves[")
                && let Some((at, after)) = rest.split_once(']')
                && let Some(curve) = at
                    .parse::<usize>()
                    .ok()
                    .and_then(|at| config.curves.get(at))
            {
                issue["path"] = json!(format!("curves[id={}]{after}", curve.id()));
            }
            issue.to_string()
        }

        /// The editor and the made-up service it asks, on a clock of its
        /// own; the page's `check` and `answered` as each frame calls them.
        struct Desk {
            curves: Curves,
            requests: Requests,
            /// What is stored, as the made-up service holds it.
            kept: Config,
            /// Whether the running check's answers are held back, and those
            /// that are.
            holding: bool,
            waiting: Vec<(Reply, Answer)>,
            /// Whether the check fails (`refusal("unreachable")`).
            failing: bool,
            /// How many checks were asked, and the document of the last.
            validated: usize,
            last_checked: Option<Config>,
            now: f64,
        }

        impl Desk {
            /// The editor opened on these curves (`serving`, `opened`).
            fn serving(stored: Vec<CurveDef>, holding: bool) -> Self {
                let stored = stored_as(5, stored, None);
                let mut curves = Curves::default();
                curves.follow(Some(&stored), &[], 0.0);
                Self {
                    curves,
                    requests: Requests::default(),
                    kept: stored.config,
                    holding,
                    waiting: Vec::new(),
                    failing: false,
                    validated: 0,
                    last_checked: None,
                    now: 0.0,
                }
            }

            /// The made-up service's answer.
            fn answer(&mut self, method: &str, params: &Value) -> Answer {
                let config: Config =
                    serde_json::from_value(params["config"].clone()).expect("a document");
                if method == "config.validate" {
                    self.validated += 1;
                    self.last_checked = Some(config.clone());
                    if self.failing {
                        return Err(Failure::of(FailureCode::Unreachable));
                    }
                    let issues = findings(&config);
                    return Ok(json!({ "ok": issues.is_empty(), "issues": issues }));
                }
                let standing: Vec<String> = findings(&self.kept)
                    .iter()
                    .map(|issue| compared(&self.kept, issue))
                    .collect();
                let brought: Vec<Value> = findings(&config)
                    .into_iter()
                    .filter(|issue| !standing.contains(&compared(&config, issue)))
                    .collect();
                if !brought.is_empty() && params.get("accept_warnings") != Some(&json!(true)) {
                    return Err(Failure::with(
                        FailureCode::NeedsConfirmation,
                        json!({ "issues": brought }),
                    ));
                }
                let revision = self.kept.revision + 1;
                let mut kept = config;
                kept.revision = revision;
                self.kept = kept;
                Ok(json!({ "revision": revision }))
            }

            /// Every question written down, answered - a check held back
            /// while `holding`; says what came of a store.
            fn pump(&mut self) -> Option<Outcome> {
                let mut outcome = None;
                for request in self.requests.take() {
                    let answer = self.answer(request.method, &request.params);
                    if self.holding && request.method == "config.validate" {
                        self.waiting.push((request.reply, answer));
                        continue;
                    }
                    outcome = self
                        .curves
                        .answered(request.reply, &answer, self.now)
                        .or(outcome);
                }
                outcome
            }

            /// The running check's wait run out, and its answer arrived
            /// (`checked`).
            fn checked(&mut self) {
                self.now += CHECK_S;
                self.curves.check(self.now, &mut self.requests);
                self.pump();
            }

            /// A change to a curve, a moment later.
            fn replace(&mut self, curve: CurveDef) {
                self.now += 0.01;
                self.curves.replace(curve, false, self.now);
            }

            /// "Übernehmen", and the check the next frame asks where the
            /// store wants one at once.
            fn apply(&mut self, accepted: bool) -> Option<Outcome> {
                self.now += 0.01;
                assert!(self.curves.apply(accepted, &mut self.requests));
                let outcome = self.pump();
                self.curves.check(self.now, &mut self.requests);
                self.pump();
                outcome
            }

            /// The answers that were held back arrive (`released`).
            fn released(&mut self) {
                self.holding = false;
                for (reply, answer) in std::mem::take(&mut self.waiting) {
                    self.curves.answered(reply, &answer, self.now);
                }
            }

            /// The marks, as the list and the band read them: curve by
            /// curve, the paths (`marks`).
            fn marks(&self) -> BTreeMap<String, Vec<String>> {
                self.curves
                    .warnings_by_curve()
                    .into_iter()
                    .map(|(id, issues)| (id, issues.into_iter().map(|issue| issue.path).collect()))
                    .collect()
            }

            /// What the question is about (`asked`).
            fn asked(&self) -> Option<Vec<String>> {
                self.curves
                    .warnings_to_accept
                    .as_ref()
                    .map(|issues| issues.iter().map(|issue| issue.path.clone()).collect())
            }
        }

        fn marked(pairs: &[(&str, &str)]) -> BTreeMap<String, Vec<String>> {
            pairs
                .iter()
                .map(|(id, path)| ((*id).to_owned(), vec![(*path).to_owned()]))
                .collect()
        }

        /// "keeps the mark of a curve whose warning stood before, and asks
        /// only about the new one".
        #[test]
        fn keeps_the_mark_of_a_curve_whose_warning_stood_before_and_asks_only_about_the_new_one() {
            let mut desk = Desk::serving(
                vec![a_graph("old", "Alt", 10.0), a_graph("new", "Neu", 50.0)],
                false,
            );
            desk.checked();
            assert_eq!(desk.marks(), marked(&[("old", "curves[0].points")]));
            desk.replace(a_graph("new", "Neu", 5.0));
            desk.checked();
            let both = marked(&[("old", "curves[0].points"), ("new", "curves[1].points")]);
            assert_eq!(desk.marks(), both);
            desk.validated = 0;

            assert_eq!(desk.apply(false), Some(Outcome::Warned));
            assert_eq!(desk.asked(), Some(vec!["curves[1].points".to_owned()]));
            assert_eq!(desk.marks(), both);
            assert_eq!(desk.validated, 0);

            assert_eq!(desk.apply(true), Some(Outcome::Stored));
            assert_eq!(desk.marks(), both);
        }

        /// "carries the standing mark over where the store was asked for
        /// before the check ran".
        #[test]
        fn carries_the_standing_mark_over_where_the_store_was_asked_for_before_the_check_ran() {
            let mut desk = Desk::serving(
                vec![a_graph("old", "Alt", 10.0), a_graph("new", "Neu", 50.0)],
                false,
            );
            desk.checked();
            desk.replace(a_graph("new", "Neu", 5.0));
            desk.holding = true;
            desk.validated = 0;

            assert_eq!(desk.apply(false), Some(Outcome::Warned));
            assert_eq!(desk.asked(), Some(vec!["curves[1].points".to_owned()]));
            let both = marked(&[("old", "curves[0].points"), ("new", "curves[1].points")]);
            assert_eq!(desk.marks(), both);
            // And the check is asked for this draft at once.
            assert_eq!(desk.validated, 1);
            assert_eq!(
                desk.last_checked.as_ref().map(|checked| &checked.curves),
                desk.curves.draft().map(|draft| &draft.curves)
            );

            desk.released();
            assert_eq!(desk.marks(), both);
            assert_eq!(desk.asked(), Some(vec!["curves[1].points".to_owned()]));
        }

        /// "marks what the store brings at once, and the rest with the
        /// check's answer, where no check had answered".
        #[test]
        fn marks_what_the_store_brings_at_once_and_the_rest_with_the_check_s_answer_where_no_check_had_answered()
         {
            let mut desk = Desk::serving(
                vec![a_graph("old", "Alt", 10.0), a_graph("new", "Neu", 50.0)],
                true,
            );
            desk.replace(a_graph("new", "Neu", 5.0));

            assert_eq!(desk.apply(false), Some(Outcome::Warned));
            assert_eq!(desk.asked(), Some(vec!["curves[1].points".to_owned()]));
            assert_eq!(desk.marks(), marked(&[("new", "curves[1].points")]));
            assert_eq!(desk.validated, 1);

            desk.released();
            assert_eq!(
                desk.marks(),
                marked(&[("old", "curves[0].points"), ("new", "curves[1].points")])
            );
        }

        /// "stores at the first ask where a warned curve only moved, and
        /// keeps its mark".
        #[test]
        fn stores_at_the_first_ask_where_a_warned_curve_only_moved_and_keeps_its_mark() {
            let mut desk = Desk::serving(
                vec![a_graph("first", "Erste", 50.0), a_graph("old", "Alt", 10.0)],
                false,
            );
            desk.checked();
            assert_eq!(desk.marks(), marked(&[("old", "curves[1].points")]));
            assert!(desk.curves.remove("first", desk.now + 0.01));
            desk.holding = true;

            assert_eq!(desk.apply(false), Some(Outcome::Stored));
            assert_eq!(desk.asked(), None);
            assert_eq!(desk.marks(), marked(&[("old", "curves[1].points")]));

            desk.checked();
            desk.released();
            assert_eq!(desk.marks(), marked(&[("old", "curves[0].points")]));
        }

        /// "marks a curve once whose warning is carried over and brought".
        #[test]
        fn marks_a_curve_once_whose_warning_is_carried_over_and_brought() {
            let mut desk = Desk::serving(
                vec![
                    a_graph("other", "Andere", 50.0),
                    a_graph("new", "Neu", 50.0),
                ],
                false,
            );
            desk.replace(a_graph("new", "Neu", 5.0));
            desk.checked();
            assert_eq!(desk.marks(), marked(&[("new", "curves[1].points")]));
            desk.replace(a_graph("other", "Andere", 60.0));
            desk.holding = true;

            assert_eq!(desk.apply(false), Some(Outcome::Warned));
            assert_eq!(desk.asked(), Some(vec!["curves[1].points".to_owned()]));
            assert_eq!(desk.marks(), marked(&[("new", "curves[1].points")]));
        }

        /// "does not carry a mark over for a curve that was changed since".
        #[test]
        fn does_not_carry_a_mark_over_for_a_curve_that_was_changed_since() {
            let mut desk = Desk::serving(
                vec![a_graph("old", "Alt", 10.0), a_graph("new", "Neu", 50.0)],
                false,
            );
            desk.checked();
            desk.replace(a_graph("old", "Alt", 60.0));
            desk.replace(a_graph("new", "Neu", 5.0));
            desk.holding = true;

            assert_eq!(desk.apply(false), Some(Outcome::Warned));
            assert_eq!(desk.marks(), marked(&[("new", "curves[1].points")]));
            desk.released();
            assert_eq!(desk.marks(), marked(&[("new", "curves[1].points")]));
        }

        /// "keeps what it put together where the check it asked for fails".
        #[test]
        fn keeps_what_it_put_together_where_the_check_it_asked_for_fails() {
            let mut desk = Desk::serving(
                vec![a_graph("old", "Alt", 10.0), a_graph("new", "Neu", 50.0)],
                false,
            );
            desk.checked();
            desk.replace(a_graph("new", "Neu", 5.0));
            desk.failing = true;

            assert_eq!(desk.apply(false), Some(Outcome::Warned));
            assert_eq!(desk.validated, 2);
            assert_eq!(
                desk.marks(),
                marked(&[("old", "curves[0].points"), ("new", "curves[1].points")])
            );
        }
    }
}
