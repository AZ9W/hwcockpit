// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The machine's memory modules as the firmware lists them, put together
//! where they are alike and named in one line (`alike_of`,
//! `maker_and_part`, `memory_title_of`).
//!
//! The overview's memory card names the modules at the far end of its head;
//! the memory page lists them, from the same groups
//! (`pages/memory/modules.rs`).

use hwcockpit_ipc::MemoryModule;

use crate::words::Words;

/// What parts two entries of the list: everything the line says of them.
type Likeness<'a> = (
    Option<u64>,
    Option<&'a str>,
    Option<&'a str>,
    Option<u32>,
    Option<u32>,
    Option<&'a str>,
    bool,
    Option<&'a str>,
);

fn likeness(module: &MemoryModule) -> Likeness<'_> {
    (
        module.bytes,
        module.form.as_deref(),
        module.kind.as_deref(),
        module.speed,
        module.configured,
        module.maker.as_deref(),
        module.maker_from_part,
        module.part.as_deref(),
    )
}

/// The entries put together where they are alike, in the order the first
/// of each came; empty sockets - nought bytes - left out.
pub(crate) fn alike_of(modules: &[MemoryModule]) -> Vec<Vec<&MemoryModule>> {
    let mut groups: Vec<Vec<&MemoryModule>> = Vec::new();
    for module in modules {
        if module.bytes == Some(0) {
            continue;
        }
        match groups.iter_mut().find(|group| {
            group
                .first()
                .is_some_and(|first| likeness(first) == likeness(module))
        }) {
            Some(group) => group.push(module),
            None => groups.push(vec![module]),
        }
    }
    groups
}

/// The maker and the part number, each where it is named.
pub(crate) fn maker_and_part(module: &MemoryModule, words: &dyn Words) -> String {
    let maker = module.maker.as_deref().map(|maker| {
        if module.maker_from_part {
            words.module_maker_from_part(maker)
        } else {
            maker.to_owned()
        }
    });
    [maker, module.part.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Between the parts of the line (`SEPARATOR`).
const SEPARATOR: &str = " · ";

/// The kind and the speed: "DDR3-1600".
fn kind_and_speed(module: &MemoryModule) -> String {
    let Some(kind) = &module.kind else {
        return String::new();
    };
    match module.speed.or(module.configured) {
        None => kind.clone(),
        Some(rate) => format!("{kind}-{rate}"),
    }
}

/// The modules in one line, for the head of the memory's card
/// (`memory_title_of`): maker and part, count, size, kind and speed where
/// they are all alike; the total, the kind they share and the count where
/// they are not; nothing where no module is named.
pub(crate) fn memory_title_of(modules: &[MemoryModule], words: &dyn Words) -> Option<String> {
    let groups = alike_of(modules);
    let only = groups.first()?;
    if groups.len() == 1 {
        let first = only.first()?;
        let maker = maker_and_part(first, words);
        #[expect(clippy::cast_precision_loss, reason = "a module's bytes")]
        let size = first.bytes.map_or_else(String::new, |bytes| {
            words.module_count(only.len(), &words.module_size(bytes as f64))
        });
        let what = [size, kind_and_speed(first)]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let parts: Vec<String> = [maker, what]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        return (!parts.is_empty()).then(|| parts.join(SEPARATOR));
    }
    let fitted: Vec<&MemoryModule> = groups.iter().flatten().copied().collect();
    let total = fitted
        .iter()
        .map(|module| module.bytes)
        .sum::<Option<u64>>()
        .map_or_else(String::new, |bytes| {
            #[expect(clippy::cast_precision_loss, reason = "a machine's bytes")]
            let bytes = bytes as f64;
            words.module_size(bytes)
        });
    let mut kinds: Vec<Option<&str>> = fitted.iter().map(|module| module.kind.as_deref()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let shared = match kinds.as_slice() {
        [Some(kind)] => (*kind).to_owned(),
        _ => String::new(),
    };
    let what = [total, shared]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some(
        [what, words.modules_counted(fitted.len())]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(SEPARATOR),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A stick of the mock's board.
    fn stick() -> MemoryModule {
        MemoryModule {
            bytes: Some(8 * GIB),
            form: Some("dimm".to_owned()),
            kind: Some("DDR3".to_owned()),
            speed: Some(1600),
            configured: Some(1600),
            maker: Some("Kingston".to_owned()),
            part: Some("KHX1600C10D3/8G".to_owned()),
            ..MemoryModule::default()
        }
    }

    fn empty(place: &str) -> MemoryModule {
        MemoryModule {
            place: Some(place.to_owned()),
            bytes: Some(0),
            form: Some("dimm".to_owned()),
            ..MemoryModule::default()
        }
    }

    fn placed(place: &str) -> MemoryModule {
        MemoryModule {
            place: Some(place.to_owned()),
            ..stick()
        }
    }

    #[test]
    fn alike_entries_go_together_and_empty_sockets_are_left_out() {
        let board = [
            placed("DIMM_A1"),
            empty("DIMM_A2"),
            placed("DIMM_B1"),
            empty("DIMM_B2"),
        ];
        let groups = alike_of(&board);
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0]
                .iter()
                .map(|module| module.place.as_deref())
                .collect::<Vec<_>>(),
            [Some("DIMM_A1"), Some("DIMM_B1")]
        );
        let slower = MemoryModule {
            configured: Some(1333),
            ..stick()
        };
        assert_eq!(alike_of(&[stick(), slower]).len(), 2);
        let guessed = MemoryModule {
            maker_from_part: true,
            ..stick()
        };
        assert_eq!(alike_of(&[stick(), guessed]).len(), 2);
    }

    #[test]
    fn the_line_names_maker_and_part_then_count_size_kind_and_speed() {
        let speech = speech();
        let board = [
            placed("DIMM_A1"),
            empty("DIMM_A2"),
            placed("DIMM_B1"),
            empty("DIMM_B2"),
        ];
        assert_eq!(
            memory_title_of(&board, &*speech).as_deref(),
            Some("Kingston KHX1600C10D3/8G · 2 × 8 GiB DDR3-1600")
        );
        let ryzen = MemoryModule {
            kind: Some("DDR4".to_owned()),
            speed: Some(3200),
            configured: Some(3200),
            maker: Some("Corsair".to_owned()),
            maker_from_part: true,
            part: Some("CMK16GX4M2B3200C16".to_owned()),
            ..stick()
        };
        assert_eq!(
            memory_title_of(&[ryzen.clone(), ryzen.clone()], &*speech).as_deref(),
            Some("Corsair (laut Teilenummer) CMK16GX4M2B3200C16 · 2 × 8 GiB DDR4-3200")
        );
        let nameless = MemoryModule {
            maker: None,
            ..ryzen
        };
        assert_eq!(
            memory_title_of(&[nameless], &*speech).as_deref(),
            Some("CMK16GX4M2B3200C16 · 8 GiB DDR4-3200")
        );
        let soldered: Vec<MemoryModule> = (0..8)
            .map(|_| MemoryModule {
                bytes: Some(2 * GIB),
                form: Some("row_of_chips".to_owned()),
                kind: Some("LPDDR5".to_owned()),
                speed: Some(7467),
                configured: Some(7467),
                maker: Some("Samsung".to_owned()),
                part: Some("K3KL8L80CM-MGCT".to_owned()),
                ..MemoryModule::default()
            })
            .collect();
        assert_eq!(
            memory_title_of(&soldered, &*speech).as_deref(),
            Some("Samsung K3KL8L80CM-MGCT · 8 × 2 GiB LPDDR5-7467")
        );
    }

    #[test]
    fn the_line_leaves_out_what_the_firmware_did_not_give() {
        let speech = speech();
        let title = |module: MemoryModule| memory_title_of(&[module], &*speech);
        assert_eq!(
            title(MemoryModule {
                maker: None,
                ..stick()
            })
            .as_deref(),
            Some("KHX1600C10D3/8G · 8 GiB DDR3-1600")
        );
        assert_eq!(
            title(MemoryModule {
                part: None,
                ..stick()
            })
            .as_deref(),
            Some("Kingston · 8 GiB DDR3-1600")
        );
        assert_eq!(
            title(MemoryModule {
                speed: None,
                configured: None,
                ..stick()
            })
            .as_deref(),
            Some("Kingston KHX1600C10D3/8G · 8 GiB DDR3")
        );
        assert_eq!(
            title(MemoryModule {
                speed: None,
                ..stick()
            })
            .as_deref(),
            Some("Kingston KHX1600C10D3/8G · 8 GiB DDR3-1600")
        );
    }

    #[test]
    fn modules_that_differ_are_named_by_their_total_and_count() {
        let speech = speech();
        let other = MemoryModule {
            kind: Some("DDR4".to_owned()),
            maker: Some("Crucial".to_owned()),
            part: Some("CT8G4DFS8266".to_owned()),
            ..stick()
        };
        let ddr4 = MemoryModule {
            bytes: Some(16 * GIB),
            part: Some("CT16G4DFD8266".to_owned()),
            ..other.clone()
        };
        assert_eq!(
            memory_title_of(&[other.clone(), ddr4.clone()], &*speech).as_deref(),
            Some("24 GiB DDR4 · 2 Module")
        );
        assert_eq!(
            memory_title_of(&[stick(), other.clone()], &*speech).as_deref(),
            Some("16 GiB · 2 Module")
        );
        let sizeless = MemoryModule {
            bytes: None,
            ..other
        };
        assert_eq!(
            memory_title_of(&[sizeless, ddr4], &*speech).as_deref(),
            Some("DDR4 · 2 Module")
        );
        assert_eq!(memory_title_of(&[], &*speech), None);
        assert_eq!(memory_title_of(&[empty("DIMM_A1")], &*speech), None);
    }

    /// "names the maker the service named, not the code it came from": the
    /// test machine's firmware writes "04CD", and the service sends the
    /// maker it stands for (ADR-0168).
    #[test]
    fn names_the_maker_the_service_named_not_the_code_it_came_from() {
        let speech = speech();
        let rig = MemoryModule {
            kind: Some("DDR3".to_owned()),
            speed: Some(2400),
            configured: Some(2400),
            maker: Some("G.Skill".to_owned()),
            maker_code: Some("04CD".to_owned()),
            part: Some("F3-2400C11-8GAB".to_owned()),
            ..stick()
        };
        assert_eq!(
            memory_title_of(&[rig.clone(), rig], &*speech).as_deref(),
            Some("G.Skill F3-2400C11-8GAB · 2 × 8 GiB DDR3-2400")
        );
    }

    /// A maker taken from the part number, in English, on the made-up AMD of
    /// `--mock-cpu=amd`, whose modules are the Ryzen machine's (decided on
    /// 2026-10-21).
    #[cfg(feature = "mock")]
    mod english {
        use super::*;
        use crate::mock::address::{Address, CpuWord};

        fn english() -> Speech {
            Speech::new(Locale::restore(Some("en"), None, "de-DE"))
        }

        /// The made-up AMD's modules, as `system.info` sends them.
        fn ryzen(words: &dyn Words) -> Vec<MemoryModule> {
            let address = Address {
                cpu: CpuWord::Amd,
                ..Address::PLAIN
            };
            crate::mock::model_at(crate::testing::INSTANT, 5, 0, address, words)
                .and_then(|model| model.info)
                .map_or_else(
                    || panic!("the made-up AMD's description"),
                    |info| info.memory_modules,
                )
        }

        #[test]
        fn says_where_the_maker_came_from_in_the_card_s_head() {
            let english = english();
            assert_eq!(
                memory_title_of(&ryzen(&*english), &*english).as_deref(),
                Some("Corsair (from the part number) CMK16GX4M2B3200C16 · 2 × 8 GiB DDR4-3200")
            );
        }
    }
}
