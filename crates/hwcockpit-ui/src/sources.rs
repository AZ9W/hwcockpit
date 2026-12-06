// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's own sources as the tests read them: without their test code.
//!
//! Three tests read the crate's sources for what its code may not hold - a
//! type size below the rung (`crates/hwcockpit-ui/src/look/smallest_type.rs`),
//! a bare unit K (`crates/hwcockpit-ui/src/words/cases.rs`, which reads the
//! catalogues this way as well), a unit or a language tag of its own
//! (`no_source_writes_a_unit_or_a_tag_of_its_own` in
//! `crates/hwcockpit-ui/src/words.rs`) - and leave the tests out of what they
//! read. Test code is every item behind a `#[cfg(test)]`, wherever it
//! stands: the module at a file's foot as much as an item among the drawing
//! code that only a test builds, which carries its second condition in an
//! attribute of its own (`docs/05-development/rust-guidelines.md`, "What
//! Clippy counts as a test").

use std::iter::Peekable;
use std::str::Lines;

/// `text` without the items behind a `#[cfg(test)]`, each with the
/// attributes and comments between that one and the item.
///
/// Read by lines, as `cargo fmt` lays an item out: an item whose first line
/// ends in `;`, `,` or `}` is that line. Once a line of it has opened a
/// bracket at its end, it ends on the first line at its own indent that
/// closes one - `}`, `)` or `]` with nothing opened after it on the line -,
/// whatever stands in between. Until then - `const X: &str =` - it ends
/// before the first line at its own indent or further out, but for a
/// `where` and its `{`.
///
/// A string over several lines is not read as one: where a line of it at
/// the item's indent begins with a closing bracket, the item ends there and
/// the rest of it is read as code (as in the test module of
/// `crates/hwcockpit-ui/src/bundle.rs`). So more is read than the code, never
/// less.
pub(crate) fn without_tests(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim() != "#[cfg(test)]" {
            kept.push_str(line);
            kept.push('\n');
            continue;
        }
        let indent = indent_of(line);
        skip_attributes(&mut lines, indent);
        let Some(first) = lines.next() else {
            break;
        };
        if first.trim_end().ends_with([';', ',', '}']) {
            continue;
        }
        let mut open = first.trim_end().ends_with(OPENING);
        while let Some(next) = lines.peek() {
            let rest = next.trim();
            if indent_of(next) == indent && rest.starts_with(['}', ')', ']']) {
                lines.next();
                if !rest.ends_with(OPENING) {
                    break;
                }
                open = true;
            } else if open || rest.is_empty() || indent_of(next) > indent {
                lines.next();
            } else if indent_of(next) == indent
                && (rest.starts_with('{') || rest.starts_with("where"))
            {
                open = rest.ends_with(OPENING);
                lines.next();
            } else {
                break;
            }
        }
    }
    kept
}

/// What a line ends on when it opens a bracket that a later line closes.
const OPENING: [char; 3] = ['{', '(', '['];

/// Skips the further attributes and comments before an item; an attribute
/// over several lines ends on the line at `indent` that closes it.
fn skip_attributes(lines: &mut Peekable<Lines<'_>>, indent: usize) {
    while let Some(attribute) = lines.next_if(|next| {
        let rest = next.trim_start();
        rest.starts_with("#[") || rest.starts_with("//")
    }) {
        let rest = attribute.trim();
        if rest.starts_with("#[") && !rest.ends_with(']') {
            for next in lines.by_ref() {
                if indent_of(next) == indent && next.trim_start().starts_with([')', ']']) {
                    break;
                }
            }
        }
    }
}

/// How far a line is indented, in bytes.
fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

#[test]
fn the_test_module_at_the_foot_is_left_out() {
    let text = concat!(
        "fn drawn() {}\n",
        "\n",
        "#[cfg(test)]\n",
        "mod tests {\n",
        "    #[test]\n",
        "    fn holds() {}\n",
        "}\n",
    );
    assert_eq!(without_tests(text), "fn drawn() {}\n\n");
}

#[test]
fn an_item_only_a_test_builds_is_left_out_and_the_code_after_it_read() {
    let text = concat!(
        "fn drawn() {}\n",
        "/// For the pictures.\n",
        "#[cfg(test)]\n",
        "#[cfg(feature = \"mock\")]\n",
        "pub(crate) fn pictured(\n",
        "    state: &mut State,\n",
        ") {\n",
        "    state.shown = true;\n",
        "}\n",
        "\n",
        "fn after() {}\n",
    );
    assert_eq!(
        without_tests(text),
        "fn drawn() {}\n/// For the pictures.\n\nfn after() {}\n"
    );
}

#[test]
fn a_field_a_statement_and_a_declaration_are_left_out() {
    let text = concat!(
        "#[cfg(test)]\n",
        "#[cfg(feature = \"mock\")]\n",
        "mod english;\n",
        "struct Laid {\n",
        "    height: f32,\n",
        "    #[cfg(test)]\n",
        "    #[cfg(feature = \"mock\")]\n",
        "    noted: rows::Row,\n",
        "}\n",
        "fn paint() {\n",
        "    #[cfg(test)]\n",
        "    #[cfg(feature = \"mock\")]\n",
        "    noted::with(|noted| {\n",
        "        noted.push(1);\n",
        "    });\n",
        "    drawn();\n",
        "}\n",
    );
    assert_eq!(
        without_tests(text),
        "struct Laid {\n    height: f32,\n}\nfn paint() {\n    drawn();\n}\n"
    );
}

#[test]
fn a_string_at_the_margin_does_not_end_the_test_module() {
    let text = concat!(
        "#[cfg(test)]\n",
        "mod tests {\n",
        "    #[test]\n",
        "    fn cleaned() {\n",
        "        let text = r\"the first line\n",
        "and the second, at the margin\";\n",
        "        assert!(!text.is_empty());\n",
        "    }\n",
        "}\n",
        "fn after() {}\n",
    );
    assert_eq!(without_tests(text), "fn after() {}\n");
}

#[test]
fn an_item_over_several_lines_ends_where_the_next_one_begins() {
    let text = concat!(
        "#[cfg(test)]\n",
        "#[expect(\n",
        "    dead_code,\n",
        "    reason = \"only a test reads it\"\n",
        ")]\n",
        "const MEASURED: &str =\n",
        "    \"lpc/nct6779d/control/2\";\n",
        "const KEPT: u8 = 1;\n",
        "#[cfg(test)]\n",
        "impl Setup {\n",
        "    fn at(&self) -> u8 {\n",
        "        if self.ready {\n",
        "            1\n",
        "        } else {\n",
        "            2\n",
        "        }\n",
        "    }\n",
        "}\n",
        "fn after() {}\n",
    );
    assert_eq!(without_tests(text), "const KEPT: u8 = 1;\nfn after() {}\n");
}
