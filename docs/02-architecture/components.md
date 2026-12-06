Status: In review | Updated: 2026-12-05

# Components and crates

Cut of the Cargo workspace, responsibilities and dependency rules. Basis: ADR-0001, ADR-0002, ADR-0005, ADR-0006, ADR-0009, ADR-0012, ADR-0218.

## 1. Overview

Source: `diagrams/building-blocks-crates.mmd`

```mermaid
flowchart TB
    subgraph bins["Binaries – Windows, without unsafe"]
        daemon["hwcockpitd<br/>service"]
        cli["hwcockpit<br/>CLI"]
        ui["hwcockpit-ui<br/>window and tray, egui"]
    end
    subgraph uicore["Without egui – forbid(unsafe_code)"]
        uicorebox["hwcockpit-ui-core<br/>pipe, typed requests, a page's logic"]
    end
    subgraph neutral["Platform-neutral – forbid(unsafe_code)"]
        engine["hwcockpit-engine<br/>sensors, curves, control"]
        ipc["hwcockpit-ipc<br/>protocol, codec"]
        config["hwcockpit-config<br/>model, schema, migration"]
    end
    subgraph windows["Windows – unsafe with SAFETY comment"]
        hw["hwcockpit-hw<br/>hardware access"]
        platform["hwcockpit-platform<br/>service, pipe ACL, token, power"]
    end

    daemon --> engine
    daemon --> ipc
    daemon --> config
    daemon --> hw
    daemon --> platform
    cli --> ipc
    cli --> config
    cli --> platform
    ui --> uicorebox
    ui --> ipc
    ui --> config
    ui --> platform
    uicorebox --> ipc
    uicorebox --> config
    uicorebox --> platform
    hw --> platform
    engine --> config
    ipc --> config
```

## 2. Crates

| Crate | Kind | Responsibility | `unsafe` |
|---|---|---|---|
| `hwcockpit-hw` | Library | Hardware access: PawnIO binding, Super I/O, EC, SMBIOS and board tables, CPU (MSR, SMN), GPU (NVAPI, NVML, ADLX), drives (storage IOCTLs, NVMe health page, ADR-0033), RAM, network (`GetIfTable2`, ADR-0035). Detection, reading, writing with a backup of the original state and `restore()`. Vendor DLLs loaded dynamically. **Does not know the engine** – a hardware library usable on its own (ADR-0001). | allowed |
| `hwcockpit-platform` | Library | Windows system functions without a hardware connection (ADR-0012): service helpers (privilege list, SID type, recovery actions), pipe transport with a DACL for server and client, identity and rights of the client, power notifications, ACLs, process hardening (DLL search paths). In two parts (ADR-0230): what the window and the command line need of the desktop - notifications, file dialogs, the look, the language, the tray's pictures, autostart, elevation - lies under `hwcockpit_platform::desktop` (`crates/hwcockpit-platform/src/desktop.rs`), the rest is what the service may use; the service's sources never name `desktop`, held by the test `the_service_names_no_desktop_function` (`crates/hwcockpitd/src/main.rs`). Also the binding to the WLAN service through `wlanapi.dll` (`crates/hwcockpit-platform/src/wireless.rs`, ADR-0279), which `hwcockpit-hw` makes the radio's readings of and the window will search the networks in range with - it lies here because the window may hold it and must never hold the hardware layer. Provides only safe functions. | allowed |
| `hwcockpit-config` | Library | Persistent configuration model (`serde`), migration chain, validation (ADR-0008). The JSON schema of ADR-0008 is `crates/hwcockpit-config/config.schema.json`, generated from the types behind the feature `schema` by the test in `crates/hwcockpit-config/src/schema.rs`, which `scripts/test.ps1` runs. Knows neither runtime nor hardware. | forbidden |
| `hwcockpit-engine` | Library | Runtime model for sensors and controls, custom sensors, curves, control parameters, calibration logic, emergency rule. Defines the `Backend` trait and provides a `MockBackend`. Pure calculation without I/O. | forbidden |
| `hwcockpit-ipc` | Library | Protocol (ADR-0006): JSON-RPC 2.0 types for methods and notifications, codec with a length prefix, client and server generic over `AsyncRead`/`AsyncWrite`, protocol version, error codes. No transport. The protocol's OpenRPC document of ADR-0232 is `crates/hwcockpit-ipc/openrpc.json`, generated from the table of methods and the messages' types behind the feature `schema` by the test in `crates/hwcockpit-ipc/src/schema.rs`, which `scripts/test.ps1` runs. | forbidden |
| `hwcockpitd` | Binary | Service (ADR-0005): life cycle, control loop, watchdog, adapter `hwcockpit-hw` → `Backend`, file and external sensors, configuration storage (atomic, backups), IPC server with rights check, history buffer, leases. | forbidden |
| `hwcockpit` | Binary | CLI (F-043), console subsystem: status, load, export and check the configuration, profiles, release controls, Manage actions with elevated rights, show or hide the UI window. Speaks German or English, chosen at its start by `HWCOCKPIT_LANG` or the window's language (`crates/hwcockpit/src/language.rs`, the catalogue in `crates/hwcockpit/src/words.rs`; ADR-0240). | forbidden |
| `hwcockpit-ui` | Binary | The window in egui, drawn by wgpu (ADR-0218), GUI subsystem: dashboard, curve editor, history charts, settings, the catalogue in German and English (`crates/hwcockpit-ui/src/words.rs`), tray, autostart, single instance, pipe client (`bridge.rs`), notifications, UI preferences. **Planned:** the update check of ADR-0005, not before 1.0 (ADR-0227). | forbidden |
| `hwcockpit-ui-core` | Library | What of the window does not depend on egui (ADR-0226): the pipe to the service (`crates/hwcockpit-ui-core/src/bridge.rs`), the pages' questions typed by the protocol's methods (`requests.rs`), what Windows says of the service (`service.rs`), the wake function in place of the event loop's proxy (`wake.rs`), the logic of the calibration, the proof run and a few figures, and what was begun on the page of profiles and curves and not yet acted on - the questions for a new custom sensor, an input picked for a custom sensor or a mix curve, the fans ticked for a curve -, which outlasts the frame and a window closed to the tray (`curve_picks.rs`; tests `choices_not_acted_on_yet_outlast_the_tray` in `crates/hwcockpit-ui/src/shell/state.rs` and `an_input_picked_for_a_mix_curve_comes_to_its_button_and_outlasts_the_tray` in `crates/hwcockpit-ui/src/pages/curve_editor.rs`). Used by `hwcockpit-ui` alone, no interface for others (ADR-0204). **Planned:** the model, the words, the curves, the charts' geometry, the made-up service and the preferences (ADR-0226); each still depends on something drawn or on the window's other modules. | forbidden |

## 3. Dependency rules

1. **No cycles.** Only the edges from the diagram are allowed.
2. **Platform-neutral:** `hwcockpit-engine`, `hwcockpit-config` and `hwcockpit-ipc` depend neither on `windows`/`windows-sys` nor on `hwcockpit-hw` or `hwcockpit-platform`. CI additionally checks this with `cargo check` for a non-Windows target.
3. **`unsafe`** only in `hwcockpit-hw` and `hwcockpit-platform`, every block with a `// SAFETY:` comment. All other crates set `#![forbid(unsafe_code)]` (ADR-0012).
4. **No egui below the window's drawing:** `hwcockpit-ui-core` depends on neither egui nor winit nor wgpu, nor on anything that brings one of them (ADR-0226, `crates/hwcockpit-ui-core/Cargo.toml`); `hwcockpit-ui` depends on it, never the other way round.
5. **Hardware only in the service:** only `hwcockpitd` depends on `hwcockpit-hw`. UI and CLI never access hardware directly.
6. **`hwcockpit-hw` stays independent of everything but the platform:** the translation into the engine's `Backend` trait lives as an adapter in `hwcockpitd`, not in `hwcockpit-hw`. Its one edge inside the workspace is to `hwcockpit-platform`, for the binding to the WLAN service that the window must be able to hold as well (ADR-0279, `crates/hwcockpit-hw/Cargo.toml`); it depends on no other crate here, and nothing of the engine, the protocol or the configuration reaches it.
7. **Vendor DLLs** are loaded dynamically; a missing DLL only deactivates the affected backend and produces a warning (AGENTS.md, rule 8).
8. **Errors:** `thiserror` in libraries, `anyhow` only in binaries (`05-development/conventions.md`).

## 4. Central interfaces (sketch)

A sketch for orientation, not binding; the final form emerges in M1 with tests.

The interface splits into a reading and a writing side (ADR-0060). Whoever only reads implements `SensorSource` and stops there – "read-only" is thereby a property of the type and not a comment. Only the reading side may go onto a sampler thread, because nothing about it can move a fan.

```rust
/// Source of sensors. Implemented by processor, graphics, drives,
/// network and memory – and as half the job by everything that also writes.
pub trait SensorSource: Send {
    /// Stable prefix of the IDs of this source, e.g. `lpc/nct6798d`.
    fn id(&self) -> &str;
    /// Determine sensors and controls – at start-up and after waking up.
    fn enumerate(&mut self) -> Result<Inventory, BackendError>;
    /// Read all sensors. Missing values are marked as invalid, not left out.
    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError>;
}

/// A source that can also be written: the mainboard chip, the
/// simulator, later external controllers and a plugin host (ADR-0009).
pub trait Backend: SensorSource {
    /// Set the target value. The original state is saved before the first write.
    fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError>;
    /// Hand the control back to the hardware or BIOS.
    fn restore(&mut self, control: &ControlId) -> Result<(), BackendError>;
}

impl Engine {
    /// One control cycle: pure calculation without hardware access, fully
    /// testable with synthetic readings and simulated time.
    pub fn step(&mut self, readings: &Readings, now: Instant) -> Vec<ControlCommand> { /* … */ }
}
```

## 5. Concurrency in the service

No asynchronous runtime: ordinary operating system threads, a `Mutex` around what is written, and one small record under its own lock for each source that is only read (ADR-0060).

- **The engine calculates in time and not in passes** (ADR-0060). Every pass is told how much time has passed since the last one; rates are percentage points per second, deadlines are seconds. A pass is not a unit: its length is `general.cycle_ms`, and the loop waits that out *after* its work. The time span is capped at five cycles – a gap in which the loop did not run is not time in which a condition held, because nobody was looking. Evidence: `hwcockpit_engine::model::Step`, test `a_shorter_cycle_does_not_change_what_a_configuration_does`.
  - **Two counters stay counters:** the patience of the watchdog and the grace period after a standstill. The security model gives the reason – time that has passed is no sign of life, only a pass is one, and a counter cannot be fooled by a jumping clock.
- **Control loop** in a thread of its own. In the cycle it reads only the mainboard chip itself – an LPC register sequence, short and rightly kept under the lock – and copies the samplers' snapshot for everything else. Evidence: `crates/hwcockpitd/src/control.rs`, `Regulating::read`.
- **Samplers**, one thread per source that is only read: processor, graphics, NVIDIA, memory, drives, network. Each reads at its own pace and stores value and time. A read that does not come back – a hard disk spinning up is the textbook case – hangs alone; its values become `Stale` after three passes and thereby run into the error behaviour of ADR-0025. Evidence: `crates/hwcockpit-engine/src/sampling.rs`.
  - **The processor is read in two parts, on two threads** (ADR-0140). What the emergency rule needs - the package's temperature, its power, the loads - is one part: a call or two, bound to no core. The temperature, voltage and clock of every core are the other, because reading them means binding the thread to each core in turn, and under load that took seconds. A source hands out its slow part (`SensorSource::slow_part`), the sampler gives it a thread and a record of its own, and one goes stale without the other; the sensors stay in the source's inventory, in their places. Evidence: `crates/hwcockpitd/src/cpu.rs`, `Cores`; tests `a_part_inside_a_read_leaves_its_source_fresh` (`sampling.rs`) and `with_the_cores_taken_a_pass_asks_for_the_package_alone` (`cpu.rs`).
  - **The thread that reads the emergency rule's source runs a step above normal**, as the control loop does, and no other sampler does (ADR-0141). Under a load that occupied every processor, readers at the ordinary priority had passes of seconds whether they bind to cores or not, and the loop strayed by 66 ms. A source says that its reading is waited for (`SensorSource::waited_for`), and the sampler does on that thread what it was handed (`Sampling::start_with`; `rule_source_comes_first` in `crates/hwcockpitd/src/startup.rs`; `rule_source_thread_comes_first` in `crates/hwcockpit-platform/src/pace.rs`). Tests: `only_the_thread_of_a_source_that_is_waited_for_comes_first` (`sampling.rs`), `the_rule_source_thread_gets_the_loops_step_and_no_more` (`pace.rs`). **Measured once**, on 2026-10-12 on the notebook (ASUS Vivobook S 16, Core Ultra 7 155H, 16 cores) under the same load - three runs of the unit tests at once and the window's tests beside them, for some ten minutes: no pass of that thread over a second, where there had been sixteen, and the rule kept its source, which it had lost twice before. The same run shows that the step would not help the other readers. A program of its own, measuring at three priorities at once for 594 s, found a one-second wait coming back up to 1992 ms late at the ordinary priority, 27 ms one step above and 20 ms at the highest; binding to the 16 cores in turn took over three seconds 13 to 16 times at every priority, its longest 12.5 to 12.8 s at all three; and `GetIfTable2`, called once a second, took over 100 ms 172 to 234 times at every priority. On the idle machine both take 2 ms.
  - **A pass that outlives its interval is said**, with how long it took (`Report::slow`; `Word::Slow` in `crates/hwcockpitd/src/control.rs`): as information, and as a warning where it took longer than its values keep. A source inside a read past that is warned of once, not once a pass (test `a_source_inside_a_read_is_said_once_and_said_to_be_back_once`).
- **Hardware lock** only for writes and the LPC register sequences now. That way the three paths by which the fans come back – stop, sleep, watchdog – no longer hang on any read. Evidence: the test `a_source_stuck_inside_a_read_stops_neither_the_loop_nor_the_hand_back` in `crates/hwcockpitd/src/main.rs`.
- **IPC server** in threads of its own, one per connection, without an asynchronous runtime. It never takes the hardware lock, but reads from a board that the loop writes (`ipc.md`). An overloaded IPC side cannot block the control.
  - **The service no longer looks, it sleeps**. A connection thread looked every 20 ms, the client every 5 ms – fifty and two hundred wake-ups per second respectively, measured from a program whose job is to show a machine at idle. Now the three things a quiet connection waits for are all handles: the read lies with the kernel (`FILE_FLAG_OVERLAPPED`), the control loop sets an event when it publishes a cycle, and `Stopping` has carried its own since ADR-0060. `WaitForMultipleObjects` gets the three, and the thread costs nothing until one of them occurs. Evidence: `crates/hwcockpit-platform/src/waitable.rs`, `until_any`; `crates/hwcockpit-platform/src/pipe.rs`, `PipeConnection::wait_for_bytes`; `crates/hwcockpitd/src/ipc/transport.rs`, `sleep_until_something_happens`. Tests: `a_connection_sleeps_until_a_message_arrives` and `something_other_than_the_pipe_can_end_the_wait`.
    - **One clock remains**, and only one: `IDLE_LOOK`, one and a half cycles. Nothing in the protocol needs it – requests, frames and the stop wake things up by themselves. It is needed for `overstayed`, the deadlines from ADR-0061, because a connection that says nothing at all cannot be measured by anything it does. Once every one and a half seconds instead of fifty times a second.
    - **The order within the pass is part of the point:** first reset the event, then read the state, then sleep. The other way round, a connection swallows the cycle that was published between reading and resetting – a chart that stands still for one and a half seconds without anybody finding out why.
    - **The buffer belongs to the kernel** as long as a read is in progress. `PipeConnection::drop` fetches it back with `CancelIoEx` and waits with `GetOverlappedResult` until the kernel is done before anything is freed. Test: `a_connection_may_be_dropped_while_a_read_is_outstanding`.
  - **The client keeps pausing,** with a waiting time growing from 1 ms to at most 50 ms (`crates/hwcockpit-ipc/src/waiting.rs`, `Backoff`). It is platform-neutral and has no handles; a quiet quarter of a second there is ten looks instead of fifty. The same `Backoff` is the fallback in the service when no events can be created.
  - **And less work per look.** Building a frame is one lookup per sensor and one string per control; at a 20 ms tick and one cycle per second, forty-nine of fifty frames were built and thrown away. The number now decides before building, under the same lock – likewise for the news of a calibration and for the revision of the configuration. The frame of a cycle is built and encoded only once, by the first connection that wants it; every further one sends the same bytes. Evidence: `crates/hwcockpitd/src/ipc/board.rs`, `Board::frame_after`; `crates/hwcockpitd/src/ipc/transport.rs`, `push_what_changed`, tests `a_frame_already_sent_is_not_built_again` and `news_already_passed_on_is_not_copied_again`.
  - **Measured, not estimated.** Measured against NF-004, on the development machine on 2026-09-30: a quiet second cost 189 wake-ups at a fixed 5 ms, 50 at a fixed 20 ms, 25 with `Backoff`. The expensive part was never the interval but the work per look – building a frame 11 680 ns against 9.6 ns for comparing a number, a factor of 1200; at a cheap look even 189 looks a second are 0.0002 % of a core.
- **Configuration lock: two locks instead of one**. The loop asks for the revision on every pass, every client every 20 ms – and saving means a backup copy, thinning out the old copies, two flushes and a durable rename. That ran under the same lock, so a slow disk slowed down the control. Now: a gate at which only writers queue, held from the first look at the configuration until the new one takes effect; inside it the read lock is taken twice, briefly, with the disk in between. The gate at the same time replaces what the read lock did on the side – two simultaneous writers would otherwise not just lose a change but both run onto `config.json.new`, which is created exclusively. Evidence: `crates/hwcockpitd/src/settings.rs`, `Settings::writing` and `Writable::commit`, tests `a_reader_does_not_wait_for_a_writer` and `two_writers_do_not_lose_each_other_s_change`.
  - **The loop no longer writes the places itself.** When a drive comes or goes, the change goes to a thread that does nothing else (`write_places_beside_the_loop`). The message carries nothing: whoever writes reads the places at the moment their turn comes – so a late message writes what is true and not what was. At start-up and in tests the caller writes itself, because there is no loop to hold up there.
  - **One exception, with a reason:** saving at the end of a calibration stays on the loop. The answer to the client depends on whether it worked; handing it off would mean announcing a calibration before it is saved. Evidence and reasoning: `crates/hwcockpitd/src/calibrating.rs`, `Calibrating::store`.
- **Watchdog** in a thread of its own; monitors the heartbeat of the control loop and triggers `restore()` (`security-model.md`).
- **Tick and priority** (NF-003: jitter < 100 ms, ADR-0060). The control thread keeps its time via a periodic `CreateWaitableTimerExW` with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` and asks for `THREAD_PRIORITY_ABOVE_NORMAL` – one step above normal and no further. It waits on the timer **and** on the stop condition at the same time (`WaitForMultipleObjects`), for which `Stopping` carries an event next to its condvar: a condition variable is not a handle. Periodic and not re-armed after each pass, so that the duration of a pass does not shift the period.
  - **Fallback in two stages:** if the system does not know the resolution flag (before Windows 10 1803), the same timer is taken without it – then it ticks at the scheduler's 15.6 ms. If there is no timer at all or no event, the loop waits on the condvar as before ADR-0060. Which stage applies is stated in one line at start-up (`timing`).
  - **Measured** on the test machine on 2026-09-29: a wait asked for 1.0 ms took 15.4 ms on average (worst 16.1) with the ordinary timer and 1.55 ms (worst 1.81) with the high-resolution one; a wait asked for 15.6 ms took 23.3 ms (worst 31.2) against 15.96 ms (worst 16.2) - the ordinary timer rounds up to the scheduler's tick and now and then hits only the one after. Against NF-003's 100 ms of jitter for a whole cycle, the ordinary timer spends up to 16 % of it on the wait alone, the high-resolution one under 1 %.
  - Evidence: `crates/hwcockpit-platform/src/pace.rs`, tests `the_machine_gives_a_high_resolution_timer` and `a_stop_ends_the_wait_at_once`.
- **Shared bus locks:** HardwareCockpit takes the system-wide mutexes of the shared mutex convention for the shared buses – `Global\Access_ISABUS.HTP.Method` for the Super I/O connection and `Global\Access_PCI`. Processes that follow the same convention therefore never use a bus at the same time. Evidence: `crates/hwcockpit-hw/src/motherboard/bus_lock.rs`, `ISA_BUS_MUTEX` and `PCI_BUS_MUTEX`, with the LHM citation in the module header. That a process outside HardwareCockpit still changes the chip while the service is not looking is caught by the look afterwards (ADR-0065; `motherboard/takeover.rs`, `look_again`).

### 2b. The cut of the service (ADR-0070)

`ipc.rs` had 3 114 lines of production code and mixed transport, session, rights, routing, handlers and the state of the control loop. Since 2026-10-01 it is a directory:

| Module | What is in it |
|---|---|
| `ipc/board.rs` | The board that the loop writes and the clients read: `Board`, `Published`, `frame_after`, `status` |
| `ipc/rights.rs` | The rights model from ADR-0006 in one place: `rights_of`, `guarded`, `permitted`, the method lists `WRITING` and `REGULATION` |
| `ipc/session.rs` | A conversation and its deadlines: `Session`, `overstayed`, the quota per account and the two places kept for a session with `manage` (`Clients`, `Place`, `Refused`; ADR-0264) |
| `ipc/transport.rs` | The pipe and one thread per conversation: `start`, `accept_until_stopped`, `converse`, `push_what_changed`, `sleep_until_something_happens` |
| `ipc/handlers/sensors.rs` | The layout, the history, the lists of drives and interfaces |
| `ipc/handlers/report.rs` | The questions about the service itself: handshake, `system.status`, `system.info`, log, diagnostic report |
| `ipc/handlers/config.rs` | Read, check, write, import, reload, restore a backup – and `store`, through which every write path goes |
| `ipc/handlers/controls.rs` | What a client may say about the fans: assign a curve, take an output back, switch profile |
| `ipc/handlers/calibration.rs` | Measure an output and find out which fan hangs on it |
| `ipc.rs` | The types and the routing: `Service`, `Facts`, `Rescan`, `Reclaim`, `Release`, `dispatch`, `admitted`, `route` |

Measured on 2026-10-01, production code only:

```
ipc.rs                 445   (before 3 114)
ipc/handlers/config.rs     649
ipc/transport.rs           525
ipc/board.rs               363
ipc/handlers/controls.rs   357
ipc/handlers/calibration.rs 354
ipc/session.rs             214
ipc/handlers/report.rs     176
ipc/rights.rs              128
ipc/handlers/sensors.rs    115
```

**`ipc.rs` is now what its name says** (called `ipc/mod.rs` until ADR-0152 put every module with submodules beside its folder): the shared types and the table that decides who answers. What the answer is, is in the handlers.

### And the service itself

| Module | What is in it |
|---|---|
| `startup.rs` | Everything that happens once: open driver, chip, processor, graphics; which of them may be driven and which only read; the facts for the diagnostic report |
| `graphics.rs` | The trait the graphics classes share - Intel in the processor (`gpu.rs`), NVIDIA (`nvidia.rs`), AMD (`amd.rs`) - and their list in order, which the start, the places, `system.info` and the report go through (ADR-0178) |
| `control.rs` | The control loop: read, decide, write, publish, once per cycle. Plus the watchdog and catching a panic |
| `control/places.rs` | Writing the places into the configuration, and the thread that keeps that away from the loop |
| `main.rs` | The life cycle: arguments, service binding, panic hook, loading the configuration, plugging it all together in `serve` |

Production code on 2026-10-01, after the whole cut:

```
control.rs   976      main.rs before  1 900
main.rs          738      ipc.rs  before  3 114
startup.rs       677
ipc.rs       445
control/places.rs 121
```

**No file of the service carries more than a thousand lines of production code any more.**

**What the cut did not resolve:** the tests. `ipc.rs` still carries around 2 400 lines of them, because most go through `dispatch` and are thus integration tests of the routing, not tests of a handler. Moved along are those that call a function directly – `marked`, `from_another_machine`, `saved_copies`, the round trip over the pipe.

Two things the cut improved along the way, rather than just moving them:

- The parent module reached into `Published` to read two numbers. Now there are `Board::seq` and `Board::layout_number`, and `read`/`write` are private to `board.rs` again.
- The fields of `Session` are open **within** `ipc` and nowhere else. Before, they were private to a file with three thousand lines.

## 6. Workspace layout

```
hwcockpit/
├── Cargo.toml                 # workspace, shared lints, profiles, publish = false
├── crates/
│   ├── hwcockpit-hw/
│   ├── hwcockpit-platform/
│   ├── hwcockpit-engine/
│   ├── hwcockpit-config/
│   ├── hwcockpit-ipc/
│   ├── hwcockpitd/
│   ├── hwcockpit/
│   ├── hwcockpit-ui-core/      # what of the window does not depend on egui (ADR-0226)
│   └── hwcockpit-ui/           # the window and the tray (egui), icons, kept pictures
├── fixtures/                  # register dumps
└── docs/
```

## 7. Features and operating modes

- **Feature `hw-tests`** (`hwcockpit-hw`, `hwcockpitd`): tests against real hardware, manual only, with admin rights and explicit approval.
- **Proposal: `hwcockpitd --console --mock`** – service without hardware with `MockBackend` on a pipe of its own (`hwcockpit-dev`). Enables UI development, IPC and long-running tests (`06-quality/test-strategy.md`) without admin rights and without risk to real fans.
- **Without a switch** – `hwcockpitd` registers with the service control manager. Started by hand, this ends with a pointer to `--console`, not with a Windows error number.
- **`hwcockpitd --console`** – the same body in a console window. Ctrl+C and closing the window end it the way a service stop does. On closing, the console handler keeps the process open for up to 4.5 s for this (`security-model.md`).
- **One run at a time** (ADR-0248): the service, `--console`, `--rehearse` and `--restore-only` take the machine-wide lock `Global\HardwareCockpit.Service` before anything else; a second one ends at once with code 13, `--restore-only` after waiting up to 10 s (`crates/hwcockpit-platform/src/run_lock.rs`, `patience_for` in `crates/hwcockpitd/src/main.rs`; `security-model.md`, "one run at a time"). `--uninstall` takes it once it has stopped the service, waiting as `--restore-only` does, and ends with 13 before it hands anything back where another run holds it (`uninstall` in `crates/hwcockpitd/src/install.rs`, decided on 2026-11-15).
- **`hwcockpitd --rehearse`** – demonstrates once what is otherwise only visible in tests: a calibration, the standby path and the standstill. Ends by itself and does not regulate.
- **`hwcockpit-ui`** – the window. Connects to the service on its own and keeps trying after a loss of connection; without a service it shows that instead of staying empty.
- **`hwcockpit-ui --minimized`** – starts with only the tray icon, without a window. That is the command the autostart entry runs.
- **A second start** does not open a second window but brings the existing one to the front (single instance per logon session).
- **`hwcockpit-ui -ToastActivated -Embedding`** - how Windows starts the window for a press on one of its notifications in the notification centre, through the COM class the installer registers (ADR-0245). The process takes the press from the class, tells a running window where it leads and ends, or becomes the window and opens there; a start that brings no press it knows ends at once (`started_by_windows` and `receive` in `crates/hwcockpit-platform/src/desktop/activator.rs`, `activated` and `hand_over` in `crates/hwcockpit-ui/src/window.rs`; tests `a_start_by_windows_is_known_by_its_arguments` and `a_press_hands_back_what_the_toast_carried` in `activator.rs`). **Planned:** tried on an installed package.
- **`hwcockpit status | sensors | watch | config | log-level | event-log | embedded-controller | smu-table | asus-fans | report | version`** – the command line against the running service. Exit codes: 0 OK, 1 error, 2 usage, 3 service not reachable. Every word a command takes is English since 2026-10-21 (`on|off`, `error|warn|info|debug`, `automatic|manual|disabled`); the German words taken before are still read and not shown in the help (`usage_lines` in `crates/hwcockpit/src/main.rs`, test `the_help_shows_only_the_english_words`).
- **`hwcockpit report [<file>]`** (ADR-0187) – the quick hardware report of the running service (`diagnostics.report`, right "Bedienen"), written to the file or to `hwcockpit-report-<token>.txt` in the current folder. **`hwcockpit report --detailed [--load] [--firmware] [--registers] [--seconds N] [<file>]`** starts the service's binary beside the command line elevated - `hwcockpit-service.exe`, in a build from Cargo `hwcockpitd.exe` - with `--diagnose --measure`, waits the run's length (60 s, 120 s with `--load`, or N from 1 to 3600) and 60 s more, and names the file `hwcockpit-report-detailed-<token>.txt` after the token in its header. It says beforehand how long it takes and what each flag set does, and ends with 1 for a declined prompt, a missing binary, a failed run and one still running (`crates/hwcockpit/src/report.rs`; tests there).
- **`hwcockpitd --restore-only`** – hands all controls back using the saved original state and exits; used by the recovery action and the uninstaller (`security-model.md`). A control whose hand-back is refused runs at 100 %, the state file keeps its original, and the run ends with code 4 (ADR-0078; `Driver::full_where_not_handed_back` in `crates/hwcockpitd/src/restore.rs`, called from `crates/hwcockpitd/src/recovery.rs`).
- **`hwcockpitd --install`** (ADR-0029, admin rights) – copies itself as `hwcockpit-service.exe` and, if present beside it, `hwcockpit-cli.exe` and `hwcockpit-ui.exe` to `%ProgramFiles%\HardwareCockpit\`, registers the copy as the service `HardwareCockpit` and starts it. The program that runs is what is installed, under the installed name, not a neighbour of that name (ADR-0130; `install` and `copy_programs` in `crates/hwcockpitd/src/install.rs`, test `the_program_that_runs_is_installed_not_a_neighbour_of_the_service_s_name`); a `hwcockpitd.exe` left by an installation from before is removed once the new file is registered (`retire_former`). A second call stops the service, copies again, updates the registration and starts it again.
- **`hwcockpitd --uninstall`** (ADR-0029, admin rights) – stops the service, hands back, like `--restore-only`, whatever a state file still names, and removes the registration; with code 4, or 10 where the saved state cannot be believed in a data folder that is not the service's own, it stays. Removed beside such a folder, it ends with 11, so that the installer does not delete it (ADR-0222). Programs and data folders stay.
