// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The power plan and the power mode Windows runs under, followed while the
//! service runs (ADR-0210).
//!
//! Read once at the start and again whenever Windows reports a change
//! (`hwcockpit_platform::power_plan`). What it is now, and where it changed
//! in the last hour, is what `system.info` says under `power_plan`; each
//! change counts for `system.changed`, so that a window and the command line
//! ask again, and is a line with the code [`POWER_PLAN_CHANGED`], which the
//! events page words and the processor page draws as a mark in its charts.
//!
//! Not an entry of the Windows application log: a notebook moving between
//! battery and mains changes its mode several times a day, and the application
//! log is for what somebody has to look at (ADR-0030).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use hwcockpit_ipc::{PowerPlanChange, PowerPlanInfo};
use hwcockpit_platform::power_plan::{self, Mode, Plan, PlanHandler, PlanWatch};
use tracing::{info, warn};

use crate::ipc::now_ms;

/// The code of the line a change is said in, which the window's events page
/// words (ADR-0057).
pub(crate) const POWER_PLAN_CHANGED: &str = "power_plan_changed";

/// How far back the changes are kept: the history's hour, which is as far
/// as the processor page's charts reach (ADR-0056).
const KEPT_FOR_MS: u64 = 60 * 60 * 1000;

/// How many changes are kept at the most, however many the hour had.
const KEPT: usize = 32;

/// The plan and the mode as they are now, and their changes; shared with the
/// protocol.
#[derive(Debug, Clone, Default)]
pub(crate) struct Shared {
    state: Arc<Mutex<State>>,
    /// Counts the changes, for `system.changed`.
    changes: Arc<AtomicU64>,
}

/// What is known, and when it changed.
#[derive(Debug, Default)]
struct State {
    plan: Option<Plan>,
    mode: Option<Mode>,
    /// The changes, oldest first: when, and what it was afterwards.
    moments: VecDeque<PowerPlanChange>,
}

impl Shared {
    /// As `system.info` says it: `None` before anything was heard.
    pub(crate) fn get(&self, now_ms: u64) -> Option<PowerPlanInfo> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        forget_before(&mut state.moments, now_ms);
        if state.plan.is_none() && state.mode.is_none() {
            return None;
        }
        Some(PowerPlanInfo {
            plan: state.plan.as_ref().and_then(|plan| plan.name.clone()),
            plan_id: state.plan.as_ref().map(|plan| plan.id.clone()),
            mode: state.mode.map(|mode| mode.code().to_owned()),
            changes: state.moments.iter().cloned().collect(),
        })
    }

    /// How many times the plan or the mode changed since the start.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    /// Notes what Windows said: a plan, a mode, or both. The first word of
    /// each is what it is, not a change; every later one that differs is.
    pub(crate) fn heard(&self, plan: Option<Plan>, mode: Option<Mode>, now_ms: u64) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut changed = false;
        if let Some(plan) = plan
            && state.plan.as_ref() != Some(&plan)
        {
            changed |= state.plan.is_some();
            state.plan = Some(plan);
        }
        if let Some(mode) = mode
            && state.mode != Some(mode)
        {
            changed |= state.mode.is_some();
            state.mode = Some(mode);
        }
        if !changed {
            return;
        }
        let plan = state.plan.as_ref().and_then(|plan| plan.name.clone());
        let mode = state.mode.map(|mode| mode.code().to_owned());
        info!(
            code = POWER_PLAN_CHANGED,
            plan = plan.as_deref().unwrap_or(""),
            mode = mode.as_deref().unwrap_or(""),
            "Windows changed its power plan or mode"
        );
        state.moments.push_back(PowerPlanChange {
            at: now_ms,
            plan,
            mode,
        });
        forget_before(&mut state.moments, now_ms);
        while state.moments.len() > KEPT {
            state.moments.pop_front();
        }
        drop(state);
        self.changes.fetch_add(1, Ordering::AcqRel);
    }
}

/// Drops the changes older than the hour that is kept.
fn forget_before(moments: &mut VecDeque<PowerPlanChange>, now_ms: u64) {
    let from = now_ms.saturating_sub(KEPT_FOR_MS);
    while moments.front().is_some_and(|moment| moment.at < from) {
        moments.pop_front();
    }
}

/// What the power manager's threads hand a change to.
struct Heard(Shared);

impl PlanHandler for Heard {
    fn plan_changed(&self) {
        self.0.heard(power_plan::active_plan(), None, now_ms());
    }

    fn mode_is(&self, mode: Mode) {
        self.0.heard(None, Some(mode), now_ms());
    }
}

/// Reads the plan and follows it, and the mode, from now on. `None` where
/// Windows would not register the watch; the plan read at the start stands
/// then, and the log says so.
pub(crate) fn follow(shared: &Shared) -> Option<PlanWatch> {
    shared.heard(power_plan::active_plan(), None, now_ms());
    match power_plan::watch_plan(Arc::new(Heard(shared.clone()))) {
        Ok(watch) => {
            if watch.follows_the_mode() {
                info!("the power plan and the power mode are followed");
            } else {
                info!("the power plan is followed; Windows does not report the power mode here");
            }
            Some(watch)
        }
        Err(problem) => {
            warn!(%problem, "the power plan cannot be followed - the one read at the start stands");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(name: &str) -> Plan {
        Plan {
            id: format!("{name:0>36}"),
            name: Some(name.to_owned()),
        }
    }

    /// ADR-0210: the first word of the plan and of the mode is what they
    /// are; every later one that differs is a change, counted and kept with
    /// its moment.
    #[test]
    fn a_change_of_the_plan_or_the_mode_is_counted_and_kept() {
        let shared = Shared::default();
        assert_eq!(shared.get(0), None, "nothing heard yet");

        shared.heard(Some(plan("Ausbalanciert")), None, 1_000);
        shared.heard(None, Some(Mode::Balanced), 1_000);
        assert_eq!(shared.changes(), 0, "what it is, not a change");

        shared.heard(None, Some(Mode::Balanced), 2_000);
        assert_eq!(shared.changes(), 0, "the same again is no change");

        shared.heard(None, Some(Mode::MaxPerformance), 3_000);
        shared.heard(Some(plan("Höchstleistung")), None, 4_000);
        assert_eq!(shared.changes(), 2);

        let said = shared.get(5_000).expect("said");
        assert_eq!(said.plan.as_deref(), Some("Höchstleistung"));
        assert_eq!(said.mode.as_deref(), Some("max_performance"));
        assert_eq!(
            said.changes
                .iter()
                .map(|change| (change.at, change.mode.clone()))
                .collect::<Vec<_>>(),
            [
                (3_000, Some("max_performance".to_owned())),
                (4_000, Some("max_performance".to_owned()))
            ]
        );
    }

    /// The changes reach back an hour and no further, and no more than
    /// [`KEPT`] of them.
    #[test]
    fn the_changes_reach_back_an_hour() {
        let shared = Shared::default();
        shared.heard(None, Some(Mode::Balanced), 0);
        for at in 1..=40 {
            let mode = if at % 2 == 0 {
                Mode::Balanced
            } else {
                Mode::MaxPerformance
            };
            shared.heard(None, Some(mode), at * 1_000);
        }
        assert_eq!(shared.get(40_000).expect("said").changes.len(), KEPT);
        assert!(
            shared
                .get(40_001 + KEPT_FOR_MS)
                .expect("said")
                .changes
                .is_empty(),
            "more than an hour later"
        );
    }
}
