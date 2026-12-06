# Diagrams

Source files for architecture diagrams. One diagram per file; the file name describes content and view:

| File | Content | Embedded in |
|---|---|---|
| `context-system-context.mmd` | System context | `overview.md`, section 3 |
| `building-blocks-crates.mmd` | Crates and allowed dependencies | `components.md` |
| `runtime-control-cycle.mmd` | One control cycle in the service | `overview.md`, section 6.1 |
| `runtime-lifecycle.mmd` | Start, sleep, wake-up, stop | `overview.md`, section 6.2 |
| `deployment-processes.mmd` | Processes, sessions, files | `overview.md`, section 7 |
| `safety-faults.mmd` | Reaction to faults | `security-model.md`, section 2.2 |
| `ipc-connection.mmd` | Connection set-up and rights check | `ipc.md`, section 1 |

The diagrams are Mermaid (`.mmd`), because it can be versioned and embedded in Markdown. The `.mmd` file is the source; the documents contain a copy in a Mermaid code block so that the hosting platform renders it directly. On changes, adjust both. All diagrams have been checked with Mermaid 11. Exports (`.svg`, `.png`) are not checked in but generated during the documentation build.
