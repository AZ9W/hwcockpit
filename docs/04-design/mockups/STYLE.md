# Style contract for the mockups

Binding for every mockup file in this folder. Reference implementation: `curve-editor.html` – take structure, title bar, navigation and components from there.

## Chosen direction

Direction **A "Control room"** (dense, measuring-instrument feel) is the expert view, direction **B "Studio"** (calm, talkative) the simple view. Both use the same tokens and components, only a different density. Direction **C "Schematic"** lives on as the "Steuerung" ("Control") screen.

Every screen shows the switch "Einfach | Experte" ("Simple | Expert") in the toolbar. Where both densities make sense, the expert view is drawn. **The window does not have this switch:** ADR-0110 dropped it, and there is one density. The rule stands for the existing files; a new mockup leaves the switch out.

## Technical rules

- **One file, no dependencies.** Copy the tokens inline as a `<style>` block (source: `tokens.css`), no external CSS, font or script files, no network access. Reason: the preview loads the files without a file context.
- Only CSS, SVG, canvas and a little vanilla JavaScript – everything must be directly transferable into the window.
- Target size 1440×900, minimum window 1024×680, no horizontal scrolling.
- Live values at most 1 Hz, respect `prefers-reduced-motion` (static in that case).
- Own title bar in Windows 11 style with the states "Dienst verbunden" ("Service connected") and "Failsafe aktiv" ("Failsafe active"); navigation as a narrow left bar with the current page marked.
- German with real umlauts. No fixed button widths; the layout tolerates 35 % longer texts.

## Design rules

- Readings in `var(--font-mono)` with tabular figures, unit smaller and muted next to them.
- Spacing from the 4/8 grid, thin lines, sparing depth. No blur over large surfaces, no decoration without informational value.
- **Accent colour only for operation**, never as a data series. **Status colours are reserved.**
- **Status never through colour alone:** always a dot or symbol plus text.
- **At most three series per chart**, legend always present, with up to four series additionally labelled directly. **Never two Y axes** – temperature and speed belong in separate fields.
- Temperature is not encoded as a colour gradient, but as a number with a status sign.
- **One palette means nothing, and it is the only one:** `--key-1` to `--key-6` key a shape to its row on the Wifi page and say nothing else - not strong or weak, not good or bad (ADR-0281, ADR-0282). They are held 11 Oklab units clear of the accent, the status colours and the series, there are six because eight cannot keep that distance, and nothing on the page rests on them: the picked shape has a ring, our own is filled and heavier, a contrast theme drops the hues and keeps the forms. No other chart takes them.
- Grid and axes restrained, lines 1.5–2 px, points with at least an 8 px hit area (hitbox larger).

## Honest about the hardware

- Actuators that cannot be controlled and read-only sensors dashed or with the marker "nur lesbar" ("read only") – do not grey out and hide.
- Unreachable ranges hatched with a short explanation (example: GPU fan below 30 %).
- Label estimated values (loudness) as "geschätzt" ("estimated").

## Safety before features

- Connection to the service and failsafe state are always visible.
- Risky changes go through a confirmation dialog with "Behalten" ("Keep") and "Zurücknehmen" ("Revert") (for the pattern see `curve-editor.html`). **No timer** (ADR-0038): the dialog waits, it does not decide by itself. The drawn mockups still show the countdown – they are drafts from before.
- Every screen has states thought through for empty, loading, error – where the screen allows it, show one of them.

## Accessibility

- Contrast at least WCAG AA, full keyboard operation, `:focus-visible` visible.
- Interactive elements are real `button`, `input`, `select`, `dialog`; ARIA only as a supplement (`aria-pressed`, `aria-current`, `role="slider"` on curve points).

## Sample data (use identically everywhere)

| Area | Values |
|---|---|
| CPU | Ryzen 7 9800X3D · 47 °C Tctl · 12 % · 4,72 GHz · 38 W |
| GPU | GeForce RTX 5080 · 38 °C core, 49 °C hotspot · 3 % · 21 W · fan 0 rpm (zero RPM, minimum 30 %) |
| Mainboard | Nuvoton NCT6798D · VRM 52 °C · chipset 44 °C · case 31 °C (read only) · +12 V 12,06 V · +5 V 5,04 V · Vcore 1,18 V |
| Drives | Samsung 990 Pro 2 TB NVMe 41 °C · WD SN850X 1 TB NVMe 44 °C · Seagate BarraCuda 8 TB HDD 33 °C (92 % full) |
| RAM | 32 GB DDR5-6000 · 18,4 GB used · DIMM 42/43 °C |
| Fans | CPU 780 rpm (28 %) · front 1–3 620/610/615 rpm (25 %) · rear 700 rpm (30 %) · radiator 1–2 840/845 rpm (35 %) · pump 2400 rpm (fixed) · GPU 0 rpm (zero RPM) |
| Curves | "CPU leise" ("CPU quiet"), "Gehäuse" ("Case") (max of CPU and VRM), "Radiator-Mix" ("Radiator mix") (max of CPU and water), "GPU leise" ("GPU quiet"), "Pumpe fest" ("Pump fixed") |
| Profiles | Leise ("Quiet", active), Ausgewogen ("Balanced"), Leistung ("Performance") |
| System | Profile "Leise", loudness 28 dB(A) estimated, control cycle 1 s, service connected, failsafe active, PawnIO 2.2.0 |
