// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The info page's logic: what the page
//! asks and of whom, when it asks what the window holds, what an answer and
//! a failure make of the row, how this session stands to each right, and
//! that the pipe it names is the one the service listens on. What every row
//! says is held in `parts/tests.rs`, the Windows card's rows in `facts.rs`.

use serde_json::json;

use super::link::{PIPE, PROTOCOL_DOCS, Stand, stand_of};
use super::*;
use crate::bridge::{Failure, FailureCode};
use crate::pages::info::held::Memory;
use crate::words::Speech;

/// The errands of a frame, by kind.
fn errands(requests: &mut Requests) -> Vec<Errand> {
    requests
        .take_errands()
        .into_iter()
        .map(|(errand, _)| errand)
        .collect()
}

/// Answers the clock's question with this figure for the window.
fn answer_held(page: &mut Info, bytes: Option<u64>) {
    let number = page.asks;
    let answer: Answer = match bytes {
        Some(bytes) => Ok(json!({ "bytes": bytes, "missing": null })),
        None => Err(Failure::of(FailureCode::InternalError)),
    };
    page.answered(Reply::MemoryHeld(number), &answer);
}

/// What the window's row of the list says of its memory now.
fn window_cell(page: &Info) -> Option<Memory> {
    held::window_memory(page.held(), &*Speech::default())
}

#[test]
fn it_asks_windows_twice_and_the_service_nothing() {
    let mut page = Info::default();
    let mut requests = Requests::default();
    page.follow(1_791_788_760_000, 0.0, false, &mut requests);
    assert_eq!(
        errands(&mut requests),
        [Errand::WindowBuild, Errand::CliBuild, Errand::MemoryHeld]
    );
    // No question to the service, and no address anywhere.
    assert_eq!(requests.take(), []);
    // The builds once; the memory every five seconds.
    page.answered(
        Reply::InfoBuild,
        &Ok(json!({ "version": "0.1.0", "commit": "def5678", "committed": "2026-10-11" })),
    );
    answer_held(&mut page, Some(7_704_576));
    for second in 1..5 {
        page.follow(1_791_788_760_000, f64::from(second), false, &mut requests);
        assert_eq!(errands(&mut requests), [], "at {second} s");
    }
    page.follow(1_791_788_765_000, 5.0, false, &mut requests);
    assert_eq!(errands(&mut requests), [Errand::MemoryHeld]);
    answer_held(&mut page, Some(7_704_576));
    page.follow(1_791_788_775_000, 15.0, false, &mut requests);
    assert_eq!(errands(&mut requests), [Errand::MemoryHeld]);
    assert_eq!(
        page.mine.as_ref().map(|mine| mine.commit.as_str()),
        Some("def5678")
    );
}

#[test]
fn the_newest_figure_stands_and_a_failed_question_is_a_missing_one() {
    let mut page = Info::default();
    let mut requests = Requests::default();
    page.follow(0, 0.0, false, &mut requests);
    // Nothing in the cell while the answer is on its way.
    assert_eq!(window_cell(&page), None);
    answer_held(&mut page, Some(7_704_576));
    assert_eq!(
        window_cell(&page),
        Some(Memory::Figure {
            text: "7,3 MiB".to_owned(),
        })
    );
    page.follow(0, 5.0, false, &mut requests);
    answer_held(&mut page, Some(8_536_064));
    assert_eq!(
        window_cell(&page),
        Some(Memory::Figure {
            text: "8,1 MiB".to_owned(),
        })
    );
    // A figure of five seconds ago would stand as if just read.
    page.follow(0, 10.0, false, &mut requests);
    answer_held(&mut page, None);
    assert_eq!(
        window_cell(&page),
        Some(Memory::Missing {
            why: "Windows hat die Zahl nicht herausgegeben."
        })
    );
}

#[test]
fn a_hidden_window_sits_out_its_turns_and_makes_up_one() {
    let mut page = Info::default();
    let mut requests = Requests::default();
    page.follow(0, 0.0, false, &mut requests);
    let _ = requests.take_errands();
    answer_held(&mut page, Some(1));
    page.follow(0, 5.0, true, &mut requests);
    page.follow(0, 50.0, true, &mut requests);
    assert_eq!(errands(&mut requests), []);
    page.follow(0, 51.0, false, &mut requests);
    assert_eq!(errands(&mut requests), [Errand::MemoryHeld]);
}

#[test]
fn the_page_left_asks_nothing_and_an_answer_from_before_lands_nowhere() {
    let mut page = Info::default();
    let mut requests = Requests::default();
    page.follow(0, 0.0, false, &mut requests);
    let before = page.asks;
    let _ = requests.take_errands();
    // Left: the frame does not draw it, so nothing is asked; opened anew,
    // it asks again at once.
    page.reopen();
    page.follow(0, 60.0, false, &mut requests);
    assert_eq!(
        errands(&mut requests),
        [Errand::WindowBuild, Errand::CliBuild, Errand::MemoryHeld]
    );
    page.answered(
        Reply::MemoryHeld(before),
        &Ok(json!({ "bytes": 1, "missing": null })),
    );
    assert_eq!(window_cell(&page), None);
}

#[test]
fn a_command_line_that_names_nothing_and_one_that_does_not_answer() {
    let mut page = Info::default();
    page.answered(Reply::CliBuild, &Ok(serde_json::Value::Null));
    assert_eq!(page.cli, CliBuild::Unnamed);
    let mut page = Info::default();
    page.answered(Reply::CliBuild, &Err(Failure::of(FailureCode::Timeout)));
    assert_eq!(page.cli, CliBuild::Asking);
    page.answered(
        Reply::CliBuild,
        &Ok(json!({ "version": "0.1.0", "commit": "3a1c9e2", "committed": "2026-09-26" })),
    );
    assert!(matches!(&page.cli, CliBuild::Named(cli) if cli.commit == "3a1c9e2"));
    // A window whose build does not come names none, and says nothing.
    page.answered(Reply::InfoBuild, &Err(Failure::of(FailureCode::Timeout)));
    assert_eq!(page.mine, None);
}

#[test]
fn how_this_window_stands_to_each_right() {
    let operate = [Right::Read, Right::Operate];
    assert_eq!(
        [Right::Read, Right::Operate, Right::Manage].map(|right| stand_of(right, true, &operate)),
        [Some(Stand::Held), Some(Stand::Held), Some(Stand::Request)]
    );
    assert_eq!(
        stand_of(Right::Operate, true, &[Right::Read]),
        Some(Stand::Not)
    );
    let all = [Right::Read, Right::Operate, Right::Manage];
    assert_eq!(stand_of(Right::Manage, true, &all), Some(Stand::Held));
    // Without a session no right carries a state.
    assert_eq!(stand_of(Right::Read, false, &all), None);
}

/// The card writes the pipe out because the window cannot ask for it; held
/// here against the one name the service listens on and every client
/// connects by, and against the description it hands out, so a renamed pipe
/// fails this.
#[test]
fn the_pipe_is_the_one_the_service_listens_on() {
    assert_eq!(PIPE, format!(r"\\.\pipe\{}", hwcockpit_ipc::PIPE_NAME));
    let described = include_str!("../../../../../docs/02-architecture/ipc.md");
    assert!(described.contains(PIPE));
    assert_eq!(PROTOCOL_DOCS, "docs/02-architecture/ipc.md");
}

/// The page's own paths, as the data model writes them and as they are
/// copied: unexpanded.
#[test]
fn the_paths_are_written_as_the_data_model_writes_them() {
    assert_eq!(
        places::CONFIG_FILE,
        r"%ProgramData%\HardwareCockpit\config.json"
    );
    assert_eq!(places::UI_FILE, r"%AppData%\HardwareCockpit\ui.json");
    assert_eq!(
        places::DOCS_ADDRESS,
        "https://github.com/AZ9W/hwcockpit/blob/main/docs/README.md"
    );
    assert!(places::DOCS_ADDRESS.contains(places::DOCS_SHOWN));
}
