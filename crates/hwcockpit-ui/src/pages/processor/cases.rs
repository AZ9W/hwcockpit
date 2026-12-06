// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor page's cases that ask the drawn page, on the tests'
//! window against the made-up service: the two kinds of nothing, the telemetry's mark and its
//! sentence, the strip's word where the telemetry is not read, the switches
//! of Windows' power mode handed to the temperature's field and to the
//! card's hour, the plan named for a screen reader, and the shape's switch
//! by its name.

use egui::Rect;
use egui::accesskit::Role;

use crate::mock::address::{Address, CpuWord, PowerWord, TelemetryWord};
use crate::testing::{Opening, Widget, Window};
use crate::words::Speech;
use crate::words::locale::Locale;

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// The processor's page, tall enough for the whole card.
fn a_processor_page(address: Address) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page("hardware/cpu")
        .size(1240.0, 2400.0)
        .open();
    let _ = window.answer_from_mock();
    window
}

fn meteor_lake() -> Address {
    Address {
        telemetry: TelemetryWord::Mtl,
        ..Address::PLAIN
    }
}

/// Every text painted, one after the other: a sentence wrapped over lines
/// is its lines with a space between.
fn joined(window: &Window) -> String {
    window.texts().join(" ")
}

/// The page without its processor.
fn without_processor(window: &mut Window) {
    if let Some(info) = window.model.info.as_mut() {
        info.processor = None;
    }
    window.run(2);
}

/// Where a node of this name stands among what is read.
fn at(nodes: &[Widget], name: &str) -> Option<usize> {
    nodes.iter().position(|node| node.name == name)
}

#[test]
fn says_it_is_loading_until_the_window_has_heard_anything() {
    let speech = speech();
    let mut window = a_processor_page(Address::PLAIN);
    window.model.connection = None;
    without_processor(&mut window);
    let said = joined(&window);
    assert!(said.contains(speech.loading()), "{said}");
    assert!(!said.contains(speech.no_layout_offline()));
}

#[test]
fn says_there_is_no_service_where_there_is_none() {
    let speech = speech();
    let mut window = a_processor_page(Address::PLAIN);
    window.model.connected = false;
    without_processor(&mut window);
    let said = joined(&window);
    assert!(said.contains(speech.no_layout_offline()), "{said}");
    assert!(!said.contains(speech.loading()));
}

/// "marks what rests on Intel's description alone, with the telemetry's
/// sentence": the three powers the layout marks as from tables carry the
/// mark, the sentence behind it is the telemetry's and not a driver map's,
/// and the block's heading has one explanation.
#[test]
fn marks_what_rests_on_intel_s_description_alone_with_the_telemetry_s_sentence() {
    let speech = speech();
    let mut window = a_processor_page(meteor_lake());
    for sensor in &mut window.model.sensors {
        if [
            "cpu/0/power/package-telemetry",
            "cpu/0/power/vr-ia",
            "cpu/0/power/vr-gt",
        ]
        .contains(&sensor.id.as_str())
        {
            sensor.trust = Some("from-tables".to_owned());
        }
    }
    window.run(2);
    let nodes = window.under(Role::Main, "");
    let heading = at(&nodes, &speech.telemetry_heading().to_uppercase())
        .unwrap_or_else(|| panic!("the telemetry's block"));
    let mark = speech.trust_mark(Some("from-tables"));
    let block = &nodes[heading..];
    let marked: Vec<String> = block
        .iter()
        .enumerate()
        .filter(|(_, node)| node.name == mark && node.role == Role::Button)
        .filter_map(|(index, _)| {
            block[..index]
                .iter()
                .rev()
                .find(|node| {
                    node.role == Role::Label
                        && node.name == node.name.to_uppercase()
                        && !node.name.chars().any(|c| c.is_ascii_digit())
                })
                .map(|node| node.name.clone())
        })
        .collect();
    let named: Vec<String> = ["package_power", "ia_power", "gt_power"]
        .iter()
        .map(|field| speech.telemetry_label(field).to_uppercase())
        .collect();
    assert_eq!(marked, named, "{block:#?}");
    // The heading's explanation stands once, beside it.
    assert_eq!(block[1].role, Role::Button);
    assert_ne!(block[2].role, Role::Button, "{:?}", &block[..3]);
    // The sentence behind the mark is the telemetry's: what describes the
    // mark, and what the tip opened
    // from the keyboard says.
    let tags: Vec<Widget> = window
        .find_all(Role::Button)
        .into_iter()
        .filter(|node| node.name == mark)
        .collect();
    assert_eq!(tags.len(), 3);
    for tag in &tags {
        assert_eq!(
            tag.description.as_deref(),
            Some(speech.telemetry_unproven()),
            "{tag:?}"
        );
    }
}

/// "says why it is not read, in the strip, and draws no block": the
/// telemetry's heading as an entry of the strip with the state in words,
/// and none of its rows.
#[test]
fn says_why_it_is_not_read_in_the_strip_and_draws_no_block() {
    let speech = speech();
    for (state, reason) in [
        ("unknown", None),
        ("not_walked", Some("past_window")),
        ("failed", Some("lock")),
    ] {
        let mut window = a_processor_page(meteor_lake());
        if let Some(telemetry) = window
            .model
            .info
            .as_mut()
            .and_then(|info| info.processor.as_mut())
            .and_then(|processor| processor.telemetry.as_mut())
        {
            telemetry.state = state.to_owned();
            telemetry.reason = reason.map(str::to_owned);
        }
        window.run(2);
        let nodes = window.under(Role::Main, "");
        let heading = at(&nodes, &speech.telemetry_heading().to_uppercase())
            .unwrap_or_else(|| panic!("the strip's entry, {state}"));
        let said = speech.telemetry_state(state, reason);
        let first = said.split_whitespace().next().unwrap_or_default();
        assert!(
            nodes[heading + 1..]
                .iter()
                .take(3)
                .any(|node| node.name.starts_with(first)),
            "{state}: {:?}",
            &nodes[heading..]
        );
        assert!(joined(&window).contains(&said), "{state}");
        let pch = speech.telemetry_label("pch").to_uppercase();
        assert!(at(&nodes, &pch).is_none(), "{state}");
    }
}

/// "hands the switches to the temperature's field and to the hour of the
/// card": the field's small hour says the newest switch to the second, the
/// card's chart to the minute, each in the clock its own moments are said
/// in.
#[test]
fn hands_the_switches_to_the_temperature_s_field_and_to_the_hour_of_the_card() {
    let speech = speech();
    let window = a_processor_page(Address {
        power: PowerWord::Switches,
        ..Address::PLAIN
    });
    let moments = crate::processor::power_moments_of(
        window
            .model
            .info
            .as_ref()
            .and_then(|info| info.power_plan.as_ref()),
        &*speech,
    );
    let newest = moments.last().unwrap_or_else(|| panic!("a switch"));
    #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
    let seconds = newest.at as f64 / 1000.0;
    let to_the_second = speech.chart_moment(
        &crate::charts::hourchart::clock(&*speech, seconds),
        &newest.label,
    );
    let to_the_minute = speech.chart_moment(
        &speech
            .locale()
            .moment(newest.at, crate::words::locale::Moment::ShortTime),
        &newest.label,
    );
    let nodes = window.under(Role::Main, "");
    let field = at(&nodes, &speech.kind_label("temperature").to_uppercase())
        .unwrap_or_else(|| panic!("the temperature's field"));
    let hour = nodes[field..]
        .iter()
        .find(|node| node.role == Role::Slider)
        .and_then(|slider| slider.description.clone())
        .unwrap_or_default();
    assert!(hour.contains(&to_the_second), "{hour}");
    let card = nodes
        .iter()
        .find(|node| node.role == Role::Label && node.name.starts_with(speech.chart_summary()))
        .map(|node| node.name.clone())
        .unwrap_or_default();
    assert!(card.contains(&to_the_minute), "{card}");
}

/// "shows the plan and the mode now in the head, named for a screen
/// reader": the badge read after "Energieplan von Windows:".
#[test]
fn shows_the_plan_and_the_mode_now_in_the_head_named_for_a_screen_reader() {
    let speech = speech();
    let window = a_processor_page(Address::PLAIN);
    let plan = window
        .model
        .info
        .as_ref()
        .and_then(|info| info.power_plan.as_ref())
        .unwrap_or_else(|| panic!("the made-up plan"));
    let badge =
        crate::processor::power_now_of(Some(plan), &*speech).unwrap_or_else(|| panic!("a badge"));
    let read = format!("{}: {badge}", speech.power_plan());
    assert!(
        window
            .under(Role::Main, "")
            .iter()
            .any(|node| node.name == read),
        "{read}"
    );
}

/// The switch over the groups of the cores is a group named by what it
/// chooses (`says={GROUP_SHAPE_CHOICE}`).
#[test]
fn the_shape_s_switch_is_named_by_what_it_chooses() {
    let speech = speech();
    let window = a_processor_page(Address::PLAIN);
    let groups: Vec<Widget> = window
        .under(Role::Main, "")
        .into_iter()
        .filter(|node| node.role == Role::RadioGroup)
        .collect();
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(groups[0].name, speech.group_shape_choice());
    let radios: Vec<String> = window
        .under(Role::RadioGroup, speech.group_shape_choice())
        .into_iter()
        .map(|radio| radio.name)
        .collect();
    assert_eq!(radios.len(), 2, "{radios:?}");
}

/// The groups of the cores, each a region named by its heading of the
/// fourth level, in the order the page draws them.
#[test]
fn heads_every_group_of_the_cores_and_names_its_region() {
    let speech = speech();
    let window = a_processor_page(Address::PLAIN);
    let names = [
        speech.cpu_temperature(),
        speech.cpu_clock(),
        speech.cpu_load(),
        speech.cpu_voltage(),
    ];
    let headings: Vec<(String, Option<usize>)> = window
        .under(Role::Main, "")
        .into_iter()
        .filter(|node| node.role == Role::Heading && node.level == Some(4))
        .map(|node| (node.name, node.level))
        .collect();
    assert_eq!(
        headings,
        names
            .iter()
            .map(|name| ((*name).to_owned(), Some(4)))
            .collect::<Vec<_>>()
    );
    for name in names {
        let region = window.find(Role::Region, name).rect;
        assert!(region.width() > 0.0 && region != Rect::NOTHING);
        // What it paints is told in it: its rows with their cores' names
        // and figures (a region that holds its texts, as the graphics
        // page's groups).
        let said = window
            .under(Role::Region, name)
            .into_iter()
            .map(|node| node.name.to_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        for (text, _) in window
            .painted()
            .into_iter()
            .filter(|(text, at)| region.contains_rect(*at) && !text.trim().is_empty())
        {
            let text = text.trim().to_lowercase();
            assert!(said.contains(&text), "{name}: {text:?} in {said:?}");
        }
    }
}

/// The processor's page and its chiplets on an AMD processor: each card a
/// region named by its heading and standing in `main` - the processor's, taller than
/// the window, and the chiplets' and the programs' under it, scrolled out
/// of sight at the size the window opens in.
#[test]
fn names_each_card_a_region_by_its_heading_in_sight_or_not() {
    let speech = speech();
    let mut window = Opening::default()
        .address(Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        })
        .page("hardware/cpu")
        .size(1240.0, 760.0)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    let main = window.under(Role::Main, "");
    let headed: Vec<String> = main
        .iter()
        .filter(|node| node.role == Role::Heading && node.level == Some(2))
        .map(|node| node.name.clone())
        .collect();
    assert_eq!(headed.len(), 3, "{headed:?}");
    assert_eq!(headed[1..], [speech.cpu_chiplets(), speech.busy_head()]);
    for name in &headed {
        assert!(
            main.iter()
                .any(|node| node.role == Role::Region && node.name == *name),
            "{name}"
        );
        assert!(
            window
                .under(Role::Region, name)
                .iter()
                .any(|node| node.role == Role::Heading && node.name == *name),
            "{name}"
        );
    }
    let busy = window.find(Role::Region, speech.busy_head()).rect;
    assert!(busy.min.y > 760.0, "out of sight: {busy:?}");
}

/// The pointer and the keys on an hour's drawing - a field's on the processor's
/// page, the processor card's on the overview - on the tests' window at the
/// size it opens in. A mark's label is read off what is painted, `"41,0 °C ·
/// 09:05:12"`; where it stands is asked of its box against the pointer.
mod pointed {
    use egui::accesskit::Role;
    use egui::{Key, Rect, pos2};
    use egui_kittest::kittest::Queryable;

    use crate::testing::{Opening, Widget, Window};

    /// The label of a mark: a reading in °C and its moment.
    fn label(window: &Window, within: Rect) -> Option<Rect> {
        window
            .painted()
            .into_iter()
            .find(|(text, rect)| {
                text.contains(" · ")
                    && text.contains('°')
                    && text.matches(':').count() == 2
                    && within.contains(rect.center())
            })
            .map(|(_, rect)| rect)
    }

    /// The pointer at shares of a drawing's width, on its middle line: where
    /// the label stands from the pointer at each, held inside `within`.
    fn offsets(window: &mut Window, hour: Rect, within: Rect, shares: &[f32]) -> Vec<f32> {
        let mut offs = Vec::new();
        for share in shares {
            let x = hour.min.x + share * hour.width();
            window.hover(pos2(x, hour.center().y));
            window.run(2);
            let at = label(window, within.expand(1.0))
                .unwrap_or_else(|| panic!("a label at {share}: {:?}", window.texts()));
            assert!(within.expand(1.0).contains_rect(at), "{at:?} in {within:?}");
            offs.push(at.center().x - x);
        }
        offs
    }

    /// The first chart of a temperature that is a slider, as a screen
    /// reader is told it.
    fn temperature_hour(window: &Window) -> Widget {
        window
            .find_all(Role::Slider)
            .into_iter()
            .find(|slider| {
                slider
                    .description
                    .as_deref()
                    .is_some_and(|said| said.starts_with("Temperatur"))
            })
            .unwrap_or_else(|| panic!("a temperature's hour in {:#?}", window.spoken()))
    }

    /// "The mark of a field's chart follows the
    /// pointer and its label stays inside the field": right of the pointer at
    /// the left end, under it in the middle, left of it at the right end;
    /// the big figure the reading of now throughout; gone with the pointer.
    #[test]
    fn the_mark_of_a_field_s_chart_follows_the_pointer_inside_the_field() {
        let mut window = Opening::default().page("hardware/cpu").open();
        window.answer_from_mock();
        let hour = temperature_hour(&window).rect;
        let field = Rect::from_min_max(
            pos2(hour.min.x, hour.min.y - 80.0),
            pos2(hour.max.x, hour.max.y + 30.0),
        );
        let big: Vec<String> = window.texts();
        let offs = offsets(&mut window, hour, field, &[0.02, 0.3, 0.5, 0.7, 0.98]);
        assert!(offs[0] > 10.0, "{offs:?}");
        assert!(offs[2].abs() <= 3.0, "{offs:?}");
        assert!(offs[4] < -10.0, "{offs:?}");
        // The figure of now stands as it stood.
        let figures = |texts: &[String]| -> Vec<String> {
            texts
                .iter()
                .filter(|text| text.chars().all(|c| c.is_ascii_digit() || c == ','))
                .cloned()
                .collect()
        };
        assert_eq!(figures(&window.texts())[..1], figures(&big)[..1]);
        window.hover(pos2(hour.center().x, hour.max.y + 200.0));
        window.run(2);
        assert_eq!(label(&window, field), None);
    }

    /// "Hovering the processor's hour marks a
    /// reading, with its label inside the card": no mark until the pointer
    /// comes; at the ends the label is held inside, on either side, under the
    /// pointer in the middle; gone with the pointer.
    #[test]
    fn hovering_the_processor_s_hour_on_the_overview_marks_a_reading() {
        let mut window = Opening::default().open();
        window.answer_from_mock();
        let hour = temperature_hour(&window).rect;
        assert_eq!(label(&window, hour.expand(40.0)), None);
        let card = hour.expand2(egui::vec2(24.0, 60.0));
        let offs = offsets(&mut window, hour, card, &[0.02, 0.5, 0.98]);
        assert!(offs[0] > 10.0, "{offs:?}");
        assert!(offs[1].abs() <= 3.0, "{offs:?}");
        assert!(offs[2] < -10.0, "{offs:?}");
        window.hover(pos2(hour.center().x, hour.min.y - 60.0));
        window.run(2);
        assert_eq!(label(&window, card), None);
    }

    /// "The processor's hour is read off with the
    /// arrow keys, and Escape lets go": nothing chosen at first, the newest
    /// reading at the left arrow with its label, the oldest at Home, and
    /// nothing again after Escape.
    #[test]
    fn the_processor_s_hour_is_read_off_with_the_arrow_keys_and_escape_lets_go() {
        let mut window = Opening::default().open();
        window.answer_from_mock();
        let hour = temperature_hour(&window);
        assert_eq!(hour.value.as_deref(), Some("Kein Zeitpunkt gewählt"));
        let rect = hour.rect;
        window
            .query_all_by_role(Role::Slider)
            .find(|node| (node.rect().center() - rect.center()).length() < 1.0)
            .unwrap_or_else(|| panic!("the hour's node"))
            .focus();
        window.step();
        window.key(Key::ArrowLeft);
        let newest = temperature_hour(&window).value.unwrap_or_default();
        assert!(
            newest.contains(" · ") && newest.contains('°') && newest.matches(':').count() == 2,
            "{newest}"
        );
        assert!(label(&window, rect.expand2(egui::vec2(24.0, 60.0))).is_some());
        window.key(Key::Home);
        let oldest = temperature_hour(&window);
        assert_ne!(oldest.value.as_deref(), Some(newest.as_str()));
        assert_eq!(oldest.number, Some(0.0));
        window.key(Key::Escape);
        assert_eq!(label(&window, rect.expand2(egui::vec2(24.0, 60.0))), None);
        assert_eq!(
            temperature_hour(&window).value.as_deref(),
            Some("Kein Zeitpunkt gewählt")
        );
    }
}

/// The badge of the particulars by its name, pressed.
fn open_particulars(window: &mut Window, speech: &Speech) {
    window.press(Role::Button, speech.particulars_open());
    window.run(2);
}

/// ADR-0285: the badge after the name opens the sheet of particulars - a
/// dialog of that name with the three groups, what the made-up quad-core
/// says of itself in them and its instruction sets by their names - and
/// Escape closes it again.
#[test]
fn the_badge_opens_the_sheet_of_particulars_and_escape_closes_it() {
    let speech = speech();
    let mut window = a_processor_page(Address::PLAIN);
    assert!(
        window
            .try_find(Role::Dialog, speech.particulars())
            .is_none(),
        "closed until it is pressed"
    );
    let badge = window.find(Role::Button, speech.particulars_open());
    assert_eq!(badge.expanded, Some(false));

    open_particulars(&mut window, &speech);
    let _ = window.find(Role::Dialog, speech.particulars());
    assert_eq!(
        window
            .find(Role::Button, speech.particulars_open())
            .expanded,
        Some(true)
    );
    let said = window.texts();
    for heading in [
        speech.particulars_processor(),
        speech.particulars_build(),
        speech.particulars_cache(),
        speech.particulars_instructions(),
    ] {
        assert!(
            said.contains(&heading.to_uppercase()),
            "{heading}: {said:?}"
        );
    }
    for text in [
        "LGA1155",
        "6h",
        "3Ah",
        "4 × 32 KiB · 8-fach",
        "1 × 8 MiB · 16-fach",
        "L1 Daten",
        "L1 Befehle",
        "SSE4.2",
        "AVX",
    ] {
        assert!(said.iter().any(|one| one == text), "{text}: {said:?}");
    }
    // No code name on a processor the service knows none for, and no line
    // in its place (B1).
    assert!(!said.iter().any(|one| one == speech.particulars_code_name()));

    window.key(egui::Key::Escape);
    window.run(2);
    assert!(
        window
            .try_find(Role::Dialog, speech.particulars())
            .is_none()
    );
}

/// The made-up AMD: its code name from the SMU's table, its socket, the
/// voltage under the name the strip at the foot gives it, and AMD's own
/// instruction sets.
#[test]
fn the_sheet_says_an_amd_processor_s_code_name_and_requested_voltage() {
    let speech = speech();
    let mut window = a_processor_page(Address {
        cpu: CpuWord::Amd,
        ..Address::PLAIN
    });
    open_particulars(&mut window, &speech);
    let said = window.texts();
    for text in [
        speech.particulars_code_name(),
        "Matisse",
        "AM4",
        "17h",
        "71h",
        speech.cpu_voltage_requested(),
        "SSE4A",
        "SHA",
    ] {
        assert!(said.iter().any(|one| one == text), "{text}: {said:?}");
    }
}

/// E2: the clock in the sheet is the page's own reading, not another one.
#[test]
fn the_sheet_s_clock_is_the_page_s_reading() {
    let speech = speech();
    let mut window = a_processor_page(Address::PLAIN);
    let seen = super::Seen::of(&window.model, 60, &*speech).expect("a processor");
    let key = seen
        .drawn
        .keys
        .iter()
        .find(|key| key.key == "clock")
        .expect("the clock's field");
    let held = super::particulars::held_of(&seen, &*speech);
    let build = held
        .groups
        .iter()
        .find(|group| group.heading == speech.particulars_build())
        .expect("the group");
    let clock = build.entries[0].clone();
    assert_eq!(
        clock,
        (key.label.clone(), format!("{} {}", key.figure, key.si))
    );
    open_particulars(&mut window, &speech);
    assert!(window.texts().contains(&clock.1));
}

/// A processor whose cores are ranked: how many of each rank, under the
/// cores (ADR-0050), and caches of two sizes as two entries.
#[test]
fn the_sheet_counts_the_cores_of_each_rank() {
    let speech = speech();
    let window = a_processor_page(Address {
        cpu: CpuWord::I9,
        ..Address::PLAIN
    });
    let seen = super::Seen::of(&window.model, 60, &*speech).expect("a processor");
    let held = super::particulars::held_of(&seen, &*speech);
    let build = &held.groups[1].entries;
    let value = |name: &str| {
        build
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(value(speech.cpu_cores()), Some("16"));
    assert_eq!(
        value(&format!("– {}", speech.core_class_fast())),
        Some("8"),
        "{build:?}"
    );
    assert_eq!(
        value(&format!("– {}", speech.core_class_thrifty())),
        Some("8"),
        "{build:?}"
    );
    assert_eq!(value(speech.particulars_threads()), Some("24"));
    let caches = &held.groups[2].entries;
    let first: Vec<&str> = caches
        .iter()
        .filter(|(name, _)| *name == speech.particulars_cache_name(1, "data"))
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(first, ["8 × 32 KiB · 8-fach", "8 × 48 KiB · 12-fach"]);
}

/// A service from before the particulars: the sheet holds what it has
/// always been told - family, model, the readings, the cores - and neither
/// the caches' group nor the instruction sets.
#[test]
fn an_older_service_s_sheet_holds_what_it_was_told() {
    let speech = speech();
    let mut window = a_processor_page(Address::PLAIN);
    if let Some(processor) = window
        .model
        .info
        .as_mut()
        .and_then(|info| info.processor.as_mut())
    {
        processor.particulars = None;
    }
    window.run(2);
    let seen = super::Seen::of(&window.model, 60, &*speech).expect("a processor");
    let held = super::particulars::held_of(&seen, &*speech);
    let headings: Vec<&str> = held
        .groups
        .iter()
        .map(|group| group.heading.as_str())
        .collect();
    assert_eq!(
        headings,
        [speech.particulars_processor(), speech.particulars_build()]
    );
    assert_eq!(held.sets, [] as [String; 0]);
    let processor = &held.groups[0].entries;
    assert!(processor.contains(&(speech.particulars_family().to_owned(), "6h".to_owned())));
    assert!(
        !processor
            .iter()
            .any(|(name, _)| name == speech.particulars_stepping())
    );
    open_particulars(&mut window, &speech);
    let said = window.texts();
    assert!(!said.contains(&speech.particulars_cache().to_uppercase()));
    assert!(!said.contains(&speech.particulars_instructions().to_uppercase()));
}

/// In a window too narrow for the groups side by side they stand under
/// each other, inside the window.
#[test]
fn in_a_narrow_window_the_groups_stand_under_each_other() {
    let speech = speech();
    let mut window = Opening::default()
        .page("hardware/cpu")
        .size(520.0, 1400.0)
        .open();
    let _ = window.answer_from_mock();
    open_particulars(&mut window, &speech);
    let sheet = window.find(Role::Dialog, speech.particulars());
    assert!(
        sheet.rect.min.x >= 0.0 && sheet.rect.max.x <= 520.0,
        "{sheet:?}"
    );
    let painted = window.painted();
    let top_of = |text: &str| {
        painted
            .iter()
            .find(|(held, _)| held == text)
            .map_or_else(|| panic!("{text} is painted"), |(_, rect)| rect.min.y)
    };
    assert!(
        top_of(&speech.particulars_build().to_uppercase())
            > top_of(&speech.particulars_processor().to_uppercase()) + 20.0
    );
}

/// The head counts the cores on AMD as well, where no temperature per core
/// is read: the badge stands in the head's line, beside the name (decided
/// on 2026-11-28).
#[test]
fn the_head_counts_an_amd_processor_s_cores() {
    let speech = speech();
    let window = a_processor_page(Address {
        cpu: CpuWord::Amd,
        ..Address::PLAIN
    });
    let cpu = window
        .model
        .info
        .as_ref()
        .and_then(|info| info.processor.clone())
        .expect("a processor");
    assert_eq!(cpu.cores, [] as [String; 0], "none per core on AMD");
    let painted = window.painted();
    let name = painted
        .iter()
        .find(|(text, _)| *text == cpu.brand)
        .map(|(_, rect)| *rect)
        .expect("the processor's name");
    let badge = speech.core_count(cpu.loads.len());
    assert!(
        painted.iter().any(|(text, rect)| *text == badge
            && rect.min.x > name.max.x
            && (rect.center().y - name.center().y).abs() < 8.0),
        "{badge} beside {name:?}"
    );
}

/// "the chart's span is chosen at its label with the keys, and its heading
/// says it" (ADR-0293): Escape closes the list and leaves the keyboard on
/// the label; Down opens it on the span drawn, Up goes to the quarter of an
/// hour, Enter chooses it - the heading, the label and what is kept follow.
#[test]
fn the_chart_s_span_is_chosen_at_its_label_with_the_keys_and_its_heading_says_it() {
    use egui::Key;

    let speech = speech();
    let mut window = a_processor_page(Address::PLAIN);
    let hour = speech.span_of(speech.processor(), 60);
    assert_eq!(window.find(Role::Button, &hour).expanded, Some(false));
    assert!(window.texts().contains(&"LETZTE STUNDE".to_owned()));

    window.press(Role::Button, &hour);
    assert_eq!(window.find_all(Role::MenuItemRadio).len(), 4);
    window.key(Key::Escape);
    assert_eq!(window.find_all(Role::MenuItemRadio).len(), 0);
    assert!(
        window.find(Role::Button, &hour).focused,
        "the keyboard stays on the label"
    );

    window.key(Key::ArrowDown);
    window.key(Key::ArrowUp);
    window.key(Key::Enter);
    window.run(2);

    let quarter = speech.span_of(speech.processor(), 15);
    assert!(window.try_find(Role::Button, &quarter).is_some());
    assert!(window.texts().contains(&"LETZTE 15 MINUTEN".to_owned()));
    assert_eq!(window.state.spans.chosen("processor/history"), 15);
}
