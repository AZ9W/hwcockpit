Status: Draft | Updated: 2026-12-05

# Intel's documents, by generation

Which public Intel documents describe the processors HardwareCockpit reads, from Sandy Bridge to Nova Lake, and which of what they describe has been compared with a machine. Compiled on 2026-10-27, after the memory controller's timings on the notebook (Core Ultra 7 155H) were decoded from Intel's register document and its datasheet and held against its dumps (the row of Meteor Lake below).

**A document is not evidence (ADR-0054).** It says where to read and how to decode; whether a machine answers that way is said by a dump. On 2026-10-27 alone, three of Intel's statements did not hold on the notebook as written: two fields outside their documented range, `MEMSS_PMA_CR_BIOS_DATA` holding the trained clock and not the clock of the moment, and `SA_PERF_STATUS` - described for the 12th generation with the memory's clock - reading nought. The last column says what has been held against a dump, and nothing more.

## What HardwareCockpit reads of an Intel processor

- **Temperatures, power and clocks through MSRs** - Intel's *Software Developer's Manual*, volume 4, for every generation (`crates/hwcockpit-hw/src/cpu/intel.rs`, `crates/hwcockpit-hw/src/rapl.rs`). Not repeated per row below.
- **The memory controller through MCHBAR** - the PawnIO module `IntelMCHBAR` loads from Sandy Bridge to Nova Lake; HardwareCockpit decodes Ivy Bridge and Meteor Lake, in the detailed report only (ADR-0187, ADR-0217; `crates/hwcockpit-hw/src/memory/mchbar.rs`). This is what volume 2 and the register documents describe.
- **The processor's telemetry (PMT)** from Meteor Lake on - Intel's *PMT Technical* specification, document 710389, and Intel's XML descriptions per processor (ADR-0184; `docs/03-hardware/cpu.md`).

## The list

"Not found" means searched for on 2026-10-27 and not found - not that the document does not exist. "At hand" means read as a file, not only seen listed. Revisions are those seen; a later one may exist.

| Generation | Volume 1 | Volume 2 / registers | Specification update | At hand | Checked against a dump |
|---|---|---|---|---|---|
| 2nd, Sandy Bridge (desktop) | 324641, rev 007 (2012-09) | not found | not found | – | no |
| 3rd, Ivy Bridge (desktop) | 326764, rev 008 (2013-11) | 326765, rev 005 | not found | 326765-005 | **yes** - Core i7-3770K: the bin timings, channel and DIMM decode (`mchbar-i7-3770k-2026-10-20.txt`), the MSRs (`cpu-i7-3770k-2026-10-20.txt`), RAPL (`rapl-i7-3770k-2026-10-19.txt`) |
| 4th, Haswell (desktop) | 328897, rev 010 (2015-03) | 328898, rev 001 (2013-06) | 328899 (rev 007, 2013-12, seen) | – | no |
| 5th, Broadwell | 330834 (mobile) | 330835 (mobile); 332377 (desktop), 332379 (mobile H) | ID not read | – | no |
| 6th, Skylake (S) | 332687 | not found | not found | – | no |
| 7th, Kaby Lake | 335195 (S) | 334662 (U/Y); S not found | 334663 (7th and 8th) | – | no |
| 8th and 9th, Coffee Lake / Whiskey Lake | 338023 (8th, U, Whiskey Lake) | 337345 (8th and 9th, S/H/U); 338024 (8th, U), rev 001 | 337346 | 338024-001 | no |
| 10th, Comet Lake | not found | not found | 615213, rev 013 (2023-04) | – | no |
| 10th, Ice Lake (mobile) | not searched | not searched | not searched | – | no |
| 11th, Tiger Lake (mobile) | 631121, rev 012 | 631122 (2a), rev 003; 643524 (2b, H), rev 003 | ID not read | all three volumes | no |
| 11th, Rocket Lake (desktop) | 634648, rev 004 | 636761, rev 004 | not found | both volumes | no |
| 12th, Alder Lake (S) | 655258, rev 011 | 655259, rev 003 | rev 041 (2026-10), ID not read | all three | no |
| Alder Lake-N / Twin Lake (N series) | not read | 759604, rev 003 | 764616, rev 004 | volume 2, specification update | no |
| 13th and 14th, Raptor Lake | 743844 | 743846, rev 001 | 740518 (rev 016, 2024-10, seen) | volume 2 | no |
| Core Ultra series 1, Meteor Lake (H/U) | 792044, rev 008 (2025-05-09) | registers: 795258, version 002 (2024-07-29) | 792254, rev 025 | all three | **yes** - Core Ultra 7 155H: `MEMSS_PMA_CR_BIOS_DATA`, `TC_PRE`, `TC_CAS`, `TC_ACT` idle and under load (`mchbar-core-ultra-7-155h-2026-10-20.txt`, `-2026-10-27-idle.txt`, `-2026-10-27-load.txt`), the PMT discovery and temperatures (`docs/03-hardware/cpu.md`), the MSRs (`cpu-core-ultra-7-155h-2026-10-20.txt`) |
| Core Ultra 200S/HX, Arrow Lake (S, HX) | 832586 | 834966, rev 001 (2025-01-29); registers: 835538 (2025-01-29) | 834774 (series 2, rev 008, 2025-05) | – | no |
| Core Ultra 200H/U, Arrow Lake (H, U) | published, ID not read | published, ID not read | whether 834774 covers it: not read | – | no |
| Core Ultra 200V, Lunar Lake | 829568 | 831519, rev 001 - three pages, an introduction only; the registers not in it | 827538, rev 023 | volume 2, specification update | no; PMT from Intel's XML only (ADR-0184) |
| Core Ultra series 3, Panther Lake | 872188, rev 002 (with Arc G3) | not found | not found | volume 1 | no; PMT from Intel's XML only (ADR-0184) |
| Core series 3, Wildcat Lake | 913965, rev 002 | not found | 914196, rev 006 | volume 1, specification update | no; PMT from Intel's XML only (ADR-0184) |
| Nova Lake | not found | not found | not found | – | no; PMT descriptions only (ADR-0184) |

## What the documents have shown so far

- **Volume 1** describes interfaces, power management and the memory's supported speeds and timings - for Meteor Lake the SAGV points and a timing table that matched the loaded register set to the cycle - but no registers. Panther Lake's and Wildcat Lake's volume 1 carry the same kind of timing table (LPDDR5x at 7466 and 8533, at 6800 and 7467 MT/s) and SAGV.
- **Volume 2**, or a separate register document from Meteor Lake on, describes the configuration and MCHBAR registers field by field. For the 11th to 13th generations and the N series, volume 2 holds the memory controller's timing registers (`TC_PRE` among them; no `TC_CAS` by that name) and `SA_PERF_STATUS`; the 8th generation's (338024) names the QCLK's reference and ratio.
- **The specification update** lists errata and corrections to the other two; for Meteor Lake, MTL015 concerns SAGV, nothing the reading of the timing registers.

## What is open

- The rows marked "not found" and "ID not read".
- A dump per generation for what HardwareCockpit would read there, before any of it is decoded in the service. Generations to dump on: Ivy Bridge (the test machine) and Meteor Lake (the notebook).
- Intel's portal refuses many requests in a row; documents are fetched by hand.

## References

- Intel, *Technical Resources: Intel Core Processors*, https://ark.intel.com/content/www/us/en/products/docs/processors/core/core-technical-resources.html
- Intel, content details per document: https://www.intel.com/content/www/us/en/content-details/<ID>.html (for instance 337345, 334663, 332687)
- Intel, *Datasheets for Intel Core Ultra (Series 1) and (Series 2)*, https://www.intel.com/content/www/us/en/support/articles/000100721.html
- Intel's Electronic Design Center, edc.intel.com - the Core Ultra datasheets and register documents as web pages and PDF.
