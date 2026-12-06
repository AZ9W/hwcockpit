# 02 – Architecture

How the system is built and why.

## Where to start

What holds now is in the documents: the requirements in `../01-requirements/`, then the documents of this folder listed below, `../03-hardware/` and `../04-design/`, and the conventions, tests and operations in the folders after them. They are written in the present tense and cite the code (ADR-0054).

Why it is so is in the decision register, `decisions.md`: one short entry per decision that holds, under the number the code cites it by ("ADR-0218") - what was decided, why, what it was chosen over, and which document describes it. Whoever works on a task reads the entries of the area it touches, found by their area and a search for the subject.

## Contents

- `project-overview.md` – tour of the current state of the code: crates, data flow from the hardware to the user interface, divergences from the target documentation
- `overview.md` – architecture overview according to arc42: context, solution strategy, runtime, deployment, risks
- `components.md` – crates/modules, responsibilities, dependency rules
- `data-model.md` – sensors, controls, curves, configuration
- `ipc.md` – protocol between service, UI and CLI
- `security-model.md` – rights, fail-safe, watchdog, restore
- `decisions.md` – the decision register: why the system is as the documents describe it
- `diagrams/` – source files for diagrams, in Mermaid (`.mmd`)

The rules for the register - how an entry is written, proposed, decided and replaced - are at the head of `decisions.md`.
