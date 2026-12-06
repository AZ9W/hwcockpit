// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What every row says in every state the page has to be honest in, the
//! verdict, and the plain text for a bug report held to its exact wording.

use serde_json::{Value, json};

use super::*;
use crate::memory::Held;
use crate::pages::info::facts::tests::{english, info_with};
use crate::pages::info::held::MemoryHeld;
use crate::words::Speech;

/// The window's build, and the one every other program is unless a case
/// says so.
fn mine() -> ProgramBuild {
    ProgramBuild {
        version: "0.1.0".to_owned(),
        commit: "abc1234".to_owned(),
        committed: "2026-10-11".to_owned(),
    }
}

/// A build of two weeks before.
fn older() -> ProgramBuild {
    ProgramBuild {
        version: "0.1.0".to_owned(),
        commit: "3a1c9e2".to_owned(),
        committed: "2026-09-26".to_owned(),
    }
}

/// What the service says about itself: the window's build, one module, with
/// the parts a case names laid over it.
fn an_info(parts: &Value) -> SystemInfo {
    let mut base = json!({
        "driver": { "usable": true, "version": "2.0.1" },
        "processor": { "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" } },
        "build": { "commit": "abc1234", "committed": "2026-10-11" },
    });
    if let (Some(base), Some(parts)) = (base.as_object_mut(), parts.as_object()) {
        for (key, value) in parts {
            base.insert(key.clone(), value.clone());
        }
    }
    info_with(&base)
}

/// The older service's build, as `system.info` names it.
fn older_build() -> Value {
    json!({ "build": { "commit": "3a1c9e2", "committed": "2026-09-26" } })
}

/// What a case knows, owned: a window that is connected, with every program
/// the same build (`known`).
struct Case {
    connected: bool,
    problem: Option<FailureCode>,
    info: Option<SystemInfo>,
    mine: Option<ProgramBuild>,
    cli: CliBuild,
    schema: Option<u32>,
    held: WindowHeld,
    service_held: ServiceHeld,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            connected: true,
            problem: None,
            info: Some(an_info(&json!({}))),
            mine: Some(mine()),
            cli: CliBuild::Named(mine()),
            schema: None,
            held: None,
            service_held: None,
        }
    }
}

impl Case {
    fn known(&self) -> Known<'_> {
        Known {
            connected: self.connected,
            problem: self.problem,
            info: self.info.as_ref(),
            mine: self.mine.as_ref(),
            cli: &self.cli,
            schema: self.schema,
            held: &self.held,
            service_held: self.service_held,
        }
    }

    fn parts(&self) -> Vec<Part> {
        parts_of(&self.known(), &*Speech::default())
    }

    fn verdict(&self) -> Option<Verdict> {
        verdict_of(&self.parts(), &*Speech::default())
    }

    fn report(&self) -> String {
        report_of(&self.parts(), &*Speech::default())
    }

    fn foot(&self) -> Vec<&'static str> {
        foot_of(&self.known(), &*Speech::default())
    }
}

/// One row, by its key.
fn row_of<'a>(parts: &'a [Part], key: &str) -> &'a Part {
    parts
        .iter()
        .find(|part| part.key == key)
        .unwrap_or_else(|| panic!("no row {key}"))
}

fn keys(parts: &[Part]) -> Vec<&str> {
    parts.iter().map(|part| part.key.as_str()).collect()
}

/// What a row names in a program's three columns.
fn three(part: &Part) -> [Option<&str>; 3] {
    [
        part.version.as_deref(),
        part.commit.as_deref(),
        part.day.as_deref(),
    ]
}

#[test]
fn the_rows_are_the_programs_the_protocol_the_driver_and_its_modules_in_that_order() {
    let parts = Case::default().parts();
    assert_eq!(
        keys(&parts),
        [
            "window",
            "service",
            "cli",
            "protocol",
            "driver",
            "module:IntelMSR"
        ]
    );
    let names: Vec<&str> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Fenster",
            "Dienst",
            "Kommandozeile",
            "Protokollversion",
            "Treiber PawnIO",
            "Modul IntelMSR"
        ]
    );
    for key in ["window", "service", "cli"] {
        let row = row_of(&parts, key);
        assert_eq!(
            three(row),
            [Some("0.1.0"), Some("abc1234"), Some("11.10.2026")],
            "{key}"
        );
        assert_eq!(row.across, None, "{key}");
    }
}

#[test]
fn service_and_command_line_are_the_window_s_build_with_the_tick() {
    let parts = Case::default().parts();
    for key in ["service", "cli"] {
        let row = row_of(&parts, key);
        assert_eq!(row.note, Some("derselbe Build wie das Fenster"), "{key}");
        assert_eq!(row.tone, Tone::Good, "{key}");
        assert_eq!(row.why, None, "{key}");
    }
    assert_eq!(row_of(&parts, "window").note, None);
}

#[test]
fn an_older_service_is_a_finding_and_against_which_build() {
    let parts = Case {
        info: Some(an_info(&older_build())),
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "service");
    assert_eq!(
        three(row),
        [Some("0.1.0"), Some("3a1c9e2"), Some("26.09.2026")]
    );
    assert_eq!(row.note, Some("älter als das Fenster"));
    assert_eq!(row.tone, Tone::Warn);
    assert_eq!(
        row.why.as_deref(),
        Some("Älter als dieses Fenster (0.1.0, Commit abc1234 vom 11.10.2026).")
    );
    assert_eq!(row.standing, Some(Standing::Apart));
}

#[test]
fn a_newer_command_line_and_one_of_the_same_day() {
    let parts = Case {
        mine: Some(older()),
        cli: CliBuild::Named(mine()),
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "cli");
    assert_eq!(row.note, Some("neuer als das Fenster"));
    assert_eq!(row.tone, Tone::Warn);
    assert_eq!(
        row.why.as_deref(),
        Some("Neuer als dieses Fenster (0.1.0, Commit 3a1c9e2 vom 26.09.2026).")
    );

    let parts = Case {
        cli: CliBuild::Named(ProgramBuild {
            commit: "4d5e6f7".to_owned(),
            ..mine()
        }),
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "cli");
    assert_eq!(row.note, Some("anderer Build als das Fenster"));
    assert_eq!(row.tone, Tone::Plain);
    assert!(
        row.why
            .as_deref()
            .is_some_and(|why| why.contains("Beide Commits sind vom selben Tag."))
    );
    assert_eq!(row.standing, Some(Standing::Unknown));
}

#[test]
fn a_service_that_is_gone_names_nothing_whatever_it_said_before() {
    let parts = Case {
        connected: false,
        problem: Some(FailureCode::Unreachable),
        ..Case::default()
    }
    .parts();
    for key in ["service", "protocol", "driver"] {
        let row = row_of(&parts, key);
        assert_eq!(row.absent, Some("nicht verbunden"), "{key}");
        assert_eq!(three(row), [None, None, None], "{key}");
        assert_eq!((row.across.as_deref(), row.note), (None, None), "{key}");
    }
    assert!(!parts.iter().any(|part| part.key.starts_with("module:")));
    assert_eq!(row_of(&parts, "window").commit.as_deref(), Some("abc1234"));
    assert_eq!(
        row_of(&parts, "cli").note,
        Some("derselbe Build wie das Fenster")
    );
}

#[test]
fn a_service_or_command_line_that_names_no_build_is_said_as_that() {
    let parts = Case {
        info: Some(an_info(&json!({ "build": null }))),
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "service");
    assert_eq!(three(row), [Some("0.1.0"), None, None]);
    assert_eq!(row.note, Some("nennt keinen Build"));
    assert_eq!(
        row.why.as_deref(),
        Some(Speech::default().service_build_unsaid())
    );
    assert_eq!(row.tone, Tone::Plain);
    assert_eq!(row.standing, Some(Standing::Unknown));

    let parts = Case {
        cli: CliBuild::Unnamed,
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "cli");
    assert_eq!(three(row), [None, None, None]);
    assert_eq!(row.note, Some("nennt keinen Build"));
    assert_eq!(
        row.why.as_deref(),
        Some(Speech::default().info_cli_unsaid_why())
    );
    assert_eq!(row.standing, Some(Standing::Unknown));
}

#[test]
fn nothing_is_compared_with_an_edited_tree_or_a_window_without_a_checkout() {
    let dirty = ProgramBuild {
        commit: "abc1234-dirty".to_owned(),
        ..mine()
    };
    let parts = Case {
        mine: Some(dirty.clone()),
        cli: CliBuild::Named(dirty),
        info: Some(an_info(
            &json!({ "build": { "commit": "abc1234-dirty", "committed": "2026-10-11" } }),
        )),
        ..Case::default()
    }
    .parts();
    assert_eq!(
        row_of(&parts, "window").note,
        Some("aus geändertem Arbeitsbaum gebaut")
    );
    for key in ["service", "cli"] {
        let row = row_of(&parts, key);
        assert_eq!(row.note, Some("nicht vergleichbar"), "{key}");
        assert_eq!(row.tone, Tone::Plain, "{key}");
        assert!(
            row.why
                .as_deref()
                .is_some_and(|why| why.contains("sein Commit benennt ihn nicht")),
            "{key}"
        );
        assert!(row.covered, "{key}");
    }

    let parts = Case {
        mine: Some(ProgramBuild {
            version: "0.1.0".to_owned(),
            commit: "unbekannt".to_owned(),
            committed: "unbekannt".to_owned(),
        }),
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "window");
    assert_eq!(three(row), [Some("0.1.0"), Some("unbekannt"), None]);
    assert_eq!(row.note, Some("ohne Checkout gebaut"));
    assert_eq!(row_of(&parts, "service").note, Some("nicht vergleichbar"));
}

#[test]
fn the_protocol_both_ends_agreed_on_or_that_they_did_not() {
    let parts = Case {
        info: Some(an_info(&json!({ "protocol": 3 }))),
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "protocol");
    assert_eq!(row.across.as_deref(), Some("3"));
    assert_eq!(row.note, Some("Fenster und Dienst sprechen dieselbe"));
    assert_eq!(row.tone, Tone::Good);

    let parts = Case {
        connected: false,
        problem: Some(FailureCode::ProtocolMismatch),
        ..Case::default()
    }
    .parts();
    let row = row_of(&parts, "protocol");
    assert_eq!((row.across.as_deref(), row.absent), (None, None));
    assert_eq!(row.note, Some("Fenster und Dienst sprechen verschiedene"));
    assert_eq!(row.tone, Tone::Warn);
    assert_eq!(
        row.why.as_deref(),
        Some(
            Speech::default()
                .problem(Some("protocol_mismatch"))
                .as_str()
        )
    );
    assert_eq!(row.standing, Some(Standing::Apart));
}

#[test]
fn the_driver_s_library_and_each_module_once_with_how_it_got_there() {
    let digest = "9f".repeat(32);
    let parts = Case {
        info: Some(an_info(&json!({ "graphics": [
            { "power_module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" } },
            { "power_module": {
                "name": "AMDFamily17", "release": "PawnIO.Modules 0.2.3",
                "file": r"C:\ProgramData\HardwareCockpit\modules\AMDFamily17.bin", "sha256": digest,
            } },
        ] }))),
        ..Case::default()
    }
    .parts();
    let driver = row_of(&parts, "driver");
    assert_eq!(driver.across.as_deref(), Some("PawnIOLib 2.0.1"));
    assert_eq!(driver.note, Some("nutzbar"));
    assert_eq!(driver.tone, Tone::Good);
    let embedded = row_of(&parts, "module:IntelMSR");
    assert!(embedded.sub);
    assert_eq!(embedded.across.as_deref(), Some("PawnIO.Modules 0.2.3"));
    assert_eq!(
        embedded.note,
        Some("eingebettet, gegen seine im Bau hinterlegte Prüfsumme geprüft")
    );
    assert_eq!(embedded.tone, Tone::Good);
    assert_eq!(embedded.records, Vec::<String>::new());
    let replaced = row_of(&parts, "module:AMDFamily17");
    assert_eq!(replaced.note, Some("durch eine Datei ersetzt"));
    assert_eq!(replaced.tone, Tone::Plain);
    assert_eq!(
        replaced.why.as_deref(),
        Some(Speech::default().info_replaced_why())
    );
    assert_eq!(
        replaced.records,
        [
            r"C:\ProgramData\HardwareCockpit\modules\AMDFamily17.bin".to_owned(),
            format!("SHA-256 {digest}")
        ]
    );
    assert_eq!(
        parts
            .iter()
            .filter(|part| part.key.starts_with("module:"))
            .count(),
        2
    );

    let parts = Case {
        info: Some(an_info(&json!({ "driver": { "usable": false } }))),
        ..Case::default()
    }
    .parts();
    let driver = row_of(&parts, "driver");
    assert_eq!(driver.note, Some("nicht erreichbar"));
    assert_eq!(driver.tone, Tone::Warn);
    assert_eq!(driver.across, None);
    assert!(!parts.iter().any(|part| part.key.starts_with("module:")));
}

#[test]
fn the_schema_only_where_there_is_a_source() {
    assert!(!keys(&Case::default().parts()).contains(&"schema"));
    let parts = Case {
        schema: Some(1),
        ..Case::default()
    }
    .parts();
    assert_eq!(row_of(&parts, "schema").across.as_deref(), Some("1"));
    assert!(
        !keys(
            &Case {
                schema: Some(1),
                connected: false,
                ..Case::default()
            }
            .parts()
        )
        .contains(&"schema")
    );
}

#[test]
fn the_rows_stay_empty_while_an_answer_is_on_its_way() {
    let parts = Case {
        mine: None,
        cli: CliBuild::Asking,
        ..Case::default()
    }
    .parts();
    let window = row_of(&parts, "window");
    assert_eq!(
        (window.version.as_deref(), window.note, window.standing),
        (None, None, Some(Standing::Pending))
    );
    let service = row_of(&parts, "service");
    assert_eq!(
        (service.commit.as_deref(), service.note, service.standing),
        (Some("abc1234"), None, Some(Standing::Pending))
    );
    assert_eq!(row_of(&parts, "cli").standing, Some(Standing::Pending));
}

/// What the window is told it holds: the figure of a real machine on
/// 2026-10-12.
fn held() -> MemoryHeld {
    MemoryHeld {
        window: Held {
            bytes: Some(7_704_576),
            missing: None,
        },
    }
}

/// Every row's cell, by the row's key.
fn cells(case: Case) -> Vec<(String, Option<Memory>)> {
    Case {
        schema: Some(1),
        ..case
    }
    .parts()
    .into_iter()
    .map(|part| (part.key, part.memory))
    .collect()
}

fn cell(cells: &[(String, Option<Memory>)], key: &str) -> Option<Memory> {
    cells
        .iter()
        .find(|(of, _)| of == key)
        .and_then(|(_, memory)| memory.clone())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "a cell as a row holds it, which may be none"
)]
fn figure(text: &str) -> Option<Memory> {
    Some(Memory::Figure {
        text: text.to_owned(),
    })
}

#[test]
fn the_memory_is_a_figure_for_the_window_and_the_service() {
    let all = cells(Case {
        held: Some(Some(held())),
        service_held: Some(Some(12_083_200)),
        ..Case::default()
    });
    assert_eq!(cell(&all, "window"), figure("7,3 MiB"));
    assert_eq!(cell(&all, "service"), figure("11,5 MiB"));
    assert_eq!(
        cell(&all, "cli"),
        Some(Memory::NoProcess {
            because: "läuft nur bei Aufruf"
        })
    );
    assert_eq!(cell(&all, "protocol"), None);
    assert_eq!(
        cell(&all, "driver"),
        Some(Memory::NoProcess {
            because: "im Kernel"
        })
    );
    assert_eq!(cell(&all, "module:IntelMSR"), None);
    assert_eq!(cell(&all, "schema"), None);

    // Nothing while an answer is on its way, but what is true whatever is
    // answered.
    let waiting = cells(Case::default());
    assert_eq!(cell(&waiting, "window"), None);
    assert_eq!(cell(&waiting, "service"), None);
    assert_eq!(
        cell(&waiting, "cli"),
        Some(Memory::NoProcess {
            because: "läuft nur bei Aufruf"
        })
    );
}

#[test]
fn a_service_that_names_no_figure_or_is_gone() {
    let unsaid = Speech::default().info_memory_service_unsaid();
    for info in [an_info(&json!({})), an_info(&older_build())] {
        let all = cells(Case {
            held: Some(Some(held())),
            service_held: Some(None),
            info: Some(info),
            ..Case::default()
        });
        assert_eq!(cell(&all, "service"), Some(Memory::Missing { why: unsaid }));
    }
    assert_eq!(
        unsaid,
        "Der Dienst meldet nicht, wie viel Arbeitsspeicher er belegt. Das tut ein Dienst, der älter ist als dieses Fenster, und einer, dessen Windows die Zahl nicht nennt."
    );
    // The status from before the outage is not a reading of now.
    let gone = cells(Case {
        connected: false,
        held: Some(Some(held())),
        service_held: Some(Some(12_083_200)),
        ..Case::default()
    });
    assert_eq!(cell(&gone, "service"), None);
    assert_eq!(cell(&gone, "driver"), None);
    assert_eq!(cell(&gone, "window"), figure("7,3 MiB"));
    // Nor of a driver the service cannot reach.
    let unusable = cells(Case {
        held: Some(Some(held())),
        info: Some(an_info(&json!({ "driver": { "usable": false } }))),
        ..Case::default()
    });
    assert_eq!(cell(&unusable, "driver"), None);
}

#[test]
fn a_missing_figure_says_the_reason_given() {
    let why = |missing: Option<&str>| {
        let mut answer = held();
        answer.window = Held {
            bytes: None,
            missing: missing.map(str::to_owned),
        };
        cell(
            &cells(Case {
                held: Some(Some(answer)),
                ..Case::default()
            }),
            "window",
        )
    };
    let missing = |why: &'static str| Some(Memory::Missing { why });
    assert_eq!(
        why(Some("unsupported")),
        missing(
            "Dieses Windows nennt die Zahl nicht. Sie kam mit dem Update vom September 2023 für Windows 10 22H2 und Windows 11 22H2."
        )
    );
    assert_eq!(
        why(Some("refused")),
        missing("Windows hat die Frage nach dem Prozess abgelehnt.")
    );
    assert_eq!(
        why(Some("gone")),
        missing("Der Prozess war beendet, bevor er gefragt werden konnte.")
    );
    assert_eq!(
        why(Some("failed")),
        missing("Windows hat die Zahl nicht herausgegeben.")
    );
    assert_eq!(why(Some("from_a_later_build")), why(Some("failed")));
    assert_eq!(why(None), why(Some("failed")));

    // No answer came: the window's row is missing, the service's
    // figure stands.
    let silent = cells(Case {
        held: Some(None),
        service_held: Some(Some(12_083_200)),
        ..Case::default()
    });
    assert_eq!(
        cell(&silent, "window"),
        missing("Windows hat die Zahl nicht herausgegeben.")
    );
    assert_eq!(cell(&silent, "service"), figure("11,5 MiB"));
}

#[test]
fn the_memory_takes_no_part_in_the_verdict() {
    let without = Case::default().verdict();
    assert_eq!(
        Case {
            held: Some(Some(held())),
            service_held: Some(Some(12_083_200)),
            ..Case::default()
        }
        .verdict(),
        without
    );
    assert_eq!(
        Case {
            held: Some(None),
            service_held: Some(None),
            ..Case::default()
        }
        .verdict(),
        without
    );
}

#[test]
fn the_memory_stands_in_the_plain_text_with_what_is_missing_and_why() {
    let text = Case {
        held: Some(Some(held())),
        service_held: Some(Some(12_083_200)),
        ..Case::default()
    }
    .report();
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        [
            "HardwareCockpit",
            "Fenster: 0.1.0, Commit abc1234 vom 11.10.2026 – Arbeitsspeicher 7,3 MiB",
            "Dienst: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster – Arbeitsspeicher 11,5 MiB",
            "Kommandozeile: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster",
            "Protokollversion: 1 – Fenster und Dienst sprechen dieselbe",
            "Treiber PawnIO: PawnIOLib 2.0.1 – nutzbar",
            "Modul IntelMSR: PawnIO.Modules 0.2.3 – eingebettet, gegen seine im Bau hinterlegte Prüfsumme geprüft",
        ]
    );
    let mut answer = held();
    answer.window = Held {
        bytes: None,
        missing: Some("unsupported".to_owned()),
    };
    let text = Case {
        held: Some(Some(answer)),
        service_held: Some(None),
        ..Case::default()
    }
    .report();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[1],
        "Fenster: 0.1.0, Commit abc1234 vom 11.10.2026 – Arbeitsspeicher fehlt: Dieses Windows nennt die Zahl nicht. Sie kam mit dem Update vom September 2023 für Windows 10 22H2 und Windows 11 22H2."
    );
    assert_eq!(
        lines[2],
        format!(
            "Dienst: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster – Arbeitsspeicher fehlt: {}",
            Speech::default().info_memory_service_unsaid()
        )
    );
    // A figure alone does not make a line.
    let text = Case {
        mine: None,
        held: Some(Some(held())),
        ..Case::default()
    }
    .report();
    assert!(!text.lines().any(|line| line.starts_with("Fenster:")));
    assert!(!text.contains("7,3 MiB"));
}

#[test]
fn the_sentences_under_the_list() {
    let de = Speech::default();
    let lede = de.info_memory_lede();
    let driver = de.info_driver_lede();
    assert_eq!(Case::default().foot(), [lede, driver]);
    assert_eq!(
        Case {
            connected: false,
            mine: None,
            ..Case::default()
        }
        .foot(),
        [lede, driver]
    );
    assert!(lede.contains("„Arbeitsspeicher (privater Arbeitssatz)“"));
    assert!(lede.contains("„Details“"));

    let dirty = Case {
        mine: Some(ProgramBuild {
            commit: "abc1234-dirty".to_owned(),
            ..mine()
        }),
        ..Case::default()
    }
    .foot();
    assert!(dirty.contains(&de.info_dirty()));
    assert!(!dirty.contains(&de.info_no_commit()));
    assert!(
        de.info_dirty()
            .contains("mit keinem anderen Build vergleichen")
    );
    let unnamed = Case {
        mine: Some(ProgramBuild {
            version: "0.1.0".to_owned(),
            commit: "unbekannt".to_owned(),
            committed: "unbekannt".to_owned(),
        }),
        ..Case::default()
    }
    .foot();
    assert!(unnamed.contains(&de.info_no_commit()));
    assert!(!unnamed.contains(&de.info_dirty()));

    let apart = an_info(&json!({ "service": "0.2.0" }));
    assert!(
        Case {
            info: Some(apart.clone()),
            ..Case::default()
        }
        .foot()
        .contains(&de.info_apart())
    );
    assert!(!Case::default().foot().contains(&de.info_apart()));
    assert!(
        !Case {
            connected: false,
            info: Some(apart),
            ..Case::default()
        }
        .foot()
        .contains(&de.info_apart())
    );

    let unusable = an_info(&json!({ "driver": { "usable": false } }));
    assert!(
        Case {
            info: Some(unusable.clone()),
            ..Case::default()
        }
        .foot()
        .contains(&de.info_driver_none())
    );
    assert!(
        !Case {
            info: Some(info_with(&json!({ "driver": { "usable": true } }))),
            ..Case::default()
        }
        .foot()
        .contains(&de.info_driver_none())
    );
    assert!(
        !Case {
            connected: false,
            info: Some(unusable),
            ..Case::default()
        }
        .foot()
        .contains(&de.info_driver_none())
    );
}

#[test]
#[expect(clippy::too_many_lines, reason = "every verdict, one after the other")]
fn the_verdict_in_the_head_band() {
    assert_eq!(
        Case::default().verdict(),
        Some(Verdict {
            tone: Tone::Good,
            head: "Alles passt zusammen",
            more: vec!["Fenster, Dienst und Kommandozeile sind derselbe Build.".to_owned()],
        })
    );
    assert_eq!(
        Case {
            info: Some(an_info(&older_build())),
            ..Case::default()
        }
        .verdict(),
        Some(Verdict {
            tone: Tone::Warn,
            head: "Nicht alles passt zusammen",
            more: vec!["Dienst: älter als das Fenster".to_owned()],
        })
    );
    let both = Case {
        cli: CliBuild::Unnamed,
        info: Some(an_info(&older_build())),
        ..Case::default()
    }
    .verdict()
    .expect("a verdict");
    assert_eq!(both.tone, Tone::Warn);
    assert_eq!(
        both.more,
        [
            "Dienst: älter als das Fenster",
            "Kommandozeile: nennt keinen Build"
        ]
    );
    assert_eq!(
        Case {
            connected: false,
            problem: Some(FailureCode::Unreachable),
            ..Case::default()
        }
        .verdict(),
        Some(Verdict {
            tone: Tone::Plain,
            head: "Nicht alles lässt sich vergleichen",
            more: vec!["Dienst: nicht verbunden".to_owned()],
        })
    );
    assert_eq!(
        Case {
            info: Some(an_info(&json!({ "build": null }))),
            ..Case::default()
        }
        .verdict()
        .map(|verdict| verdict.more),
        Some(vec!["Dienst: nennt keinen Build".to_owned()])
    );
    // Said once why nothing can be compared with an edited tree.
    assert_eq!(
        Case {
            mine: Some(ProgramBuild {
                commit: "abc1234-dirty".to_owned(),
                ..mine()
            }),
            ..Case::default()
        }
        .verdict(),
        Some(Verdict {
            tone: Tone::Plain,
            head: "Nicht alles lässt sich vergleichen",
            more: vec!["Fenster: aus geändertem Arbeitsbaum gebaut".to_owned()],
        })
    );
    let refused = Case {
        connected: false,
        problem: Some(FailureCode::ProtocolMismatch),
        ..Case::default()
    }
    .verdict()
    .expect("a verdict");
    assert_eq!(refused.tone, Tone::Warn);
    assert_eq!(
        refused.more,
        [
            "Dienst: nicht verbunden",
            "Protokollversion: Fenster und Dienst sprechen verschiedene"
        ]
    );
    // Not while an answer is on its way.
    for case in [
        Case {
            mine: None,
            ..Case::default()
        },
        Case {
            cli: CliBuild::Asking,
            ..Case::default()
        },
        Case {
            info: None,
            ..Case::default()
        },
    ] {
        assert_eq!(case.verdict(), None);
    }
    // A driver is no build.
    assert_eq!(
        Case {
            info: Some(an_info(&json!({ "driver": { "usable": false } }))),
            ..Case::default()
        }
        .verdict()
        .map(|verdict| verdict.tone),
        Some(Tone::Good)
    );
}

#[test]
fn the_plain_text_for_a_bug_report() {
    assert_eq!(
        Case::default().report(),
        [
            "HardwareCockpit",
            "Fenster: 0.1.0, Commit abc1234 vom 11.10.2026",
            "Dienst: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster",
            "Kommandozeile: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster",
            "Protokollversion: 1 – Fenster und Dienst sprechen dieselbe",
            "Treiber PawnIO: PawnIOLib 2.0.1 – nutzbar",
            "Modul IntelMSR: PawnIO.Modules 0.2.3 – eingebettet, gegen seine im Bau hinterlegte Prüfsumme geprüft",
        ]
        .join("\n")
    );
    let digest = "ab".repeat(32);
    let mut replaced = an_info(&older_build());
    replaced = {
        let mut value = serde_json::to_value(&replaced).expect("a description");
        value["processor"]["module"] = json!({
            "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3",
            "file": r"C:\mods\IntelMSR.bin", "sha256": digest,
        });
        serde_json::from_value(value).expect("a description")
    };
    assert_eq!(
        Case {
            cli: CliBuild::Unnamed,
            schema: Some(1),
            info: Some(replaced),
            ..Case::default()
        }
        .report(),
        [
            "HardwareCockpit".to_owned(),
            "Fenster: 0.1.0, Commit abc1234 vom 11.10.2026".to_owned(),
            "Dienst: 0.1.0, Commit 3a1c9e2 vom 26.09.2026 – älter als das Fenster".to_owned(),
            "Kommandozeile: nennt keinen Build".to_owned(),
            "Protokollversion: 1 – Fenster und Dienst sprechen dieselbe".to_owned(),
            "Treiber PawnIO: PawnIOLib 2.0.1 – nutzbar".to_owned(),
            format!(
                r"Modul IntelMSR: PawnIO.Modules 0.2.3 – durch eine Datei ersetzt, C:\mods\IntelMSR.bin, SHA-256 {digest}"
            ),
            "Konfigurationsschema: 1".to_owned(),
        ]
        .join("\n")
    );
    assert_eq!(
        Case {
            connected: false,
            problem: Some(FailureCode::Unreachable),
            ..Case::default()
        }
        .report(),
        [
            "HardwareCockpit",
            "Fenster: 0.1.0, Commit abc1234 vom 11.10.2026",
            "Dienst: nicht verbunden",
            "Kommandozeile: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster",
            "Protokollversion: nicht verbunden",
            "Treiber PawnIO: nicht verbunden",
        ]
        .join("\n")
    );
    let text = Case {
        mine: Some(ProgramBuild {
            commit: "abc1234-dirty".to_owned(),
            ..mine()
        }),
        info: Some(an_info(
            &json!({ "build": null, "driver": { "usable": false } }),
        )),
        ..Case::default()
    }
    .report();
    assert_eq!(
        text.lines().skip(1).take(2).collect::<Vec<_>>(),
        [
            "Fenster: 0.1.0, Commit abc1234-dirty vom 11.10.2026 – aus geändertem Arbeitsbaum gebaut",
            "Dienst: 0.1.0 – nennt keinen Build",
        ]
    );
    assert!(text.contains("\nTreiber PawnIO: nicht erreichbar"));
    // A row whose answer is on its way is left out.
    let text = Case {
        cli: CliBuild::Asking,
        ..Case::default()
    }
    .report();
    assert!(!text.contains("Kommandozeile"));
    assert_eq!(
        text.lines().nth(1),
        Some("Fenster: 0.1.0, Commit abc1234 vom 11.10.2026")
    );
    // Nothing of the moment in it, nothing padded.
    let text = Case::default().report();
    assert_eq!(text, Case::default().report());
    for line in text.lines() {
        assert_eq!(line, line.trim());
        assert!(!line.contains("  "));
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the cases in English, one after the other"
)]
fn the_list_of_builds_in_english() {
    let en = english();
    let words: &dyn Words = &*en;
    assert_eq!(en.locale().language.code(), "en");
    let parts = |case: &Case| parts_of(&case.known(), words);
    assert_eq!(
        verdict_of(&parts(&Case::default()), words),
        Some(Verdict {
            tone: Tone::Good,
            head: "Everything fits together",
            more: vec!["Window, service and command line are the same build.".to_owned()],
        })
    );
    assert_eq!(
        verdict_of(
            &parts(&Case {
                cli: CliBuild::Unnamed,
                info: Some(an_info(&older_build())),
                ..Case::default()
            }),
            words
        ),
        Some(Verdict {
            tone: Tone::Warn,
            head: "Not everything fits together",
            more: vec![
                "Service: older than the window".to_owned(),
                "Command line: names no build".to_owned()
            ],
        })
    );
    assert_eq!(
        verdict_of(
            &parts(&Case {
                connected: false,
                ..Case::default()
            }),
            words
        ),
        Some(Verdict {
            tone: Tone::Plain,
            head: "Not everything can be compared",
            more: vec!["Service: not connected".to_owned()],
        })
    );
    assert_eq!(
        report_of(&parts(&Case::default()), words),
        [
            "HardwareCockpit",
            "Window: 0.1.0, commit abc1234 of 11/10/2026",
            "Service: 0.1.0, commit abc1234 of 11/10/2026 – the same build as the window",
            "Command line: 0.1.0, commit abc1234 of 11/10/2026 – the same build as the window",
            "Protocol version: 1 – window and service speak the same",
            "PawnIO driver: PawnIOLib 2.0.1 – usable",
            "Module IntelMSR: PawnIO.Modules 0.2.3 – embedded, checked against the checksum recorded in the build",
        ]
        .join("\n")
    );

    // What each program holds, and why a row has no figure (ADR-0137).
    let case = Case {
        held: Some(Some(MemoryHeld {
            window: Held {
                bytes: Some(7_704_576),
                missing: None,
            },
        })),
        service_held: Some(None),
        ..Case::default()
    };
    let said = parts(&case);
    let memory_of = |key: &str| row_of(&said, key).memory.clone();
    assert_eq!(memory_of("window"), figure("7.3 MiB"));
    assert_eq!(
        memory_of("service"),
        Some(Memory::Missing {
            why: "The service does not report how much memory it holds. That is so for a service older than this window, and for one whose Windows does not report the figure."
        })
    );
    assert_eq!(
        memory_of("cli"),
        Some(Memory::NoProcess {
            because: "runs only when called"
        })
    );
    assert_eq!(
        memory_of("driver"),
        Some(Memory::NoProcess {
            because: "in the kernel"
        })
    );
    assert_eq!(
        report_of(&said, words).lines().collect::<Vec<_>>(),
        [
            "HardwareCockpit",
            "Window: 0.1.0, commit abc1234 of 11/10/2026 – Memory 7.3 MiB",
            "Service: 0.1.0, commit abc1234 of 11/10/2026 – the same build as the window – Memory missing: The service does not report how much memory it holds. That is so for a service older than this window, and for one whose Windows does not report the figure.",
            "Command line: 0.1.0, commit abc1234 of 11/10/2026 – the same build as the window",
            "Protocol version: 1 – window and service speak the same",
            "PawnIO driver: PawnIOLib 2.0.1 – usable",
            "Module IntelMSR: PawnIO.Modules 0.2.3 – embedded, checked against the checksum recorded in the build",
        ]
    );

    // What does not fit and what is not there, in English as well.
    assert_eq!(
        report_of(
            &parts(&Case {
                connected: false,
                cli: CliBuild::Named(older()),
                ..Case::default()
            }),
            words
        ),
        [
            "HardwareCockpit",
            "Window: 0.1.0, commit abc1234 of 11/10/2026",
            "Service: not connected",
            "Command line: 0.1.0, commit 3a1c9e2 of 26/09/2026 – older than the window",
            "Protocol version: not connected",
            "PawnIO driver: not connected",
        ]
        .join("\n")
    );
}
