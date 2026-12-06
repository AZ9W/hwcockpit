Status: Draft | Updated: 2026-12-05

# Security policy

HardwareCockpit installs a Windows service that runs as LocalSystem and, where a machine has none, the PawnIO kernel driver. A fault in it can reach the whole machine. Please report one privately, never in a public issue, a discussion or a pull request.

## Reporting a vulnerability

Reports go through GitHub's private vulnerability reporting: "Report a vulnerability" on the repository's Security tab. Only the project's maintainers see a report there, and the fix is published from it as a GitHub security advisory. There is no e-mail address to report to (ADR-0273).

Report one here:
<https://github.com/AZ9W/hwcockpit/security/advisories/new>

What to expect:

- the receipt of a report confirmed within 7 days;
- a critical fault fixed within 90 days;
- the fix published as a GitHub security advisory, naming the versions affected and the one that fixes it.

A useful report says:

- the version of each program - the info page's "Für Fehlerbericht kopieren" ("Copy for a bug report") puts them on the clipboard;
- what an attacker needs to begin with - an ordinary account on the machine, an administrator account, physical access, nothing;
- what they gain, and the steps that show it.

Leave the diagnostic bundle out of the first message: it holds logs and the configuration of your machine. It can be sent once it is clear that it helps.

## Supported versions

Before 1.0, only the latest release receives fixes. So far there are only pre-releases, the first 0.1.0-alpha.1, and a fix comes as the next one.

## Checking a package

A package for others is built from a commit without changes (`-Release` in `scripts/build-installer.ps1`). It is signed only where a certificate is named, and then every signature is checked before it is published; there is no certificate yet, so a package is unsigned and Windows warns about an unknown publisher (ADR-0274). Whether a package is the one published is then told by its SHA-256, compared with `SHA256SUMS` as it stands where the package was published - a copy that travelled with the package proves nothing about it. Beside it are:

- `SHA256SUMS` - the SHA-256 of the package and of the list below, in the form `sha256sum -c` reads;
- `HardwareCockpit_<version>_sbom.cdx.json` - a CycloneDX list of the crates built into the three programs, each with its version, its declared licence and the SHA-256 Cargo checked it against, and of what the package carries besides them: the PawnIO setup with its pinned version and SHA-256, each PawnIO module built into the service with the SHA-256 of its file, and the archive of the modules' source with its own (`scripts/write-sbom.ps1`);
- where a known advisory of a dependency was let through for this release, `HardwareCockpit_<version>_advisory-exceptions.txt` - each with its number, its reason and the last day it holds. A package is not built while an advisory is named that no such exception covers (ADR-0261).

**Planned:** a release run on a hosted runner that builds, signs and attests where the package was built (ADR-0227).
