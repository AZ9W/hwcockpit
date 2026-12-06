// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What Windows says of a wireless interface's own radio (ADR-0157).
//!
//! Three things, for the interfaces [`super::list`] already reports: the
//! strength of the signal in dBm, the channel's number, and the standard of
//! the connection (Wi-Fi 4 to 7). **This machine's own connection only** -
//! no scan, no list of the networks in range (ADR-0133).
//!
//! # What is here and what is not
//!
//! The call itself is not (ADR-0279): `wlanapi.dll`, the client handle and
//! the three questions live in `hwcockpit_platform::wireless`, where the
//! window can reach them for its search without taking this crate with it.
//! What is here is what makes readings of them - the digest an interface is
//! recognised by, the generations' names, and the refusal said as such.
//!
//! Which question needs the user's consent to precise location, and which
//! does not, is measured and written down where the calls are. Only the
//! standard is behind that consent; it is said as [`Asked::Withheld`], so
//! that the window can name the setting. How often it is asked for is the
//! backend's to say (`hwcockpitd/src/network.rs`).
//!
//! # The band is not read
//!
//! Windows names a channel by its number, and the same number belongs to
//! more than one band: a frequency needs the band besides the number. The
//! frequency is in the BSS list, which is the neighbourhood - searched for
//! in the window and never here (ADR-0133, ADR-0278). So there is no band
//! here, and no telling Wi-Fi 6 from 6E either: both are HE (ADR-0157,
//! 3.1).
//!
//! # No identifier
//!
//! Interfaces are told apart by the same digest [`super::Interface`]
//! carries; the GUID does not leave this module, and neither the network's
//! name nor the access point's address is ever read (ADR-0133).
//!
//! There is nothing to port: the template's network hardware reads interface
//! statistics only (`LibreHardwareMonitorLib/Hardware/Network/Network.cs`).

/// The standard of a connection, by the PHY type Windows reports for it
/// (`DOT11_PHY_TYPE` in `windot11.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standard {
    /// 802.11be, `dot11_phy_type_eht`.
    Wifi7,
    /// 802.11ax, `dot11_phy_type_he` - in 2.4, 5 or 6 GHz (6E), which the
    /// PHY type does not tell apart.
    Wifi6,
    /// 802.11ac, `dot11_phy_type_vht`.
    Wifi5,
    /// 802.11n, `dot11_phy_type_ht`.
    Wifi4,
    /// 802.11a, b or g - older than the generations' names.
    Older,
    /// A type this build does not name: a vendor's own, or a newer one.
    Other,
}

impl Standard {
    /// The standard of a PHY type's number.
    #[must_use]
    pub fn of_phy(phy: i32) -> Self {
        match phy {
            11 => Self::Wifi7,
            10 => Self::Wifi6,
            8 => Self::Wifi5,
            7 => Self::Wifi4,
            // DSSS, OFDM, HR/DSSS, ERP: 802.11 itself, a, b and g.
            2 | 4..=6 => Self::Older,
            _ => Self::Other,
        }
    }

    /// The language-neutral code the protocol carries.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Wifi7 => "wifi7",
            Self::Wifi6 => "wifi6",
            Self::Wifi5 => "wifi5",
            Self::Wifi4 => "wifi4",
            Self::Older => "older",
            Self::Other => "other",
        }
    }
}

/// What came of asking for a connection's standard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Windows named it.
    Answered(Standard),
    /// Windows refused, as it does with location off (see the module).
    Withheld,
    /// No answer for another reason: not connected, or the call failed.
    Unanswered,
}

impl Asked {
    /// What a PHY type that was asked for came to: the generation where
    /// Windows named one, the refusal where it was the one behind the
    /// location consent, nothing where it failed otherwise.
    #[cfg(windows)]
    fn of(answered: Result<i32, u32>) -> Self {
        match answered {
            Ok(phy) => Self::Answered(Standard::of_phy(phy)),
            Err(code) if code == hwcockpit_platform::wireless::ACCESS_DENIED => Self::Withheld,
            Err(_) => Self::Unanswered,
        }
    }
}

/// What one interface's radio says this moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Radio {
    /// The digest the interface is recognised by, as in
    /// [`super::Interface::fingerprint`].
    pub fingerprint: String,
    /// The signal's strength in dBm, where Windows gives one.
    pub signal_dbm: Option<i32>,
    /// The channel's number, where Windows gives one.
    pub channel: Option<u32>,
}

/// What one interface answered, for the hardware report (ADR-0160): its
/// state and the code of each question asked of it. Only the two questions
/// that need no location consent are asked; the standard is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answers {
    /// Whether the WLAN service calls it connected.
    pub connected: bool,
    /// `wlan_intf_opcode_rssi`: the value, or the code it was refused with.
    /// Not asked of an interface that is not connected.
    pub rssi: Option<Result<i32, u32>>,
    /// `wlan_intf_opcode_channel_number`, likewise.
    pub channel: Option<Result<i32, u32>>,
}

/// The radio of this machine's wireless interfaces, read through the
/// binding in `hwcockpit-platform` (ADR-0279).
#[cfg(windows)]
#[derive(Debug)]
pub struct Wireless(hwcockpit_platform::wireless::Wlan);

#[cfg(windows)]
impl Wireless {
    /// The WLAN service, or nothing where it cannot be asked.
    #[must_use]
    pub fn open() -> Option<Self> {
        hwcockpit_platform::wireless::Wlan::open().map(Self)
    }

    /// The signal and the channel of every wireless interface - asked every
    /// cycle; neither is behind the location consent.
    #[must_use]
    pub fn radios(&self) -> Vec<Radio> {
        self.0
            .interfaces()
            .into_iter()
            .map(|found| {
                let (signal_dbm, channel) = if found.connected {
                    (
                        self.0.rssi(&found.guid).ok(),
                        self.0
                            .channel(&found.guid)
                            .ok()
                            .and_then(|channel| u32::try_from(channel).ok())
                            .filter(|&channel| channel > 0),
                    )
                } else {
                    (None, None)
                };
                Radio {
                    fingerprint: super::mark_of(&super::guid_bytes(&found.guid)),
                    signal_dbm,
                    channel,
                }
            })
            .collect()
    }

    /// What each interface answers to the two questions that need no
    /// location consent, with the codes it refused with - for the hardware
    /// report (ADR-0160), in the order the WLAN service lists the
    /// interfaces. The interfaces are not named: the report numbers them.
    #[must_use]
    pub fn answers(&self) -> Vec<Answers> {
        self.0
            .interfaces()
            .into_iter()
            .map(|found| Answers {
                connected: found.connected,
                rssi: found.connected.then(|| self.0.rssi(&found.guid)),
                channel: found.connected.then(|| self.0.channel(&found.guid)),
            })
            .collect()
    }

    /// The standard of one interface's connection, by its digest.
    #[must_use]
    pub fn standard(&self, fingerprint: &str) -> Asked {
        let Some(found) = self
            .0
            .interfaces()
            .into_iter()
            .find(|found| super::mark_of(&super::guid_bytes(&found.guid)) == fingerprint)
        else {
            return Asked::Unanswered;
        };
        if !found.connected {
            return Asked::Unanswered;
        }
        Asked::of(self.0.phy_type(&found.guid))
    }
}

/// Where there is no Windows there is no WLAN service to ask (ADR-0002).
#[cfg(not(windows))]
#[derive(Debug)]
pub struct Wireless;

#[cfg(not(windows))]
impl Wireless {
    /// Never opens.
    #[must_use]
    pub fn open() -> Option<Self> {
        None
    }

    /// Nothing to report.
    #[must_use]
    pub fn radios(&self) -> Vec<Radio> {
        Vec::new()
    }

    /// Nothing to report.
    #[must_use]
    pub fn standard(&self, _fingerprint: &str) -> Asked {
        Asked::Unanswered
    }

    /// Nothing to report.
    #[must_use]
    pub fn answers(&self) -> Vec<Answers> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_generation_is_named_by_its_phy_type() {
        // `DOT11_PHY_TYPE` in the `windows` crate: vht 8, he 10, eht 11, ht 7.
        assert_eq!(Standard::of_phy(11), Standard::Wifi7);
        assert_eq!(Standard::of_phy(10), Standard::Wifi6);
        assert_eq!(Standard::of_phy(8), Standard::Wifi5);
        assert_eq!(Standard::of_phy(7), Standard::Wifi4);
        for older in [2, 4, 5, 6] {
            assert_eq!(Standard::of_phy(older), Standard::Older, "{older}");
        }
        // dmg (60 GHz), unknown, and a vendor's own range.
        for other in [0, 9, i32::MIN] {
            assert_eq!(Standard::of_phy(other), Standard::Other, "{other}");
        }
    }

    #[test]
    fn the_codes_are_the_protocol_s() {
        let codes: Vec<&str> = [
            Standard::Wifi7,
            Standard::Wifi6,
            Standard::Wifi5,
            Standard::Wifi4,
            Standard::Older,
            Standard::Other,
        ]
        .into_iter()
        .map(Standard::code)
        .collect();
        assert_eq!(
            codes,
            ["wifi7", "wifi6", "wifi5", "wifi4", "older", "other"]
        );
    }

    /// The refusal behind the location consent is the only code that
    /// becomes [`Asked::Withheld`]; every other failure is simply no
    /// answer, and the window must not offer a setting for it.
    #[cfg(windows)]
    #[test]
    fn only_the_denied_code_is_a_withheld_answer() {
        assert_eq!(Asked::of(Ok(10)), Asked::Answered(Standard::Wifi6));
        assert_eq!(
            Asked::of(Err(hwcockpit_platform::wireless::ACCESS_DENIED)),
            Asked::Withheld
        );
        for other in [0, 1, 1168] {
            assert_eq!(Asked::of(Err(other)), Asked::Unanswered, "{other}");
        }
    }
}
