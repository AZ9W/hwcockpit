# Mockups

Runnable high-fidelity drafts of the user interface. Plain HTML, CSS, SVG and a little JavaScript – without dependencies and without network access, so that they can be carried over directly into the window. Updates at most 1 Hz, `prefers-reduced-motion` is respected.

**Entry point: `index.html`** – start page with all screens.

## Chosen direction

Direction **A "Control room"** is the expert view, direction **B "Studio"** the simple view – same tokens, same components, different density. **The window has one density** (ADR-0110): the "Einfach | Experte" ("Simple | Expert") switch drawn in these files is dropped, and so are the screens `profile.html` (switching rules come after 1.0) and `plugins-api.html` (after 1.0; in 1.0 a card "Lokale Schnittstelle" on the Info page). The files stay as the design space and bind nothing (ADR-0077). Direction **C "Schematic"** lives on as the "Steuerung" ("Control") screen. Binding rules: `STYLE.md`.

## Files

| File | Content |
|---|---|
| `index.html` | Start page, links all screens |
| `STYLE.md` | Style contract: technology, design, honesty about the hardware, safety, accessibility, sample data |
| `tokens.css` | Canonical design tokens (light and dark) |
| **Style directions** | |
| `dashboard-a-control-room.html` | Direction A, dense measuring-instrument feel; from 1920 px an ultrawide grid with 16 columns |
| `dashboard-b-studio.html` | Direction B, calm and talkative |
| `dashboard-c-schematic.html` | Direction C, signal flow as the main motif |
| `dashboard-en.html` | Direction A in English – proof of tolerance for text length |
| **Screens** | |
| `curve-editor.html` | Curve editor, light and dark; points draggable, editable by keyboard and as a number |
| `control.html` | Assignment sensor → curve → actuator, path highlighting, manual override with lease |
| `sensor-explorer.html` | Tree and table of all sensors, min/max/average, search, filters, favourites, history |
| `profile.html` | Profiles, switching rules, hotkeys |
| `alarms.html` | Thresholds, actions, event history, emergency rule that cannot be deleted |
| `plugins-api.html` | Clients, rights levels, consents, endpoint, live log |
| `settings.html` | Language, units, theme, service, data, rights; no telemetry, no accounts |
| `first-run-setup.html` | Four steps, step 2 (calibration) worked out |
| `tray.html` | Tray flyout and tray icon in four states |
| `states.html` | Service gone, safe state, missing rights, driver missing, sensor failed, loading, empty, toasts |
| `hardware-navigation.html` | Proposal: side bar in three variants, processor page (AMD and Intel example), command palette with Ctrl+K (`hardware-and-command-palette.md`) |
| `wireless-colour.html` | Proposal: the Wifi page in colour - a palette that keys rows to shapes and means nothing else, a grid across and along, the names in the pictures, and a picked row with everything known about it under the table. Light by default |
| `wireless-page.html` | Proposal: the Wifi page as the rest of this window is built - both bands at once and a sortable table under them (A), the table first with the picked row lit in the picture (B), and one row per channel for a crowded band (C). Drawn after the built page was tried in a crowded band |
| `wireless-scanner.html` | Proposal against a decision: the wireless neighbourhood, which ADR-0133 rejected. Three ways to draw it – channel occupancy per band as a page, signal over time in the chart that exists, the channels as a strip on the card that exists – with the states for refused location consent, and the questions |
| **Foundation** | |
| `component-sheet.html` | All components with their states |
| `tokens.html` | Token overview with measured contrast values |

## Decisions built into all files

- **Series colours** are validated against the dark surface: `#3987e5` CPU, `#d95926` GPU, `#199e70` cooling, `#c98500` storage, `#d55181` RAM. The assignment follows the entity, not the order in the chart.
- **At most three series per chart**; more rows are grouped. No chart with two Y axes – temperature and speed always stand apart.
- **The accent colour (cyan/teal) is reserved for operation** and never becomes a data series; status colours are reserved.
- **Temperature is not encoded as a colour gradient**, but as a number with a status sign. Reason: a gradient cool → warm → critical is not readable with red-green colour blindness.
- **Status never through colour alone**: always a dot or symbol plus text.
- **Honest about the hardware**: actuators that cannot be controlled are dashed, unreachable ranges hatched and explained, estimated values labelled.
- **Safety visible**: connection and failsafe permanently in the title bar, risky changes with a revert countdown.

## Checks

All files are checked by machine: syntax of all script blocks (`node --check`), no external references, `lang` attribute and title present, real umlauts, `[hidden]` not overridden by `display`. A visual acceptance of every screen at 1024 × 680 is still pending.
