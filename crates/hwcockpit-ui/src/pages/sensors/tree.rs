// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sensors as a tree: device › kind › sensor, with the favourites as a
//! group of their own above the devices (ADR-0194).
//!
//! Rows, a search, the folds that are open and a column go in, and lines in
//! an order come out; what draws them (`tree_grid.rs`) keeps the focus and
//! the keys.
//!
//! # What a level is
//!
//! - **A device**, named as the flat grouping by device names it
//!   (`device_head` in `list.rs`), in the order the service first names it,
//!   the custom sensors last.
//! - **A kind under a device**, named by its word, in the order the service
//!   first reports it under that device (ADR-0194).
//! - **A sensor**, in the service's order, or in the order of the column in
//!   force within its kind.
//!
//! The favourites are a group at the first level, before the devices, and a
//! favourite stands there and in its place.
//!
//! # What is open
//!
//! At first the favourites and the devices, and of the kinds only the one of a
//! device that has no other. What somebody opened or folded by hand is kept
//! ([`Folds`], `sensor_tree` in `ui.json`); a key in neither list stands as it
//! is first drawn. A search or a kind in force opens the path to every sensor
//! it leaves and folds nothing (`holding`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::BTreeSet;

use super::glyphs;
use super::list::{Column, Extents, Row, device_head, sorted};
use crate::devices::Naming;
use crate::shell::icons::Icon;
use crate::words::Words;

pub(crate) use crate::preferences::SensorTree as Folds;

/// The key of the favourites' group.
pub(crate) const FAVOURITES: &str = "favourites";

/// The key of a kind under a device: both, because a kind is under many.
pub(crate) fn kind_key(device: &str, kind: &str) -> String {
    format!("kind:{device}|{kind}")
}

/// A kind under a device, with its sensors in the order they are drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KindBranch<'a> {
    pub(crate) key: String,
    pub(crate) kind: String,
    pub(crate) title: String,
    /// The kind's glyph (`glyphs.rs`).
    pub(crate) glyph: Option<Icon>,
    pub(crate) rows: Vec<Row<'a>>,
}

/// A device, with its kinds in the service's order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DeviceBranch<'a> {
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) detail: Option<String>,
    /// The device's glyph (`glyphs.rs`).
    pub(crate) glyph: Option<Icon>,
    pub(crate) kinds: Vec<KindBranch<'a>>,
    /// How many sensors stand under it.
    pub(crate) count: usize,
}

/// The whole tree: the favourites, where there are any, and the devices.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tree<'a> {
    pub(crate) favourites: Vec<Row<'a>>,
    pub(crate) devices: Vec<DeviceBranch<'a>>,
}

/// The tree of these rows: what the search, the kind and the
/// hiding left, so a device without a sensor left is not in it, and neither
/// is a kind. Sorted within each kind and among the favourites by the column
/// in force; no column is the service's order.
#[expect(
    clippy::too_many_arguments,
    reason = "the rows, how their devices are named, the favourites, and the sort with what it sorts by"
)]
pub(crate) fn tree_of<'a>(
    rows: &[Row<'a>],
    device: &Naming<'_>,
    favourites: &BTreeSet<String>,
    column: Option<Column>,
    ascending: bool,
    values: &[Option<f64>],
    extents: Extents<'_>,
    words: &dyn Words,
) -> Tree<'a> {
    let mut devices: Vec<DeviceBranch<'a>> = Vec::new();
    let mut custom: Vec<DeviceBranch<'a>> = Vec::new();
    for row in rows {
        let head = device_head(row.sensor, device, words);
        let home = if head.key == glyphs::CUSTOM {
            &mut custom
        } else {
            &mut devices
        };
        let branch = if let Some(at) = home.iter().position(|branch| branch.key == head.key) {
            &mut home[at]
        } else {
            home.push(DeviceBranch {
                title: head.title.clone().unwrap_or_else(|| head.key.clone()),
                key: head.key,
                detail: head.detail,
                glyph: head.glyph,
                kinds: Vec::new(),
                count: 0,
            });
            let last = home.len() - 1;
            &mut home[last]
        };
        let key = kind_key(&branch.key, &row.sensor.kind);
        if let Some(kind) = branch.kinds.iter_mut().find(|kind| kind.key == key) {
            kind.rows.push(*row);
        } else {
            branch.kinds.push(KindBranch {
                key,
                kind: row.sensor.kind.clone(),
                title: words.kind_label(&row.sensor.kind).to_owned(),
                glyph: glyphs::of_kind(&row.sensor.kind),
                rows: vec![*row],
            });
        }
        branch.count += 1;
    }
    devices.extend(custom);
    for branch in &mut devices {
        for kind in &mut branch.kinds {
            kind.rows = sorted(&kind.rows, column, ascending, values, extents, words);
        }
    }
    let liked: Vec<Row<'a>> = rows
        .iter()
        .filter(|row| favourites.contains(&row.sensor.id))
        .copied()
        .collect();
    Tree {
        favourites: sorted(&liked, column, ascending, values, extents, words),
        devices,
    }
}

/// Whether a group is open at first: all but a kind beside another kind.
pub(crate) fn open_at_first(tree: &Tree<'_>, key: &str) -> bool {
    if !key.starts_with("kind:") {
        return true;
    }
    tree.devices
        .iter()
        .find(|branch| branch.kinds.iter().any(|kind| kind.key == key))
        .is_some_and(|branch| branch.kinds.len() == 1)
}

/// Whether a group is open: by hand where somebody said, else at first.
pub(crate) fn is_open(tree: &Tree<'_>, folds: &Folds, key: &str) -> bool {
    if folds.open.iter().any(|each| each == key) {
        return true;
    }
    if folds.folded.iter().any(|each| each == key) {
        return false;
    }
    open_at_first(tree, key)
}

/// The folds with one group opened or folded by hand.
pub(crate) fn with_fold(folds: &Folds, key: &str, open: bool) -> Folds {
    let others = |list: &[String]| -> Vec<String> {
        list.iter().filter(|each| *each != key).cloned().collect()
    };
    let (mut opened, mut folded) = (others(&folds.open), others(&folds.folded));
    if open {
        opened.push(key.to_owned());
    } else {
        folded.push(key.to_owned());
    }
    Folds {
        open: opened,
        folded,
    }
}

/// The folds with every group of the tree opened, or every one folded:
/// "Alle aufklappen" and "Alle zuklappen". Keys of groups this
/// tree does not draw stay as they were.
pub(crate) fn with_all(folds: &Folds, tree: &Tree<'_>, open: bool) -> Folds {
    keys_of(tree)
        .iter()
        .fold(folds.clone(), |next, key| with_fold(&next, key, open))
}

/// Every group of the tree, by key, in the order they are drawn.
pub(crate) fn keys_of(tree: &Tree<'_>) -> Vec<String> {
    let mut keys = Vec::new();
    if !tree.favourites.is_empty() {
        keys.push(FAVOURITES.to_owned());
    }
    for branch in &tree.devices {
        keys.push(branch.key.clone());
        keys.extend(branch.kinds.iter().map(|kind| kind.key.clone()));
    }
    keys
}

/// What sort of group a line is: the name's treatment and the words follow
/// from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Of {
    Favourites,
    Device,
    Kind,
}

/// What a line holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Holds<'a> {
    /// A group: its name, the device's prefix where its name is a class's
    /// word, the glyph before its name, how many sensors stand under it,
    /// whether it is open.
    Group {
        of: Of,
        title: String,
        detail: Option<String>,
        glyph: Option<Icon>,
        count: usize,
        open: bool,
    },
    /// A sensor under a group.
    Sensor(Row<'a>),
}

/// A line of the tree (`Line`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line<'a> {
    /// Tells the lines apart: a favourite stands twice, so its parent is in
    /// it.
    pub(crate) key: String,
    /// 1 for the favourites and the devices, 2 for a kind, 3 for a sensor
    /// under it.
    pub(crate) level: usize,
    /// The group this line stands under; none at the first level.
    pub(crate) parent: Option<String>,
    /// How many lines share its parent, and its place among them (from 1).
    pub(crate) setsize: usize,
    pub(crate) posinset: usize,
    pub(crate) holds: Holds<'a>,
}

/// The lines the tree draws, top to bottom: every group, and
/// the lines under each open one. `holding` is a search or a kind in force,
/// and then every group is open whatever is kept.
pub(crate) fn lines_of<'a>(tree: &Tree<'a>, folds: &Folds, holding: bool) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let open = |key: &str| holding || is_open(tree, folds, key);
    let firsts = usize::from(!tree.favourites.is_empty()) + tree.devices.len();
    let mut first = 0;
    let sensors = |lines: &mut Vec<Line<'a>>, rows: &[Row<'a>], parent: &str, level: usize| {
        for (at, row) in rows.iter().enumerate() {
            lines.push(Line {
                key: format!("sensor:{parent}#{}", row.at),
                level,
                parent: Some(parent.to_owned()),
                setsize: rows.len(),
                posinset: at + 1,
                holds: Holds::Sensor(*row),
            });
        }
    };
    if !tree.favourites.is_empty() {
        first += 1;
        let shown = open(FAVOURITES);
        lines.push(Line {
            key: FAVOURITES.to_owned(),
            level: 1,
            parent: None,
            setsize: firsts,
            posinset: first,
            holds: Holds::Group {
                of: Of::Favourites,
                title: String::new(),
                detail: None,
                glyph: Some(glyphs::FAVOURITES),
                count: tree.favourites.len(),
                open: shown,
            },
        });
        if shown {
            sensors(&mut lines, &tree.favourites, FAVOURITES, 2);
        }
    }
    for branch in &tree.devices {
        first += 1;
        let shown = open(&branch.key);
        lines.push(Line {
            key: branch.key.clone(),
            level: 1,
            parent: None,
            setsize: firsts,
            posinset: first,
            holds: Holds::Group {
                of: Of::Device,
                title: branch.title.clone(),
                detail: branch.detail.clone(),
                glyph: branch.glyph,
                count: branch.count,
                open: shown,
            },
        });
        if !shown {
            continue;
        }
        for (at, kind) in branch.kinds.iter().enumerate() {
            let unfolded = open(&kind.key);
            lines.push(Line {
                key: kind.key.clone(),
                level: 2,
                parent: Some(branch.key.clone()),
                setsize: branch.kinds.len(),
                posinset: at + 1,
                holds: Holds::Group {
                    of: Of::Kind,
                    title: kind.title.clone(),
                    detail: None,
                    glyph: kind.glyph,
                    count: kind.rows.len(),
                    open: unfolded,
                },
            });
            if unfolded {
                sensors(&mut lines, &kind.rows, &kind.key, 3);
            }
        }
    }
    lines
}

/// The places of the sensors whose rows the table draws - what the picked
/// sensor's column may show (decided on 2026-10-24): every row in
/// a flat grouping; in the tree a row whose device and kind are open, or a
/// favourite while the favourites are.
pub(crate) fn drawn_at(
    rows: &[Row<'_>],
    tree_grouping: bool,
    device: &Naming<'_>,
    favourites: &BTreeSet<String>,
    folds: &Folds,
    holding: bool,
    words: &dyn Words,
) -> BTreeSet<usize> {
    if !tree_grouping {
        return rows.iter().map(|row| row.at).collect();
    }
    let none = |_: usize| None;
    let tree = tree_of(rows, device, favourites, None, true, &[], &none, words);
    lines_of(&tree, folds, holding)
        .iter()
        .filter_map(|line| match line.holds {
            Holds::Sensor(row) => Some(row.at),
            Holds::Group { .. } => None,
        })
        .collect()
}

/// The path to a sensor in its place: its device and its kind, by key -
/// what has to be open for its line to be drawn. Nothing for a
/// sensor the tree does not hold.
pub(crate) fn path_to(tree: &Tree<'_>, id: &str) -> Vec<String> {
    for branch in &tree.devices {
        for kind in &branch.kinds {
            if kind.rows.iter().any(|row| row.sensor.id == id) {
                return vec![branch.key.clone(), kind.key.clone()];
            }
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::list::tests::{info, list, speech};
    use super::super::list::{found, ids_of, rows_of};
    use super::*;
    use crate::devices::KnownNames;
    use crate::extremes::Extent;
    use crate::words::Speech;
    use hwcockpit_ipc::{SensorInfo, SystemInfo};

    fn machine_info() -> SystemInfo {
        info(&json!({
            "chips": [{ "prefix": "lpc/nct6798d", "model": "Nuvoton NCT6798D", "writable": true, "trust": "read-verified" }],
            "processor": {
                "vendor": "intel", "brand": "Intel Core i7", "family": 6, "model": 58,
                "sensor": "cpu/0/temp/package", "reading": "package",
                "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
            },
        }))
    }

    /// A machine as a service would enumerate it: the board's chip first,
    /// then the processor.
    fn machine() -> Vec<SensorInfo> {
        list(&[
            ("lpc/nct6798d/fan/0", "speed", "Lüfter 1"),
            ("lpc/nct6798d/temp/0", "temperature", "SYSTIN"),
            ("lpc/nct6798d/fan/1", "speed", "Lüfter 2"),
            ("cpu/0/temp/package", "temperature", "CPU Package"),
            ("lpc/nct6798d/voltage/0", "voltage", "Vcore"),
            ("custom/mean", "temperature", "Mittel"),
        ])
    }

    fn none(_: usize) -> Option<Extent> {
        None
    }

    fn ids(list: &[&str]) -> BTreeSet<String> {
        let owned: Vec<String> = list.iter().map(|id| (*id).to_owned()).collect();
        ids_of(&owned)
    }

    /// The lines in a shape a test can read: level, then the name or the
    /// sensor's.
    fn drawn(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match &line.holds {
                Holds::Group {
                    of,
                    title,
                    count,
                    open,
                    ..
                } => format!(
                    "{} {} ({count}){}",
                    line.level,
                    if *of == Of::Favourites { "★" } else { title },
                    if *open { "" } else { " +" }
                ),
                Holds::Sensor(row) => format!("{} {}", line.level, row.sensor.name),
            })
            .collect()
    }

    struct Fixture {
        speech: Speech,
        info: SystemInfo,
        sensors: Vec<SensorInfo>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                speech: speech(),
                info: machine_info(),
                sensors: machine(),
            }
        }

        fn naming(&self) -> Naming<'_> {
            Naming::new(Some(&self.info), KnownNames::default(), &*self.speech)
        }

        fn tree(&self, favourites: &[&str]) -> Tree<'_> {
            tree_of(
                &rows_of(&self.sensors),
                &self.naming(),
                &ids(favourites),
                None,
                true,
                &[],
                &none,
                &*self.speech,
            )
        }
    }

    #[test]
    fn the_devices_stand_in_the_services_order_custom_last_their_kinds_as_reported() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&[]);
        assert_eq!(
            tree.devices
                .iter()
                .map(|branch| branch.key.as_str())
                .collect::<Vec<_>>(),
            ["device:lpc/nct6798d", "device:cpu/0", "custom"]
        );
        assert_eq!(tree.devices[2].title, "Eigene Sensoren");
        assert_eq!(
            tree.devices[0]
                .kinds
                .iter()
                .map(|kind| kind.kind.as_str())
                .collect::<Vec<_>>(),
            ["speed", "temperature", "voltage"]
        );
        assert_eq!(tree.devices[0].kinds[0].title, "Drehzahl");
        // Counted per device and per kind.
        assert_eq!(
            tree.devices
                .iter()
                .map(|branch| branch.count)
                .collect::<Vec<_>>(),
            [4, 1, 1]
        );
        assert_eq!(
            tree.devices[0]
                .kinds
                .iter()
                .map(|kind| kind.rows.len())
                .collect::<Vec<_>>(),
            [2, 1, 1]
        );
    }

    #[test]
    fn a_device_the_search_and_the_kind_left_nothing_of_is_not_in_it() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let rows = found(
            &rows_of(&fixture.sensors),
            "",
            Some("voltage"),
            Some(&naming),
            &*fixture.speech,
        );
        let tree = tree_of(
            &rows,
            &naming,
            &ids(&[]),
            None,
            true,
            &[],
            &none,
            &*fixture.speech,
        );
        assert_eq!(tree.devices.len(), 1);
        assert_eq!(tree.devices[0].key, "device:lpc/nct6798d");
        assert_eq!(tree.devices[0].kinds[0].kind, "voltage");
    }

    #[test]
    fn the_favourites_are_a_group_of_their_own_and_stay_in_their_place() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&["cpu/0/temp/package", "lpc/nct6798d/fan/1"]);
        let names = |rows: &[Row<'_>]| {
            rows.iter()
                .map(|row| row.sensor.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&tree.favourites), ["Lüfter 2", "CPU Package"]);
        assert_eq!(names(&tree.devices[1].kinds[0].rows), ["CPU Package"]);
    }

    #[test]
    fn each_kind_sorts_by_the_column_and_the_devices_and_kinds_stay() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let rows = rows_of(&fixture.sensors);
        let values = [
            Some(1200.0),
            Some(40.0),
            Some(900.0),
            Some(55.0),
            Some(1.2),
            Some(47.0),
        ];
        let tree = |ascending| {
            tree_of(
                &rows,
                &naming,
                &ids(&[]),
                Some(Column::Value),
                ascending,
                &values,
                &none,
                &*fixture.speech,
            )
        };
        let (up, down) = (tree(true), tree(false));
        let fans = |tree: &Tree<'_>| {
            tree.devices[0].kinds[0]
                .rows
                .iter()
                .map(|row| row.sensor.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(fans(&up), ["Lüfter 2", "Lüfter 1"]);
        assert_eq!(fans(&down), ["Lüfter 1", "Lüfter 2"]);
        assert_eq!(keys_of(&up), keys_of(&down));
        // The favourites sort by the column as well, by the lowest here.
        let extents = |at: usize| match at {
            0 => Some(Extent {
                low: 700.0,
                high: 1300.0,
            }),
            2 => Some(Extent {
                low: 600.0,
                high: 950.0,
            }),
            _ => None,
        };
        let liked = tree_of(
            &rows,
            &naming,
            &ids(&["lpc/nct6798d/fan/0", "lpc/nct6798d/fan/1"]),
            Some(Column::Low),
            true,
            &[],
            &extents,
            &*fixture.speech,
        );
        assert_eq!(
            liked
                .favourites
                .iter()
                .map(|row| row.sensor.name.as_str())
                .collect::<Vec<_>>(),
            ["Lüfter 2", "Lüfter 1"]
        );
    }

    #[test]
    fn at_first_the_favourites_and_devices_are_open_and_a_lone_kind() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&["custom/mean"]);
        assert!(open_at_first(&tree, FAVOURITES));
        assert!(open_at_first(&tree, "device:lpc/nct6798d"));
        assert!(!open_at_first(
            &tree,
            &kind_key("device:lpc/nct6798d", "speed")
        ));
        assert!(open_at_first(
            &tree,
            &kind_key("device:cpu/0", "temperature")
        ));
        assert_eq!(
            drawn(&lines_of(&tree, &Folds::default(), false)),
            [
                "1 ★ (1)",
                "2 Mittel",
                "1 Nuvoton NCT6798D (4)",
                "2 Drehzahl (2) +",
                "2 Temperatur (1) +",
                "2 Spannung (1) +",
                "1 Intel Core i7 (1)",
                "2 Temperatur (1)",
                "3 CPU Package",
                "1 Eigene Sensoren (1)",
                "2 Temperatur (1)",
                "3 Mittel",
            ]
        );
    }

    #[test]
    fn what_was_opened_and_folded_by_hand_holds_for_the_keys_it_names() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&[]);
        let speed = kind_key("device:lpc/nct6798d", "speed");
        let folds = with_fold(&Folds::default(), &speed, true);
        let folds = with_fold(&folds, "device:cpu/0", false);
        assert_eq!(folds.open, std::slice::from_ref(&speed));
        assert_eq!(folds.folded, ["device:cpu/0"]);
        assert!(is_open(&tree, &folds, &speed));
        assert!(!is_open(&tree, &folds, "device:cpu/0"));
        assert!(is_open(&tree, &folds, "custom"));
        let again = with_fold(&folds, "device:cpu/0", true);
        assert_eq!(again.open, [speed, "device:cpu/0".to_owned()]);
        assert_eq!(again.folded, Vec::<String>::new());
        assert_eq!(
            drawn(&lines_of(&tree, &folds, false))[..4],
            [
                "1 Nuvoton NCT6798D (4)",
                "2 Drehzahl (2)",
                "3 Lüfter 1",
                "3 Lüfter 2"
            ]
        );
    }

    #[test]
    fn every_group_opens_and_folds_at_once_and_another_machines_keys_stay() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&["custom/mean"]);
        let start = Folds {
            open: vec!["device:gpu/9".to_owned()],
            folded: vec!["kind:device:gpu/9|speed".to_owned()],
        };
        let open = with_all(&start, &tree, true);
        assert_eq!(open.folded, ["kind:device:gpu/9|speed"]);
        let mut expected = vec!["device:gpu/9".to_owned()];
        expected.extend(keys_of(&tree));
        assert_eq!(open.open, expected);
        let sensors = lines_of(&tree, &open, false)
            .into_iter()
            .filter(|line| matches!(line.holds, Holds::Sensor(_)))
            .count();
        assert_eq!(sensors, 7);
        let folded = with_all(&open, &tree, false);
        assert_eq!(
            drawn(&lines_of(&tree, &folded, false)),
            [
                "1 ★ (1) +",
                "1 Nuvoton NCT6798D (4) +",
                "1 Intel Core i7 (1) +",
                "1 Eigene Sensoren (1) +",
            ]
        );
    }

    #[test]
    fn a_search_holds_every_group_open_and_keeps_what_was_folded() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let folds = with_all(&Folds::default(), &fixture.tree(&[]), false);
        let rows = found(
            &rows_of(&fixture.sensors),
            "lufter",
            None,
            Some(&naming),
            &*fixture.speech,
        );
        let tree = tree_of(
            &rows,
            &naming,
            &ids(&[]),
            None,
            true,
            &[],
            &none,
            &*fixture.speech,
        );
        assert_eq!(
            drawn(&lines_of(&tree, &folds, true)),
            [
                "1 Nuvoton NCT6798D (2)",
                "2 Drehzahl (2)",
                "3 Lüfter 1",
                "3 Lüfter 2"
            ]
        );
        let all = fixture.tree(&[]);
        assert!(
            lines_of(&all, &folds, false)
                .iter()
                .all(|line| matches!(line.holds, Holds::Group { open: false, .. }))
        );
        // By its identifier as well.
        let rows = found(
            &rows_of(&fixture.sensors),
            "voltage/0",
            None,
            Some(&naming),
            &*fixture.speech,
        );
        let tree = tree_of(
            &rows,
            &naming,
            &ids(&[]),
            None,
            true,
            &[],
            &none,
            &*fixture.speech,
        );
        assert_eq!(
            drawn(&lines_of(&tree, &Folds::default(), true)),
            ["1 Nuvoton NCT6798D (1)", "2 Spannung (1)", "3 Vcore"]
        );
    }

    #[test]
    fn the_lines_say_their_level_their_parent_and_their_place() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&["custom/mean"]);
        let lines = lines_of(&tree, &with_all(&Folds::default(), &tree, true), false);
        let firsts: Vec<(usize, usize)> = lines
            .iter()
            .filter(|line| line.level == 1)
            .map(|line| (line.posinset, line.setsize))
            .collect();
        assert_eq!(firsts, [(1, 4), (2, 4), (3, 4), (4, 4)]);
        let speed = kind_key("device:lpc/nct6798d", "speed");
        let fans: Vec<(usize, usize, usize)> = lines
            .iter()
            .filter(|line| line.parent.as_deref() == Some(speed.as_str()))
            .map(|line| (line.level, line.posinset, line.setsize))
            .collect();
        assert_eq!(fans, [(3, 1, 2), (3, 2, 2)]);
        // A favourite stands twice, told apart by the group it stands under.
        let mean: Vec<(Option<String>, usize)> = lines
            .iter()
            .filter(
                |line| matches!(line.holds, Holds::Sensor(row) if row.sensor.id == "custom/mean"),
            )
            .map(|line| (line.parent.clone(), line.level))
            .collect();
        assert_eq!(
            mean,
            [
                (Some(FAVOURITES.to_owned()), 2),
                (Some(kind_key("custom", "temperature")), 3)
            ]
        );
        let keys: BTreeSet<&str> = lines.iter().map(|line| line.key.as_str()).collect();
        assert_eq!(keys.len(), lines.len());
    }

    /// A device's line carries its device's glyph and a kind's its kind's
    /// (asked for on 2026-11-21); the favourites' line the outlined star, the
    /// board's chip the board (decided on 2026-11-21, `glyphs.rs`).
    #[test]
    fn a_device_s_and_a_kind_s_line_carry_their_glyph_and_the_favourites_the_star() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&["custom/mean"]);
        let glyphs: Vec<(usize, Option<Icon>)> =
            lines_of(&tree, &with_all(&Folds::default(), &tree, true), false)
                .iter()
                .filter_map(|line| match &line.holds {
                    Holds::Group { glyph, .. } => Some((line.level, *glyph)),
                    Holds::Sensor(_) => None,
                })
                .collect();
        assert_eq!(
            glyphs,
            [
                (1, Some(Icon::Star)),
                (1, Some(Icon::Board)),
                (2, Some(Icon::Speed)),
                (2, Some(Icon::Temperature)),
                (2, Some(Icon::Voltage)),
                (1, Some(Icon::Processor)),
                (2, Some(Icon::Temperature)),
                (1, Some(Icon::Curves)),
                (2, Some(Icon::Temperature)),
            ]
        );
    }

    #[test]
    fn the_way_to_a_sensor_is_named_in_its_place() {
        let fixture = Fixture::new();
        let tree = fixture.tree(&[]);
        assert_eq!(
            path_to(&tree, "lpc/nct6798d/voltage/0"),
            [
                "device:lpc/nct6798d".to_owned(),
                kind_key("device:lpc/nct6798d", "voltage")
            ]
        );
        assert_eq!(path_to(&tree, "gpu/0/temp/0"), Vec::<String>::new());
    }

    fn at(
        fixture: &Fixture,
        tree_grouping: bool,
        favourites: &[&str],
        folds: &Folds,
        holding: bool,
    ) -> Vec<usize> {
        drawn_at(
            &rows_of(&fixture.sensors),
            tree_grouping,
            &fixture.naming(),
            &ids(favourites),
            folds,
            holding,
            &*fixture.speech,
        )
        .into_iter()
        .collect()
    }

    #[test]
    fn a_flat_grouping_draws_every_row_and_the_tree_what_its_folds_leave() {
        let fixture = Fixture::new();
        let folded = with_fold(&Folds::default(), "device:lpc/nct6798d", false);
        assert_eq!(at(&fixture, false, &[], &folded, false), [0, 1, 2, 3, 4, 5]);
        assert_eq!(at(&fixture, true, &[], &Folds::default(), false), [3, 5]);
        let fans = with_fold(
            &Folds::default(),
            &kind_key("device:lpc/nct6798d", "speed"),
            true,
        );
        assert_eq!(at(&fixture, true, &[], &fans, false), [0, 2, 3, 5]);
        let chip = with_fold(&fans, "device:lpc/nct6798d", false);
        assert_eq!(at(&fixture, true, &[], &chip, false), [3, 5]);
        // While a search or a kind holds it open, every row.
        assert_eq!(at(&fixture, true, &[], &folded, true), [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_favourite_counts_where_the_favourites_draw_it() {
        let fixture = Fixture::new();
        let folded = with_fold(&Folds::default(), "device:cpu/0", false);
        assert_eq!(
            at(&fixture, true, &["cpu/0/temp/package"], &folded, false),
            [3, 5]
        );
        let both = with_fold(&folded, FAVOURITES, false);
        assert_eq!(
            at(&fixture, true, &["cpu/0/temp/package"], &both, false),
            [5]
        );
    }
}
