Status: Valid | Updated: 2026-12-05

# Fuzzing

The service reads input that does not come from HardwareCockpit, and all of it as LocalSystem. Two parsers take it from accounts and files:

- **`hwcockpit_ipc::Decoder`** – four bytes of length, then that many bytes of UTF-8 JSON, in arbitrary chunks from the pipe. Every interactively signed-in user may connect (ADR-0006).
- **`hwcockpit_config::from_json`** – `config.json` at every start and every `config.reload`, plus everything an import sends over the pipe. Threat T5 in the security model.

Two decoders take it from hardware that is not HardwareCockpit's to trust:

- **`hwcockpit_hw::controller::Family::decode`** – the report of an external controller on the USB bus, every cycle (ADR-0015), from a device that may be broken or not what its identifiers say.
- **`hwcockpit_hw::memory::firmware`** – the firmware's SMBIOS table for the memory modules and the board: structures whose lengths and strings the firmware chooses.

A panic in any of them takes control down with it (ADR-0052). That is the reason for this page.

## Two instruments, and why there are two

| | Where | Runs when | Cases |
|---|---|---|---|
| **libFuzzer** via `cargo-fuzz` | `fuzz/fuzz_targets/` | by hand, or the job `fuzzing` of `.github/workflows/heavy.yml` | millions, coverage-guided, with a growing corpus |
| **`proptest`** | `crates/*/tests/untrusted_input.rs` | in `scripts\test.ps1`, at every commit | thousands, unguided |

libFuzzer is the better instrument and needs a nightly toolchain. `rust-toolchain.toml` deliberately pins **1.99.1 stable**, so that everyone builds the same thing. A fuzz run is therefore an action, not part of the gate – and a tool that only runs by hand rarely runs.

Hence the same questions twice: once thoroughly and on request, once superficially and always. The `proptest` half catches the regression with the person who caused it; the libFuzzer half finds what nobody thought of.

## The fuzz targets

| Target | What goes in |
|---|---|
| `codec` | Arbitrary bytes in arbitrary chunks; the first byte determines the chunk size, so that one input covers "everything at once" and "byte by byte" |
| `request` | Arbitrary text as a JSON-RPC request, response and notification |
| `config_json` | Arbitrary text as configuration; what is accepted must pass validation and survive the write-read round trip |
| `hid_reports` | Arbitrary bytes as a controller's report; the first byte picks one of the families of `hwcockpit_hw::controller::Family` (every variant), the rest is the report, its id first |
| `smbios` | Arbitrary bytes as the table `GetSystemFirmwareTable('RSMB')` returns, read for the modules, the board and the firmware's version |

`hid_reports` and `smbios` depend on `hwcockpit-hw`, which builds on Windows only - as the fuzzing does anyway (below). The two families read value by value rather than report by report, the Razer controller and the Corsair supplies, refuse a report at once in `Family::decode`; their decoders (`razer::decode_speed`, `corsair_psu::decode`) have no target yet.

## The corpus

`fuzz/corpus/<target>/` holds the seeds a run starts from, checked in and made from what the repository already holds, so that no seed names a person or a machine:

- `codec`, `request`: the requests and answers of `hwcockpit-ipc`'s own examples and tests (`codec.rs`, `rpc.rs`), as frames fed whole, byte by byte and two at once;
- `config_json`: four configurations from `hwcockpit-config`'s tests (`src/lib.rs`), the documented shape among them;
- `hid_reports`: the Aquaero's status report (`docs/03-hardware/register-dumps/aquaero-2026-09-20.txt`, its serial number set to nought there), behind the byte that picks the Aquaero;
- `smbios`: the three SMBIOS tables of `docs/03-hardware/register-dumps/`, serial numbers and asset tags replaced there.

A run adds what it finds new to the same folder, and the corpus may grow along (`.gitignore`). `fuzz/corpus/.gitattributes` keeps every file of it bytes: a line end turned into two would make a seed another input.

`fuzz/` is **not a workspace member** (`exclude` in the root `Cargo.toml`): `libfuzzer-sys` needs nightly, and as a member it would make every stable `cargo build --workspace` fail.

## What reaches `dispatch`

The targets end where the request is parsed. What the service then does with it is decided in `dispatch` (`crates/hwcockpitd/src/ipc.rs`) and the handlers behind it, and no fuzz target reaches it: `hwcockpitd` is a program and not a library, so a target cannot call into it. Cutting the crate into a library and a program for that was weighed and left for later (ADR-0213).

What searches there instead is the property test `no_request_makes_the_dispatcher_panic` next to `dispatch`:

- **The methods** are taken from the protocol's own list (`hwcockpit_ipc::methods::ALL`), so that a method added later is in it, mixed with made-up names. `diagnostics.report` is left out: it reads the hardware.
- **The parameters** are small and odd in nine cases of ten; in the tenth one of the keys the handlers read carries a string of up to some 3.5 MB, an array of up to 200 000 elements, or objects nested up to 120 deep. A request over `MAX_FRAME_BYTES` is not sent, as the decoder would refuse it first.
- **Every answer within two seconds** (`ANSWERED_WITHIN`): a handler that holds the machine for long on a large request stalls the control loop, and past five cycles the watchdog hands every fan back to the board.
- **The number of cases** comes from `HWCOCKPIT_DISPATCH_CASES`: 256 at every run of `scripts\test.ps1`, 20 000 in a release build in the job `dispatcher` of `.github/workflows/heavy.yml`.

The test is unguided: a fault behind a combination that none of its keys leads to stays where it is.

## Starting a run

```
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --version 0.13.2 --locked
cargo +nightly fuzz run codec
```

The job `fuzzing` of `.github/workflows/heavy.yml` runs every target for five minutes, one step each, from the corpus above. Started by hand like the other heavy runs; written on 2026-11-11 and not run yet - it needs the component below on the machine that runs it.

A run does not end by itself; `-- -max_total_time=300` gives it five minutes. A find lands in `fuzz/artifacts/<target>/` and is repeated with `cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<file>`.

**The first thing a find gets is a test** – in `crates/*/tests/untrusted_input.rs` or next to the code itself, with the input as a fixture. The fuzzer finds; the gate holds.

## On Windows a component is missing

On the development machine `cargo +nightly fuzz build` fails at linking:

```
LINK : fatal error LNK1104: cannot open file
'clang_rt.asan_dynamic_runtime_thunk-x86_64.lib'
```

Under MSVC, libFuzzer needs the sanitizer runtime from the Visual Studio component **"C++ AddressSanitizer"**. Without it the targets compile (`cargo +nightly check --manifest-path fuzz/Cargo.toml` is green), but no program comes out. `--sanitizer none` does not help: then the `__sancov` symbols are missing, which the same runtime brings along.

To be installed via the Visual Studio Installer, under "Individual components". **Not done** – a change to the IDE installation is a local step outside the repository.

It should be said that ASan contributes little here: `hwcockpit-ipc` and `hwcockpit-config` both set `#![forbid(unsafe_code)]` (ADR-0012). What the fuzzing looks for is panics and endless loops, not memory errors. What is missing is not the sanitizer, but the runtime library that libFuzzer itself needs as well.

## What the counter-check showed

The first version of the `proptest` half asserted that no frame larger than `MAX_FRAME_BYTES` comes out. Then the counter-check: check in the decoder removed – **test stayed green**.

The reason: the generator produces at most 512 bytes. A frame over four mebibytes cannot come about at all, so the assertion was unreachable.

What the limit really achieves is something else: an *announced* length above the limit must be **refused at once** and not waited for. Four bytes are enough to announce four gibibytes; a decoder that waits for them holds a slot (threat T11) until a deadline from ADR-0061 ends the connection. That is exactly what `an_announcement_over_the_limit_is_refused_at_once` asserts, and the same counter-check makes it fail – shrunk to `4194305`, the limit plus one.

Evidence: `crates/hwcockpit-ipc/tests/untrusted_input.rs`, `crates/hwcockpit-config/tests/untrusted_input.rs`.
