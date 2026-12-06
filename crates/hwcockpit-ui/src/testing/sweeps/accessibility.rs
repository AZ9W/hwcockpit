// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The accessibility rules, as a sweep over the tree the tests' window gives
//! a screen reader: every page the side bar leads to and seven states that
//! bring their own words - the battery in the overview's band among them
//! (ADR-0276) -, in both themes, and besides them the bar, the
//! strip open, the zoom said, its field open and its settings row, the start
//! screen standing, the connection panel and the question before the service
//! is stopped, the service's page in eleven states, the rule's card in
//! three, the graphics in a processor with its line closed and open, a
//! wireless connection, the info page in six states and the curve editor
//! on an empty profile.
//!
//! It asks the AccessKit tree UI Automation is handed ([`Window::tree`]),
//! node by node with its role, its name as AccessKit's consumer works it out
//! (what it is labelled by and a button's words included), its states and
//! its relations. Each state is opened once, made ready by the presses a
//! person would make, and swept in the dark theme and then, the same window,
//! in the light one: the tree does not change with the theme, and the sweep
//! holds that too.
//!
//! # The rules
//!
//! Each rule of a common accessibility audit, by its usual identifier, and
//! what stands for it - [`RULES`] lists them with the check that holds
//! each, or why none can:
//!
//! - **Names**: every node of a role that asks a name - a button, a link,
//!   a field, a list to choose from, a check box, a radio, a switch, an
//!   option, a tab, a slider, a menu's entry, a tree's item, a tip, a
//!   dialog, a heading, a column's head, a picture, a region - has one, and
//!   so does any other node that takes a press or the keyboard; no name
//!   begins or ends with white space.
//! - **Hidden**: nothing that takes the keyboard is hidden, nor under
//!   something hidden; the root is not hidden.
//! - **States and values**: a slider says where it stands, a heading its
//!   level, a check box, a radio and a switch whether they are on; a spin
//!   button, a combo box and a progress bar say their value; a state stands
//!   only on a role that has it (WAI-ARIA 1.2's tables of whether a role is
//!   checked, selected, has a level, a value, is expanded or opens a popup),
//!   and no name on a role that may not have one; a number lies within its
//!   range; every node a relation names - labelled by, described by,
//!   controls, details, flows to, the active descendant - is in the tree; a
//!   description says something.
//! - **What holds what**: a list's items are in a list and a list holds
//!   items; an option is in a list box, a tab in a tab list, an entry in a
//!   menu, a tree's item in a tree, a row in a table or grid, a cell in a row,
//!   and each of those holds what it must; a term and its definition are in
//!   a definition list.
//! - **Headings**: in the page and in each dialog, no heading more than one
//!   level below the one before it; exactly one heading of level 1 outside
//!   the dialogs.
//! - **Landmarks**: one `main`, at most one banner and one content info,
//!   none of them inside another landmark; no two landmarks of one role with
//!   one name; everything read stands in a landmark, a dialog or a live
//!   region, but for a skip link (a link into the page itself).
//! - **Nesting**: nothing that takes the keyboard inside a button, a check
//!   box, a radio, a switch, an option, a tab, a slider or a progress bar.
//! - **Live regions**: no two live regions say the same at once, and none
//!   stands inside another.
//! - **Alike**: no two controls of one role side by side - in one parent -
//!   with one name and nothing that tells them apart.
//! - **The window**: it has a title, and its root names the language it
//!   speaks, one the window knows.
//!
//! # What is known and left
//!
//! What the sweep finds and is left to fix stands in [`KNOWN`], each entry
//! with the cases it is found in and its reason - none at present; what is
//! named alike on purpose in [`ALIKE`]; what is apart on purpose in
//! [`APART`]. A finding no entry excuses fails its case, and so does an
//! entry its case no longer needs: a fix deletes its entry.

use std::collections::{HashMap, HashSet};

use egui::accesskit::{Action, HasPopup, Live, NodeId, Role};
use egui::{Key, Rect, pos2};
use egui_kittest::kittest::{AccessKitNode, State as Tree};

use crate::mock::address::{
    Address, Boot, CliWord, GraphicsWord, RightsWord, Scenario, ServiceWord, StartWord, StopWord,
    WifiWord,
};
use crate::shell::route::Page;
use crate::testing::{Opening, Window};

/// Every rule of the audit, by its usual identifier: the check of
/// [`findings_in`] that holds it, or why the tree cannot express it.
const RULES: &[(&str, &str)] = &[
    ("accesskeys", "none: the window sets no access keys"),
    ("area-alt", "none: there are no image maps"),
    ("aria-allowed-attr", "checked"),
    (
        "aria-allowed-role",
        "none: a node is a role, there is no element under it",
    ),
    ("aria-braille-equivalent", "none: no braille label is set"),
    ("aria-command-name", "checked"),
    (
        "aria-conditional-attr",
        "held by aria-allowed-attr's tables",
    ),
    (
        "aria-deprecated-role",
        "none: AccessKit's roles are a closed list",
    ),
    ("aria-dialog-name", "checked"),
    ("aria-hidden-body", "checked"),
    ("aria-hidden-focus", "checked"),
    ("aria-input-field-name", "checked"),
    ("aria-meter-name", "checked"),
    ("aria-progressbar-name", "checked"),
    ("aria-prohibited-attr", "checked"),
    ("aria-required-attr", "checked"),
    ("aria-required-children", "checked"),
    ("aria-required-parent", "checked"),
    (
        "aria-roles",
        "none: a role is a value of AccessKit's enum, never misspelt",
    ),
    ("aria-tab-name", "checked"),
    ("aria-text", "none: no role of text"),
    ("aria-toggle-field-name", "checked"),
    ("aria-tooltip-name", "checked"),
    ("aria-treeitem-name", "checked"),
    ("aria-valid-attr-value", "checked"),
    ("aria-valid-attr", "none: the properties are typed fields"),
    ("autocomplete-valid", "none: no field carries autocomplete"),
    (
        "avoid-inline-spacing",
        "none: text spacing is not set per node",
    ),
    ("blink", "none: a document's element"),
    ("button-name", "checked"),
    (
        "bypass",
        "held by landmark-one-main: `main` is the way past the bar",
    ),
    (
        "color-contrast",
        "held by `look/contrast.rs`, the contrast probes and `legibility.rs`",
    ),
    ("definition-list", "checked"),
    ("dlitem", "checked"),
    ("document-title", "checked"),
    (
        "duplicate-id-aria",
        "held by AccessKit's consumer, which refuses a node twice",
    ),
    ("empty-heading", "checked"),
    ("empty-table-header", "checked"),
    (
        "form-field-multiple-labels",
        "none: a name, not label elements",
    ),
    ("frame-focusable-content", "none: there are no frames"),
    ("frame-tested", "none: there are no frames"),
    ("frame-title-unique", "none: there are no frames"),
    ("frame-title", "none: there are no frames"),
    ("heading-order", "checked"),
    ("html-has-lang", "checked"),
    ("html-lang-valid", "checked"),
    ("html-xml-lang-mismatch", "none: there is no xml:lang"),
    ("image-alt", "checked, as role-img-alt"),
    ("image-redundant-alt", "none: no picture is named"),
    ("input-button-name", "checked, as button-name"),
    ("input-image-alt", "checked, as role-img-alt"),
    ("label", "checked, as aria-input-field-name"),
    ("label-title-only", "none: there are no title attributes"),
    ("landmark-banner-is-top-level", "checked"),
    ("landmark-contentinfo-is-top-level", "checked"),
    ("landmark-main-is-top-level", "checked"),
    ("landmark-no-duplicate-banner", "checked"),
    ("landmark-no-duplicate-contentinfo", "checked"),
    ("landmark-no-duplicate-main", "checked"),
    ("landmark-one-main", "checked"),
    ("landmark-unique", "checked"),
    (
        "link-in-text-block",
        "held by the contrast probes: a colour's rule",
    ),
    ("link-name", "checked"),
    ("list", "checked"),
    ("listitem", "checked"),
    ("marquee", "none: a document's element"),
    ("meta-refresh", "none: a document's element"),
    ("meta-viewport", "none: a document's element"),
    ("meta-viewport-large", "none: a document's element"),
    ("nested-interactive", "checked"),
    ("no-autoplay-audio", "none: there is no audio"),
    ("object-alt", "none: there are no objects"),
    ("page-has-heading-one", "checked"),
    (
        "presentation-role-conflict",
        "none: no role of presentation",
    ),
    ("region", "checked"),
    ("role-img-alt", "checked"),
    ("scope-attr-valid", "none: a table's attribute"),
    (
        "scrollable-region-focusable",
        "held by the focus tests: Tab and scrolling, not the tree",
    ),
    ("select-name", "checked, as aria-input-field-name"),
    ("server-side-image-map", "none: there are no image maps"),
    (
        "skip-link",
        "held by `shell/focus.rs`: the skip link lands on `main`",
    ),
    ("summary-name", "none: there is no disclosure element"),
    ("svg-img-alt", "checked, as role-img-alt"),
    ("tabindex", "none: Tab walks `Focus`'s stops in their order"),
    (
        "table-duplicate-name",
        "none: a table's caption and summary",
    ),
    ("td-headers-attr", "none: a table's attribute"),
    ("th-has-data-cells", "checked"),
    ("valid-lang", "checked, as html-lang-valid"),
    ("video-caption", "none: there is no video"),
];

/// The sweep's own checks, beyond the audit's: a name that begins or ends with
/// white space, a node that takes a press and has no name and no role that
/// asks one, a region without a name, a field, a list to choose from or a
/// progress bar with no value, a description that says nothing, a live
/// region inside another or two saying the same, and two controls alike
/// side by side.
const OWN: &[&str] = &[
    "name-trimmed",
    "focusable-name",
    "region-name",
    "value",
    "described-empty",
    "live-nested",
    "live-doubled",
    "identical-names",
];

/// Two controls alike: the parent they stand in, their role, their name and
/// their description.
type Alike<'a> = (Option<usize>, Role, &'a str, Option<&'a str>);

/// One node as the sweep reads it.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a node's states, each a property of its own"
)]
struct Seen {
    role: Role,
    /// Its name as AccessKit's consumer works it out - its label, what it is
    /// labelled by, a button's words -, or a text's words.
    name: String,
    /// The label set on the node itself, as it was set.
    own_label: Option<String>,
    description: Option<String>,
    value: Option<String>,
    numeric: Option<f64>,
    range: (Option<f64>, Option<f64>),
    /// An empty field's placeholder is set.
    placeholder: bool,
    toggled: bool,
    expanded: bool,
    selected: bool,
    level: Option<usize>,
    popup: Option<HasPopup>,
    live: bool,
    /// It takes a press or the keyboard.
    acts: bool,
    /// It takes the keyboard.
    focusable: bool,
    /// Refused.
    disabled: bool,
    /// Marked invalid: a field holding an entry it refuses.
    invalid: bool,
    /// A link into the page itself (a URL that starts with `#`): a skip link,
    /// which may stand outside every landmark.
    skip: bool,
    /// It or something it stands in is hidden.
    hidden: bool,
    /// What it stands in, nearest first: every ancestor that is not one of
    /// egui's own containers, the root left out.
    ancestors: Vec<usize>,
    /// The relations it names that point at no node of the tree.
    dangling: Vec<&'static str>,
}

impl Seen {
    fn parent(&self) -> Option<usize> {
        self.ancestors.first().copied()
    }
}

/// Every node of a tree, depth first in the order they are read, hidden ones
/// too; and the root's language.
fn read_tree(tree: &Tree) -> (Vec<Seen>, Option<String>) {
    fn walk(
        node: &AccessKitNode<'_>,
        hidden: bool,
        ancestors: &[usize],
        ids: &HashSet<NodeId>,
        into: &mut Vec<Seen>,
    ) {
        for child in node.children() {
            let data = child.data();
            let hidden = hidden || child.is_hidden();
            let mut dangling = Vec::new();
            let relations: [(&'static str, &[NodeId]); 5] = [
                ("labelled by", data.labelled_by()),
                ("described by", data.described_by()),
                ("controls", data.controls()),
                ("details", data.details()),
                ("flows to", data.flow_to()),
            ];
            for (relation, targets) in relations {
                if targets.iter().any(|target| !ids.contains(target)) {
                    dangling.push(relation);
                }
            }
            if data
                .active_descendant()
                .is_some_and(|target| !ids.contains(&target))
            {
                dangling.push("active descendant");
            }
            let name = if child.role() == Role::Label {
                child.value().or_else(|| child.label())
            } else {
                child.label()
            };
            let focusable = data.supports_action(Action::Focus);
            let at = into.len();
            into.push(Seen {
                role: child.role(),
                name: name.unwrap_or_default(),
                own_label: data.label().map(str::to_owned),
                description: child.description(),
                value: child.value(),
                numeric: data.numeric_value(),
                range: (data.min_numeric_value(), data.max_numeric_value()),
                placeholder: data
                    .placeholder()
                    .is_some_and(|said| !said.trim().is_empty()),
                toggled: data.toggled().is_some(),
                expanded: data.is_expanded().is_some(),
                selected: data.is_selected().is_some(),
                level: data.level(),
                popup: data.has_popup(),
                live: matches!(data.live(), Some(Live::Polite | Live::Assertive))
                    || matches!(child.role(), Role::Status | Role::Alert),
                acts: focusable || data.supports_action(Action::Click),
                focusable,
                disabled: child.is_disabled(),
                invalid: data.invalid().is_some(),
                skip: child.role() == Role::Link
                    && data.url().is_some_and(|url| url.starts_with('#')),
                hidden,
                ancestors: ancestors.to_vec(),
                dangling,
            });
            let inner: Vec<usize> = if child.role() == Role::GenericContainer {
                ancestors.to_vec()
            } else {
                std::iter::once(at)
                    .chain(ancestors.iter().copied())
                    .collect()
            };
            walk(&child, hidden, &inner, ids, into);
        }
    }
    fn ids_of(node: &AccessKitNode<'_>, into: &mut HashSet<NodeId>) {
        into.insert(node.locate().0);
        for child in node.children() {
            ids_of(&child, into);
        }
    }
    let root = tree.root();
    let mut ids = HashSet::new();
    ids_of(&root, &mut ids);
    let mut all = Vec::new();
    walk(&root, root.is_hidden(), &[], &ids, &mut all);
    let language = root.data().language().map(str::to_owned);
    (all, language)
}

/// What the sweep found: the rule, and the node's role and name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Finding {
    rule: &'static str,
    role: String,
    name: String,
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} @ {} {:?}", self.rule, self.role, self.name)
    }
}

fn found(rule: &'static str, seen: &Seen) -> Finding {
    Finding {
        rule,
        role: format!("{:?}", seen.role),
        name: seen.name.clone(),
    }
}

/// The landmarks' roles (`landmark` in WAI-ARIA 1.2): a form and a region only
/// where they are named.
const LANDMARKS: [Role; 8] = [
    Role::Banner,
    Role::Complementary,
    Role::ContentInfo,
    Role::Form,
    Role::Main,
    Role::Navigation,
    Role::Region,
    Role::Search,
];

fn is_landmark(seen: &Seen) -> bool {
    LANDMARKS.contains(&seen.role)
        && (!matches!(seen.role, Role::Form | Role::Region) || !seen.name.trim().is_empty())
}

fn is_dialog(role: Role) -> bool {
    matches!(role, Role::Dialog | Role::AlertDialog)
}

/// The rule that asks a name of a node of this role, if one does.
fn naming_rule(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::Button | Role::DefaultButton => "button-name",
        Role::Link => "link-name",
        Role::MenuItem => "aria-command-name",
        Role::ComboBox
        | Role::EditableComboBox
        | Role::ListBox
        | Role::SearchInput
        | Role::TextInput
        | Role::MultilineTextInput
        | Role::Slider
        | Role::SpinButton => "aria-input-field-name",
        Role::CheckBox
        | Role::RadioButton
        | Role::Switch
        | Role::ListBoxOption
        | Role::MenuItemCheckBox
        | Role::MenuItemRadio => "aria-toggle-field-name",
        Role::Tab => "aria-tab-name",
        Role::TreeItem => "aria-treeitem-name",
        Role::Tooltip => "aria-tooltip-name",
        Role::ProgressIndicator => "aria-progressbar-name",
        Role::Meter => "aria-meter-name",
        Role::Dialog | Role::AlertDialog => "aria-dialog-name",
        Role::Heading => "empty-heading",
        Role::ColumnHeader | Role::RowHeader => "empty-table-header",
        Role::Image => "role-img-alt",
        _ => return None,
    })
}

/// The roles that may say whether they are checked or pressed.
const TOGGLES: [Role; 8] = [
    Role::CheckBox,
    Role::RadioButton,
    Role::Switch,
    Role::MenuItemCheckBox,
    Role::MenuItemRadio,
    Role::Button,
    Role::ListBoxOption,
    Role::TreeItem,
];

/// The roles that may say whether they are selected.
const SELECTS: [Role; 8] = [
    Role::Tab,
    Role::ListBoxOption,
    Role::Row,
    Role::TreeItem,
    Role::Cell,
    Role::GridCell,
    Role::ColumnHeader,
    Role::RowHeader,
];

/// The roles that may have a level.
const LEVELS: [Role; 4] = [Role::Heading, Role::ListItem, Role::Row, Role::TreeItem];

/// The roles that may have a value and its range.
const NUMBERS: [Role; 6] = [
    Role::Slider,
    Role::SpinButton,
    Role::ProgressIndicator,
    Role::ScrollBar,
    Role::Splitter,
    Role::Meter,
];

/// The roles that may say whether they are expanded.
const EXPANDS: [Role; 16] = [
    Role::Application,
    Role::Button,
    Role::CheckBox,
    Role::ComboBox,
    Role::EditableComboBox,
    Role::GridCell,
    Role::Link,
    Role::ListBox,
    Role::MenuItem,
    Role::MenuItemCheckBox,
    Role::MenuItemRadio,
    Role::Row,
    Role::RowHeader,
    Role::ColumnHeader,
    Role::Tab,
    Role::TreeItem,
];

/// The roles that may say that they open a popup.
const POPUPS: [Role; 12] = [
    Role::Application,
    Role::Button,
    Role::ComboBox,
    Role::EditableComboBox,
    Role::GridCell,
    Role::Link,
    Role::MenuItem,
    Role::Slider,
    Role::Tab,
    Role::TextInput,
    Role::SearchInput,
    Role::TreeItem,
];

/// The roles a name is prohibited on (`aria-prohibited-attr`).
const NAMELESS: [Role; 6] = [
    Role::GenericContainer,
    Role::Paragraph,
    Role::Caption,
    Role::Code,
    Role::Emphasis,
    Role::Strong,
];

/// The roles whose children are presentational, which nothing that takes
/// the keyboard may stand in (`nested-interactive`).
const PRESENTATIONAL: [Role; 13] = [
    Role::Button,
    Role::CheckBox,
    Role::Image,
    Role::Meter,
    Role::MenuItemCheckBox,
    Role::MenuItemRadio,
    Role::ListBoxOption,
    Role::ProgressIndicator,
    Role::RadioButton,
    Role::ScrollBar,
    Role::Slider,
    Role::Switch,
    Role::Tab,
];

/// What a role must stand in (`aria-required-parent`, `listitem`,
/// `dlitem`), if anything.
fn required_parent(role: Role) -> Option<(&'static str, &'static [Role])> {
    Some(match role {
        Role::ListItem => ("listitem", &[Role::List]),
        Role::ListBoxOption => ("aria-required-parent", &[Role::ListBox, Role::Group]),
        Role::Tab => ("aria-required-parent", &[Role::TabList]),
        Role::TreeItem => ("aria-required-parent", &[Role::Tree, Role::Group]),
        Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio => (
            "aria-required-parent",
            &[Role::Menu, Role::MenuBar, Role::Group],
        ),
        Role::Row => (
            "aria-required-parent",
            &[Role::Table, Role::Grid, Role::TreeGrid, Role::RowGroup],
        ),
        Role::Cell | Role::GridCell | Role::ColumnHeader | Role::RowHeader => {
            ("aria-required-parent", &[Role::Row])
        }
        Role::Term | Role::Definition => ("dlitem", &[Role::DescriptionList]),
        _ => return None,
    })
}

/// What a role must hold, and only that (`aria-required-children`,
/// `list`), if anything.
fn required_children(role: Role) -> Option<(&'static str, &'static [Role])> {
    Some(match role {
        Role::List => ("list", &[Role::ListItem]),
        Role::ListBox => (
            "aria-required-children",
            &[Role::ListBoxOption, Role::Group],
        ),
        Role::TabList => ("aria-required-children", &[Role::Tab]),
        Role::Menu | Role::MenuBar => (
            "aria-required-children",
            &[
                Role::MenuItem,
                Role::MenuItemCheckBox,
                Role::MenuItemRadio,
                Role::Group,
                Role::Splitter,
            ],
        ),
        Role::Tree => ("aria-required-children", &[Role::TreeItem, Role::Group]),
        Role::Table | Role::Grid | Role::TreeGrid => (
            "aria-required-children",
            &[Role::Row, Role::RowGroup, Role::Caption],
        ),
        Role::Row => (
            "aria-required-children",
            &[
                Role::Cell,
                Role::GridCell,
                Role::ColumnHeader,
                Role::RowHeader,
            ],
        ),
        Role::DescriptionList => ("definition-list", &[Role::Term, Role::Definition]),
        _ => return None,
    })
}

/// Whether a language tag is one the window speaks, well formed
/// (`html-lang-valid`, `valid-lang`).
fn spoken_language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    matches!(primary, "de" | "en")
        && parts.all(|part| {
            (2..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric())
        })
}

/// Everything the sweep finds in the window as it was last drawn, sorted.
fn findings(window: &Window) -> Vec<Finding> {
    findings_in(window.tree(), &window.state.window_title)
}

/// The same of a tree, and the title of the window it stands for.
#[expect(
    clippy::too_many_lines,
    reason = "one pass per rule, each a few lines, in the order of the module's head"
)]
fn findings_in(tree: &Tree, title: &str) -> Vec<Finding> {
    let (nodes, language) = read_tree(tree);
    let mut out = Vec::new();
    let shown: Vec<usize> = (0..nodes.len()).filter(|at| !nodes[*at].hidden).collect();
    let in_dialog = |seen: &Seen| seen.ancestors.iter().any(|at| is_dialog(nodes[*at].role));

    // The window: its title and its language.
    if title.trim().is_empty() {
        out.push(Finding {
            rule: "document-title",
            role: "Window".to_owned(),
            name: String::new(),
        });
    }
    match language.as_deref() {
        None | Some("") => out.push(Finding {
            rule: "html-has-lang",
            role: "Window".to_owned(),
            name: String::new(),
        }),
        Some(tag) if !spoken_language(tag) => out.push(Finding {
            rule: "html-lang-valid",
            role: "Window".to_owned(),
            name: tag.to_owned(),
        }),
        Some(_) => {}
    }
    if tree.root().is_hidden() {
        out.push(Finding {
            rule: "aria-hidden-body",
            role: "Window".to_owned(),
            name: String::new(),
        });
    }

    for seen in &nodes {
        // Hidden and still taking the keyboard.
        if seen.hidden {
            if seen.focusable {
                out.push(found("aria-hidden-focus", seen));
            }
            continue;
        }
        // Names.
        let unnamed = seen.name.trim().is_empty();
        if let Some(rule) = naming_rule(seen.role) {
            if unnamed {
                out.push(found(rule, seen));
            }
        } else if seen.acts && unnamed && !matches!(seen.role, Role::Label | Role::Row) {
            out.push(found("focusable-name", seen));
        }
        if seen.role == Role::Region && unnamed {
            out.push(found("region-name", seen));
        }
        if let Some(label) = &seen.own_label
            && label.trim() != label
        {
            out.push(found("name-trimmed", seen));
        }
        // States and values.
        let required = match seen.role {
            Role::Slider | Role::ScrollBar => seen.numeric.is_none(),
            Role::Heading => seen.level.is_none(),
            Role::CheckBox
            | Role::RadioButton
            | Role::Switch
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio => !seen.toggled,
            _ => false,
        };
        if required {
            out.push(found("aria-required-attr", seen));
        }
        // A field left empty says what it wants instead, its placeholder; a
        // refused one may hold nothing at all.
        let valueless = match seen.role {
            Role::SpinButton | Role::ComboBox | Role::EditableComboBox => {
                seen.numeric.is_none()
                    && seen.value.as_deref().is_none_or(str::is_empty)
                    && !seen.placeholder
                    && !seen.disabled
            }
            Role::ProgressIndicator | Role::Meter => seen.numeric.is_none(),
            _ => false,
        };
        if valueless {
            out.push(found("value", seen));
        }
        let misplaced = (seen.toggled && !TOGGLES.contains(&seen.role))
            || (seen.selected && !SELECTS.contains(&seen.role))
            || (seen.level.is_some() && !LEVELS.contains(&seen.role))
            || ((seen.numeric.is_some() || seen.range.0.is_some() || seen.range.1.is_some())
                && !NUMBERS.contains(&seen.role))
            || (seen.expanded && !EXPANDS.contains(&seen.role))
            || (seen.popup.is_some() && !POPUPS.contains(&seen.role));
        if misplaced {
            out.push(found("aria-allowed-attr", seen));
        }
        if NAMELESS.contains(&seen.role) && seen.own_label.is_some() {
            out.push(found("aria-prohibited-attr", seen));
        }
        // A field marked invalid holds what was typed into it, outside its
        // range or not, as a number input's value does.
        let out_of_range = match (seen.numeric, seen.range) {
            (Some(_), _) if seen.invalid => false,
            (Some(now), (Some(least), Some(most))) => {
                least > most || now < least - 1e-9 || now > most + 1e-9
            }
            _ => false,
        } || seen.level == Some(0);
        if out_of_range || !seen.dangling.is_empty() {
            out.push(found("aria-valid-attr-value", seen));
        }
        if seen
            .description
            .as_deref()
            .is_some_and(|said| said.trim().is_empty())
        {
            out.push(found("described-empty", seen));
        }
        // What holds what.
        if let Some((rule, parents)) = required_parent(seen.role)
            && seen
                .parent()
                .is_none_or(|at| !parents.contains(&nodes[at].role))
        {
            out.push(found(rule, seen));
        }
        // Nesting.
        if seen.focusable
            && seen
                .ancestors
                .iter()
                .any(|at| PRESENTATIONAL.contains(&nodes[*at].role))
        {
            out.push(found("nested-interactive", seen));
        }
        // Live regions inside live regions.
        if seen.live && seen.ancestors.iter().any(|at| nodes[*at].live) {
            out.push(found("live-nested", seen));
        }
        // Everything read in a landmark, a dialog or a live region - but a
        // skip link, which stands before them.
        let content = ((seen.role == Role::Label && !unnamed) || seen.acts) && !seen.skip;
        let held = seen.live
            || is_dialog(seen.role)
            || seen.ancestors.iter().any(|at| {
                let holder = &nodes[*at];
                is_landmark(holder) || is_dialog(holder.role) || holder.live
            });
        if content && !held {
            out.push(found("region", seen));
        }
    }

    // What a role holds.
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for at in &shown {
        if let Some(parent) = nodes[*at].parent() {
            children.entry(parent).or_default().push(*at);
        }
    }
    for at in &shown {
        let seen = &nodes[*at];
        if let Some((rule, allowed)) = required_children(seen.role) {
            let held = children.get(at).cloned().unwrap_or_default();
            if held.is_empty()
                || held
                    .iter()
                    .any(|child| !allowed.contains(&nodes[*child].role))
            {
                out.push(found(rule, seen));
            }
        }
        if seen.role == Role::ColumnHeader {
            let table = seen.ancestors.iter().find(|ancestor| {
                matches!(
                    nodes[**ancestor].role,
                    Role::Table | Role::Grid | Role::TreeGrid
                )
            });
            let has_cells = table.is_some_and(|table| {
                shown.iter().any(|cell| {
                    matches!(nodes[*cell].role, Role::Cell | Role::GridCell)
                        && nodes[*cell].ancestors.contains(table)
                })
            });
            if !has_cells {
                out.push(found("th-has-data-cells", seen));
            }
        }
    }

    // Headings: in order in the page and in each dialog, one of level 1 in
    // the page.
    let mut last: HashMap<Option<usize>, usize> = HashMap::new();
    let mut first_level = 0;
    for at in &shown {
        let seen = &nodes[*at];
        if seen.role != Role::Heading {
            continue;
        }
        let context = seen
            .ancestors
            .iter()
            .copied()
            .find(|ancestor| is_dialog(nodes[*ancestor].role));
        let level = seen.level.unwrap_or_default();
        if let Some(before) = last.get(&context)
            && level > before + 1
        {
            out.push(found("heading-order", seen));
        }
        last.insert(context, level);
        if context.is_none() && level == 1 {
            first_level += 1;
        }
    }
    if first_level != 1 {
        out.push(Finding {
            rule: "page-has-heading-one",
            role: "Window".to_owned(),
            name: format!("{first_level} of level 1"),
        });
    }

    // Landmarks.
    let page: Vec<&Seen> = shown
        .iter()
        .map(|at| &nodes[*at])
        .filter(|seen| !in_dialog(seen))
        .collect();
    let mains = page.iter().filter(|seen| seen.role == Role::Main).count();
    if mains != 1 {
        out.push(Finding {
            rule: if mains == 0 {
                "landmark-one-main"
            } else {
                "landmark-no-duplicate-main"
            },
            role: "Main".to_owned(),
            name: format!("{mains}"),
        });
    }
    for (role, rule) in [
        (Role::Banner, "landmark-no-duplicate-banner"),
        (Role::ContentInfo, "landmark-no-duplicate-contentinfo"),
    ] {
        if page.iter().filter(|seen| seen.role == role).count() > 1 {
            out.push(Finding {
                rule,
                role: format!("{role:?}"),
                name: String::new(),
            });
        }
    }
    let mut landmarks: HashMap<(Role, &str), usize> = HashMap::new();
    for at in &shown {
        let seen = &nodes[*at];
        if !is_landmark(seen) {
            continue;
        }
        let rule = match seen.role {
            Role::Banner => Some("landmark-banner-is-top-level"),
            Role::Main => Some("landmark-main-is-top-level"),
            Role::ContentInfo => Some("landmark-contentinfo-is-top-level"),
            _ => None,
        };
        if let Some(rule) = rule
            && seen
                .ancestors
                .iter()
                .any(|ancestor| is_landmark(&nodes[*ancestor]))
        {
            out.push(found(rule, seen));
        }
        *landmarks
            .entry((seen.role, seen.name.as_str()))
            .or_default() += 1;
    }
    for ((role, name), count) in landmarks {
        if count > 1 {
            out.push(Finding {
                rule: "landmark-unique",
                role: format!("{role:?}"),
                name: name.to_owned(),
            });
        }
    }

    // Live regions saying the same at once.
    let mut live: HashMap<&str, usize> = HashMap::new();
    for at in &shown {
        let seen = &nodes[*at];
        if seen.live && !seen.name.trim().is_empty() {
            *live.entry(seen.name.as_str()).or_default() += 1;
        }
    }
    for (name, count) in live {
        if count > 1 {
            out.push(Finding {
                rule: "live-doubled",
                role: "Live".to_owned(),
                name: name.to_owned(),
            });
        }
    }

    // Controls alike side by side; a table's or a grid's row tells its own
    // apart, as its cells are read with it.
    let mut alike: HashMap<Alike<'_>, usize> = HashMap::new();
    for at in &shown {
        let seen = &nodes[*at];
        let in_row = seen
            .ancestors
            .iter()
            .any(|ancestor| nodes[*ancestor].role == Role::Row);
        if naming_rule(seen.role).is_some() && seen.acts && !in_row && !seen.name.trim().is_empty()
        {
            *alike
                .entry((
                    seen.parent(),
                    seen.role,
                    seen.name.as_str(),
                    seen.description.as_deref(),
                ))
                .or_default() += 1;
        }
    }
    for ((_, role, name, _), count) in alike {
        if count > 1 {
            out.push(Finding {
                rule: "identical-names",
                role: format!("{role:?}"),
                name: name.to_owned(),
            });
        }
    }

    out.sort();
    out.dedup();
    out
}

/// A name a known entry matches.
#[derive(Debug, Clone, Copy)]
enum Named {
    Is(&'static str),
    Any,
}

impl Named {
    fn matches(self, name: &str) -> bool {
        match self {
            Self::Is(is) => name == is,
            Self::Any => true,
        }
    }
}

/// A finding known and left: the rule, the role, the name, the cases it is
/// found in, and why it stands.
#[derive(Debug, Clone, Copy)]
struct Known {
    rule: &'static str,
    role: &'static str,
    name: Named,
    cases: &'static [&'static str],
    why: &'static str,
}

/// Every case the sweep runs, each in both themes: the 22 pages and states
/// first, then the others in the order of the module's head.
const CASES: &[&str] = &[
    "the overview",
    "the sensors page",
    "the events page",
    "the processor page",
    "the graphics page",
    "the memory page",
    "the drives page",
    "the network page",
    "the curve editor with a curve open",
    "the outputs' page",
    "the control page with an output open",
    "the service's page",
    "the log page",
    "the settings page",
    "the info page",
    "the overview with trouble",
    "the sensors page with a stale and a missing value",
    "the sensors page grouped by kind",
    "the sensors' tree under a search",
    "the overview in an emergency",
    "the overview with a battery",
    "the processor's page at its throttling point",
    "a window with the strip open",
    "a window that says its zoom",
    "a window with the zoom's field open",
    "the settings page's zoom row",
    "the start screen while it stands",
    "the connection panel with its button",
    "the connection panel with a failure said under it",
    "the connection panel with a declined prompt said under it",
    "the question before the service is stopped",
    "the question with a failure said in it",
    "the question with a declined prompt said in it",
    "the service's page once the service is gone",
    "the service's page at 1240 by 760",
    "the service's page at 760 by 520",
    "the service's page with the service stopped",
    "the service's page with a failed start under its button",
    "the service's page with the restart's question open",
    "the service's page with the question about Deaktiviert open",
    "the service's page disabled and stopped",
    "the service's page under --mock-service=missing",
    "the service's page under --mock-service=console",
    "the service's page under --mock-service=older",
    "the service's page under --mock-service=unknown",
    "the rule's card with own values and one of them refused",
    "the rule's card locked",
    "the rule's card with own values stored and in force",
    "the graphics in a processor with the line closed",
    "the graphics in a processor with the line open",
    "the network page with a wireless connection",
    "the network page with the standard withheld",
    "the info page at 1240 by 760",
    "the info page at 760 by 520",
    "the info page's list as rows of name and value",
    "the info page with an older service and no command line",
    "the info page with an explanation open",
    "the info page while the service is gone",
    "the curve editor on an empty profile",
];

/// The pages the cases open as the side bar leads to them; the legibility
/// probes ask the same (`legibility.rs`).
pub(super) const PAGES: &[&str] = &[
    "overview",
    "sensors",
    "events",
    "hardware/cpu",
    "hardware/gpu/0",
    "hardware/memory",
    "hardware/drives",
    "hardware/network",
    "hardware/wireless",
    "rules/profiles-and-curves",
    "rules/outputs",
    "system/service",
    "system/logs",
    "settings",
    "system/info",
];

/// The cases that show the overview's two hours.
const OVERVIEWS: &[&str] = &[
    "the overview",
    "the overview with trouble",
    "the overview in an emergency",
    "the overview with a battery",
    "a window with the strip open",
    "a window that says its zoom",
    "a window with the zoom's field open",
    "the connection panel with its button",
    "the connection panel with a failure said under it",
    "the connection panel with a declined prompt said under it",
];

/// The cases on the service's page with its card of the logs.
const SERVICE_PAGES: &[&str] = &[
    "the service's page",
    "the question before the service is stopped",
    "the question with a failure said in it",
    "the question with a declined prompt said in it",
    "the service's page once the service is gone",
    "the service's page at 1240 by 760",
    "the service's page at 760 by 520",
    "the service's page with the service stopped",
    "the service's page with a failed start under its button",
    "the service's page with the restart's question open",
    "the service's page with the question about Deaktiviert open",
    "the service's page disabled and stopped",
    "the service's page under --mock-service=missing",
    "the service's page under --mock-service=console",
    "the service's page under --mock-service=older",
    "the service's page under --mock-service=unknown",
];

/// The cases on the info page, whose card of the files copies four paths.
const INFO_PAGES: &[&str] = &[
    "the info page",
    "the info page at 1240 by 760",
    "the info page at 760 by 520",
    "the info page's list as rows of name and value",
    "the info page with an older service and no command line",
    "the info page with an explanation open",
    "the info page while the service is gone",
];

/// What the sweep finds and is left to fix, each entry with its reason: none
/// at present. A fix deletes its entry - the case fails until that is done.
const KNOWN: &[Known] = &[];

/// Named alike on purpose, and told apart by where they stand and what
/// describes them: the audit asks no control's name to be unique, and the
/// sweep's own rule is stricter than it.
const ALIKE: &[Known] = &[
    Known {
        rule: "identical-names",
        role: "Button",
        name: Named::Is("Linien wählen"),
        cases: OVERVIEWS,
        why: "`pick_open` names the button of each hour",
    },
    Known {
        rule: "identical-names",
        role: "Slider",
        name: Named::Is("Messwerte im Diagramm ablesen"),
        cases: OVERVIEWS,
        why: "`chart_read` names the reading of every chart",
    },
    Known {
        rule: "identical-names",
        role: "Button",
        name: Named::Is("Pfad kopieren"),
        cases: INFO_PAGES,
        why: "`info_copy_path` names the button of each path",
    },
    Known {
        rule: "identical-names",
        role: "Button",
        name: Named::Is("Standby"),
        cases: &["the memory page"],
        why: "`memory_standby` names the ring's key and the row",
    },
    Known {
        rule: "identical-names",
        role: "Button",
        name: Named::Is("Übernehmen"),
        cases: SERVICE_PAGES,
        why: "`apply_elevated` names the button of both of the logs' settings",
    },
];

/// Apart on purpose: while the start screen stands nothing of the frame is
/// drawn under it (`shell::frame`), so there is no `main` and no heading of
/// level 1 to find.
const APART: &[Known] = &[
    Known {
        rule: "landmark-one-main",
        role: "Main",
        name: Named::Any,
        cases: &["the start screen while it stands"],
        why: "the start screen stands in place of the frame",
    },
    Known {
        rule: "page-has-heading-one",
        role: "Window",
        name: Named::Any,
        cases: &["the start screen while it stands"],
        why: "the start screen stands in place of the frame",
    },
];

/// Every entry of the three lists.
fn every_entry() -> impl Iterator<Item = &'static Known> {
    KNOWN.iter().chain(ALIKE).chain(APART)
}

/// Whether an entry stands for a case.
fn for_case(known: &Known, case: &str) -> bool {
    known.cases.contains(&case)
}

fn excuses(known: &Known, finding: &Finding) -> bool {
    known.rule == finding.rule
        && (known.role == "*" || known.role == finding.role)
        && known.name.matches(&finding.name)
}

/// The sweep of one case in both themes: the findings no entry excuses,
/// and the entries of the case nothing found any more, fail it.
fn sweep(window: &mut Window, case: &str) {
    assert!(CASES.contains(&case), "{case:?} is not among `CASES`");
    let dark = findings(window);
    let spoken_dark = window.spoken();
    window.state.system_dark = false;
    window.run(2);
    let light = findings(window);
    let spoken_light = window.spoken();
    // Back to the dark theme, for a case that goes on.
    window.state.system_dark = true;
    window.run(2);
    let mut failures = Vec::new();
    if spoken_dark != spoken_light {
        failures.push(format!(
            "{case}: the tree changed with the theme\ndark: {spoken_dark:#?}\nlight: {spoken_light:#?}"
        ));
    }
    for (theme, found) in [("dark", &dark), ("light", &light)] {
        let new: Vec<String> = found
            .iter()
            .filter(|finding| {
                !every_entry().any(|known| for_case(known, case) && excuses(known, finding))
            })
            .map(ToString::to_string)
            .collect();
        if !new.is_empty() {
            failures.push(format!("{case}, {theme}: not known {new:#?}"));
        }
        let stale: Vec<String> = every_entry()
            .filter(|known| for_case(known, case))
            .filter(|known| !found.iter().any(|finding| excuses(known, finding)))
            .map(|known| {
                format!(
                    "{} @ {} {:?} ({})",
                    known.rule, known.role, known.name, known.why
                )
            })
            .collect();
        if !stale.is_empty() {
            failures.push(format!(
                "{case}, {theme}: known but no longer found - delete them {stale:#?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// How tall the window is made where a case asks the page as it opens: the
/// sweep reads the whole page, scrolled out of sight or not, and a page
/// this tall is drawn whole. What a box that scrolls hides is told where it
/// stands in it (`access::view`), but the sensors' tree draws the lines in
/// sight alone.
const WHOLE: f32 = 2400.0;

/// The window on a page: five seconds in, everything it asked as it opened
/// answered - as wide as the window opens and tall enough for the whole page
/// ([`WHOLE`]).
fn opened(address: Address, at: &str) -> Window {
    opened_in(address, at, 1240.0, WHOLE)
}

fn opened_in(address: Address, at: &str, width: f32, height: f32) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page(at)
        .size(width, height)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

fn scenario(scenario: Scenario) -> Address {
    Address {
        scenario,
        ..Address::PLAIN
    }
}

/// The page, swept.
fn page(case: &str, address: Address, at: &str) {
    let mut window = opened(address, at);
    sweep(&mut window, case);
}

// Three cases about the cases.

/// "there is a case for every page the side bar leads to": each of its
/// links pressed, the page it opened is among the pages the cases open.
#[test]
fn there_is_a_case_for_every_page_the_side_bar_leads_to() {
    let mut window = opened(Address::PLAIN, "overview");
    let links: Vec<Rect> = window
        .under(Role::Navigation, "Hauptnavigation")
        .into_iter()
        .filter(|node| node.role == Role::Link)
        .map(|node| node.rect)
        .collect();
    assert!(links.len() >= PAGES.len(), "{links:?}");
    let counted: Vec<Page> = PAGES
        .iter()
        .map(|at| Page::of(&format!("#/{at}")))
        .collect();
    for link in links {
        window.press_at(link.center());
        let _ = window.answer_from_mock();
        let page = window.state.route.page();
        assert!(counted.contains(&page), "no case for {page:?}");
    }
}

/// "nothing is allowed for a case that is not here": every entry of the
/// three lists names cases the sweep runs.
#[test]
fn nothing_is_known_for_a_case_that_is_not_here() {
    for known in every_entry() {
        assert!(!known.cases.is_empty(), "{known:?}");
        for case in known.cases {
            assert!(CASES.contains(case), "{case:?} of {known:?}");
        }
    }
}

/// Every rule of the audit is held - by a check here or elsewhere - or said
/// why it cannot be, once; and every rule an entry names is one the sweep
/// checks.
#[test]
fn every_accessibility_rule_is_held_or_said_why() {
    // The audit's 89 rules; one added is added with its check or its reason.
    assert_eq!(RULES.len(), 89);
    let ids: HashSet<&str> = RULES.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), RULES.len(), "a rule twice");
    let checked = |rule: &str| {
        OWN.contains(&rule)
            || RULES
                .iter()
                .any(|(id, held)| *id == rule && held.starts_with("checked"))
    };
    for known in every_entry() {
        assert!(checked(known.rule), "{known:?}");
    }
}

/// The sweep does report what it is there for, so that its silence means
/// something: a tree drawn with a button without a name, a list holding
/// no item, a heading two levels under the one before it, something hidden
/// that takes the keyboard, a text outside every landmark, a control inside
/// a button, and no title and no language - each found; and a ground told
/// by `access::ground`, the way the window tells one, not found.
#[test]
fn the_sweep_does_report_what_it_is_there_for() {
    use crate::shell::access::Told;
    let ctx = egui::Context::default();
    let tree = crate::shell::access::tests::tree_of(&ctx, |ui| {
        let at = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), egui::vec2(100.0, 20.0));
        Told::new(Role::Main).container().stays().at(
            ui,
            egui::Id::NULL.with("main"),
            Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(800.0, 600.0)),
        );
        Told::heading("Eins", 1).at(ui, egui::Id::NULL.with("one"), at(10.0, 10.0));
        Told::heading("Drei", 3).at(ui, egui::Id::NULL.with("three"), at(10.0, 40.0));
        let unnamed = ui.interact(
            at(10.0, 70.0),
            egui::Id::NULL.with("unnamed"),
            egui::Sense::click(),
        );
        Told::new(Role::Button).on(ui, &unnamed);
        Told::new(Role::List).named("Liste").container().at(
            ui,
            egui::Id::NULL.with("list"),
            at(10.0, 100.0),
        );
        let held = ui.interact(
            at(10.0, 100.0),
            egui::Id::NULL.with("held"),
            egui::Sense::click(),
        );
        Told::button("In der Liste").on(ui, &held);
        let hidden = ui.interact(
            at(10.0, 130.0),
            egui::Id::NULL.with("hidden"),
            egui::Sense::click(),
        );
        ui.ctx()
            .accesskit_node_builder(hidden.id, egui::accesskit::Node::set_hidden);
        let ground = ui.interact(
            at(10.0, 160.0),
            egui::Id::NULL.with("ground"),
            egui::Sense::click(),
        );
        crate::shell::access::ground(&ground);
        let outer = ui.interact(
            at(10.0, 190.0),
            egui::Id::NULL.with("outer"),
            egui::Sense::click(),
        );
        Told::button("Außen")
            .container()
            .keeps_texts()
            .on(ui, &outer);
        let inner = ui.interact(
            Rect::from_min_size(pos2(20.0, 195.0), egui::vec2(10.0, 10.0)),
            egui::Id::NULL.with("inner"),
            egui::Sense::click(),
        );
        Told::link("Innen").on(ui, &inner);
        crate::shell::access::text(
            ui.painter(),
            Rect::from_min_size(pos2(900.0, 700.0), egui::vec2(60.0, 16.0)),
            "draußen",
            false,
        );
    });
    let found: Vec<&str> = findings_in(&tree, "")
        .iter()
        .map(|finding| finding.rule)
        .collect();
    for rule in [
        "button-name",
        "list",
        "heading-order",
        "aria-hidden-focus",
        "region",
        "nested-interactive",
        "document-title",
        "html-has-lang",
    ] {
        assert!(found.contains(&rule), "{rule} not found in {found:?}");
        assert!(
            RULES
                .iter()
                .any(|(id, held)| *id == rule && held.starts_with("checked")),
            "{rule}"
        );
    }
    let hidden = findings_in(&tree, "")
        .into_iter()
        .filter(|finding| finding.rule == "aria-hidden-focus")
        .count();
    assert_eq!(hidden, 1, "the ground is not found, the hidden button is");
}

/// The rule `region` lets a skip link stand outside every landmark: a link
/// into the page itself, as the window's "Zum Inhalt" before its frame, is
/// not found; a text beside it is.
#[test]
fn a_skip_link_may_stand_outside_every_landmark() {
    use crate::shell::access::Told;
    let ctx = egui::Context::default();
    let tree = crate::shell::access::tests::tree_of(&ctx, |ui| {
        let at = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), egui::vec2(100.0, 20.0));
        let skip = ui.interact(
            at(10.0, 10.0),
            egui::Id::NULL.with("skip"),
            egui::Sense::click(),
        );
        Told::link("Zum Inhalt").url("#content").on(ui, &skip);
        let other = ui.interact(
            at(10.0, 40.0),
            egui::Id::NULL.with("other"),
            egui::Sense::click(),
        );
        Told::link("Woandershin").on(ui, &other);
    });
    let outside: Vec<String> = findings_in(&tree, "Fenster")
        .into_iter()
        .filter(|finding| finding.rule == "region")
        .map(|finding| finding.name)
        .collect();
    assert_eq!(outside, ["Woandershin"]);
}

// Every page the side bar leads to, in both themes; the header of the
// overview is swept with the rest of `the_overview`.

#[test]
fn the_overview() {
    page("the overview", Address::PLAIN, "overview");
}

#[test]
fn the_sensors_page() {
    page("the sensors page", Address::PLAIN, "sensors");
}

#[test]
fn the_events_page() {
    page("the events page", Address::PLAIN, "events");
}

#[test]
fn the_processor_page() {
    page("the processor page", Address::PLAIN, "hardware/cpu");
}

#[test]
fn the_graphics_page() {
    page("the graphics page", Address::PLAIN, "hardware/gpu/0");
}

#[test]
fn the_memory_page() {
    page("the memory page", Address::PLAIN, "hardware/memory");
}

#[test]
fn the_drives_page() {
    page("the drives page", Address::PLAIN, "hardware/drives");
}

#[test]
fn the_network_page() {
    page("the network page", Address::PLAIN, "hardware/network");
}

/// The curve "CPU" on the workbench, every section of its settings under
/// its graph opened by the keyboard on its band (ADR-0275), so that the
/// sweep asks every control of them.
#[test]
fn the_curve_editor_with_a_curve_open() {
    let mut window = opened(Address::PLAIN, "rules/profiles-and-curves");
    super::open_a_curve(&mut window);
    sweep(&mut window, "the curve editor with a curve open");
}

#[test]
fn the_outputs_page() {
    page("the outputs' page", Address::PLAIN, "rules/outputs");
}

#[test]
fn the_control_page_with_an_output_open() {
    let mut window = opened(Address::PLAIN, "rules/outputs");
    let line = window
        .find_all(Role::Button)
        .into_iter()
        .find(|each| each.expanded == Some(false) && each.rect.width() > 600.0)
        .unwrap_or_else(|| panic!("a row to open"));
    window.press_at(line.rect.center());
    let _ = window.answer_from_mock();
    assert_eq!(window.find_all(Role::Slider).len(), 2);
    sweep(&mut window, "the control page with an output open");
}

#[test]
fn the_service_s_page() {
    page("the service's page", Address::PLAIN, "system/service");
}

#[test]
fn the_log_page() {
    page("the log page", Address::PLAIN, "system/logs");
}

#[test]
fn the_settings_page() {
    page("the settings page", Address::PLAIN, "settings");
}

#[test]
fn the_info_page() {
    page("the info page", Address::PLAIN, "system/info");
}

// The states that bring their own words: alarms in the header, a stale and
// a missing value, the emergency band, the battery in the band.

#[test]
fn the_overview_with_trouble() {
    page(
        "the overview with trouble",
        scenario(Scenario::Limited),
        "overview",
    );
}

#[test]
fn the_sensors_page_with_a_stale_and_a_missing_value() {
    // Every kind unfolded is longer than the page drawn whole elsewhere.
    let mut window = opened_in(scenario(Scenario::Limited), "sensors", 1240.0, 5000.0);
    window.press(Role::Button, "Alle aufklappen");
    let _ = window.answer_from_mock();
    sweep(
        &mut window,
        "the sensors page with a stale and a missing value",
    );
}

#[test]
fn the_sensors_page_grouped_by_kind() {
    page(
        "the sensors page grouped by kind",
        scenario(Scenario::Limited),
        "sensors?group=kind",
    );
}

#[test]
fn the_sensors_tree_under_a_search() {
    page(
        "the sensors' tree under a search",
        Address::PLAIN,
        "sensors?q=fan",
    );
}

#[test]
fn the_overview_in_an_emergency() {
    page(
        "the overview in an emergency",
        scenario(Scenario::Emergency),
        "overview",
    );
}

/// The battery in the band (ADR-0276): its label a link to its page, its
/// state with "Kritisch" and its time left (`--mock-battery=critical`).
#[test]
fn the_overview_with_a_battery() {
    page(
        "the overview with a battery",
        Address {
            battery: crate::mock::address::BatteryWord::Critical,
            ..Address::PLAIN
        },
        "overview",
    );
}

#[test]
fn the_processor_s_page_at_its_throttling_point() {
    page(
        "the processor's page at its throttling point",
        scenario(Scenario::Throttling),
        "hardware/cpu",
    );
}

// A window with the strip open: the overview with the log's strip open, and
// the strip among what was looked at - its region, its separator, its list
// and its button.

#[test]
fn a_window_with_the_strip_open() {
    let mut window = opened(Address::PLAIN, "overview");
    window.ctrl(Key::J);
    let _ = window.answer_from_mock();
    window.run(2);
    let lines = window.state.speech.log_strip_lines();
    assert!(window.try_find(Role::List, lines).is_some(), "the list");
    assert!(!window.find_all(Role::Splitter).is_empty(), "the separator");
    assert!(
        window
            .find_all(Role::Button)
            .iter()
            .any(|button| button.name.starts_with("Protokoll")),
        "the strip's button"
    );
    sweep(&mut window, "a window with the strip open");
}

// A window that says its zoom: the bar's button at 110 %, its field open at
// the top of the list, and the settings page's row at 120 %.

#[test]
fn a_window_that_says_its_zoom() {
    let mut window = Opening::default()
        .zoom(1.1)
        .page("overview")
        .size(1240.0, WHOLE)
        .open();
    let _ = window.answer_from_mock();
    let button = zoom_button(&window);
    assert!(button.name.contains("110"), "{button:?}");
    sweep(&mut window, "a window that says its zoom");
}

/// The bar's button, the one named by the zoom that opens a dialog.
fn zoom_button(window: &Window) -> crate::testing::Widget {
    window
        .find_all(Role::Button)
        .into_iter()
        .find(|button| button.popup == Some(HasPopup::Dialog) && button.name.starts_with("Zoom"))
        .unwrap_or_else(|| panic!("the zoom's button in {:#?}", window.spoken()))
}

#[test]
fn a_window_with_the_zoom_s_field_open() {
    let mut window = Opening::default()
        .zoom(5.0)
        .page("overview")
        .size(1240.0, WHOLE)
        .open();
    let _ = window.answer_from_mock();
    let at = zoom_button(&window).rect.center();
    window.press_at(at);
    let steps = window
        .under(Role::Dialog, "Zoom")
        .into_iter()
        .filter(|node| {
            node.role == Role::Button
                && (node.name.starts_with("Zoom ver") || node.name.starts_with("Zoom auf"))
        })
        .count();
    assert_eq!(steps, 3, "{:#?}", window.spoken());
    sweep(&mut window, "a window with the zoom's field open");
}

#[test]
fn the_settings_page_s_zoom_row() {
    let mut window = Opening::default()
        .zoom(1.2)
        .page("settings")
        .size(1240.0, WHOLE)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    assert!(
        window
            .find_all(Role::ComboBox)
            .iter()
            .any(|list| list.value.as_deref() == Some("120 %")),
        "the zoom's list"
    );
    sweep(&mut window, "the settings page's zoom row");
}

// The start screen while it stands: the start screen two seconds into a start
// whose hour is stuck.

#[test]
fn the_start_screen_while_it_stands() {
    let mut window = Opening::default()
        .address(Address {
            boot: Boot::Stuck,
            ..Address::PLAIN
        })
        .seconds(2)
        .open();
    window.state.start = Some(crate::shell::start::Start::new());
    window.run(2);
    assert!(window.state.start.is_some(), "the screen stands");
    sweep(&mut window, "the start screen while it stands");
}

// The connection panel and the question before the service is stopped.

/// The window ten seconds in, its service gone since the fourth.
fn without_service(start: StartWord) -> Window {
    let mut window = Opening::default()
        .address(Address {
            scenario: Scenario::Offline,
            start,
            ..Address::PLAIN
        })
        .seconds(10)
        .size(1240.0, WHOLE)
        .open();
    window.run(2);
    assert!(window.try_find(Role::Button, "Dienst starten").is_some());
    window
}

/// The panel's start pressed, and what Windows answered handed back.
fn started(window: &mut Window, answer: Result<(), crate::bridge::FailureCode>) {
    let at = window.find(Role::Button, "Dienst starten").rect.center();
    window.press_at(at);
    let _ = window.answer_start(answer, std::time::Instant::now());
    window.run(2);
}

#[test]
fn the_connection_panel_with_its_button() {
    let mut window = without_service(StartWord::Ok);
    sweep(&mut window, "the connection panel with its button");
}

#[test]
fn the_connection_panel_with_a_failure_said_under_it() {
    let mut window = without_service(StartWord::Failed);
    started(&mut window, Err(crate::bridge::FailureCode::ElevatedFailed));
    assert!(window.find_all(Role::Status).iter().any(|status| {
        status
            .name
            .starts_with("Der Dienst ließ sich nicht starten.")
    }));
    sweep(
        &mut window,
        "the connection panel with a failure said under it",
    );
}

#[test]
fn the_connection_panel_with_a_declined_prompt_said_under_it() {
    let mut window = without_service(StartWord::Declined);
    started(&mut window, Err(crate::bridge::FailureCode::Declined));
    assert!(window.find_all(Role::Status).iter().any(|status| {
        status
            .name
            .starts_with("Die Nachfrage von Windows wurde abgelehnt.")
    }));
    sweep(
        &mut window,
        "the connection panel with a declined prompt said under it",
    );
}

/// The question before the service is stopped, the service's page opened
/// as `stop` says.
fn asked_to_stop(stop: StopWord) -> Window {
    let mut window = opened(
        Address {
            stop,
            ..Address::PLAIN
        },
        "system/service",
    );
    window.press(Role::Button, "Dienst beenden …");
    window.run(2);
    assert!(
        window
            .try_find(Role::AlertDialog, "Dienst beenden?")
            .is_some()
    );
    window
}

/// The question's answer that stops pressed, and the made-up
/// Windows' answer to it.
fn stop_answered(window: &mut Window) {
    let at = window
        .under(Role::AlertDialog, "Dienst beenden?")
        .into_iter()
        .find(|node| node.role == Role::Button && node.name == "Dienst beenden")
        .unwrap_or_else(|| panic!("the stopping answer in {:#?}", window.spoken()))
        .rect
        .center();
    window.press_at(at);
    let _ = window.answer_from_mock();
    window.run(2);
}

/// What came of the answer, where the question says it.
fn said_in_the_question(window: &Window) -> String {
    window
        .under(Role::AlertDialog, "Dienst beenden?")
        .into_iter()
        .find(|node| node.role == Role::Status)
        .map(|node| node.name)
        .unwrap_or_default()
}

#[test]
fn the_question_before_the_service_is_stopped() {
    let mut window = asked_to_stop(StopWord::Ok);
    sweep(&mut window, "the question before the service is stopped");
}

#[test]
fn the_question_with_a_failure_said_in_it() {
    let mut window = asked_to_stop(StopWord::Failed);
    stop_answered(&mut window);
    assert!(
        said_in_the_question(&window).starts_with("Der Dienst ließ sich nicht beenden."),
        "{:#?}",
        window.spoken()
    );
    sweep(&mut window, "the question with a failure said in it");
}

#[test]
fn the_question_with_a_declined_prompt_said_in_it() {
    let mut window = asked_to_stop(StopWord::Declined);
    stop_answered(&mut window);
    let said = said_in_the_question(&window);
    assert!(
        said.starts_with("Die Nachfrage von Windows wurde abgelehnt."),
        "{said}"
    );
    sweep(
        &mut window,
        "the question with a declined prompt said in it",
    );
}

/// The service stopped from its page, as the made-up Windows stops it: the
/// made-up service switched to what a stop leaves before the answer.
fn stopped_from_the_page(window: &mut Window, service: ServiceWord) {
    window.press(Role::Button, "Dienst beenden …");
    window.run(2);
    let at = window
        .under(Role::AlertDialog, "Dienst beenden?")
        .into_iter()
        .find(|node| node.role == Role::Button && node.name == "Dienst beenden")
        .unwrap_or_else(|| panic!("the stopping answer in {:#?}", window.spoken()))
        .rect
        .center();
    window.press_at(at);
    window.readdress(Address {
        scenario: Scenario::Offline,
        service,
        ..Address::PLAIN
    });
    let _ = window.answer_from_mock();
    window.run(3);
    let _ = window.answer_from_mock();
    window.run(2);
    assert!(
        window
            .try_find(Role::AlertDialog, "Dienst beenden?")
            .is_none()
    );
}

#[test]
fn the_service_s_page_once_the_service_is_gone() {
    let mut window = opened(Address::PLAIN, "system/service");
    stopped_from_the_page(&mut window, ServiceWord::Ok);
    sweep(&mut window, "the service's page once the service is gone");
}

// The service's page: as it opens at two sizes, the service stopped, a
// failed start under the page's button, the two questions open, a disabled
// service stopped and four words of `--mock-service`.

#[test]
fn the_service_s_page_at_1240_by_760() {
    let mut window = opened_in(Address::PLAIN, "system/service", 1240.0, 760.0);
    sweep(&mut window, "the service's page at 1240 by 760");
}

#[test]
fn the_service_s_page_at_760_by_520() {
    let mut window = opened_in(Address::PLAIN, "system/service", 760.0, 520.0);
    sweep(&mut window, "the service's page at 760 by 520");
}

#[test]
fn the_service_s_page_with_the_service_stopped() {
    let mut window = opened(Address::PLAIN, "system/service");
    stopped_from_the_page(&mut window, ServiceWord::Ok);
    assert!(
        window
            .widgets()
            .iter()
            .any(|node| node.name.contains("Der Dienst läuft nicht."))
    );
    sweep(&mut window, "the service's page with the service stopped");
}

#[test]
fn the_service_s_page_with_a_failed_start_under_its_button() {
    let mut window = opened(
        Address {
            start: StartWord::Failed,
            ..Address::PLAIN
        },
        "system/service",
    );
    stopped_from_the_page(&mut window, ServiceWord::Ok);
    let band = window.state.speech.service_standing();
    let at = window
        .under(Role::Region, band)
        .into_iter()
        .find(|node| node.role == Role::Button && node.name == "Dienst starten")
        .unwrap_or_else(|| panic!("the band's start in {:#?}", window.spoken()))
        .rect
        .center();
    window.press_at(at);
    let _ = window.answer_start(
        Err(crate::bridge::FailureCode::ElevatedFailed),
        std::time::Instant::now(),
    );
    window.run(2);
    assert!(
        window
            .under(Role::Region, band)
            .iter()
            .any(|node| node.role == Role::Status
                && node.name.contains("Der Dienst ließ sich nicht starten.")),
        "{:#?}",
        window.spoken()
    );
    sweep(
        &mut window,
        "the service's page with a failed start under its button",
    );
}

#[test]
fn the_service_s_page_with_the_restart_s_question_open() {
    let mut window = opened(Address::PLAIN, "system/service");
    window.press(Role::Button, "Dienst neu starten …");
    window.run(2);
    assert!(
        window
            .try_find(Role::AlertDialog, "Dienst neu starten?")
            .is_some()
    );
    sweep(
        &mut window,
        "the service's page with the restart's question open",
    );
}

#[test]
fn the_service_s_page_with_the_question_about_deaktiviert_open() {
    let mut window = opened(Address::PLAIN, "system/service");
    let list = window.state.speech.start_type();
    window.press(Role::ComboBox, list);
    window.press(Role::ListBoxOption, "Deaktiviert");
    window.run(2);
    assert!(
        window
            .find_all(Role::AlertDialog)
            .iter()
            .any(|question| question.name.starts_with("Starttyp auf")),
        "{:#?}",
        window.spoken()
    );
    sweep(
        &mut window,
        "the service's page with the question about Deaktiviert open",
    );
}

#[test]
fn the_service_s_page_disabled_and_stopped() {
    let mut window = opened(
        Address {
            service: ServiceWord::Disabled,
            ..Address::PLAIN
        },
        "system/service",
    );
    stopped_from_the_page(&mut window, ServiceWord::Disabled);
    assert!(
        window
            .widgets()
            .iter()
            .any(|node| node.name.contains("Starttyp ist „Deaktiviert“")),
        "{:#?}",
        window.spoken()
    );
    sweep(&mut window, "the service's page disabled and stopped");
}

#[test]
fn the_service_s_page_under_service_missing() {
    let address = Address {
        service: ServiceWord::Missing,
        ..Address::PLAIN
    };
    page(
        "the service's page under --mock-service=missing",
        address,
        "system/service",
    );
}

#[test]
fn the_service_s_page_under_service_console() {
    let address = Address {
        service: ServiceWord::Console,
        ..Address::PLAIN
    };
    page(
        "the service's page under --mock-service=console",
        address,
        "system/service",
    );
}

#[test]
fn the_service_s_page_under_service_older() {
    let address = Address {
        service: ServiceWord::Older,
        ..Address::PLAIN
    };
    page(
        "the service's page under --mock-service=older",
        address,
        "system/service",
    );
}

#[test]
fn the_service_s_page_under_service_unknown() {
    let address = Address {
        service: ServiceWord::Unknown,
        ..Address::PLAIN
    };
    page(
        "the service's page under --mock-service=unknown",
        address,
        "system/service",
    );
}

// The rule's card: own values with one of them refused, the card locked, and
// own values stored and in force.

/// The settings page with "Verwalten", the rule as the made-up service
/// describes it, nothing stored for it.
fn a_rule_page() -> Window {
    let mut window = opened(
        Address {
            rights: RightsWord::Manage,
            ..Address::PLAIN
        },
        "settings",
    );
    with_rule(&mut window, &a_rule(&serde_json::json!({})));
    with_stored(&mut window, |config| config.safety.emergency = None);
    window
}

/// The rule the service describes, with `parts` over it.
fn a_rule(parts: &serde_json::Value) -> serde_json::Value {
    let mut rule = serde_json::json!({
        "sources": ["cpu/0/temp/package"],
        "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit",
        "by_itself": { "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit" },
        "bounds": {
            "enter_min_celsius": 60, "enter_max_celsius": 110,
            "exit_below_min_kelvin": 5, "exit_below_max_kelvin": 30, "hold_max_s": 60,
        },
    });
    if let (Some(rule), Some(parts)) = (rule.as_object_mut(), parts.as_object()) {
        rule.extend(parts.clone());
    }
    rule
}

fn with_rule(window: &mut Window, rule: &serde_json::Value) {
    if let Some(info) = window.model.info.as_mut() {
        info.emergency = serde_json::from_value(rule.clone()).ok();
    }
    window.run(2);
}

fn with_stored(window: &mut Window, change: impl FnOnce(&mut hwcockpit_config::Config)) {
    let Some(mut stored) = window
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| (*stored.0).clone())
    else {
        panic!("a stored configuration");
    };
    change(&mut stored.config);
    window.model.profiles = Some(crate::bridge::Profiles::of(&stored));
    window.run(2);
}

/// The field of this name, everything in it chosen and `text` typed over it.
fn write(window: &mut Window, name: &str, text: &str) {
    let at = window
        .widgets()
        .into_iter()
        .find(|node| matches!(node.role, Role::SpinButton | Role::TextInput) && node.name == name)
        .unwrap_or_else(|| panic!("no field {name:?} in {:#?}", window.spoken()))
        .rect
        .center();
    window.press_at(at);
    window.ctrl(Key::A);
    window.type_text(text);
}

/// The three fields typed as a person types them.
fn typed(window: &mut Window, enter: &str) {
    let speech = window.state.speech;
    window.press(Role::RadioButton, speech.rule_own());
    write(window, speech.rule_enter(), enter);
    write(window, speech.rule_exit(), "12");
    write(window, speech.rule_hold(), "20");
}

#[test]
fn the_rule_s_card_with_own_values_and_one_of_them_refused() {
    let mut window = a_rule_page();
    typed(&mut window, "120");
    let save = window.state.speech.rule_save();
    window.press(Role::Button, save);
    let _ = window.answer_from_mock();
    window.run(2);
    assert!(
        window
            .state
            .toasts
            .failures()
            .any(|toast| toast.title == "Notfallregel nicht geändert.")
    );
    sweep(
        &mut window,
        "the rule's card with own values and one of them refused",
    );
}

#[test]
fn the_rule_s_card_locked() {
    let mut window = opened(Address::PLAIN, "settings");
    let own = window.state.speech.rule_own();
    assert!(window.find(Role::RadioButton, own).disabled);
    sweep(&mut window, "the rule's card locked");
}

#[test]
fn the_rule_s_card_with_own_values_stored_and_in_force() {
    let mut window = a_rule_page();
    with_stored(&mut window, |config| {
        config.safety.emergency = serde_json::from_value(
            serde_json::json!({ "enter_celsius": 98.0, "exit_below_kelvin": 12.0, "hold_s": 20.0 }),
        )
        .ok();
    });
    with_rule(
        &mut window,
        &a_rule(
            &serde_json::json!({ "enter_celsius": 98, "exit_celsius": 86, "hold_s": 20, "basis": "set" }),
        ),
    );
    sweep(
        &mut window,
        "the rule's card with own values stored and in force",
    );
}

// The page of the graphics in a processor: with the line of the rested
// engines closed and open, the chart's switch on the clock.

#[test]
fn the_graphics_in_a_processor_with_the_line_closed_and_open() {
    const RESTED: &str = "4 weitere ohne Last in der letzten Stunde";
    let mut window = opened(
        Address {
            graphics: GraphicsWord::Integrated,
            ..Address::PLAIN
        },
        "hardware/gpu/0",
    );
    sweep(
        &mut window,
        "the graphics in a processor with the line closed",
    );
    window.press(Role::Button, RESTED);
    window.press(Role::RadioButton, "Takt");
    assert_eq!(window.find(Role::Button, RESTED).expanded, Some(true));
    sweep(
        &mut window,
        "the graphics in a processor with the line open",
    );
}

// The network page: a wireless connection with its standard named and
// withheld.

#[test]
fn the_network_page_with_a_wireless_connection() {
    page(
        "the network page with a wireless connection",
        Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        "hardware/network",
    );
}

#[test]
fn the_network_page_with_the_standard_withheld() {
    page(
        "the network page with the standard withheld",
        Address {
            wifi: WifiWord::Withheld,
            ..Address::PLAIN
        },
        "hardware/network",
    );
}

// The info page: where everything fits at two sizes, the list as rows of name
// and value, an older service and no command line, an explanation open, and
// the service gone.

#[test]
fn the_info_page_at_1240_by_760() {
    let mut window = opened_in(Address::PLAIN, "system/info", 1240.0, 760.0);
    sweep(&mut window, "the info page at 1240 by 760");
}

#[test]
fn the_info_page_at_760_by_520() {
    let mut window = opened_in(Address::PLAIN, "system/info", 760.0, 520.0);
    sweep(&mut window, "the info page at 760 by 520");
}

#[test]
fn the_info_page_s_list_as_rows_of_name_and_value() {
    let mut window = opened_in(Address::PLAIN, "system/info", 560.0, 760.0);
    sweep(
        &mut window,
        "the info page's list as rows of name and value",
    );
}

#[test]
fn the_info_page_with_an_older_service_and_no_command_line() {
    page(
        "the info page with an older service and no command line",
        Address {
            service: ServiceWord::Older,
            cli: CliWord::Missing,
            ..Address::PLAIN
        },
        "system/info",
    );
}

#[test]
fn the_info_page_with_an_explanation_open() {
    let mut window = opened(
        Address {
            service: ServiceWord::Older,
            ..Address::PLAIN
        },
        "system/info",
    );
    let nodes = window.widgets();
    let after = nodes
        .iter()
        .position(|node| node.role == Role::Label && node.name == "Dienst")
        .unwrap_or_else(|| panic!("the row of the service in {:#?}", window.spoken()));
    let open = window.state.speech.explanation_of("Dienst");
    let at = nodes[after..]
        .iter()
        .find(|node| node.role == Role::Button && node.name == open)
        .unwrap_or_else(|| panic!("the mark of the service's row"))
        .rect
        .center();
    window.press_at(at);
    assert!(window.try_find(Role::Dialog, &open).is_some());
    sweep(&mut window, "the info page with an explanation open");
}

#[test]
fn the_info_page_while_the_service_is_gone() {
    let mut window = Opening::default()
        .address(scenario(Scenario::Offline))
        .seconds(10)
        .page("system/info")
        .size(1240.0, WHOLE)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    sweep(&mut window, "the info page while the service is gone");
}

/// A profile made empty by "+ Profil": its offers as cards, each a button
/// named and described, and the outputs beside them (ADR-0193).
#[test]
fn the_curve_editor_on_an_empty_profile() {
    let mut window = opened(Address::PLAIN, "rules/profiles-and-curves");
    crate::pages::curve_editor::pictured(
        &mut window.state,
        crate::pages::curve_editor::Pictured::Empty("Leer"),
    );
    window.run(2);
    let offers = window.state.speech.new_from_template();
    assert!(
        window
            .under(Role::Group, offers)
            .iter()
            .any(|node| node.role == Role::Button && node.description.is_some()),
        "the cards"
    );
    sweep(&mut window, "the curve editor on an empty profile");
}
