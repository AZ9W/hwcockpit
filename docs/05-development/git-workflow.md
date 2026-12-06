Status: Draft | Updated: 2026-12-06

# Git workflow

- `main` always builds. Development happens on feature branches `feat/<topic>`, `fix/<topic>`, `docs/<topic>`.
- Commits follow Conventional Commits: `feat(hw): NCT6798D fan control`, `fix(engine): hysteresis at min temp`, `docs(decisions): ADR-0297 the info page links to the documentation`.
- Scopes: the crate's name without `hwcockpit-` (`hw`, `platform`, `engine`, `ipc`, `config`, `ui`, `ui-core`), `service` for `hwcockpitd`, `cli` for `hwcockpit`, `installer` for the setup package; for documentation its area (`docs(decisions)`, `docs(guide)`, `docs(legal)`); `ci` for the workflows and `build` for the scripts and the build.
- Hosting: public on GitHub, `AZ9W/hwcockpit`, already before the first version (ADR-0011, ADR-0296).
- Reference requirement IDs in the commit body (`Refs: F-004, NF-001`).
- Versioning: SemVer. Before 1.0 any minor version may break.
- Tags `v0.1.0`; release notes generated from the commits.
