// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installing the kernel driver from the window (ADR-0013, F-046).
//!
//! One store for the window, like `shell/starting.rs`: the places that offer
//! the button beside the driver's warning - the overview's card of the system
//! state, step 1 of the setup and the header's list under the light
//! (`components/driver_install.rs`) - must not fight. One press is one
//! elevated run and one prompt of Windows, whichever was pressed, and every
//! button shows the same wait.
//!
//! **The wait is shared**: [`Installing::busy`] is what every button reads,
//! so all of them rest while the command line runs - Windows asking, the
//! package's setup and the restart of the service, up to a hundred and
//! thirty seconds (`DRIVER_WITHIN` in `control.rs`).
//!
//! **What came of it is said once**, where the person pressed
//! ([`Installing::said`]): said in two places at once it would be read out
//! twice. It stands until the next press, or until the button is gone -
//! which is what a press that worked comes to, once the window has
//! connected again and the service no longer reports the warning.
//!
//! **No wait for the connection.** Unlike the start of the service, nothing
//! here waits for the window to connect after the answer: the command
//! answers once the service runs again, and a second press in the gap would
//! be a second installation, which the button offers only for as long as
//! the warning stands.

use crate::bridge::FailureCode;
use crate::requests::{Answer, Errand, Reply, Requests};

/// Where a button that installs the driver stands (`Place`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The overview's card of the system state.
    Overview,
    /// Step 1 of the setup.
    Setup,
    /// The header's list of what is wrong, under the light
    /// (`shell/messages.rs`).
    Header,
}

/// What came of a press (`Outcome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The command line's answer that the driver is installed and the
    /// service runs again.
    Installed,
    /// The refusal `reboot_needed`, which is none: installed, and not used
    /// before Windows is restarted.
    Reboot,
    /// Refused with the errand's code; the words are the button's.
    Refused(FailureCode),
}

impl Outcome {
    /// Whether it is said quietly, in the voice of the sentences around it
    /// and without the mark (`quiet`): a press that worked, a driver that
    /// waits for a restart, and a declined prompt.
    pub(crate) fn quiet(self) -> bool {
        matches!(
            self,
            Self::Installed | Self::Reboot | Self::Refused(FailureCode::Declined)
        )
    }
}

/// Where a press stands, wherever it was made, and what came of the last.
#[derive(Debug, Clone, Default)]
pub(crate) struct Installing {
    /// Whether a press is being carried out.
    busy: bool,
    /// What came of the last press, and where it was pressed.
    outcome: Option<(Place, Outcome)>,
    /// Where the press under way was made.
    from: Option<Place>,
    /// Counts the presses, so that an answer to one put back by
    /// `Installing::forget` changes nothing.
    run: u64,
}

impl Installing {
    /// Whether a press is being carried out, wherever it was made.
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    /// What came of the last press, for the place it was made at; nothing
    /// elsewhere (`said`).
    pub(crate) fn said(&self, at: Place) -> Option<Outcome> {
        self.outcome
            .filter(|(from, _)| *from == at)
            .map(|(_, what)| what)
    }

    /// Installs the driver: `hwcockpit driver install` run elevated, as an
    /// errand (`install`). One at a time, across every place: a second
    /// press while Windows is asking would put a second prompt behind the
    /// first. Says whether this press counts.
    pub(crate) fn press(&mut self, from: Place, requests: &mut Requests) -> bool {
        if self.busy {
            return false;
        }
        self.run += 1;
        self.busy = true;
        self.outcome = None;
        self.from = Some(from);
        requests.run(Errand::InstallDriver, Reply::DriverInstalled(self.run));
        true
    }

    /// What the command line answered.
    pub(crate) fn answered(&mut self, run: u64, answer: &Answer) {
        if run != self.run || !self.busy {
            return;
        }
        let what = match answer {
            Ok(_) => Outcome::Installed,
            Err(failure) if failure.code == FailureCode::RebootNeeded => Outcome::Reboot,
            Err(failure) => Outcome::Refused(failure.code),
        };
        self.outcome = self.from.map(|from| (from, what));
        self.busy = false;
    }

    /// Puts the store back to a window that has just opened (`forget`, for
    /// the tests' setup): an answer that comes back afterwards finds another
    /// run and changes nothing.
    #[cfg(test)]
    pub(crate) fn forget(&mut self) {
        self.run += 1;
        self.outcome = None;
        self.busy = false;
    }

    /// The state after a press at `from` that ended so - for the pictures,
    /// which draw what a click came to without running one.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn ended(from: Place, what: Outcome) -> Self {
        Self {
            outcome: Some((from, what)),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    //! The store: one run, its outcome said where it was pressed.

    use super::*;
    use crate::bridge::Failure;

    fn refused(code: FailureCode) -> Answer {
        Err(Failure::of(code))
    }

    #[test]
    fn it_asks_once_and_rests_while_the_command_line_runs() {
        let mut installing = Installing::default();
        let mut requests = Requests::default();
        assert!(installing.press(Place::Overview, &mut requests));
        assert!(installing.busy());
        // A second press, here or in the other place, is no second prompt.
        assert!(!installing.press(Place::Overview, &mut requests));
        assert!(!installing.press(Place::Setup, &mut requests));
        assert_eq!(
            requests.take_errands(),
            [(Errand::InstallDriver, Reply::DriverInstalled(1))]
        );
        installing.answered(1, &Ok(serde_json::Value::Null));
        assert!(!installing.busy());
        assert_eq!(installing.said(Place::Overview), Some(Outcome::Installed));
        // Said only where it was pressed.
        assert_eq!(installing.said(Place::Setup), None);
    }

    #[test]
    fn a_restart_of_the_computer_is_an_answer_and_not_a_fault() {
        let mut installing = Installing::default();
        let mut requests = Requests::default();
        installing.press(Place::Setup, &mut requests);
        installing.answered(1, &refused(FailureCode::RebootNeeded));
        let said = installing.said(Place::Setup);
        assert_eq!(said, Some(Outcome::Reboot));
        assert!(said.is_some_and(Outcome::quiet));
    }

    #[test]
    fn a_declined_prompt_is_quiet_a_failure_is_not_and_both_can_be_pressed_again() {
        let mut installing = Installing::default();
        let mut requests = Requests::default();
        installing.press(Place::Overview, &mut requests);
        installing.answered(1, &refused(FailureCode::Declined));
        let declined = installing.said(Place::Overview);
        assert_eq!(declined, Some(Outcome::Refused(FailureCode::Declined)));
        assert!(declined.is_some_and(Outcome::quiet));
        assert!(installing.press(Place::Overview, &mut requests));
        // The new press takes the old sentence away.
        assert_eq!(installing.said(Place::Overview), None);
        installing.answered(2, &refused(FailureCode::ElevatedFailed));
        let failed = installing.said(Place::Overview);
        assert_eq!(failed, Some(Outcome::Refused(FailureCode::ElevatedFailed)));
        assert!(!failed.is_some_and(Outcome::quiet));
    }

    #[test]
    fn an_answer_to_a_press_put_back_changes_nothing() {
        let mut installing = Installing::default();
        let mut requests = Requests::default();
        installing.press(Place::Overview, &mut requests);
        installing.forget();
        assert!(!installing.busy());
        installing.answered(1, &Ok(serde_json::Value::Null));
        assert_eq!(installing.said(Place::Overview), None);
    }
}
