Status: Valid | Updated: 2026-12-05

# The pass with Narrator and NVDA

What no test asks: what a screen reader makes of the tree the window hands UI Automation (`06-quality/ui-tests.md`, "What remains open"). This list is walked before every release (`07-operations/release-process.md`, section 2) with two screen readers - Narrator, which comes with Windows, and NVDA in its current release - and it is what NF-013 means by the pass by hand (ADR-0246). The automated sweeps hold the tree (`06-quality/accessibility.md`, "How it is checked"); this pass holds what is heard.

## Before the pass

- **The build that ships**: the release candidate's package installed on the test machine, its service running - without the service the hardware pages are not in the side bar at all (`AGENTS.md`, "Commands"). States the machine is not to be driven into - the emergency, a service gone - are walked on a development build with the made-up service, which draws the same window in the same words (`cargo run -p hwcockpit-ui --features mock -- --mock --mock-scenario=emergency`, `--mock-scenario=offline`; `crates/hwcockpit-ui/src/mock.rs`).
- **The two readers**, one after the other: Narrator (Ctrl+Windows+Enter), then NVDA. The window speaks German first; the walk is repeated in English for the frame, one hardware page and the curve editor ("Sprache" in "Einstellungen"; NF-012).
- **Noted before starting**: the Windows build, Narrator's and NVDA's versions, the package's version.

Every expectation below cites where the window does it. Where a reader says something else, that is noted with the reader and the place (see "After the pass"); a known gap is named by its entry in `06-quality/accessibility.md` and is no new finding.

## The frame

| Walk | Expect |
|---|---|
| Open the window from the tray. | The window's title is spoken, "<page> – HardwareCockpit" (`window_title` in `crates/hwcockpit-ui/src/shell.rs`), in a German voice: the tree's root names the language (`access::language`, called in `crates/hwcockpit-ui/src/app.rs`). |
| Tab once. | "Zum Inhalt", a link; Enter puts the keyboard on `main` (`skip_link` in `crates/hwcockpit-ui/src/shell.rs`). |
| Walk the landmarks (NVDA: D; Narrator: the landmarks' list). | A banner, a navigation "Hauptnavigation", `main`, and a content info "Zustand des Dienstes" (`landmarks` in `crates/hwcockpit-ui/src/shell.rs`); with the strip open a region "Protokollleiste". |
| Tab through the header and the side bar. | The palette's field, the connection, the light, the theme's choice, the three window buttons, then the side bar's entries, each a link in its group's list, the page on screen said as the current page, then the button that folds the bar (`crates/hwcockpit-ui/src/shell/focus.rs`, the module comment; `item_row` in `crates/hwcockpit-ui/src/shell/sidebar.rs`). An entry with a reading is named by its page and speaks the reading as its description; resting on "Prozessor", the reading's changes are not spoken (`an_entry_keeps_its_name_while_its_reading_changes` there). |
| Press an entry. | The new page's heading of the first level is spoken, its name (`every_page_has_one_top_heading_and_it_is_the_page_s_name` in `crates/hwcockpit-ui/src/shell/title.rs`), and Tab goes on into the page. |
| Ctrl+K, type "temp", the arrows, Escape. | An editable combo box, expanded; the lines below it as options; Escape closes it (`keys_and_text_reach_the_control_with_the_keyboard` in `crates/hwcockpit-ui/src/testing.rs`). |
| Ctrl+J; Tab to the separator; the arrows, Home, End; Enter; the reader's own "activate". | The strip opens (`crates/hwcockpit-ui/src/shell/strip.rs`); a splitter "Höhe der Protokollleiste" with its height as its value and a description that says what a drag, a press and the keys do, which the arrows change by a line and Home and End to its bounds; Enter and the reader's "activate" switch it between the default height and the largest (`grip` in `crates/hwcockpit-ui/src/shell/log_strip.rs`; `a_press_on_the_separator_switches_between_its_default_and_its_largest_height` there). A reader's own "increase" does nothing (G-02). |
| Ctrl with plus to 200 %, then Ctrl+0. | The window grows; the status bar's button "Zoom 200 %, ändern" (`crates/hwcockpit-ui/src/shell/status_zoom.rs`); back at 100 % the button is gone. |
| "Alle sichtbaren kopieren" on the log page. | A toast "Kopiert." (`it_copies_only_what_is_listed` in `crates/hwcockpit-ui/src/pages/logs/tests.rs`), spoken as it arrives - a receipt as a status, a failure as an alert -; its cross is reached by Tab after the status bar (`crates/hwcockpit-ui/src/shell/toast_stack.rs`). |
| `--mock-scenario=emergency`, and `--mock-scenario=offline` past its fourth second. | Each band is an alert, spoken as it appears and not again as its clock ticks (`the_clock_ticks_outside_the_live_region` in `crates/hwcockpit-ui/src/shell/connection.rs`; `04-design/design-system.md`, section 3, "Bands and live regions"). |

## The pages

| Page | Walk | Expect |
|---|---|---|
| Übersicht | Tab through the cards; on a chart, the arrows, Shift, Home, End, Escape. | Each card's head is a link to its page; a chart is a slider "Messwerte im Diagramm ablesen" whose value is the reading at the crosshair, moved a reading by the arrows, ten with Shift or the page keys, to the ends by Home and End, taken away by Escape (`steered` in `crates/hwcockpit-ui/src/charts/text.rs`); the chart's summary - now, lowest, highest, mean, the trend - is its description (`summarize` there). A core's reading on its bar is not reached (G-03). |
| Sensoren | Tab to the tree; the arrows, Enter. | One stop, a tree grid "Sensoren"; up and down walk the lines, right opens a group or goes into it, left folds it or goes to the group above, Enter picks a sensor (`key_move` in `crates/hwcockpit-ui/src/pages/sensors/tree_grid.rs`). |
| Ereignisse | Read the page with the reader's own keys (NVDA's browse mode, Narrator's scan mode). | Every text is read inside the card it is drawn in, in the order it is drawn (`finish` in `crates/hwcockpit-ui/src/shell/access.rs`); a paragraph line by line (G-05). |
| Prozessor, Grafik, Arbeitsspeicher, Datenträger, Netzwerk | Read each card; Tab to each mark "Erklärung: …", Enter, Escape. | Each card's texts inside it, as on "Ereignisse"; a mark opens its sheet, read as a dialog named as its mark (`crates/hwcockpit-ui/src/components/explain.rs`), and Escape gives the keyboard back to the mark (`crates/hwcockpit-ui/src/shell/focus.rs`, "A sheet's hold"). A long sheet is not scrolled by keys (G-01). |
| Profile & Kurven | Open a curve; Tab to its points; the arrows, Shift; the point table. | The surface is an application named by its title, described by what runs now; each point a slider "Stützpunkt 2 von 5" whose value is its temperature and output, described by the keys that move it (`crates/hwcockpit-ui/src/pages/curve_editor/curve_plot.rs`, the module comment); the table's fields are spin buttons with their number and bounds (`told` in `crates/hwcockpit-ui/src/components/number_field.rs`). The reasons in the plot's captions are not read (G-04). |
| Ausgänge | Tab to a row; Enter; Tab through what opens. | A row is a button that opens its card and says whether it is open; "Alles ans BIOS" acts at once and a receipt says so (`crates/hwcockpit-ui/src/pages/control/cards.rs`; `04-design/design-system.md`, section 8). |
| Dienst | "Dienst beenden …", then Escape. | A dialog that asks, holding the keyboard while it stands and giving it back on Escape (`a_dialog_keeps_the_keyboard_and_gives_it_back` in `crates/hwcockpit-ui/src/shell/focus.rs`). |
| Protokoll | Tab to the list; walk its lines. | Each line a button named by its whole line - moment, level, source, message, fields - the picked one said as the current one (`crates/hwcockpit-ui/src/components/log_lines.rs`). |
| Einstellungen | Tab through the rows. | Each control named by its row's label, not by the hint before it (`access::named` in `crates/hwcockpit-ui/src/shell/access.rs`); the language's and the zoom's lists as combo boxes. |
| Info | Tab to "Pfad kopieren". | One button per path, of one name, told apart by where it stands (`ALIKE` in `crates/hwcockpit-ui/src/testing/sweeps/accessibility.rs`). |

## Windows' settings

| Walk | Expect |
|---|---|
| A contrast theme on (Settings, Accessibility, Contrast themes). | The window takes the theme's colours; text, lines and the focus ring stay seen (`04-design/design-system.md`, section 9; `crates/hwcockpit-platform/src/desktop/appearance.rs`). |
| Animation effects off (Settings, Accessibility, Visual effects). | Nothing slides or grows; the toasts appear in place (`look::still` in `crates/hwcockpit-ui/src/look.rs`). |
| "Text size" at 150 %. | No change in the window (G-08); its own zoom serves instead. |

## After the pass

- **Recorded** in the description of the release: the versions noted before starting, which rows were walked with which reader, and every place a reader said something other than the list expects.
- **A finding that is no known gap** becomes a row of `06-quality/accessibility.md` with the next free number. It does not stop the release: NF-013 is "Should".
- **This list** changes with the window: a page added gets its row, and a gap closed takes its mention out of the "Expect" column.
