// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The diagnostic bundle as the window builds it from the made-up service
//! (ADR-0017), for the row "Diagnosepaket erstellen" on the settings page.
//!
//! The shape is the real window's (`assembled` and `cleaned` in `bundle.rs`):
//! the hardware report, `System`, `State` and `Configuration` as the
//! made-up service answers them - `not available: unreachable` for each
//! while it is gone -, then the service's log of today, made of the lines
//! the made-up service said, the window's of yesterday and today, and the
//! command line's of today.
//! Cleaned of the made-up session's names, as the real one is of the
//! session's. The name after the report's token without its
//! `hwcockpit-report-`.

use serde_json::{Value, json};

use super::service::{MadeUp, USER};
use crate::bundle::{Names, assembled, cleaned};

/// A moment as RFC 3339 writes it, in UTC to the millisecond:
/// `2026-10-12T07:06:05.123Z`.
fn iso(at_ms: u64) -> String {
    let (year, month, day, hour, minute, second) = super::bench::utc(at_ms);
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z",
        at_ms % 1000
    )
}

/// The local day `offset` days before `now_ms`, as the names of the
/// daily logs write it.
fn day(now_ms: u64, offset: u64) -> String {
    crate::words::locale::local_moment(now_ms.saturating_sub(offset * 86_400_000))
        .map_or_else(String::new, |moment| {
            format!("{:04}-{:02}-{:02}", moment.year, moment.month, moment.day)
        })
}

/// The bundle at `now_ms`, from the made-up service as it stands -
/// `connected` where it answers.
pub(super) fn made_up(service: &MadeUp, connected: bool, now_ms: u64) -> Value {
    let away = "not available: unreachable";
    let pretty = |value: Value| {
        if connected {
            serde_json::to_string_pretty(&value).unwrap_or_default()
        } else {
            away.to_owned()
        }
    };
    let report = connected.then(|| service.report(now_ms));
    let service_log = service
        .said(now_ms)
        .iter()
        .map(|line| {
            let fields = if line.fields.is_empty() {
                String::new()
            } else {
                format!(" {}", line.fields)
            };
            format!(
                "{} {} {}: {}{fields}",
                iso(line.at),
                line.level.to_uppercase(),
                line.target,
                line.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let window_log = |offset: u64| {
        let day = day(now_ms, offset);
        [
            format!(
                r"{day}T08:00:02Z INFO hwcockpit_ui: window started, profile folder C:\Users\demo\AppData\Local\HardwareCockpit"
            ),
            format!("{day}T08:00:03Z INFO hwcockpit_ui::bridge: connected to the service as {USER}"),
        ]
        .join("\n")
    };
    let sections = [
        (
            "Hardware report".to_owned(),
            report
                .as_ref()
                .and_then(|report| report["text"].as_str())
                .map_or_else(|| away.to_owned(), str::to_owned),
        ),
        ("System".to_owned(), pretty(service.info(now_ms))),
        ("State".to_owned(), pretty(service.status(now_ms))),
        ("Configuration".to_owned(), pretty(service.config())),
        (
            format!("Service log hwcockpitd.{}.log", day(now_ms, 0)),
            service_log,
        ),
        (
            format!("Window log ui.{}.log", day(now_ms, 1)),
            window_log(1),
        ),
        (
            format!("Window log ui.{}.log", day(now_ms, 0)),
            window_log(0),
        ),
        // The command line's of today, beside the window's: one command
        // that did not succeed, as it writes one (`log_the_end` in
        // `crates/hwcockpit/src/main.rs`).
        (
            format!("Command-line log cli.{}.log", day(now_ms, 0)),
            format!(
                "{}T08:10:00Z WARN hwcockpit: the command did not succeed command=\"status\" code=3",
                day(now_ms, 0)
            ),
        ),
    ];
    let (domain, account) = USER.split_once('\\').unwrap_or_default();
    let names = Names {
        account: Some(account.to_owned()),
        domain: Some(domain.to_owned()),
        computer: Some(domain.to_owned()),
        profile: Some(r"C:\Users\demo".to_owned()),
    };
    let token = report
        .as_ref()
        .and_then(|report| report["report"].as_str())
        .map(|token| token.trim_start_matches("hwcockpit-report-").to_owned());
    let date = crate::words::locale::local_moment(now_ms)
        .map(|moment| (moment.year, moment.month, moment.day));
    json!({
        "text": cleaned(&assembled(&sections), &names),
        "name": crate::bundle::file_name(token.as_deref(), date),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::address::Address;
    use crate::words::Speech;

    /// 2026-10-12T07:06:00Z, the pictures' instant.
    const AT: u64 = 1_791_788_760_000;

    #[test]
    fn a_moment_is_written_as_rfc_3339_with_milliseconds() {
        assert_eq!(iso(AT + 5_123), "2026-10-12T07:06:05.123Z");
    }

    #[test]
    fn the_made_up_bundle_has_the_real_one_s_sections_cleaned_of_the_demo() {
        let words = Speech::default();
        let service = MadeUp::keeping(AT, &*words, Address::PLAIN).expect("a service");
        let bundle = made_up(&service, true, AT + 5_000);
        let text = bundle["text"].as_str().expect("a text");
        for title in [
            "===== Hardware report =====",
            "===== System =====",
            "===== State =====",
            "===== Configuration =====",
            "===== Service log hwcockpitd.",
            "===== Window log ui.",
            "===== Command-line log cli.",
        ] {
            assert!(text.contains(title), "{title}");
        }
        assert!(text.contains(r"profile folder %USERPROFILE%\AppData"));
        assert!(text.contains("connected to the service as <account>"));
        assert!(!text.contains("demo"), "the demo's names are replaced");
        assert!(
            bundle["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("hwcockpit-report-bundle-k7q2m9xd-"))
        );

        let gone = made_up(&service, false, AT + 5_000);
        let text = gone["text"].as_str().expect("a text");
        assert!(text.contains("===== System =====\n\nnot available: unreachable\n"));
        assert!(
            gone["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("hwcockpit-report-hwcockpit-bundle-"))
        );
    }
}
