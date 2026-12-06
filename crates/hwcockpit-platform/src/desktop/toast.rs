// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A Windows notification - a toast - with a title and a sentence
//! (ADR-0106, ADR-0114, ADR-0245).
//!
//! The window shows a toast through Windows' own interface
//! (`Windows.UI.Notifications`), which the `windows` crate already carries:
//! three lines - the title, an empty second line and the sentence.
//!
//! # Heard, or not
//!
//! How loud and how long is the caller's to say ([`Urgency`], ADR-0245). A
//! quiet toast is short and silent: it stands on the screen for a few seconds
//! and then waits in the notification centre without a sound. An urgent one
//! plays Windows' default sound and has the long duration - the schema's
//! `<audio src="ms-winsoundevent:Notification.Default"/>` and `duration="long"`
//! (Microsoft's toast schema, the elements `audio` and `toast`). Windows' own
//! settings - do not disturb, the sound per program - apply on top of both.
//!
//! # Under which name
//!
//! Windows shows a toast under the program an `AppUserModelID` names, and
//! shows it at all only where that name is known to it: through a shortcut
//! in the start menu that carries it, as the installer's does. Which name to
//! use is the caller's to say ([`POWERSHELL`] for a program that is not
//! installed).
//!
//! # A press on one
//!
//! Two ways, one for each place a press can be made:
//!
//! - **While the toast stands on screen and this process runs**, the toast
//!   listens with its `Activated` event, set before it is shown: the caller
//!   says what a press does ([`show`]'s `pressed`), and Windows raises the
//!   event in this process, on a thread of its own.
//! - **Later, in the notification centre**, the process that sent it may be
//!   gone. Windows reaches a desktop program then only through the COM class
//!   the start menu's shortcut names (`super::activator`, ADR-0245), and hands
//!   that class the toast's `launch` string ([`Toast::launch`]) - so a toast
//!   carries in its text what a press on it asks for. A toast with an empty
//!   `launch` asks for nothing.
//!
//! An installed program pressed on screen may hear of the one press both
//! ways; whoever acts on them makes the second do what the first did.

/// The name a program that is not installed shows its toasts under: Windows
/// PowerShell's, which every Windows has registered.
pub const POWERSHELL: &str =
    r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";

/// How a toast asks to be noticed (ADR-0245).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    /// Short and silent: a few seconds on the screen, then the notification
    /// centre without a sound.
    Quiet,
    /// Windows' default sound and the long duration.
    Urgent,
}

/// One toast as the caller wants it shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toast<'a> {
    /// The first line.
    pub title: &'a str,
    /// The third line, under an empty second one.
    pub body: &'a str,
    /// How loud and how long.
    pub urgency: Urgency,
    /// What a press hands back to the program, as the toast's `launch`
    /// attribute: Windows passes it to the COM class that answers a press in
    /// the notification centre (`super::activator`). Empty for a toast whose
    /// press asks for nothing, which then carries no `launch` at all.
    pub launch: &'a str,
}

/// What the toast says, as Windows reads it: the three lines in the generic
/// template, short and silent or long with Windows' default sound, and what
/// a press hands back where it hands back anything.
pub fn content(toast: &Toast<'_>) -> String {
    let (duration, audio) = match toast.urgency {
        Urgency::Quiet => ("short", "<audio silent=\"true\"/>"),
        Urgency::Urgent => (
            "long",
            "<audio src=\"ms-winsoundevent:Notification.Default\"/>",
        ),
    };
    let launch = if toast.launch.is_empty() {
        String::new()
    } else {
        format!(" launch=\"{}\"", escaped(toast.launch))
    };
    format!(
        "<toast duration=\"{duration}\"{launch}><visual><binding template=\"ToastGeneric\">\
         <text id=\"1\">{}</text><text id=\"2\"></text><text id=\"3\">{}</text>\
         </binding></visual>{audio}</toast>",
        escaped(toast.title),
        escaped(toast.body)
    )
}

/// Text as XML carries it between tags and in attributes.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// Shows `toast` under the program `app_id` names, and has a press on it
/// while it stands on screen call `pressed` - on a thread of Windows', not
/// the caller's.
///
/// `Ok` is handed to Windows, not seen: notifications switched off for the
/// program, or held back while somebody does not want to be disturbed, are
/// `Ok` as well, and nothing here can tell.
///
/// # Errors
///
/// [`crate::PlatformError::Call`] when Windows will not build the toast or
/// the notifier for that name.
#[cfg(windows)]
pub fn show(
    app_id: &str,
    toast: &Toast<'_>,
    pressed: impl Fn() + Send + 'static,
) -> Result<(), crate::PlatformError> {
    use windows::Foundation::TypedEventHandler;

    let toast = prepared(toast)?;
    toast
        .Activated(&TypedEventHandler::new(move |_, _| {
            pressed();
            Ok(())
        }))
        .map_err(|error| failed("Activated", error))?;
    let notifier = notifier(app_id)?;
    notifier.Show(&toast).map_err(|error| failed("Show", error))
}

/// The toast, built and not shown.
#[cfg(windows)]
fn prepared(
    toast: &Toast<'_>,
) -> Result<windows::UI::Notifications::ToastNotification, crate::PlatformError> {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::ToastNotification;
    use windows::core::HSTRING;

    let document = XmlDocument::new().map_err(|error| failed("XmlDocument", error))?;
    document
        .LoadXml(&HSTRING::from(content(toast)))
        .map_err(|error| failed("LoadXml", error))?;
    ToastNotification::CreateToastNotification(&document)
        .map_err(|error| failed("CreateToastNotification", error))
}

/// The notifier for the program `app_id` names.
#[cfg(windows)]
fn notifier(
    app_id: &str,
) -> Result<windows::UI::Notifications::ToastNotifier, crate::PlatformError> {
    use windows::UI::Notifications::ToastNotificationManager;
    use windows::core::HSTRING;

    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))
        .map_err(|error| failed("CreateToastNotifierWithId", error))
}

/// A failed call, as the crate reports one.
#[cfg(windows)]
fn failed(call: &'static str, error: windows::core::Error) -> crate::PlatformError {
    crate::PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    }
}

/// Not available outside Windows (ADR-0002).
///
/// # Errors
///
/// Always [`crate::PlatformError::Refused`].
#[cfg(not(windows))]
pub fn show(
    _app_id: &str,
    _toast: &Toast<'_>,
    _pressed: impl Fn() + Send + 'static,
) -> Result<(), crate::PlatformError> {
    Err(crate::PlatformError::Refused {
        path: String::new(),
        reason: "no notifications outside Windows",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A toast of this urgency carrying this `launch`.
    fn toast<'a>(title: &'a str, body: &'a str, urgency: Urgency, launch: &'a str) -> Toast<'a> {
        Toast {
            title,
            body,
            urgency,
            launch,
        }
    }

    /// A quiet toast whose press asks for nothing - a hint - says the three
    /// lines as the library's toast had them, short and silent, and carries
    /// no `launch`.
    #[test]
    fn the_toast_says_its_title_and_sentence_on_the_lines_they_had() {
        assert_eq!(
            content(&toast(
                "Notfall",
                "Auslöser: Kern 0, 96 °C",
                Urgency::Quiet,
                ""
            )),
            "<toast duration=\"short\"><visual><binding template=\"ToastGeneric\">\
             <text id=\"1\">Notfall</text><text id=\"2\"></text>\
             <text id=\"3\">Auslöser: Kern 0, 96 °C</text>\
             </binding></visual><audio silent=\"true\"/></toast>"
        );
    }

    /// A quiet toast whose press asks for something - the lost service - stays
    /// short and silent and carries what it asks for (ADR-0245).
    #[test]
    fn a_quiet_toast_is_short_and_silent_and_says_what_a_press_asks() {
        assert_eq!(
            content(&toast("Dienst", "weg", Urgency::Quiet, "events")),
            "<toast duration=\"short\" launch=\"events\"><visual>\
             <binding template=\"ToastGeneric\">\
             <text id=\"1\">Dienst</text><text id=\"2\"></text><text id=\"3\">weg</text>\
             </binding></visual><audio silent=\"true\"/></toast>"
        );
    }

    /// An urgent toast - the emergency, a high alarm - is long and plays
    /// Windows' default sound, and carries what a press asks for (ADR-0245).
    #[test]
    fn an_urgent_toast_is_long_and_heard() {
        assert_eq!(
            content(&toast(
                "Pumpe steht still",
                "AIO-Pumpe",
                Urgency::Urgent,
                "alarms"
            )),
            "<toast duration=\"long\" launch=\"alarms\"><visual>\
             <binding template=\"ToastGeneric\">\
             <text id=\"1\">Pumpe steht still</text><text id=\"2\"></text>\
             <text id=\"3\">AIO-Pumpe</text></binding></visual>\
             <audio src=\"ms-winsoundevent:Notification.Default\"/></toast>"
        );
    }

    /// A name of somebody's own - an output called "A & B <2>" - is text,
    /// not markup; and so is what a press hands back.
    #[test]
    fn markup_in_a_name_is_carried_as_text() {
        assert!(
            content(&toast("t", "A & B <2>: \"x\"", Urgency::Quiet, ""))
                .contains("A &amp; B &lt;2&gt;: &quot;x&quot;")
        );
        assert!(
            content(&toast("t", "b", Urgency::Urgent, "a\"b")).contains(" launch=\"a&quot;b\"")
        );
    }

    /// Windows builds the toast from the text and reads back what it was
    /// given - without showing it, which a test must not: both urgencies,
    /// and the `launch` a press in the notification centre hands back.
    #[cfg(windows)]
    #[test]
    fn windows_builds_the_toast_from_the_text() {
        let urgent = prepared(&toast("Alarm", "Satz", Urgency::Urgent, "alarms")).expect("a toast");
        let xml = urgent
            .Content()
            .and_then(|document| document.GetXml())
            .expect("its text")
            .to_string();
        assert!(xml.contains("duration=\"long\""), "{xml}");
        assert!(xml.contains("launch=\"alarms\""), "{xml}");
        assert!(xml.contains("Notification.Default"), "{xml}");

        let toast = prepared(&toast("Titel & mehr", "Satz", Urgency::Quiet, "")).expect("a toast");
        let xml = toast
            .Content()
            .and_then(|document| document.GetXml())
            .expect("its text")
            .to_string();
        assert!(xml.contains("Titel &amp; mehr"), "{xml}");
        assert!(xml.contains("<audio silent=\"true\"/>"), "{xml}");
        // It takes a listener for a press, as `show` gives it one.
        let listening =
            toast.Activated(&windows::Foundation::TypedEventHandler::new(|_, _| Ok(())));
        assert!(listening.is_ok(), "{listening:?}");
        // And the notifier for the name a program not installed uses.
        assert!(notifier(POWERSHELL).is_ok());
    }
}
