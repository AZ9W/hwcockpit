// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Searches for the wireless networks in range and prints what came back,
//! through the binding the programs use (ADR-0278, ADR-0279).
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-scan -- [file]
//! ```
//!
//! `examples/probe-wlan.rs` measured on 2026-10-16 who may read this
//! machine's **own** connection, and it never searched. This one drives the
//! other two calls of Microsoft's list - `WlanScan` and
//! `WlanGetNetworkBssList` - and it is run as the signed-in user, because
//! that is where the window runs and the only place a consent prompt can
//! appear ("if the process is running within the user's context and outside
//! of the `C:\Windows\System32` folder").
//!
//! Measured with it on 2026-11-22
//! (`docs/03-hardware/storage-memory-network.md`, "The search for networks
//! in range"): both calls answer with the location services on, both are
//! refused with `ERROR_ACCESS_DENIED` with them off and with desktop apps
//! shut out, and Windows shows a prompt of its own on the first refusal -
//! once per program. The frequency is in the list, which is what the band
//! on the card rests on.
//!
//! It calls `hwcockpit_platform::wireless`, the binding the service and the
//! window use, so what it prints is what they would see. Only the waiting
//! is its own: the search returns at once and the result is read four
//! seconds later, the deadline a driver must meet by Microsoft's logo
//! requirements.
//!
//! # What it does to the machine
//!
//! **It searches, and a search transmits.** The driver may send probe
//! requests, and a connection carrying data is slower while it runs. It
//! connects to nothing, writes no profile and changes no setting. The calls
//! land in Windows' location recent activity - that is part of what is
//! measured.
//!
//! # What it prints, and what it leaves out
//!
//! Per interface the two codes, the number of networks found, and per
//! network its band, its channel, how wide it is and its signal - the band
//! and the channel **reckoned from the frequency**, the width read out of
//! the beacon's elements. **No
//! identifier**: not the name of a network, not the address of an access
//! point, not the interface's GUID. A list of the neighbourhood's
//! identifiers is a geolocation fingerprint of the place the machine stands
//! in, and nothing of the sort may leave the screen (ADR-0133). The names
//! are counted, not printed.

use std::fmt::Write as _;

#[cfg(windows)]
fn main() {
    let report = probe();
    print!("{report}");
    if let Some(path) = std::env::args().nth(1)
        && let Err(error) = std::fs::write(&path, &report)
    {
        eprintln!("could not write {path}: {error}");
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}

/// Everything the probe saw, as the lines it prints.
#[cfg(windows)]
fn probe() -> String {
    use hwcockpit_platform::wireless::{SEARCH_SECONDS, Wlan, channel_of};

    let mut out = String::new();
    let _ = writeln!(out, "probe-scan, ADR-0278");

    let Some(wlan) = Wlan::open() else {
        let _ = writeln!(out, "no WLAN service to ask (wlanapi.dll or the handle)");
        return out;
    };
    let interfaces = wlan.interfaces();
    let _ = writeln!(out, "interfaces: {}", interfaces.len());

    for (index, found) in interfaces.iter().enumerate() {
        let _ = writeln!(out, "interface {index}: connected {}", found.connected);

        match wlan.search(&found.guid) {
            Ok(()) => {
                let _ = writeln!(out, "  search: started, waiting {SEARCH_SECONDS} s");
                std::thread::sleep(std::time::Duration::from_secs(SEARCH_SECONDS));
            }
            Err(code) => {
                let _ = writeln!(out, "  search: refused, code {code}");
            }
        }

        match wlan.seen(&found.guid) {
            Ok(seen) => {
                let named = seen.iter().filter(|one| !one.name.is_empty()).count();
                let _ = writeln!(
                    out,
                    "  seen: {} networks, {named} of them named",
                    seen.len()
                );
                for (place, one) in seen.iter().enumerate() {
                    let where_it_stands = channel_of(one.megahertz).map_or_else(
                        || format!("{} MHz, in no band this build knows", one.megahertz),
                        |(band, channel)| {
                            format!(
                                "{} GHz, channel {channel}, {} MHz",
                                band.code(),
                                one.megahertz
                            )
                        },
                    );
                    let wide = one.width_mhz.map_or_else(
                        || "width not named".to_owned(),
                        |width| format!("{width} MHz wide"),
                    );
                    let load = match (one.busy_percent, one.clients) {
                        (Some(busy), Some(clients)) => {
                            format!("{busy} % busy, {clients} clients")
                        }
                        _ => "no load named".to_owned(),
                    };
                    let reach = match (one.streams, one.top_rate) {
                        (Some(streams), Some(rate)) => {
                            format!(
                                "{streams} streams, up to {}.{} Mbit/s",
                                rate / 10,
                                rate % 10
                            )
                        }
                        (Some(streams), None) => format!("{streams} streams"),
                        _ => "no streams named".to_owned(),
                    };
                    let _ = writeln!(
                        out,
                        "    {place}: {where_it_stands}, {wide}, {load}, {reach}, quality {}, {} dBm, phy {}, {}{}",
                        one.quality,
                        one.signal_dbm,
                        one.phy,
                        if one.secured { "secured" } else { "open" },
                        if one.connected {
                            " - this connection"
                        } else {
                            ""
                        }
                    );
                }
            }
            Err(code) => {
                let _ = writeln!(out, "  seen: refused, code {code}");
            }
        }
    }
    out
}
