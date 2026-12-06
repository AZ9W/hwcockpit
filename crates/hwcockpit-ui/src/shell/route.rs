// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which page the window shows.
//!
//! A page is named by its address (`#/hardware/cpu`), which is stored as
//! `last_page` in `ui.json` (`preferences.rs`) and read in that form, so
//! that a file written before opens the same page.
//!
//! What follows the `?` - a page's own settings, `#/sensors?q=cpu` - is kept
//! per page as it came, for the address that is stored.
//!
//! "Back" and "forward": a change of page adds an address, going back steps
//! through them. The mouse's own back and forward buttons are
//! [`Route::back`] and [`Route::forward`], which the frame calls for egui's
//! `Extra1` and `Extra2` (`shell.rs`).

use std::collections::BTreeMap;

use super::icons::Icon;
use crate::words::Words;

/// The pages there are; a graphics unit's by
/// its place in the service's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Page {
    Overview,
    Sensors,
    Events,
    Processor,
    Graphics(usize),
    Memory,
    Drives,
    Network,
    Wireless,
    Battery,
    Curves,
    Control,
    Service,
    Logs,
    Settings,
    Info,
}

/// The pages there is exactly one of, with their addresses (`HASHES`).
const HASHES: [(Page, &str); 15] = [
    (Page::Overview, "#/overview"),
    (Page::Sensors, "#/sensors"),
    (Page::Events, "#/events"),
    (Page::Processor, "#/hardware/cpu"),
    (Page::Memory, "#/hardware/memory"),
    (Page::Drives, "#/hardware/drives"),
    (Page::Network, "#/hardware/network"),
    (Page::Wireless, "#/hardware/wireless"),
    (Page::Battery, "#/hardware/battery"),
    (Page::Curves, "#/rules/profiles-and-curves"),
    (Page::Control, "#/rules/outputs"),
    (Page::Service, "#/system/service"),
    (Page::Logs, "#/system/logs"),
    (Page::Settings, "#/settings"),
    (Page::Info, "#/system/info"),
];

/// Addresses a page had before, and the page they lead to now (`ALIASES`).
const ALIASES: [(&str, Page); 3] = [
    ("#/curves", Page::Curves),
    ("#/rules/profiles", Page::Curves),
    ("#/rules/control", Page::Control),
];

/// Where the graphics' addresses begin; the adapter's number follows.
const GRAPHICS_HASH: &str = "#/hardware/gpu/";

impl Page {
    /// The page's glyph and name, as the side bar and the page's title show
    /// them; a graphics unit's name
    /// hangs on how many there are.
    pub(crate) fn mark(self, words: &dyn Words, graphics: usize) -> (Icon, String) {
        let name = match self {
            Self::Overview => words.overview(),
            Self::Sensors => words.sensors_page(),
            Self::Events => words.events(),
            Self::Processor => words.processor(),
            Self::Graphics(index) => {
                return (self.glyph(), words.graphics_label(index, graphics));
            }
            Self::Memory => words.main_memory(),
            Self::Drives => words.drives(),
            Self::Network => words.network(),
            Self::Wireless => words.wireless(),
            Self::Battery => words.battery(),
            Self::Curves => words.profiles_and_curves(),
            Self::Control => words.control(),
            Self::Service => words.service_page(),
            Self::Logs => words.logs_page(),
            Self::Settings => words.settings(),
            Self::Info => words.info_page(),
        };
        (self.glyph(), name.to_owned())
    }

    /// The page's glyph, as the side bar and the page's title show it - and
    /// the cards about the device a hardware page shows, before their names
    /// (`pages/overview/head.rs`).
    pub(crate) fn glyph(self) -> Icon {
        match self {
            Self::Overview => Icon::Overview,
            Self::Sensors => Icon::Sensor,
            Self::Events => Icon::Events,
            Self::Processor => Icon::Processor,
            Self::Graphics(_) => Icon::Graphics,
            Self::Memory => Icon::Memory,
            Self::Drives => Icon::Drives,
            Self::Network => Icon::Network,
            Self::Wireless => Icon::Wireless,
            Self::Battery => Icon::Battery,
            Self::Curves => Icon::Curves,
            Self::Control => Icon::Control,
            Self::Service => Icon::Service,
            Self::Logs => Icon::Command,
            Self::Settings => Icon::Settings,
            Self::Info => Icon::Info,
        }
    }

    /// The page's address without its settings.
    pub(crate) fn hash(self) -> String {
        if let Self::Graphics(index) = self {
            return format!("{GRAPHICS_HASH}{index}");
        }
        HASHES
            .iter()
            .find(|(page, _)| *page == self)
            .map_or_else(String::new, |(_, hash)| (*hash).to_owned())
    }

    /// The page an address names, its settings left off.
    ///
    /// An address this build does not know is the overview: one typed by hand
    /// or stored by a newer build is a way into the window, not an error. A
    /// graphics address with a number is a page even where the service lists
    /// no such adapter - the page says for itself what is missing.
    pub(crate) fn of(path: &str) -> Self {
        if let Some((page, _)) = HASHES.iter().find(|(_, hash)| *hash == path) {
            return *page;
        }
        if let Some((_, page)) = ALIASES.iter().find(|(hash, _)| *hash == path) {
            return *page;
        }
        path.strip_prefix(GRAPHICS_HASH)
            .and_then(graphics_number)
            .map_or(Self::Overview, Self::Graphics)
    }
}

/// The number of a graphics address: one way of writing each - no leading
/// zero, no sign - and three digits at most (`GRAPHICS_ADDRESS`).
fn graphics_number(digits: &str) -> Option<usize> {
    let plain = !digits.is_empty()
        && digits.len() <= 3
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'));
    plain.then(|| digits.parse().ok()).flatten()
}

/// An address taken apart: the page's part, and what follows the `?`.
/// A name or a value as `URLSearchParams` writes it
/// (`application/x-www-form-urlencoded`): letters, figures and `*-._` as
/// they are, a space as `+`, every other byte of its UTF-8 as `%XX` - and
/// the slash left standing.
fn form_encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let mut written = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' | b'/' => {
                written.push(char::from(byte));
            }
            b' ' => written.push('+'),
            other => {
                let _ = write!(written, "%{other:02X}");
            }
        }
    }
    written
}

/// A name or a value read back as `URLSearchParams` reads it: a `+` is a
/// space, a `%XX` a byte of its UTF-8; anything that does not decode stays
/// as it was written.
fn form_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut read = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(byte) = bytes.get(at).copied() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (byte, hex) {
            (b'+', _) => {
                read.push(b' ');
                at += 1;
            }
            (b'%', Some(decoded)) => {
                read.push(decoded);
                at += 3;
            }
            (other, _) => {
                read.push(other);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&read).into_owned()
}

fn split(address: &str) -> (&str, &str) {
    address.split_once('?').unwrap_or((address, ""))
}

/// The page on screen, the settings each page was left with, and the
/// history behind and before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Route {
    page: Page,
    /// What each page keeps after its `?`, as it came.
    kept: BTreeMap<Page, String>,
    /// The addresses "back" leads to, the latest last.
    behind: Vec<String>,
    /// The addresses "forward" leads to, the nearest last.
    ahead: Vec<String>,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            page: Page::Overview,
            kept: BTreeMap::new(),
            behind: Vec::new(),
            ahead: Vec::new(),
        }
    }
}

impl Route {
    /// The window opened on the address it was last closed on (`restore`):
    /// the overview where nothing is stored, or something that is no address
    /// of this window. Nothing behind it: "back" from the first page leads
    /// out of nothing.
    pub(crate) fn restored(stored: Option<&str>) -> Self {
        let mut route = Self::default();
        if let Some(address) = stored.filter(|address| address.starts_with("#/")) {
            route.read(address);
        }
        route
    }

    /// The page on screen.
    pub(crate) fn page(&self) -> Page {
        self.page
    }

    /// The address of a page, with the settings it was last left with
    /// (`href`).
    pub(crate) fn href(&self, page: Page) -> String {
        match self.kept.get(&page) {
            Some(search) if !search.is_empty() => format!("{}?{search}", page.hash()),
            _ => page.hash(),
        }
    }

    /// The address on screen, as `last_page` stores it.
    pub(crate) fn address(&self) -> String {
        self.href(self.page)
    }

    /// Opens a page, as a link of the side bar does: a new address in the
    /// history, and nothing ahead of it any more. The page already on
    /// screen is no change - its address is the one there, and nothing is
    /// added for it. Says whether the page changed.
    pub(crate) fn go(&mut self, page: Page) -> bool {
        let next = self.href(page);
        let here = self.address();
        if next == here {
            return false;
        }
        self.behind.push(here);
        self.ahead.clear();
        self.read(&next);
        true
    }

    /// Keeps settings for a page, to be opened with (`keep`): the command
    /// palette's way of taking a fan to its row, opened, on the outputs'
    /// page. Written as `URLSearchParams` writes them, the slashes of an
    /// identifier left as they are; empty values are left out.
    /// The page on screen takes them at once, in place, with nothing added
    /// to the history.
    pub(crate) fn keep(&mut self, page: Page, params: &[(&str, &str)]) {
        let search = params
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| format!("{}={}", form_encoded(name), form_encoded(value)))
            .collect::<Vec<_>>()
            .join("&");
        if search.is_empty() {
            self.kept.remove(&page);
        } else {
            self.kept.insert(page, search);
        }
    }

    /// A setting a page keeps in its address, as `URLSearchParams` reads it:
    /// `+` a space, `%XX` a byte; none where it is not there.
    pub(crate) fn param(&self, page: Page, name: &str) -> Option<String> {
        let search = self.kept.get(&page)?;
        search.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (form_decoded(key) == name).then(|| form_decoded(value))
        })
    }

    /// One step back, where there is one. Says whether the page changed.
    pub(crate) fn back(&mut self) -> bool {
        let Some(previous) = self.behind.pop() else {
            return false;
        };
        self.ahead.push(self.address());
        self.read(&previous);
        true
    }

    /// One step forward, where "back" has left one.
    pub(crate) fn forward(&mut self) -> bool {
        let Some(next) = self.ahead.pop() else {
            return false;
        };
        self.behind.push(self.address());
        self.read(&next);
        true
    }

    /// Reads an address: its page, and its settings for that page.
    fn read(&mut self, address: &str) {
        let (path, search) = split(address);
        self.page = Page::of(path);
        if search.is_empty() {
            self.kept.remove(&self.page);
        } else {
            self.kept.insert(self.page, search.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_its_address() {
        assert_eq!(Page::Processor.hash(), "#/hardware/cpu");
        assert_eq!(Page::Curves.hash(), "#/rules/profiles-and-curves");
        assert_eq!(Page::Control.hash(), "#/rules/outputs");
        assert_eq!(Page::Graphics(2).hash(), "#/hardware/gpu/2");
        for (page, hash) in HASHES {
            assert_eq!(Page::of(hash), page);
            assert_eq!(page.hash(), hash);
        }
    }

    /// The table stands as written: every address of a page and every
    /// alias. An address stored in `ui.json` (`last_page`) is one of these,
    /// so none may change.
    #[test]
    fn the_addresses_stand_as_written() {
        let hashes: Vec<&str> = HASHES.iter().map(|(_, hash)| *hash).collect();
        assert_eq!(
            hashes,
            [
                "#/overview",
                "#/sensors",
                "#/events",
                "#/hardware/cpu",
                "#/hardware/memory",
                "#/hardware/drives",
                "#/hardware/network",
                "#/hardware/wireless",
                "#/hardware/battery",
                "#/rules/profiles-and-curves",
                "#/rules/outputs",
                "#/system/service",
                "#/system/logs",
                "#/settings",
                "#/system/info",
            ]
        );
        let aliases: Vec<&str> = ALIASES.iter().map(|(hash, _)| *hash).collect();
        assert_eq!(aliases, ["#/curves", "#/rules/profiles", "#/rules/control"]);
        assert_eq!(GRAPHICS_HASH, "#/hardware/gpu/");
    }

    /// "Gives every page the glyph the side bar
    /// has used for it".
    #[test]
    fn every_page_has_the_glyph_the_side_bar_has_used_for_it() {
        let words = crate::words::Speech::default();
        let pages = [
            Page::Overview,
            Page::Sensors,
            Page::Events,
            Page::Processor,
            Page::Memory,
            Page::Drives,
            Page::Network,
            Page::Curves,
            Page::Control,
            Page::Service,
            Page::Logs,
            Page::Settings,
            Page::Info,
        ];
        let glyphs: Vec<Icon> = pages.iter().map(|page| page.mark(&*words, 1).0).collect();
        assert_eq!(
            glyphs,
            [
                Icon::Overview,
                Icon::Sensor,
                Icon::Events,
                Icon::Processor,
                Icon::Memory,
                Icon::Drives,
                Icon::Network,
                Icon::Curves,
                Icon::Control,
                Icon::Service,
                Icon::Command,
                Icon::Settings,
                Icon::Info,
            ]
        );
        assert_eq!(Page::Graphics(0).mark(&*words, 1).0, Icon::Graphics);
    }

    /// The glyph a card about a page's device carries before its name
    /// (asked for on 2026-11-21) is the very glyph the side bar draws for
    /// the page, every graphics unit's the same.
    #[test]
    fn a_page_s_glyph_is_the_one_its_mark_draws() {
        let words = crate::words::Speech::default();
        let hardware = [
            (Page::Processor, Icon::Processor),
            (Page::Graphics(0), Icon::Graphics),
            (Page::Graphics(3), Icon::Graphics),
            (Page::Memory, Icon::Memory),
            (Page::Drives, Icon::Drives),
            (Page::Network, Icon::Network),
            (Page::Battery, Icon::Battery),
            (Page::Overview, Icon::Overview),
        ];
        for (page, icon) in hardware {
            assert_eq!(page.glyph(), icon, "{page:?}");
        }
        for (page, _) in HASHES {
            assert_eq!(page.glyph(), page.mark(&*words, 1).0, "{page:?}");
        }
        assert_eq!(
            Page::Graphics(3).glyph(),
            Page::Graphics(3).mark(&*words, 4).0
        );
    }

    #[test]
    fn old_and_unknown_addresses_open_a_page_all_the_same() {
        assert_eq!(Page::of("#/curves"), Page::Curves);
        assert_eq!(Page::of("#/rules/profiles"), Page::Curves);
        assert_eq!(Page::of("#/rules/control"), Page::Control);
        assert_eq!(Page::of("#/nowhere"), Page::Overview);
        assert_eq!(Page::of(""), Page::Overview);
    }

    #[test]
    fn a_graphics_address_is_written_one_way() {
        assert_eq!(Page::of("#/hardware/gpu/0"), Page::Graphics(0));
        assert_eq!(Page::of("#/hardware/gpu/12"), Page::Graphics(12));
        assert_eq!(Page::of("#/hardware/gpu/999"), Page::Graphics(999));
        for wrong in ["", "01", "1000", "-1", "+1", "1a", " 1"] {
            assert_eq!(
                Page::of(&format!("#/hardware/gpu/{wrong}")),
                Page::Overview,
                "{wrong:?}"
            );
        }
    }

    #[test]
    fn the_stored_address_opens_its_page_with_its_settings() {
        let route = Route::restored(Some("#/sensors?q=cpu&group=device"));
        assert_eq!(route.page(), Page::Sensors);
        assert_eq!(route.address(), "#/sensors?q=cpu&group=device");
        assert_eq!(Route::restored(None).page(), Page::Overview);
        // Not an address of this window: the overview.
        assert_eq!(Route::restored(Some("sensors")).page(), Page::Overview);
        assert_eq!(
            Route::restored(Some("#/curves")).address(),
            "#/rules/profiles-and-curves"
        );
    }

    #[test]
    fn back_and_forward_walk_the_pages_opened() {
        let mut route = Route::restored(Some("#/sensors?q=fan"));
        assert!(!route.back(), "nothing behind the first page");
        assert!(route.go(Page::Processor));
        assert!(route.go(Page::Graphics(1)));
        assert!(
            !route.go(Page::Graphics(1)),
            "the page on screen is no change"
        );
        assert!(route.back());
        assert_eq!(route.page(), Page::Processor);
        assert!(route.back());
        assert_eq!(route.address(), "#/sensors?q=fan");
        assert!(route.forward());
        assert_eq!(route.page(), Page::Processor);
        // A new page drops what was ahead.
        assert!(route.go(Page::Settings));
        assert!(!route.forward());
        assert!(route.back());
        assert_eq!(route.page(), Page::Processor);
    }

    #[test]
    fn a_page_is_led_to_with_the_settings_it_was_left_with() {
        let mut route = Route::restored(Some("#/sensors?q=fan"));
        assert!(route.go(Page::Overview));
        assert_eq!(route.href(Page::Sensors), "#/sensors?q=fan");
        assert!(route.go(Page::Sensors));
        assert_eq!(route.address(), "#/sensors?q=fan");
    }

    /// The palette takes a fan to its row: the settings are kept for the
    /// page and written as an address's settings are written.
    #[test]
    fn settings_kept_for_a_page_are_opened_with_it() {
        let mut route = Route::default();
        route.keep(Page::Control, &[("open", "lpc/nct6779d/pwm/1"), ("q", "")]);
        assert_eq!(
            route.href(Page::Control),
            "#/rules/outputs?open=lpc/nct6779d/pwm/1"
        );
        assert!(route.go(Page::Control));
        assert_eq!(route.address(), "#/rules/outputs?open=lpc/nct6779d/pwm/1");
        route.keep(Page::Control, &[("open", "a b&ü")]);
        assert_eq!(route.address(), "#/rules/outputs?open=a+b%26%C3%BC");
        route.keep(Page::Control, &[]);
        assert_eq!(route.address(), "#/rules/outputs");
    }

    /// "The settings a page keeps in its address":
    /// "are none where the address has none, or nothing after the `?`".
    #[test]
    fn a_page_keeps_no_settings_where_its_address_has_none() {
        for stored in ["#/sensors?", "#/sensors"] {
            let route = Route::restored(Some(stored));
            assert_eq!(route.page(), Page::Sensors, "{stored}");
            assert_eq!(route.param(Page::Sensors, "q"), None, "{stored}");
            assert_eq!(route.href(Page::Sensors), "#/sensors", "{stored}");
            assert_eq!(route.href(Page::Overview), "#/overview", "{stored}");
        }
    }

    /// "do not make an unknown address a page".
    #[test]
    fn settings_do_not_make_an_unknown_address_a_page() {
        let route = Route::restored(Some("#/nonsense?q=cpu"));
        assert_eq!(route.page(), Page::Overview);
    }

    /// "replace the address rather than adding a step per letter": what is
    /// typed into the search is kept in place, and "back" leads to the
    /// page before and not to the letter before.
    #[test]
    fn settings_replace_the_address_rather_than_adding_a_step_per_letter() {
        let mut route = Route::restored(Some("#/overview"));
        assert!(route.go(Page::Sensors));
        for typed in ["c", "cp", "cpu"] {
            route.keep(Page::Sensors, &[("q", typed)]);
        }
        assert_eq!(route.address(), "#/sensors?q=cpu");
        assert_eq!(route.behind.len(), 1);
        assert!(route.back());
        assert_eq!(route.page(), Page::Overview);
        assert!(!route.back());
    }

    /// "leave the address alone when they belong to a page not on screen".
    #[test]
    fn settings_for_a_page_not_on_screen_leave_the_address_alone() {
        let mut route = Route::restored(Some("#/overview"));
        route.keep(Page::Sensors, &[("q", "cpu")]);
        assert_eq!(route.address(), "#/overview");
        assert_eq!(route.param(Page::Sensors, "q").as_deref(), Some("cpu"));
        assert_eq!(route.behind, Vec::<String>::new());
    }

    /// The sensors page reads its search, its kind and its grouping back
    /// out of its address, as they were written.
    #[test]
    fn a_pages_settings_are_read_back_as_they_were_written() {
        let mut route = Route::restored(Some("#/sensors?q=cpu+temp&group=device"));
        assert_eq!(route.param(Page::Sensors, "q").as_deref(), Some("cpu temp"));
        assert_eq!(
            route.param(Page::Sensors, "group").as_deref(),
            Some("device")
        );
        assert_eq!(route.param(Page::Sensors, "kind"), None);
        route.keep(Page::Sensors, &[("q", "Lüfter 2&"), ("kind", "speed")]);
        assert_eq!(
            route.param(Page::Sensors, "q").as_deref(),
            Some("Lüfter 2&")
        );
        assert_eq!(route.param(Page::Sensors, "kind").as_deref(), Some("speed"));
        assert_eq!(route.param(Page::Overview, "q"), None);
    }
}
