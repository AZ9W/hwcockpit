Status: Draft | Updated: 2026-12-05

# updates

How a newer HardwareCockpit reaches a machine.

## No update check before 1.0

HardwareCockpit looks for no newer version, and will not before 1.0 (ADR-0227). The info page neither shows nor starts an update check and fetches nothing (`crates/hwcockpit-ui/src/pages/info.rs`, module comment), and the service has no network access by rule (AGENTS.md, rule 7). NF-010 holds that none of the three programs opens a network connection of its own, and that there is no update check before 1.0. **Planned** after 1.0, and decided then: whether a check comes - ADR-0005 placed one, explicit and able to be switched off, in the window -, what it asks, and its default (ADR-0227).

Until then a person learns of a new version, a security fix among them, by looking where the packages are published.

## Installing a newer version

A newer package is run over the installation; nothing is uninstalled in between and HardwareCockpit's data stays as it is (`07-operations/installer.md`, "An update"). Where the new service cannot be set up, the installer puts the previous version back and starts it again (ADR-0227; `PutPreviousBack` in `crates/hwcockpit-ui/windows/installer.nsi`).

## Installing an older version

A package older than the installed version asks first, with "Nein" as the default, and a silent installation takes the default: an older service may not read a configuration a newer one saved, and then runs on its defaults (ADR-0227; ADR-0231; `AskOlder` in `crates/hwcockpit-ui/windows/installer.nsi`).

## Checking a package

A package for others is signed only where a certificate is named, and then its signatures are checked before it is published (ADR-0274); beside it, `SHA256SUMS` names the SHA-256 of the package and of its list of contents (`07-operations/release-process.md`, section 2; `SECURITY.md`, "Checking a package").
