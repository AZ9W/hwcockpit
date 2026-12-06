// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Receipts for what was just done in this window
//! (docs/04-design/mockups/component-sheet.html, "Toasts").
//! `toast_stack.rs` draws them.
//!
//! A toast answers an action somebody took in this window a moment ago -
//! "copied", "not switched" - and nothing else; a state that lasts is said by
//! a banner, which stays exactly as long as the state does. One store for
//! the window, kept by the frame's state: whatever takes an action shows its
//! receipt here.
//!
//! A toast keeps the moment it is due, in egui's time, and the frame takes
//! away what has fallen due and asks to be drawn again when the next one
//! falls (`Toasts::follow`).
//!
//! A toast may offer one thing to do about what it says (`ToastAction`):
//! "Rückgängig" under a profile switch that regulates nothing
//! (`profile_switch.rs`), "Regelung wieder aufnehmen" under every output handed
//! to the BIOS (ADR-0244, `handover.rs`), "Ordner öffnen" under an export
//! (`transfer.rs`), "Anzeigen" under a detailed report that arrived while
//! another page was open (`pages/settings/detailed.rs`). One and not a list: a
//! receipt with two buttons is a dialog in the corner. The store keeps what the
//! button does as a [`Does`], and the frame's state carries it out once the
//! toast is gone (`State::act`); a receipt that offers something does not go by
//! itself.

/// How the action went: done, done with a catch, or not done (`ToastKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Ok,
    Warn,
    Crit,
}

/// What a toast's button does, carried out by the frame's state once the
/// toast is gone (`ToastAction.run`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Does {
    /// Puts the profile `id`, named `name`, in force again - whether it
    /// regulates nothing (`nothing`) for its own receipt - through the
    /// window's one switch (`activation.activate(before)`).
    Activate {
        id: String,
        name: String,
        nothing: bool,
    },
    /// Takes every output back from the BIOS, through the window's one
    /// handover (`handover.resume`, ADR-0244).
    Resume,
    /// Shows a file this window exported in its folder, by the path the export
    /// was answered with (`transfer.reveal`).
    Reveal(String),
    /// Opens a page (`route.go`).
    Go(super::route::Page),
}

/// The one thing a toast offers to do about what it says (`ToastAction`): what
/// its button says, and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToastAction {
    pub(crate) label: String,
    pub(crate) does: Does,
}

impl ToastAction {
    /// A button saying `label` that does `does`.
    pub(crate) fn new(label: &str, does: Does) -> Self {
        Self {
            label: label.to_owned(),
            does,
        }
    }
}

/// One toast on screen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Toast {
    pub(crate) id: u64,
    pub(crate) kind: ToastKind,
    /// What happened, in one sentence.
    pub(crate) title: String,
    /// What it means, if that needs saying.
    pub(crate) hint: Option<String>,
    /// What can be done about it from here, if anything.
    pub(crate) action: Option<ToastAction>,
    /// When it arrived, in egui's time: for the slide it comes in with.
    pub(crate) arrived: f64,
    /// When it goes by itself, where it does and is not held.
    due: Option<f64>,
}

/// How long a receipt stays, in seconds (`VISIBLE_MS`): long enough to be read
/// once, short enough to be gone before the next action - and only for the
/// plain receipt. A failure and a warning stay until they are closed (WCAG 2.2,
/// 2.2.1).
const VISIBLE: f64 = 4.0;

/// Whether a toast goes by itself (`timed`): only the plain receipt does,
/// and only while it offers nothing to do - a button that is gone after
/// four seconds is a time limit on using it (WCAG 2.2, 2.2.1).
fn timed(toast: &Toast) -> bool {
    toast.kind == ToastKind::Ok && toast.action.is_none()
}

/// Every toast on screen, oldest first (`Toasts`).
#[derive(Debug, Default)]
pub(crate) struct Toasts {
    shown: Vec<Toast>,
    next: u64,
}

impl Toasts {
    /// Shows a toast at `now`; a plain receipt goes by itself, the others
    /// stay until closed. Says its identifier.
    pub(crate) fn show(
        &mut self,
        kind: ToastKind,
        title: &str,
        hint: Option<&str>,
        now: f64,
    ) -> u64 {
        self.offer(kind, title, hint, None, now)
    }

    /// Shows a toast at `now` that offers `action`, where it offers
    /// anything: it stays until it is closed, whatever its kind.
    pub(crate) fn offer(
        &mut self,
        kind: ToastKind,
        title: &str,
        hint: Option<&str>,
        action: Option<ToastAction>,
        now: f64,
    ) -> u64 {
        self.next += 1;
        let id = self.next;
        self.shown.push(Toast {
            id,
            kind,
            title: title.to_owned(),
            hint: hint.map(str::to_owned),
            action,
            arrived: now,
            due: None,
        });
        self.release(id, now);
        id
    }

    /// What a toast offers, taking the toast away first (`act`): what it
    /// said is no longer true once the thing is undone, and whatever the
    /// action answers with is a receipt of its own. The caller carries it
    /// out.
    pub(crate) fn act(&mut self, id: u64) -> Option<Does> {
        let does = self
            .shown
            .iter()
            .find(|toast| toast.id == id)
            .and_then(|toast| toast.action.as_ref())
            .map(|action| action.does.clone());
        self.dismiss(id);
        does
    }

    /// The receipts - plain or with a catch: said politely.
    pub(crate) fn receipts(&self) -> impl Iterator<Item = &Toast> {
        self.shown
            .iter()
            .filter(|toast| toast.kind != ToastKind::Crit)
    }

    /// The failures that stay until closed: said at once, and drawn above
    /// the receipts.
    pub(crate) fn failures(&self) -> impl Iterator<Item = &Toast> {
        self.shown
            .iter()
            .filter(|toast| toast.kind == ToastKind::Crit)
    }

    /// Keeps a toast while somebody is pointing at it or has the keyboard in
    /// it (`hold`): one that vanished under the pointer would be taken away
    /// mid-sentence.
    pub(crate) fn hold(&mut self, id: u64) {
        if let Some(toast) = self.shown.iter_mut().find(|toast| toast.id == id) {
            toast.due = None;
        }
    }

    /// Lets a held receipt go again - its full time from now (`release`).
    pub(crate) fn release(&mut self, id: u64, now: f64) {
        if let Some(toast) = self.shown.iter_mut().find(|toast| toast.id == id)
            && timed(toast)
        {
            toast.due = Some(now + VISIBLE);
        }
    }

    /// Whether a toast is held: on screen, timed, and not running out.
    pub(crate) fn held(&self, id: u64) -> bool {
        self.shown
            .iter()
            .any(|toast| toast.id == id && timed(toast) && toast.due.is_none())
    }

    /// Takes a toast away, whether it was closed or its time ran out
    /// (`dismiss`).
    pub(crate) fn dismiss(&mut self, id: u64) {
        self.shown.retain(|toast| toast.id != id);
    }

    /// Takes away what has fallen due at `now`, and says in how many seconds
    /// the next falls due, where one does.
    pub(crate) fn follow(&mut self, now: f64) -> Option<f64> {
        self.shown
            .retain(|toast| toast.due.is_none_or(|due| due > now));
        self.shown
            .iter()
            .filter_map(|toast| toast.due)
            .map(|due| due - now)
            .reduce(f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles<'a>(toasts: impl Iterator<Item = &'a Toast>) -> Vec<&'a str> {
        toasts.map(|toast| toast.title.as_str()).collect()
    }

    #[test]
    fn a_receipt_goes_by_itself_once_it_has_been_there_long_enough() {
        let mut toasts = Toasts::default();
        toasts.show(ToastKind::Ok, "Kopiert.", None, 10.0);
        assert_eq!(toasts.follow(13.9).map(f64::round), Some(0.0));
        assert_eq!(titles(toasts.receipts()), ["Kopiert."]);
        assert_eq!(toasts.follow(14.0), None);
        assert_eq!(titles(toasts.receipts()), Vec::<&str>::new());
    }

    #[test]
    fn a_receipt_stays_while_it_is_held_and_gets_its_full_time_when_let_go() {
        let mut toasts = Toasts::default();
        let id = toasts.show(ToastKind::Ok, "Kopiert.", None, 0.0);
        toasts.hold(id);
        assert!(toasts.held(id));
        assert_eq!(toasts.follow(60.0), None);
        assert_eq!(titles(toasts.receipts()), ["Kopiert."]);
        toasts.release(id, 60.0);
        toasts.follow(63.9);
        assert_eq!(titles(toasts.receipts()), ["Kopiert."]);
        toasts.follow(64.0);
        assert_eq!(titles(toasts.receipts()), Vec::<&str>::new());
    }

    #[test]
    fn a_receipt_is_let_go_only_once_however_often_it_is_held_and_released() {
        let mut toasts = Toasts::default();
        let id = toasts.show(ToastKind::Ok, "Kopiert.", None, 0.0);
        for at in [1.0, 2.0, 3.0] {
            toasts.hold(id);
            toasts.release(id, at);
        }
        toasts.follow(6.9);
        assert_eq!(toasts.receipts().count(), 1);
        toasts.follow(7.0);
        assert_eq!(toasts.receipts().count(), 0);
    }

    #[test]
    fn a_failure_and_a_warning_stay_until_they_are_closed() {
        let mut toasts = Toasts::default();
        let failed = toasts.show(ToastKind::Crit, "Nicht gewechselt.", Some("Warum."), 0.0);
        let warned = toasts.show(ToastKind::Warn, "Gewechselt.", None, 0.0);
        // Released or not, they get no timer.
        toasts.release(failed, 1.0);
        toasts.release(warned, 1.0);
        assert_eq!(toasts.follow(1000.0), None);
        assert_eq!(titles(toasts.failures()), ["Nicht gewechselt."]);
        assert_eq!(titles(toasts.receipts()), ["Gewechselt."]);
        assert!(!toasts.held(failed), "nothing to hold");
        toasts.dismiss(failed);
        assert_eq!(toasts.failures().count(), 0);
    }

    #[test]
    fn several_at_once_each_go_in_their_own_time() {
        let mut toasts = Toasts::default();
        let first = toasts.show(ToastKind::Ok, "eins", None, 0.0);
        toasts.show(ToastKind::Ok, "zwei", None, 1.0);
        toasts.show(ToastKind::Ok, "drei", None, 2.0);
        toasts.dismiss(first);
        assert_eq!(titles(toasts.receipts()), ["zwei", "drei"]);
        let next = toasts.follow(4.5).expect("one is still timed");
        assert!((next - 0.5).abs() < 1e-9, "{next}");
        toasts.follow(5.0);
        assert_eq!(titles(toasts.receipts()), ["drei"]);
    }

    /// "A toast that offers something to do".
    #[test]
    fn a_toast_that_offers_something_does_not_go_by_itself() {
        let mut toasts = Toasts::default();
        let undo = ToastAction::new("undo", Does::Reveal("C:\\x.json".to_owned()));
        let id = toasts.offer(ToastKind::Ok, "switched", None, Some(undo), 0.0);
        assert_eq!(toasts.follow(40.0), None);
        assert_eq!(titles(toasts.receipts()), ["switched"]);
        assert!(!toasts.held(id), "nothing to hold");
    }

    #[test]
    fn a_toast_is_closed_first_and_then_its_action_is_handed_over_once() {
        let mut toasts = Toasts::default();
        let does = Does::Activate {
            id: "leise".to_owned(),
            name: "Leise".to_owned(),
            nothing: false,
        };
        let id = toasts.offer(
            ToastKind::Warn,
            "switched",
            None,
            Some(ToastAction::new("undo", does.clone())),
            0.0,
        );
        assert_eq!(toasts.act(id), Some(does));
        assert_eq!(toasts.receipts().count(), 0);
        // A second press on a toast already gone does nothing.
        assert_eq!(toasts.act(id), None);
        // One that offers nothing is only closed.
        let plain = toasts.show(ToastKind::Warn, "switched", None, 0.0);
        assert_eq!(toasts.act(plain), None);
        assert_eq!(toasts.receipts().count(), 0);
    }

    #[test]
    fn an_identifier_is_never_handed_out_twice_nor_one_nobody_knows_minded() {
        let mut toasts = Toasts::default();
        let first = toasts.show(ToastKind::Ok, "eins", None, 0.0);
        toasts.dismiss(first);
        let second = toasts.show(ToastKind::Ok, "zwei", None, 0.0);
        assert_ne!(first, second);
        toasts.hold(99);
        toasts.release(99, 0.0);
        toasts.dismiss(99);
        assert_eq!(titles(toasts.receipts()), ["zwei"]);
    }
}
