Status: Draft | Updated: 2026-12-06

# Build

> Draft. The parts below are settled.

## Already settled
- Toolchain, workspace manifests, lints, CI commands and build profiles: `rust-guidelines.md`.
- Workspace layout: `02-architecture/components.md`.
- CI: `.github/workflows/ci.yml` on GitHub Actions, on the hosted Windows runner (`windows-latest`): a Windows in English, in UTC, that runs every step with administrator rights. The tests take none of it for granted - the window's read German and a zone of their own (`06-quality/ui-tests.md`, "How they run"), the command line's test of its log holds for an elevated run, which keeps no log in the profile (`crates/hwcockpit/tests/unknown_command.rs`), and a test that needs an account other than the administrators - one whose folder or lock is somebody else's - checks that part only without elevation (`is_elevated` in the tests of `crates/hwcockpit-platform/src/folder.rs`, `crates/hwcockpit-platform/src/run_lock.rs`, `crates/hwcockpitd/src/folders.rs` and `crates/hwcockpitd/src/install.rs`). `scripts/test.ps1` runs the tests with `--no-fail-fast`, so a run names every test that fails, not only those of the first test program.
- Code signing: `scripts\build-installer.ps1 -Thumbprint <SHA-1>` or the environment variable `HWCOCKPIT_SIGN_THUMBPRINT`. The three programs, the uninstaller and the setup package are signed; without a certificate they stay unsigned, with a warning at the end of the run. A package for others is built with `-Release`, which refuses to build from a working tree with changes; without a certificate it builds unsigned and says so (ADR-0274), with one it checks every signature before `SHA256SUMS` is written (ADR-0227; `07-operations/installer.md`, "Building").
- SBOM: every package run writes `HardwareCockpit_<version>_sbom.cdx.json` beside the package, a CycloneDX list of the crates in the three programs, from `cargo metadata` and `Cargo.lock` by `scripts\write-sbom.ps1` - no tool added for it (ADR-0227).
- Debug symbols: the same run builds with `--remap-path-prefix`, so that no build path under a user's profile ends up in a program or a PDB, and packs the three PDBs into `target\release\bundle\symbols\HardwareCockpit_<version>_symbols.zip` with its SHA-256 (ADR-0196). How, and what becomes of the archive: `07-operations/release-process.md`, section 2. The rewriting and the check are in `scripts\build-paths.ps1`, which `build-installer.ps1` and `build-diagnostic.ps1` (the service of the diagnostic bundle, `07-operations/support.md`) both dot-source.

## What goes into the package

`scripts\build-installer.ps1` (ADR-0040, ADR-0219) builds the setup package: the three programs in release with the rewritten paths, `hwcockpit-ui.exe`, `hwcockpitd.exe` and `hwcockpit.exe`, which an installation names `hwcockpit-ui.exe`, `hwcockpit-service.exe` and `hwcockpit-cli.exe` (ADR-0096, ADR-0130); the bundled PawnIO installer, checked against `vendor\pawnio.txt` and the service's minimum version (ADR-0013); the signatures, where a certificate is named; the symbols' archive; and then the package, `target\release\bundle\nsis\HardwareCockpit_<version>_x64-setup.exe` with `SHA256SUMS` beside it, compiled by `makensis` from the project's own script `crates/hwcockpit-ui/windows/installer.nsi`. What the package does - calling `hwcockpit-service.exe --install` (ADR-0040) among it - and how it is built: `07-operations/installer.md`.

### NSIS, a build tool

The package needs **NSIS 3.11 or newer** on the machine that builds it (https://nsis.sourceforge.io): 3.08 brought `!uninstfinalize`, with which the uninstaller is signed, and 3.09 and 3.11 closed two ways for a local account into a setup that runs elevated (CVE-2023-37378, CVE-2025-43715). The script looks for `makensis.exe` where the environment variable `HWCOCKPIT_MAKENSIS` names it, then on the path, then under `%ProgramFiles(x86)%\NSIS`, and stops with a sentence saying so where there is none (`Find-MakeNsis` in `scripts/build-installer.ps1`). Everything else builds and tests without it.

NSIS is a build tool and no dependency of the programs: none of its code is in them. What of it is in the package is the setup's own program (NSIS calls it the stub), the plug-ins the script calls - System, nsExec, UserInfo, LangDLL - and the zlib decompressor, all under the zlib/libpng licence (`COPYING` of the NSIS installation). It asks nothing of a package: that its origin not be misrepresented and that altered sources be marked; an acknowledgement is welcome, not required. So nothing of NSIS is named in `THIRD-PARTY-NOTICES`. The package is compressed with zlib for that reason (`SetCompressor zlib` in `installer.nsi`): NSIS's LZMA module, about a quarter smaller on the same files (16.4 against 12.6 MB, measured on 2026-11-10), is under the Common Public License 1.0, whose terms for passing it on in object form would want a statement in the package.

The window's build script, `crates/hwcockpit-ui/build.rs`, names the build (ADR-0128) and embeds the window's icon, its version resource and its manifest.

## Commands

```
.\scripts\build-installer.ps1            # the setup package for one's own machine: programs, checks, signatures where named, package, list
.\scripts\build-installer.ps1 -Release   # the setup package for others: from a clean tree, signed and checked where a certificate is named (ADR-0274)
.\scripts\generate-notices.ps1           # regenerate the licence list
```
