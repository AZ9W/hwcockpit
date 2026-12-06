# HardwareCockpit – Documentation

Central store for all project documents. Every folder has its own `README.md` describing its purpose and content.

## Where to start

- **What holds now:** the requirements in `01-requirements/`, then `02-architecture/README.md` and the present-tense documents of `02-architecture/`, `03-hardware/` and `04-design/`; how the project is built, tested and shipped is in `05-development/` to `07-operations/`.
- **Why:** the decision register, `02-architecture/decisions.md` – one entry per decision, under the number the code cites it by ("ADR-0218"): what was decided, why, and which document describes it.

## Structure

| Folder | Content |
|---|---|
| `00-project/` | Vision, scope, roadmap, glossary – the frame of the project |
| `01-requirements/` | Functional and non-functional requirements, hardware matrix |
| `02-architecture/` | Architecture overview, the decision register, diagrams |
| `03-hardware/` | Hardware access: drivers, chips, GPU APIs, sources and research |
| `04-design/` | UI/UX, design system, interaction concepts |
| `05-development/` | Setup, conventions, Git workflow, build |
| `06-quality/` | Test strategy, security concept, review checklists |
| `07-operations/` | Release process, installer, updates, support |
| `08-legal/` | Licences, third-party notices, trademark |
| `user-guide/` | Help for the people who install and use HardwareCockpit |

## Conventions

- **Language:** English, British spelling (colour, behaviour, licence). Identifiers in code, APIs and file names in English.
- **Format:** Markdown. Diagrams as Mermaid in the text or as `.mmd` in `02-architecture/diagrams/`.
- **File names:** lower case, hyphens, no umlauts (`fan-curve-engine.md`).
- **Status header:** Every content document begins with a block `Status | Updated`. Status is one of `Draft`, `In review`, `Valid`, `Deprecated`. Documents name no authors or persons; decisions and findings are written impersonally.
- **Decisions** belong exclusively in the decision register, `02-architecture/decisions.md`, one entry each; other documents cite the entry by its number ("ADR-0218"). What a decision means for the system now is described in the documents; the entry says why. How an entry is proposed, decided and replaced is at the head of the register.
- **Evidence rule (ADR-0054):**
  - Applies to `02-architecture/`, `03-hardware/`, `05-development/`, `06-quality/`, `07-operations/` and `user-guide/`. An entry of the register names the document that carries the evidence, or the code that builds it. The user guide carries its citations in an HTML comment beneath each paragraph, so that they stay out of the reader's way and in the checked text.
  - Whoever says there that the system *does* something names the citation: the path in backticks and the symbol, ideally the test.
  - What is not built yet begins with **Planned:**.
  - What is built but not checked on hardware says so.
  - `scripts\check-docs.ps1` checks that the cited paths exist – 334 references on 2026-10-01, from documentation and doc comments. It runs as part of `test.ps1`. Not checked: whether the named symbol is in the file and whether the sentence next to it is true.
- **Findings** go into the document of their subject, in the present tense; the tree keeps no dated notes.
