// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The notifications of a window run against the made-up service, kept
//! instead of shown (`notify.rs`).
//!
//! The window's own process sends the notifications, and against the
//! made-up service it must not reach the notification centre of the machine
//! it runs on - a run for a picture or a test is no emergency. So each is
//! written down, with its title and its sentence, and said in the log, where
//! a run can be read for it.
//!
//! Each is kept with its occasion, or none for a hint, and the log says how it
//! would have been heard (`Occasion::urgency`, ADR-0245) and where a press
//! would lead (`Occasion::press`).
//!
//! With `--mock-notice=pressed` each occasion kept is pressed two seconds later
//! ([`PRESSED_AFTER`]), as somebody pressing the toast would - the hints, such
//! as the one on the first close or what the tray's hand-over came to, are not
//! (`Notifier::hint`): what a press does is the window's
//! (`Notifier::when_pressed`), so a run shows the window opening on the
//! header's list of alarms while an alarm is open, and on the Events page
//! otherwise or for the lost service (ADR-0245).

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use super::address::NoticeWord;
use crate::notify::{Notifier, Occasion, Pressed};

/// How long after it was kept a notification is pressed under
/// `--mock-notice=pressed`.
pub(crate) const PRESSED_AFTER: Duration = Duration::from_secs(2);

/// The notifications the made-up window has handed over, in order: title,
/// sentence, and the occasion - none for a hint.
#[derive(Default)]
pub(crate) struct Recorder {
    shown: Mutex<Vec<(String, String, Option<Occasion>)>>,
    /// Whether each is pressed after [`PRESSED_AFTER`].
    notice: NoticeWord,
    /// What a press does, once the window has said it.
    pressed: OnceLock<Pressed>,
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Recorder")
            .field("shown", &self.shown)
            .field("notice", &self.notice)
            .finish_non_exhaustive()
    }
}

impl Recorder {
    /// A recorder that keeps its notifications, or presses each as
    /// `notice` says.
    pub(crate) fn new(notice: NoticeWord) -> Self {
        Self {
            notice,
            ..Self::default()
        }
    }

    /// What it was handed so far: title and sentence of each.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Vec<(String, String)> {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(title, body, _)| (title.clone(), body.clone()))
            .collect()
    }

    /// The occasion of each it was handed so far; none for a hint.
    #[cfg(test)]
    pub(crate) fn occasions(&self) -> Vec<Option<Occasion>> {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(_, _, occasion)| *occasion)
            .collect()
    }

    /// Writes one down.
    fn keep(&self, title: &str, body: &str, occasion: Option<Occasion>) {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((title.to_owned(), body.to_owned(), occasion));
    }
}

impl Notifier for Recorder {
    /// Kept with how it would have been heard and where a press would lead,
    /// and pressed after [`PRESSED_AFTER`] where the address says so.
    fn show(&self, occasion: Occasion, title: &str, body: &str) -> Result<(), String> {
        let (urgency, press) = (occasion.urgency(), occasion.press());
        tracing::info!(
            title,
            body,
            ?urgency,
            ?press,
            "a notification, kept by the made-up service"
        );
        self.keep(title, body, Some(occasion));
        if self.notice == NoticeWord::Pressed
            && let Some(pressed) = self.pressed.get().cloned()
        {
            let spawned = std::thread::Builder::new()
                .name("hwcockpit-ui-mock-press".to_owned())
                .spawn(move || {
                    std::thread::sleep(PRESSED_AFTER);
                    tracing::info!(?press, "a notification, pressed by the made-up service");
                    pressed(press);
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "no thread to press the notification on");
            }
        }
        Ok(())
    }

    fn when_pressed(&self, pressed: Pressed) {
        let _ = self.pressed.set(pressed);
    }

    /// Kept like the others, quiet, and never pressed: a press on a hint
    /// asks for nothing (`Notifier::hint`).
    fn hint(&self, title: &str, body: &str) -> Result<(), String> {
        tracing::info!(title, body, "a hint, kept by the made-up service");
        self.keep(title, body, None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify;
    use crate::preferences::Notifications;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// Kept in order, each with its title, its sentence and its occasion,
    /// and never refused.
    #[test]
    fn a_notification_is_kept_and_not_shown() {
        let recorder = Recorder::default();
        assert_eq!(recorder.show(Occasion::Emergency, "Titel", "Satz"), Ok(()));
        assert_eq!(recorder.hint("Zweiter", ""), Ok(()));
        assert_eq!(recorder.show(Occasion::Lost, "Dritter", "x"), Ok(()));
        assert_eq!(
            recorder.shown(),
            [
                ("Titel".to_owned(), "Satz".to_owned()),
                ("Zweiter".to_owned(), String::new()),
                ("Dritter".to_owned(), "x".to_owned()),
            ]
        );
        assert_eq!(
            recorder.occasions(),
            [Some(Occasion::Emergency), None, Some(Occasion::Lost)]
        );
    }

    /// Under `--mock-notice=pressed` each occasion is pressed after
    /// [`PRESSED_AFTER`], leading where its occasion's press leads, and the
    /// hint is not; kept, none is.
    #[test]
    fn a_notification_is_pressed_where_the_address_says_so() {
        use crate::notify::Press;
        use std::sync::Arc;
        use std::sync::mpsc;

        let (presses, heard) = mpsc::channel();
        let recorder = Recorder::new(NoticeWord::Pressed);
        let sender = Mutex::new(presses);
        recorder.when_pressed(Arc::new(move |press| {
            let _ = sender
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .send(press);
        }));
        assert_eq!(recorder.show(Occasion::Emergency, "Titel", "Satz"), Ok(()));
        assert_eq!(
            heard
                .recv_timeout(PRESSED_AFTER + Duration::from_secs(5))
                .ok(),
            Some(Press::Alarms),
            "pressed, to the alarms"
        );
        assert_eq!(recorder.show(Occasion::Lost, "Weg", "Satz"), Ok(()));
        assert_eq!(
            heard
                .recv_timeout(PRESSED_AFTER + Duration::from_secs(5))
                .ok(),
            Some(Press::Events),
            "pressed, to the Events page"
        );
        // The hint on the first close is kept and never pressed.
        assert_eq!(recorder.hint("Hinweis", "Satz"), Ok(()));
        assert!(
            heard
                .recv_timeout(PRESSED_AFTER + Duration::from_millis(500))
                .is_err(),
            "the hint, not pressed"
        );
        assert_eq!(recorder.shown().len(), 3);

        let (presses, heard) = mpsc::channel();
        let kept = Recorder::new(NoticeWord::Kept);
        let sender = Mutex::new(presses);
        kept.when_pressed(Arc::new(move |press| {
            let _ = sender
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .send(press);
        }));
        assert_eq!(kept.show(Occasion::Emergency, "Titel", "Satz"), Ok(()));
        assert!(
            heard
                .recv_timeout(PRESSED_AFTER + Duration::from_millis(500))
                .is_err(),
            "kept, not pressed"
        );
    }

    /// An occasion sent through it arrives titled in the words of `words::Host`, its
    /// sentence as it was sent.
    #[test]
    fn an_occasion_arrives_titled() {
        let recorder = Recorder::default();
        let on = Notifications {
            emergency: true,
            service_lost: true,
        };
        notify::send(&recorder, on, Occasion::Lost, "body");
        let shown = recorder.shown();
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert_eq!(recorder.occasions(), [Some(Occasion::Lost)]);
        let (title, body) = &shown[0];
        // In the language the process speaks, which another test may have
        // changed meanwhile.
        let titles = ["de", "en"].map(|language| {
            let locale = Locale::restore(Some(language), None, "de-DE");
            Speech::new(locale).host().lost_title
        });
        assert!(titles.contains(&title.as_str()), "{title}");
        assert_eq!(body, "body");
    }
}
