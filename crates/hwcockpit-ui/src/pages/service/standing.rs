// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the service stands, worked out from its two witnesses (ADR-0129).
//!
//! **Windows** says whether a service named HardwareCockpit is installed and
//! whether it runs (`service::facts`, the service control manager). **The
//! pipe** says whether something answers this window (`Model::connected`).
//! Most of the time they agree, and the two times they do not are the ones
//! a page that trusted either alone would get wrong:
//!
//! - **Something answers, and Windows knows no running service.** The window
//!   talks to a service started by hand in a console; offering to stop "the
//!   service" there would stop nothing that runs.
//! - **Windows says it runs, and nothing answers.** Offering to start it
//!   would cost a prompt and change nothing; a restart is what may help.
//!
//! Plain arithmetic, no word of any language: the band draws what this says
//! (`band.rs`).

use crate::service::{ServiceFacts, ServiceRunning, ServiceStartType};

/// How often Windows is asked while the page is shown and the window is
/// visible, in seconds: the answer changes when somebody starts or stops the
/// service - which the page asks about out of turn anyway - or does so in
/// Windows' own list of services, which is the case the clock is for (NF-004;
/// ADR-0034).
pub(crate) const FACTS_EVERY: f64 = 5.0;

/// What Windows said, as the page holds it (`Asked`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Not answered yet.
    #[default]
    Asking,
    /// The facts, or none where no service of that name is installed - with
    /// the state of the connection the question was asked under: the two
    /// witnesses are read together only where they are of one moment.
    Answered {
        facts: Option<ServiceFacts>,
        under: bool,
    },
    /// The question itself failed, which is not "not
    /// installed" and is never shown as that.
    Failed,
}

/// How the service stands (`Standing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Windows has not answered for this state of the connection.
    Asking,
    /// Windows says it runs, and it answers.
    Running,
    /// Windows says it is stopped, and nothing answers.
    Stopped,
    /// Windows says it is on its way from one to the other.
    Moving,
    /// No service is installed, and nothing answers.
    Missing,
    /// Something answers, and it is not the installed service - none is
    /// installed, or the installed one is stopped.
    Console,
    /// Windows says it runs, and nothing answers.
    Silent,
    /// Something answers, and Windows could not be asked.
    Unconfirmed,
    /// Nothing answers, and Windows could not be asked.
    Unseen,
}

/// What the page may offer to do about the service (`Offer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    Start,
    Stop,
    Restart,
}

/// How the service stands, from what Windows said and what the pipe says.
pub(crate) fn standing_of(asked: &Asked, connected: bool) -> Standing {
    let (facts, under) = match asked {
        Asked::Failed => {
            return if connected {
                Standing::Unconfirmed
            } else {
                Standing::Unseen
            };
        }
        Asked::Asking => return Standing::Asking,
        Asked::Answered { facts, under } => (facts, *under),
    };
    if under != connected {
        return Standing::Asking;
    }
    let Some(facts) = facts else {
        return if connected {
            Standing::Console
        } else {
            Standing::Missing
        };
    };
    match facts.running {
        ServiceRunning::Moving => Standing::Moving,
        ServiceRunning::Running if connected => Standing::Running,
        ServiceRunning::Running => Standing::Silent,
        ServiceRunning::Stopped if connected => Standing::Console,
        ServiceRunning::Stopped => Standing::Stopped,
    }
}

/// What the page offers, in the order the buttons stand:
/// restart and stop for a service that runs and answers, or answers with
/// Windows silent; start for one that is stopped - unless it is disabled,
/// from which Windows starts nothing -, and where nothing answers and
/// Windows could not be asked; a restart and no stop for one that runs and
/// does not answer; nothing otherwise.
pub(crate) fn offers_of(
    standing: Standing,
    start_type: Option<ServiceStartType>,
) -> &'static [Offer] {
    match standing {
        Standing::Running | Standing::Unconfirmed => &[Offer::Restart, Offer::Stop],
        Standing::Stopped if start_type == Some(ServiceStartType::Disabled) => &[],
        Standing::Stopped | Standing::Unseen => &[Offer::Start],
        Standing::Silent => &[Offer::Restart],
        Standing::Asking | Standing::Moving | Standing::Missing | Standing::Console => &[],
    }
}

/// The facts Windows gave, where it gave any.
pub(crate) fn facts_of(asked: &Asked) -> Option<&ServiceFacts> {
    match asked {
        Asked::Answered { facts, .. } => facts.as_ref(),
        Asked::Asking | Asked::Failed => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! Every combination of the
    //! two witnesses, named by what the page then says.

    use super::*;

    /// What the window's fixture says of the installed service.
    pub(crate) fn the_facts() -> ServiceFacts {
        ServiceFacts {
            running: ServiceRunning::Running,
            start_type: ServiceStartType::Automatic,
            account: "LocalSystem".to_owned(),
            program: r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe".to_owned(),
            process: Some(4812),
            written: Some(1_789_200_000),
        }
    }

    fn stopped() -> ServiceFacts {
        ServiceFacts {
            running: ServiceRunning::Stopped,
            process: None,
            ..the_facts()
        }
    }

    fn answered(facts: Option<ServiceFacts>, under: bool) -> Asked {
        Asked::Answered { facts, under }
    }

    #[test]
    fn how_the_service_stands() {
        // Runs: Windows says so, and it answers.
        assert_eq!(
            standing_of(&answered(Some(the_facts()), true), true),
            Standing::Running
        );
        // Stopped: Windows says so, and nothing answers.
        assert_eq!(
            standing_of(&answered(Some(stopped()), false), false),
            Standing::Stopped
        );
        // A console's: something answers and Windows says stopped, or none
        // is installed.
        assert_eq!(
            standing_of(&answered(Some(stopped()), true), true),
            Standing::Console
        );
        assert_eq!(standing_of(&answered(None, true), true), Standing::Console);
        // Runs and is silent.
        assert_eq!(
            standing_of(&answered(Some(the_facts()), false), false),
            Standing::Silent
        );
        // Missing.
        assert_eq!(
            standing_of(&answered(None, false), false),
            Standing::Missing
        );
        // On its way, whatever the pipe says.
        let moving = ServiceFacts {
            running: ServiceRunning::Moving,
            ..the_facts()
        };
        assert_eq!(
            standing_of(&answered(Some(moving.clone()), true), true),
            Standing::Moving
        );
        assert_eq!(
            standing_of(&answered(Some(moving), false), false),
            Standing::Moving
        );
        // Never "not installed" where the question failed.
        assert_eq!(standing_of(&Asked::Failed, true), Standing::Unconfirmed);
        assert_eq!(standing_of(&Asked::Failed, false), Standing::Unseen);
        // Being asked before Windows has answered.
        assert_eq!(standing_of(&Asked::Asking, true), Standing::Asking);
        assert_eq!(standing_of(&Asked::Asking, false), Standing::Asking);
    }

    #[test]
    fn the_two_witnesses_are_read_together_only_where_they_are_of_one_moment() {
        // "Running" under a connection that has gone since says nothing
        // until Windows has been asked again.
        assert_eq!(
            standing_of(&answered(Some(the_facts()), true), false),
            Standing::Asking
        );
        assert_eq!(
            standing_of(&answered(Some(stopped()), false), true),
            Standing::Asking
        );
    }

    #[test]
    fn what_the_page_offers() {
        use ServiceStartType::{Automatic, Disabled, Manual};
        assert_eq!(
            offers_of(Standing::Running, Some(Automatic)),
            [Offer::Restart, Offer::Stop]
        );
        assert_eq!(
            offers_of(Standing::Stopped, Some(Automatic)),
            [Offer::Start]
        );
        assert_eq!(offers_of(Standing::Stopped, Some(Manual)), [Offer::Start]);
        // Windows refuses to start a disabled service.
        assert_eq!(offers_of(Standing::Stopped, Some(Disabled)), []);
        assert_eq!(
            offers_of(Standing::Silent, Some(Automatic)),
            [Offer::Restart]
        );
        // None of the three would reach a console's service.
        assert_eq!(offers_of(Standing::Console, Some(Automatic)), []);
        assert_eq!(offers_of(Standing::Console, None), []);
        // What the pipe alone justifies where Windows could not be asked.
        assert_eq!(
            offers_of(Standing::Unconfirmed, None),
            [Offer::Restart, Offer::Stop]
        );
        assert_eq!(offers_of(Standing::Unseen, None), [Offer::Start]);
        for standing in [Standing::Asking, Standing::Moving, Standing::Missing] {
            assert_eq!(offers_of(standing, Some(Automatic)), [], "{standing:?}");
        }
    }

    #[test]
    fn what_windows_said() {
        let facts = the_facts();
        assert_eq!(facts_of(&answered(Some(facts.clone()), true)), Some(&facts));
        assert_eq!(facts_of(&answered(None, true)), None);
        assert_eq!(facts_of(&Asked::Failed), None);
        assert_eq!(facts_of(&Asked::Asking), None);
        // Written out, so that changing the clock is a decision made in two
        // places (NF-004).
        assert!((FACTS_EVERY - 5.0).abs() < f64::EPSILON);
    }
}
