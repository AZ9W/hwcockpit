Status: Draft | Updated: 2026-12-05

# Target hardware

What version 1 is meant to support - the aim, not the state. The state of each family is in `hardware-matrix.md`; what a user can expect of a device today is in `../user-guide/compatibility.md`. Decided on 2026-11-28.

The rule behind the list: the current generation of processors, platforms and graphics cards and the two before it. A row is reached when the matrix shows it read - and, where the row asks for control, written - on at least one real machine of the row.

## Levels

| Level | Means |
|---|---|
| A | An aim of version 1: read, and controlled where the row says so |
| B | Read where it comes without much effort; no control |
| C | Kept in the code as ported, and no aim: nothing is acquired, asked for or checked for it |

## Platforms and processors

| Level | Target | Asked of it |
|---|---|---|
| A | Intel LGA1851: Core Ultra 200S and its refresh | temperatures, load, clock, power; the emergency rule's source |
| A | Intel LGA1700: 12th to 14th generation Core | the same |
| A | AMD AM5: Ryzen 7000, 8000G and 9000, the X3D parts among them | the same; AMD's stated limit for the emergency rule (ADR-0172) |
| A | AMD AM4: Ryzen 3000 and 5000 | the same |
| B | Notebook processors: Core Ultra series 1 to 3, Ryzen AI 300 and 400 | the same, read only |

Windows' share on the machines of the survey named below, October 2026: Windows 11 72.51 %, Windows 10 21.11 %. Processors there: Intel a little over half, AMD a little under (a secondary report of the same survey; the survey's own page gives no totals per maker).

## Mainboard chips

Which chip a maker's current boards carry is taken from published descriptions of single boards, and for most rows from an excerpt only. A row here is an aim to be confirmed by a hardware report from such a board, not a fact about every board of the maker.

| Level | Boards | Chip | Asked of it |
|---|---|---|---|
| A | ASUS, AM5 800 series and LGA1851 | Nuvoton NCT6701D | read and control |
| A | ASUS, earlier AM5, LGA1700 and AM4 | Nuvoton NCT6798D, NCT6799D | read and control |
| A | MSI, AM5 and LGA1851 | Nuvoton NCT6687D-R | read; control once its own map is ported |
| A | Gigabyte, AM5 800 series and LGA1851 | ITE IT8696E, often with a second chip | read and control |
| A | Gigabyte, AM4 and earlier AM5 | ITE IT8688E, IT8689E, IT8792E | read and control |
| A | ASRock, AM5 800 series and LGA1851 | Nuvoton NCT6686D and NCT6796D-S, often both on one board | read and control |
| B | ASUS boards with an embedded controller the template lists | the EC as a further source | read |
| C | Winbond W836xx, Fintek F718xx, the ITE chips before the IT8620E | boards from before about 2015 | as ported |

Read on the pages themselves: the NCT6687D-R on an MSI B850 and an MSI B650 board, the NCT6796D-S with an NCT6686D on an ASRock X870E board, the NCT6686D on an ASRock Z890 board. The IT8688E was recorded on a B550 board (`../03-hardware/register-dumps/it8688e-b550i-aorus-pro-ax-2026-10-21.txt`). The other rows rest on excerpts.

No maker of these chips publishes a datasheet for them without an agreement. The register facts are LibreHardwareMonitor's, and a row is confirmed by a machine, not by a document.

## Graphics cards

| Level | Target | Asked of it |
|---|---|---|
| A | NVIDIA GeForce RTX 30, 40 and 50 | read; fans controlled after a proof run on the machine (F-031) |
| A | NVIDIA GeForce GTX 16 | the same |
| A | AMD Radeon RX 6000, 7000 and 9000 | read; setting the fans is not part of version 1 (F-032, F-057) |
| B | Intel Arc A and B series | load and memory at least |
| B | Notebook graphics: RTX 40 and 50 Laptop, the processors' own | read |

In the survey's list of October 2026, eighteen of the twenty most frequent entries are NVIDIA's; the first three are the RTX 3060 and the RTX 5070 at 3.78 % each and the RTX 4060 Laptop at 3.60 %, and the GTX 1650 stands ninth at 2.44 %.

## Memory, drives, USB devices

| Level | Target | Asked of it |
|---|---|---|
| A | NVMe drives | temperature and the health page |
| A | SATA drives | temperature and S.M.A.R.T. |
| B | DDR5 modules with a temperature sensor in their hub | the module's temperature; the sensor is optional on a client module |
| C | DDR4 modules with a temperature sensor | as built |
| B | USB coolers, fan controllers and power supplies the template reads | read; the Arctic controller, the MSI coolers and the Kraken X42 to X72 controlled after a proof run (F-037) |
| C | USB devices the template does not know | later (`../00-project/scope.md`) |

## Sources

- Steam Hardware & Software Survey, October 2026:
  <https://store.steampowered.com/hwsurvey/> and
  <https://store.steampowered.com/hwsurvey/videocard/>
- AMD, the AM5 platform: <https://www.amd.com/en/products/processors/chipsets/am5.html>
- Microsoft, Windows 10's end of support on 2025-10-14:
  <https://learn.microsoft.com/en-us/lifecycle/products/windows-10-home-and-pro>
- Microsoft, the NVMe health page's temperature fields:
  <https://learn.microsoft.com/windows/win32/api/nvme/ns-nvme-nvme_health_info_log>
- ITE, how its datasheets are given out: <https://www.ite.com.tw/en/product/category?cid=1>
- Board descriptions read on 2026-11-28:
  <https://tech4gamers.com/msi-mag-b850-gaming-plus-max-wifi-review/>,
  <https://hwbusters.com/mainboards/msi-mag-b650m-mortar-wi-fi-matx-review/>,
  <https://hwbusters.com/mainboards/asrock-x870e-taichi-white-mainboard-review/2/>,
  <https://tech4gamers.com/asrock-z890-nova-wifi-review/>

## What the list does not say

- Not which boards exist with which chip: only what was read of single boards.
- Not that a row is reached. On 2026-11-28 no row of the mainboard chips is written on a real machine of the row, and of the graphics cards only the GTX 1650 is (`hardware-matrix.md`).
