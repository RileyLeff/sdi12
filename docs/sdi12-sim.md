# sdi12-sim Product and Technical Specification

Status: design specification for a future public crate. This document describes
the intended end state first. Implementation can be phased, but exported API
should be shaped so later work is additive rather than a migration.

## Purpose

`sdi12-sim` is a host-side simulation, development, and CI layer for the SDI-12
workspace.

It lets developers write real Rust SDI-12 recorder/logger and sensor logic, run
that logic locally on macOS, Linux, Windows, and CI with deterministic virtual
time, inspect the exact virtual wire conversation, inject repeatable faults, and
later move the same logic behind thin hardware target wrappers for ESP32, STM32,
RP2040/Raspberry Pi Pico, Raspberry Pi, or other targets.

The simulator is not a second SDI-12 implementation. Protocol semantics remain
in:

- `sdi12-core`: parsing, encoding, CRC, values, packets, and command grammar.
- `sdi12-recorder`: recorder/master/logger behavior.
- `sdi12-sensor`: responder/sensor/slave behavior.
- `sdi12-bus`: bus capability traits, frame modes, events, durations, and timing
  constants.

`sdi12-sim` models a virtual logical wire, endpoint timing, contention, faults,
and traces. It must not fabricate protocol responses or bypass the real recorder
and responder code paths.

## Non-Goals

- It is not an electrical simulator. It does not model volts, impedance, cable
  capacitance, slew rate, transients, grounding, or power supply behavior.
- It is not a hardware adapter and does not talk to real SDI-12 devices.
- It is not a Pico-as-remote-low-level-adapter bridge. If such a product exists
  later, it should be smart firmware using the real recorder stack and a
  high-level host protocol, separate from `sdi12-sim`.
- It is not a GUI, CLI, waveform viewer, or VCD generator in the core crate.
  Those can consume exported traces later.
- It is not a replacement for hardware validation. A green simulation means the
  logical protocol/timing model is satisfied; it does not prove electrical or
  target-adapter compliance.
- It does not prove analog collision garbling, sub-byte line corruption, UART
  echo handling, voltage thresholds, or interrupt-latency behavior for a real
  adapter.
- It is not a scripted-response mock. The existing `FakeBus` remains the
  one-sided scripted test tool.

## Load-Bearing Preconditions

Before implementation, verify these invariants in the existing crates:

1. All recorder and responder timing, delays, reads, writes, break detection,
   idle detection, and event waits route through `sdi12-bus` traits. There must
   be no direct `Instant::now`, `SystemTime`, `thread::sleep`,
   `embassy_time::Timer`, or equivalent wall-clock calls in protocol state
   machines.
2. `sdi12_bus::Duration` is integer-backed and remains the simulator's time
   unit. The simulator must not introduce floating-point time.
3. Timing thresholds are imported from `sdi12-bus`. The simulator must not
   duplicate protocol timing constants as independent numeric literals.

These are preconditions for deterministic virtual time. If any fail, fix the
core/bus abstraction before writing simulator code.

## Crate Graph

Add a standalone workspace crate:

```text
crates/sdi12-sim
```

Intended dependencies:

```text
sdi12-sim
  -> sdi12-bus, with async enabled
  -> sdi12-core
  -> sdi12-recorder, with async enabled
  -> sdi12-sensor, with async enabled
  -> heapless, for examples, scaffolds, and recorder buffers
  -> serde, optional, for trace serialization
```

`sdi12-sim` is async-first, but it should not expose its own `async` feature.
Instead, its `Cargo.toml` must explicitly enable the existing dependency
features it needs:

```toml
sdi12-bus = { workspace = true, features = ["async"] }
sdi12-recorder = { workspace = true, features = ["async"] }
sdi12-sensor = { workspace = true, features = ["async"] }
```

This requirement is independent of `sdi12-sim` default features. Therefore
`cargo check --workspace --no-default-features` still has the async bus,
recorder, and responder APIs available inside `sdi12-sim`.

The dependency direction is one-way. `sdi12-recorder` and `sdi12-sensor` must not
depend on `sdi12-sim`, even as a dev-dependency. Cross-state-machine integration
tests belong in `sdi12-sim/tests/`.

The facade crate may later re-export `sdi12-sim` behind an opt-in `sim` feature.
The simulator must not be part of the facade default feature set and must not
weaken no-async or no-`std` coverage of lower-level crates. The review gates
preserve that coverage with separate per-package `--no-default-features` checks,
because workspace feature unification will enable async features when
`sdi12-sim` is checked as a workspace member.

## Feature Model

`sdi12-sim` is a host-side crate. It is always `std` and should not present
itself as `no_std`-capable.

Do not add a `std` feature. Disabling default features must not imply `no_std`
support for this crate; it only disables optional simulator modules once those
modules exist.

End-state features:

| Feature | Default | Purpose |
| --- | --- | --- |
| `scaffold` | yes | Reference virtual sensors and demo devices. |
| `conformance` | no | Reusable software conformance test helpers. |
| `serde` | no | Serialize and deserialize traces, fault plans, and reports. |

Do not add an `async` feature if the async virtual-time engine is the crate's
primary engine. In this crate, async support is the default product shape rather
than an optional extra.

Features must be introduced only in the phase that ships their real module.
Phase 1 may publish `scaffold` only if it contains the implemented
`scaffold::StaticSensor` API. Phase 1 must not publish a `conformance` feature
or module. Later releases may add `conformance` as a non-default feature when
the software conformance kit exists.

`blocking-loopback` is a reserved future feature name, not a Phase 1 feature.
Do not publish it as a no-op flag. Add it only in the phase that ships a real
deterministic blocking engine.

Do not add features per sensor type, per fault type, per example, or per target.
Those should be ordinary Rust types and examples.

The `serde` feature must define a stable, versioned simulator representation for
`TraceProjection`, `FaultPlan`, and reports. Do not rely on incidental serde
derives from `sdi12-bus` types such as `FrameMode`, `LineState`, `Duration`, or
`BusEvent`. Either convert those fields into simulator-owned representation
types for serialization, or deliberately add and forward a matching
`sdi12-bus/serde` feature. The simulator `serde` feature should forward
`sdi12-core/serde` for core protocol values that already own stable serde
formats.

## Public API Names

Reserve these names as the long-term public shape:

- `Simulation`: primary async virtual-time engine and user entry point.
- `SimulationBuilder`: builder for endpoints, sensors, tracing, faults, limits,
  and recorder configuration.
- `SimEndpoint`: opaque virtual endpoint implementing existing bus traits.
- `Trace`: diagnostic record of a simulation.
- `TraceEvent`: timestamped trace event.
- `TraceProjection`: stable semantic trace view for golden tests and parity
  assertions.
- `TraceSink`: streaming trace sink interface.
- `Fault`: fault injection primitive.
- `FaultPlan`: ordered, deterministic fault schedule.
- `RunLimits`: finite step and virtual-time limits for no-hang behavior.
- `SelfEchoMode`: endpoint loopback behavior for adapters that do or do not hear
  their own transmissions.
- `SimError`: simulator error type.
- `BlockingSimulation`: reserved future blocking loopback engine, exported only
  when the real `blocking-loopback` feature exists.
- `scaffold`: module containing reference sensor/logger scaffolds.
- `conformance`: module containing reusable software conformance checks.

Avoid temporary-looking aliases such as `Sim`, `Loopback`, `Tape`, or
`VirtualBus` in public API unless the final naming is intentionally changed in
this spec first.

Growth enums such as `Fault`, `TraceEvent`, and `SimError` should be
`#[non_exhaustive]`. Closed protocol sets such as `LineState` and `FrameMode`
should not be made non-exhaustive by the simulator.

Do not freeze a public `SimClock` type in the initial API. The clock should be
internal to the engine until there is a concrete external use case. Public time
access should come through `Simulation` inspection methods and trace timestamps.

`SimEndpoint::Error` must be `SimError`. Recorder calls made through a
`SimEndpoint` therefore return `sdi12_recorder::Error<SimError>`. `SimError`
must provide conversions for simulator infrastructure failures and for recorder
errors that wrap `SimEndpoint::Error`, so examples can use one default simulator
error type when they do not need an application-specific error enum.

`SimError` must avoid recursive storage. Its conversion from
`sdi12_recorder::Error<SimError>` should flatten `Error::Bus(sim_error)` back to
the original simulator error and map other recorder error variants to
non-recursive `SimError` variants or boxed diagnostics.

## Primary User Experience

The happy path should be one call that drives user recorder logic and all
attached sensors under virtual time. Users should not manually interleave
executor steps with recorder futures.

End-state illustrative usage:

```rust
use sdi12_core::Address;
use sdi12_sim::{SimError, Simulation, Trace};
use sdi12_sim::scaffold::{SlowSensor, WeatherStation};

#[derive(Debug)]
enum MyError {
    Sim(SimError),
    Recorder(sdi12_recorder::Error<SimError>),
    App(&'static str),
}

impl From<SimError> for MyError {
    fn from(error: SimError) -> Self {
        Self::Sim(error)
    }
}

impl From<sdi12_recorder::Error<SimError>> for MyError {
    fn from(error: sdi12_recorder::Error<SimError>) -> Self {
        Self::Recorder(error)
    }
}

let zero = Address::zero();
let one = Address::new(b'1').unwrap();
let mut ident_buf = heapless::Vec::<u8, 64>::new();
let mut data_buf = heapless::Vec::<u8, 96>::new();

let mut sim = Simulation::builder()
    .sensor(WeatherStation::new(zero))
    .sensor(SlowSensor::new(one))
    .trace(Trace::in_memory())
    .build();

let report: Result<_, MyError> = sim.run(async |recorder| {
    let identification = recorder.identify(zero, &mut ident_buf).await?;
    let data = recorder.collect_ascii::<8, 8, 96>(
        zero,
        sdi12_core::MeasurementKind::Measurement {
            index: 0,
            crc: false,
        },
        &mut data_buf,
    ).await?;
    let vendor = identification.vendor.to_owned();
    let value_count = data.values.len();
    Ok::<_, MyError>((vendor, value_count))
});

let (vendor, value_count) = report?;

println!("{}", sim.trace().pretty());
```

The exact Rust signature may need helper traits to support async closures that
borrow a recorder, but the product-level requirement is stable:

- The simulator owns the virtual endpoints and sensor tasks.
- The user's closure receives a real recorder using a real `SimEndpoint`.
- The simulator drives the closure, responder tasks, wire events, and virtual
  time to completion.
- The user's async closure returns `Result<T, E>`.
- `Simulation::run` returns `Result<T, E>` where `E` can absorb both
  `SimError` and `sdi12_recorder::Error<SimError>`, or an equivalent helper-trait
  shape with the same semantics.
- User/application failures are returned unchanged; simulator infrastructure
  failures such as stalls, invalid wiring, contention mode violations, and limit
  exhaustion are converted through `From<SimError>`. Recorder protocol and bus
  failures are converted through `From<sdi12_recorder::Error<SimError>>`.
- Sensor state persists across multiple `run` calls, like physical devices.

The public `run` API should use Rust 1.85 async-closure support, such as
`AsyncFnOnce`, or an equivalently compile-tested helper trait. This is important
because recorder methods often return views borrowed from caller-provided
buffers. Examples must avoid `async move` when they intend to return data
derived from such borrowed views; either return owned summaries, return the
buffers themselves, or keep borrowed views scoped inside the closure.

Low-level stepping can exist for debugging, but it must not be the normal
interface.

The simulator should construct the canonical recorder/logger type from
`sdi12-recorder` using a `SimEndpoint`. Builder options may configure recorder
policy such as retry limits when the recorder crate exposes those knobs. The
primary API should not accept an arbitrary user-provided recorder
implementation, because that would make reviews unable to tell whether the real
recorder state machine is being exercised. User logger policy belongs in the
closure that drives the provided recorder.

Every `run` call must use finite default `RunLimits`. The caller may override
limits through the builder or `run_for`, but there must be no normal unbounded
entry point that can spin forever under virtual time. If the recorder logic keeps
making progress without completing until the step or virtual-time budget is
exhausted, the run returns a diagnostic `SimError` rather than hanging.

Minimal Phase 1 usage should also be documented with only `StaticSensor`, so the
first public example does not depend on the later scaffold catalog:

```rust
use sdi12_core::Address;
use sdi12_sim::{SimError, Simulation, Trace};
use sdi12_sim::scaffold::StaticSensor;

#[derive(Debug)]
enum MyError {
    Sim(SimError),
    Recorder(sdi12_recorder::Error<SimError>),
}

impl From<SimError> for MyError {
    fn from(error: SimError) -> Self {
        Self::Sim(error)
    }
}

impl From<sdi12_recorder::Error<SimError>> for MyError {
    fn from(error: sdi12_recorder::Error<SimError>) -> Self {
        Self::Recorder(error)
    }
}

let address = Address::zero();
let mut ident_buf = heapless::Vec::<u8, 64>::new();

let mut sim = Simulation::builder()
    .sensor(StaticSensor::minimal(address))
    .trace(Trace::in_memory())
    .build();

let result: Result<_, MyError> = sim.run(async |recorder| {
    let identification = recorder.identify(address, &mut ident_buf).await?;
    Ok::<_, MyError>(identification.vendor.to_owned())
});
```

## Sensor Definition Model

There is exactly one canonical way to define a sensor in the simulator:
implement the real sensor handler trait and attach it to the simulation.

Reference sensors in `scaffold::*` are ordinary handler implementations. They
must not bypass `AsyncResponder` or inject protocol bytes directly.

The simulator engine is async-first, but sensor handler support should include
both real handler families when the existing crates make that practical:

- `AsyncSensorHandler` through `AsyncResponder`.
- Blocking `SensorHandler` through the existing async responder bridge when a
  handler does not need async application IO.

This keeps the host-local workflow useful for firmware authors whose sensor
logic is synchronous while preserving the async virtual bus and scheduler. Phase
1 may start with async handlers only as an explicitly temporary scope choice.
If so, blocking `SensorHandler` bridge support is an early Phase 2 deliverable,
not a separate protocol path.

Illustrative usage:

```rust
struct MyProbe {
    // Device state.
}

impl sdi12_sensor::AsyncSensorHandler for MyProbe {
    // Real measurement behavior.
}

let mut sim = Simulation::builder()
    .sensor(MyProbe::new(Address::new(b'7').unwrap()))
    .build();
```

`SimulationBuilder::sensor(handler)` derives the sensor address from
`handler.address()`. Do not pass a separate address as ordinary builder state;
the real responder already owns address filtering and address-change behavior
through the handler trait. This avoids split-brain tests where the simulator
labels an endpoint as one address while the responder answers as another.

Duplicate-address tests attach two distinct handlers whose `address()` methods
return the same address. Address-change commands update the handler through the
real `set_address` path; subsequent trace projection entries use the handler's
current address plus the stable endpoint ID.

If a future diagnostic tool needs a human label independent of protocol address,
use a separate endpoint label API such as `SimulationBuilder::label(endpoint,
name)` after the endpoint exists. Do not overload protocol address for labels.

Generic handler error handling must be explicit. The simple
`sensor(handler)` form may require `H::Error: Into<SimError>` or another
compile-tested conversion bound. To support embedded handlers with arbitrary
error types, provide a `sensor_with_error_map(handler, map)`-style builder
method rather than erasing errors silently or formatting them as fake protocol
responses.

Do not add a closure API such as `on_command(|cmd| response)` to the public
surface. That would be useful for shallow tests but would bypass the responder
state machine, exactly the thing the simulator exists to exercise.

## Responder Driver Contract

`sdi12-sim` owns the host-side device loop for each attached sensor. That loop
must use the real `sdi12-sensor` responder state machine, but the loop itself is
simulator policy because the existing sensor crate intentionally leaves
long-running runtime composition to adapters and applications.

For each sensor endpoint, the simulator must preserve the responder/handler
state across multiple `Simulation::run` calls. Dropping and recreating responder
state at the end of a recorder closure is not allowed, because it would abort
pending delayed measurements, address-change quiet periods, or service-request
windows.

Responder futures are not cancellation-safe by default. Once the simulator
starts a responder operation future such as `serve_one`,
`serve_one_without_break`, or service-request emission, and that future returns
`Poll::Pending`, the simulator must keep polling that same operation until it
completes or until an explicit cancellation-safe responder API says it may be
cancelled. Dropping and recreating a pending responder operation would lose
partial command bytes, orphan registered wake conditions, and can make the
simulator appear to exercise the real responder while silently changing
behavior.

Acceptable implementation shapes:

- A long-lived owning per-endpoint task future, such as an `async move` device
  loop that owns the responder state and `SimEndpoint`, persisted by
  `Simulation` across `run` calls.
- An explicit responder step API in `sdi12-sensor` that is documented and tested
  as cancellation-safe.
- Another compile-tested design that proves pending command reads, break waits,
  idle waits, service-request waits, and response writes are not dropped after
  partial progress.

Do not store a future that borrows fields from the same owning struct in a
self-referential shape. Prefer owning task state, pinned boxed operation futures,
or a cancellation-safe step API.

The responder loop must deterministically race at least:

- Waiting for the next recorder break and command.
- Receiving no-break follow-up command bytes during an active no-break data
  window, such as immediate `D0!` retrieval or `D0!` after a service request.
- Emitting a due service request for a pending non-concurrent measurement.
- Aborting pending non-concurrent work when a qualifying break arrives.
- Respecting address-change quiet periods when the real handler reports one.

The simulator must not simultaneously hold multiple mutable responder or
endpoint borrows for competing operations. It should decide which responder
operation to start by inspecting the simulator's own ordered wire/event queue
and per-endpoint state before constructing the operation future. This is a
wire-level dispatch decision, not a protocol shortcut.

Break/no-break dispatch is correctness-bearing:

- If the next relevant input is a qualifying break, start or continue the real
  break-oriented responder path so pending non-concurrent work can be aborted.
- If the endpoint is in a valid no-break data window and the next relevant input
  is command byte traffic rather than a break, use the real no-break responder
  path for that command.
- `wait_for_break`, `wait_for_idle`, `wait_for_event`, and `read_byte` must all
  observe a single ordered per-endpoint inbox so a wrong dispatch attempt cannot
  consume or lose a break, idle, byte, timeout, contention, or corruption event.

This requires an internal, non-consuming inbox primitive that is not part of the
public bus traits: the scheduler needs to peek the next relevant event and wait
until either the inbox becomes non-empty or a virtual deadline/readiness source
fires. Do not implement this dispatch with `wait_for_event`, because that method
consumes events.

Before Phase 2 delayed-measurement support ships, the workspace must expose
enough responder state to schedule service-request wakeups without arbitrary
polling. Acceptable designs include:

- `ResponseAction::MeasurementStarted` or a companion accessor exposing the
  pending processing time/deadline.
- A responder method such as `next_service_request_deadline(now)`.
- A simulator-specific readiness adapter for handlers that can provide a
  deterministic next-ready instant.

Choosing and documenting that deadline/readiness API is a Phase 0 deliverable.
Do not begin Phase 2 delayed-service-request implementation until the accessor
or adapter exists and has tests in `sdi12-sensor` or `sdi12-sim`.

The deadline API must distinguish:

- The latest safe service-request emission instant derived from the measurement
  status `ttt`. Because the three-byte service request must complete before the
  recorder's service-request deadline, the last safe start is earlier than
  `ttt`, at least `MARK_BEFORE_RESPONSE + 3 * BYTE_TIME_7E1_US` before the
  advertised deadline.
- The earliest-ready instant when the handler can truthfully report data ready.

Scaffold sensors must carry explicit earliest-ready schedules. User handlers
that need delayed readiness should use an explicit ready-at/readiness-wake
adapter supplied by `sdi12-sim`. Opaque handler `measurement_ready` methods that
only return `bool` cannot create simulator-visible deadlines by themselves, and
must not be polled on an arbitrary interval.
The earliest-ready/readiness-wake adapter is part of the same Phase 0 deliverable
as the `ttt` deadline accessor; it must not be deferred to an ad hoc Phase 2
implementation detail.

The simulator must not repeatedly poll `measurement_ready` on a fixed host-time
or arbitrary virtual-time interval. If a handler reports "not ready" without a
registered future wake, deadline, or explicit readiness source, the simulator
returns a diagnostic `SimError` instead of guessing.

To avoid long-window spin, an idle sensor driver should register dependencies on
inbox non-empty and service-request deadline/readiness wake sources, then sleep
under virtual time until one becomes due. It should not call `serve_one` on a
fixed `SENSOR_WAKE_MAX` interval just to discover that no break is present.

Handler errors from responder operations must be surfaced deterministically. The
default policy should abort the current `run` with a `SimError` converted through
the configured handler error map; the simulator should not silently drop a
sensor, fabricate a protocol response, or retry a handler error unless an
explicit user policy opts into that behavior.

## Endpoint Trait Obligations

`SimEndpoint` is the adapter that lets existing recorder and responder code run
inside the simulator. In the async engine it must implement the current
`sdi12-bus` async trait surface:

- `AsyncSetFrameMode`
- `AsyncDriveLine`
- `AsyncReleaseLine`
- `AsyncDelay`
- `AsyncWriteByte`
- `AsyncReadByte`
- `AsyncFlush`
- `AsyncMonotonicClock`
- `AsyncWaitForEvent`
- `AsyncDetectBreak`
- `AsyncDetectIdle`

The existing blanket implementations then make it usable as `AsyncBus` and
`AsyncResponderBus`. Phase 1 should implement this async surface only. Blocking
bus traits belong to the future deterministic blocking engine and should not be
part of the Phase 1 endpoint contract.

Every endpoint operation must route through the simulator's internal scheduler.
No endpoint operation may call wall-clock APIs, sleep the host thread, spawn
untracked tasks, or shortcut directly into recorder/responder protocol methods.

## Runtime and Executor Model

The primary engine is async, deterministic, single-threaded, and virtual-time
driven.

The simulator should use a small fixed-order scheduler owned by `Simulation`.
Avoid general-purpose executors whose ready-queue ordering is unspecified. In
particular, do not depend on `futures::LocalPool` or any unordered executor for
semantic determinism unless the implementation wraps it so all task polling,
wake delivery, and simultaneous-event ordering remain explicitly fixed by
endpoint ID and event ordinal. No external executor may decide when virtual time
advances.

The recorder root future must be pinned and polled directly by the simulator
driver. It may borrow stack buffers, application state, and the recorder passed
to the user's closure, so it must not be forced through a spawned `'static` task
API. Attached responder tasks receive stable endpoint IDs and are polled in
stable attachment order.

The simulation driver loop is conceptually:

1. Poll the root recorder future with a simulator waker.
2. Poll each attached responder task in stable endpoint order.
3. Continue polling ready tasks and delivering already-due events until no task
   can make immediate progress.
4. If the recorder future has completed, return its `Result<T, E>`.
5. If a run step, event, or virtual-time budget is exceeded, return the relevant
   `SimError` through the user's error type.
6. If pending work registered timers, advance virtual time to the earliest due
   timer or bus event, deliver all events due at that timestamp using stable
   tie-breaking, wake affected tasks, and continue.
7. If all tasks are pending and there is no registered timer, bus event, inbox
   dependency, or external wake source, return `SimError::Stalled` with
   diagnostics naming the pending operations.

The async engine must not use real sleeps or real time. Virtual time advances by
jumping to the next scheduled event.

### Clock and Wakeup Wiring

Every async endpoint operation must register its wake condition before returning
`Poll::Pending`.

- `AsyncDelay::delay(duration)` registers a timer at `now + duration`.
- `AsyncReadByte::read_byte(timeout)`, `AsyncReadByte::read_event(timeout)`,
  and `AsyncWaitForEvent::wait_for_event(timeout)` register an inbox dependency
  plus a timeout deadline.
- `AsyncDetectBreak::wait_for_break(timeout)` and
  `AsyncDetectIdle::wait_for_idle(timeout)` register wire-state run detectors
  plus a timeout deadline.
- `AsyncWriteByte::write_byte(byte)` schedules byte transmission completion
  according to imported bus byte-time constants and wakes recipients when the
  byte or corruption event is delivered.
- `AsyncDriveLine::drive_line`, `AsyncReleaseLine::release_line`,
  `AsyncSetFrameMode::set_frame_mode`, `AsyncFlush::flush`, and
  `AsyncMonotonicClock::now` are immediate unless the current wire state or a
  configured fault requires scheduled work.

A future that returns `Poll::Pending` without registering a timer, inbox
dependency, wire-state dependency, or explicit wake source is an internal
simulator bug. Return a diagnostic `SimError` instead of silently stalling.

Default `RunLimits` must bound at least:

- Total poll steps.
- Total delivered virtual events.
- Maximum virtual time advanced by a single `run`.
- Maximum trace entries when using bounded traces.

There may be a deliberately named test-only/debug-only unbounded entry point if
implementation genuinely needs one, but ordinary examples, conformance helpers,
and public docs must use finite limits.

Determinism requirements:

- Use integer virtual time via `sdi12_bus::Duration`.
- Use fixed task poll order.
- Use deterministic tie-breaking for simultaneous events.
- Avoid scheduler `HashMap` iteration order or any other nondeterministic event
  ordering.
- The same simulation must produce equal `TraceProjection` values across runs
  and host OSes.
- Once `serde` trace export exists, the same simulation must also produce
  byte-identical canonical serialized `TraceProjection` values across runs and
  host OSes.
- Full diagnostic traces may add non-semantic fields over time, but their event
  ordering must still be deterministic.

## Virtual Wire Model

The virtual wire is a logical multidrop medium. It is not the trace.

The operational model should remain minimal:

- One shared bus state: idle, driven by endpoint, or break.
- Endpoint driver state: released, marking, or spacing.
- Endpoint frame mode.
- Per-endpoint receive inboxes for delivered bus events.
- A virtual event queue for byte completion, break completion, idle runs, wakeups,
  and faults.
- Contention state when overlapping or conflicting drivers exist.

Broadcast behavior:

- Recorder writes are visible to all sensor endpoints.
- Sensor writes are visible to the recorder and to other endpoints as bus
  activity.
- Self-echo is configurable through `SelfEchoMode`.
- The default mode should suppress self-echo because `SimEndpoint` models a
  logical bus receive path, not a raw UART RX pin. A second mode must allow an
  endpoint to hear its own transmitted bytes so logger/sensor logic can be
  tested against half-duplex adapters that echo local transmission. Generic
  recorder transactions should not be treated as echo-filtering tests unless an
  adapter or explicit recorder surface filters local echo; otherwise identical
  local and remote bytes are deliberately indistinguishable at the bus trait
  boundary.
- Address filtering remains responder logic, not wire logic.

Contention behavior:

- Multiple endpoints driving overlapping bytes or conflicting line states should
  default to corrupted/framing-invalid delivery or no valid delivered frame,
  plus trace events that mark contention start and end.
- Clean `BusEvent::BusContention` delivery is an explicit contention mode, not
  the default. Use it only after verifying the current `sdi12-bus` event variant
  contract still represents an observable bus-level collision rather than a
  transport-layer shortcut.
- Address-query collisions, duplicate sensor addresses, and forced contention
  faults should be testable.
- Tests should cover both clean contention reporting and realistic corrupted or
  missing response behavior where the recorder only observes retryable failure.

Frame modes:

- Track `FrameMode` at each endpoint.
- Both ASCII 7E1 and binary 8N1 are character-time equivalent at 1200 baud; frame
  mode primarily affects parity behavior and trace interpretation.
- High-volume binary tests must verify that the recorder switches to
  `Binary8N1` before DB reads and that typed binary packets round trip.

Break and idle:

- `drive_line(Spacing) + delay + release_line()` should be observable by sensors
  as break activity.
- Marking runs should be observable by sensors as idle/mark activity.
- `wait_for_break(timeout)` and `wait_for_idle(timeout)` should use
  timeout-bounded semantics that match real adapter expectations rather than
  the intentionally lenient scripted `FakeBus`.
- This should close the existing review note about `FakeBus` versus Linux GPIO
  idle/break duration behavior.

Timing constants:

- The wire synthesizer must import timing from `sdi12-bus`, including
  `BIT_TIME_US`, `BYTE_TIME_7E1_US`, `BREAK_MIN`,
  `BREAK_RECOGNIZE_ALWAYS`, `BREAK_RECOGNIZE_NEVER_BELOW_US`,
  `MARK_BEFORE_COMMAND`, `MARK_BEFORE_RESPONSE`, `SENSOR_WAKE_MAX`,
  `RESPONSE_START_MAX`, `RECORDER_RELEASE_MAX`, `SENSOR_RELEASE_MAX`,
  `INTER_CHARACTER_MAX`, `IDLE_BEFORE_BREAK_REQUIRED`, `LOW_POWER_IDLE`,
  `RETRY_RESPONSE_WAIT_MIN`, `EXTENDED_TEXT_INTERLINE_MAX`,
  `RECORDER_FLOWCHART_BREAK`, and `RECORDER_FLOWCHART_RETRY_WINDOW`.
- Do not copy those values into the simulator as independent numeric literals.
- `BYTE_TIME_7E1_US` is also the character time for binary 8N1 at 1200 baud
  because both are 10-bit frames; document this near the wire synthesizer so the
  name does not cause an accidental duplicate binary constant.
- `RECORDER_RELEASE_MAX` and `SENSOR_RELEASE_MAX` are adapter compliance bounds.
  The simulator should trace release operations and may provide validation
  helpers for release-latency models, but the default virtual endpoint releases
  immediately unless a configured fault/latency model says otherwise.

## Trace Model

`Trace` is a passive diagnostic record, not the operational wire.

The trace system has two layers:

- Full diagnostic `Trace`: detailed, useful for debugging, allowed to grow with
  additional non-semantic fields and `#[non_exhaustive]` events.
- `TraceProjection`: stable semantic view used by golden tests, engine parity
  assertions, and cross-OS determinism checks.

Full diagnostic trace events should include:

- Simulation start and stop.
- Virtual time advances.
- Endpoint attachment and address.
- Frame mode changes.
- Line drive and release operations.
- Breaks and marking runs.
- Bytes transmitted and delivered.
- Parity/framing/contention events.
- Fault application.
- Timeouts and stalls.
- Recorder closure completion or error.

Trace capabilities:

- `Trace::in_memory()` for normal examples and tests.
- `Trace::bounded(limit)` for bounded memory with hard overflow errors.
- `Trace::ring(limit)` only if lossy diagnostic capture is deliberately added
  later.
- `Trace::to_best_effort_sink(sink)` and `Trace::to_fallible_sink(sink)`, or
  equivalent names that make sink failure policy explicit.
- `Trace::pretty()` for human-readable protocol conversations.
- `Trace::semantic()` or equivalent to produce a `TraceProjection`.
- Optional `serde` support for golden trace snapshots and CI artifacts.

Unbounded traces are acceptable only as an explicit in-memory mode. High-volume
binary and soak tests need bounded or streaming trace modes. Hitting a
`Trace::bounded(limit)` cap is a hard `SimError::TraceLimitExceeded` or
equivalent; it must not silently drop old events. A future lossy ring-buffer mode
must be named distinctly from `bounded`.

`TraceProjection` must include a `format_version`. It should keep only stable
semantic facts such as endpoint IDs, addresses, frame modes, transmitted bytes,
breaks, idles, timeouts, high-level contention/corruption categories, and
simulator result categories. It should omit incidental diagnostic fields such as
internal poll counts, raw waker IDs, allocation order, and verbose debug strings.

Golden tests must compare serialized `TraceProjection` values, not full
diagnostic traces. Full traces may still be snapshot-tested inside the crate
when doing so helps catch accidental formatting regressions, but those tests
must not define the public compatibility contract.

`TraceSink` must be synchronous and must not await, sleep, wait on simulated bus
events, mutate scheduler state, or otherwise feed back into simulation behavior.
Ordinary short host writes, such as writing to an already-open file, are
acceptable for a `std` host crate.

Sink failure policy must be explicit:

- Best-effort sinks drop/report sink-local errors without changing the
  simulation result.
- Fallible sinks opt into making trace persistence part of the run contract; a
  sink error then becomes a diagnostic `SimError`.

The default examples should use best-effort or in-memory traces so tracing does
not change protocol outcomes unexpectedly.

## Fault Model

Faults must be declarative, deterministic, and scheduled.

`FaultPlan` should support scheduling by:

- Virtual time.
- Event ordinal.
- Direction or endpoint.
- Frame mode.
- Byte/character predicate where appropriate.

Initial fault families:

- Drop byte/event.
- Delay byte/event.
- Corrupt parity.
- Corrupt framing.
- Force timeout or silence.
- Force contention.
- Force a wrong-address observed response by corrupting the response address byte
  at the wire/event level or by attaching a deliberately misconfigured handler
  fixture that still goes through the real responder path.
- Exercise duplicate-address sensors as contention/address-query scenarios, not
  as wrong-address-response shortcuts.
- Truncate or split response timing.

Fault generation can later support seeded deterministic plans. Seeded faults
must produce the same plan and semantic trace projection every run.

Do not use `rand::rngs::StdRng` or any implementation-defined generator for
public seeded behavior. Pin a stable PRNG algorithm, document it, include its
version in serialized fault plans when `serde` is enabled, and keep the same
seed/algorithm/input producing the same fault schedule across supported host
targets.

Fault injection must not call protocol parsers or fabricate semantic responses.
Faults operate at the virtual wire/event level.

## Scaffold Module

`scaffold::*` provides boring, useful reference handlers and loops. These are
DX tools and test fixtures, not an alternate protocol stack.

Recommended types:

- `StaticSensor`: fixed identification and fixed measurement values.
- `WeatherStation`: multi-value v1.4-style sensor with metadata and CRC-capable
  data paths.
- `SlowSensor`: delayed measurement with service request behavior.
- `ContinuousSensor`: `R`/`RC` oriented sensor.
- `HighVolumeSensor`: high-volume ASCII and binary examples.
- `FlakySensor`: handler behavior useful with or without `FaultPlan`.
- `MemoryLogger`: simple host logger loop that stores observations in memory.

The scaffolds should be intentionally small. They demonstrate the pattern:
application logic is portable, while the bus/runtime wrapper changes between
simulation and hardware.

## Conformance Module

`conformance::*` is a reusable software conformance kit. It helps downstream
developers test their own handler or logger logic against the real stack through
the simulator.

It may include:

- Sensor checks that drive a handler with a real recorder across the command
  matrix the sensor claims to support.
- Logger/recorder checks that drive user polling logic against static, slow,
  continuous, high-volume, duplicate-address, and faulted virtual sensors.
- Golden trace helpers for regression tests.
- Reports summarizing supported commands, failures, skipped checks, and hardware
  validation disclaimers.

The conformance module must explicitly say "software conformance." It does not
claim electrical or platform-timing compliance.

## Blocking and Polling Story

The first-class engine is async. This directly supports Embassy-style
development and deterministic local host simulation.

Blocking bidirectional loopback is valuable but should not be implemented with a
flaky free-running thread model. The public end-state may include
`BlockingSimulation` behind a future `blocking-loopback` feature, but that
feature should not exist until it ships a real implementation that meets the
same determinism and no-hang gates as the async engine.

Acceptable blocking design:

- Same `Wire`, `Trace`, `FaultPlan`, and timing model as `Simulation`.
- Threads may be used only with a deterministic single-token handoff or barrier
  scheduler so only one endpoint can make progress at a time.
- Bus trait calls are the handoff points.
- Blocking and async representative scenarios must produce identical
  `TraceProjection` values. Full diagnostic traces may differ in scheduler
  details.

Do not expose `BlockingSimulation` as a half-working prototype. Reserve the name
in this spec and export it only when its deterministic contract is real.

Polling/`nb` support can be explored later if the bus abstraction grows a
polling state-machine surface suitable for cooperative stepping. Do not design
the initial simulator around an unimplemented polling API.

## Public API Rules

Hard rules:

1. No public `Rc`, `RefCell`, `Arc`, `Mutex`, waker, executor, task, or scheduler
   types.
2. No borrowed endpoint APIs such as `impl Bus + '_` as the primary surface.
   `SimEndpoint` must be a named, movable handle.
3. No `run_one_transaction`; SDI-12 transaction boundaries are fuzzy.
4. No protocol-response scripting API.
5. No direct calls from the simulator into `Responder::handle_command` or other
   protocol shortcuts.
6. No feature per sensor or per fault.
7. No real-time sleeps in the async engine.
8. No floating-point time.
9. No duplicate timing constants.
10. No exported module whose contract is not actually implemented.
11. No no-op or placeholder features for future engines.
12. No ordinary unbounded `run` API; finite default `RunLimits` are mandatory.

Recommended API families:

```text
Simulation::builder()
SimulationBuilder::sensor(handler)
SimulationBuilder::sensor_with_error_map(handler, map)
SimulationBuilder::trace(trace)
SimulationBuilder::faults(plan)
SimulationBuilder::limits(limits)
Simulation::run(...)
Simulation::run_for(...)
Simulation::elapsed()
Simulation::trace()
RunLimits::default()
Trace::in_memory()
Trace::bounded(...)
Trace::pretty()
Trace::semantic()
TraceProjection::format_version()
FaultPlan::new()
FaultPlan::seeded(...)
```

The exact helper traits for `Simulation::run` should be chosen during
implementation to work ergonomically with async closures and recorder borrows,
but the error contract is fixed: user code returns `Result<T, E>`, simulator
errors are represented through `E: From<SimError>`, and real recorder failures
through the provided `SimEndpoint` are represented through
`E: From<sdi12_recorder::Error<SimError>>` or an equivalent public adapter with
the same behavior. Do not settle for `Result<Result<T, E>, SimError>` as the
primary API.

## Complete Test Matrix

### Protocol Integration Tests

These tests must use real recorder and responder code through virtual endpoints.

- Identify: recorder identifies a static sensor and parses the response.
- Immediate measurement: `M!` followed by no-break `D0!`.
- Delayed measurement: `M!`, service request, then `D0!`.
- Delayed measurement with no service request: recorder waits until `ttt`.
- Concurrent measurement: `C!` while another sensor is queried.
- Concurrent abort rule: same-sensor command during active concurrent
  measurement aborts unless retrieving ready data.
- Break abort: recorder break during pending non-concurrent measurement causes
  later `D0!` to return no data.
- Verification: `V!` and diagnostic data.
- Continuous reads: `R` and `RC`.
- CRC paths: measurement, concurrent, and continuous CRC data.
- Metadata: `IM`, parameter reads, invalid parameter response.
- Extended text: transparent extended text and multi-line ETX termination where
  applicable.
- High-volume ASCII: `HA`, `D0..D999`, CRC, fragmentation, no padded indices.
- High-volume binary: `HB`, `DB0..DB999`, `Binary8N1`, typed packet decode,
  invalid request packet.
- Address change: new address accepted and old address ignored.
- Address query: one sensor answers; duplicate sensors contend.
- Wrong-address traffic: non-addressed sensors hear but ignore commands.
- Retry after no response.
- Retry after parity, framing, CRC, and contention errors.
- Retry after wrong-address binary packet.
- Timeout-bounded idle/break behavior.
- Determinism: same simulation run repeated produces identical
  `TraceProjection`.
- Cross-OS determinism: representative projections match on macOS, Linux, and
  Windows CI.
- No-hang: deliberately stuck simulation returns a diagnostic `SimError`, such
  as `Stalled` for a non-waking future or a `RunLimits` exhaustion error for
  infinite virtual-time progress.

### User Firmware Logic Tests

- Sensor conformance: user handler is driven by a real recorder against supported
  command families.
- Logger conformance: user logger loop is driven against static, slow,
  continuous, high-volume, duplicate-address, silent, and flaky sensors.
- Fault resilience: user logger policy under dropped bytes, timeouts, contention,
  and corrupted data.
- Golden trace regression: user stores a serialized `TraceProjection` and
  detects semantic wire-level behavior changes without depending on unstable
  diagnostic trace internals.
- Dataset regression: memory logger output matches expected collected
  observations.

### Engine Parity Tests

When `BlockingSimulation` exists, run a representative subset of protocol
integration tests under both `Simulation` and `BlockingSimulation` and assert
identical `TraceProjection` values.

Minimum parity subset:

- Identify.
- Immediate measurement.
- Delayed measurement with service request.
- Retry after parity/framing fault.
- Break abort.
- High-volume binary frame switch.
- Timeout-bounded idle/break.
- Determinism and no-hang.

## Implementation Phases

Phases are additive. A phase may document future module names, but it must not
export incomplete APIs.

### Phase 0: Preconditions

Verify timing and IO injection in existing crates. Confirm integer
`sdi12_bus::Duration`. Confirm no wall-clock operations in protocol state
machines.

Acceptance:

- Findings documented.
- Any violation fixed outside `sdi12-sim` before simulator implementation.
- If delayed service requests cannot be scheduled from existing responder
  state, add the minimal `sdi12-sensor` API needed to expose deterministic
  service-request deadlines before Phase 2 simulator work.
- Add and test the earliest-ready/readiness-wake adapter needed to avoid
  arbitrary `measurement_ready` polling for delayed handlers before Phase 2
  simulator work.

### Phase 1: Architecture Proof

Export final-shaped minimal APIs:

- `Simulation`
- `SimulationBuilder`
- `SimEndpoint`
- `Trace::in_memory`
- `Trace::pretty`
- `Trace::semantic`
- `TraceProjection`
- `RunLimits`
- `SimError`
- `scaffold::StaticSensor`

Scope:

- One recorder.
- One sensor.
- ASCII 7E1 only.
- Async endpoint traits only.
- Async sensor handler path only unless the blocking handler bridge is completed
  early.
- No fault API.
- No conformance module.
- No blocking loopback.
- No public clock type.

Acceptance:

- Real `AsyncRecorder` identifies real `AsyncResponder<StaticSensor>` through
  virtual wire and virtual time.
- `SimEndpoint` implements the async bus trait surface listed in this spec.
- Recorder parses the identity.
- `TraceProjection` is deterministic across repeated runs.
- Deliberate deadlock or pathological non-waking handler behavior returns a
  diagnostic `SimError`, such as `Stalled` or `RunLimits` exhaustion.
- Default `RunLimits` prevent an infinite virtual-time loop.
- Public API snapshot locks the exported surface.

### Phase 2: Multidrop and Timing Fidelity

Add:

- Multiple sensors.
- Broadcast delivery.
- Contention detection.
- Configurable `SelfEchoMode`.
- Blocking `SensorHandler` support via the existing async responder bridge,
  including `serve_one_async`, `serve_one_without_break_async`, and
  `serve_service_request_since_async`, if not already completed in Phase 1.
- Break and idle synthesis.
- Timeout-bounded `wait_for_break` and `wait_for_idle`.
- Frame-mode tracking.
- Service-request timing.
- Deterministic responder-driver scheduling for delayed service requests without
  arbitrary polling intervals.
- Core integration test matrix for identify, measurement, delayed measurement,
  concurrent, abort, CRC, continuous, metadata, and address query.

Acceptance:

- Integration matrix passes.
- Delayed service-request tests prove the sensor task sleeps until an explicit
  virtual deadline or readiness wake source.
- Existing workspace validation remains green.
- No-default-features path unaffected.

### Phase 3: High-Volume and Faults

Add:

- High-volume ASCII and binary integration tests.
- `Binary8N1` frame-mode assertions.
- `Fault`
- `FaultPlan`
- Deterministic fault scheduling.
- Bounded or streaming trace support.

Acceptance:

- Retry and corruption scenarios pass.
- High-volume trace does not require unbounded memory.
- Seeded fault plans are deterministic.

### Phase 4: DX and Conformance

Add:

- Full `scaffold::*` library.
- `MemoryLogger` demo.
- Default weather-station demo.
- BYO sensor example.
- BYO logger example.
- `conformance::*` software test kit behind the non-default `conformance`
  feature.
- Optional `serde` trace export.

Acceptance:

- Examples and doctests run in CI.
- Conformance helpers validate scaffold sensors.
- Documentation clearly states simulator boundaries.

### Phase 5: Blocking Loopback

Add:

- `BlockingSimulation` behind `blocking-loopback`.
- Deterministic blocking scheduler.
- Engine parity matrix.

Acceptance:

- Blocking and async representative scenarios produce identical
  `TraceProjection` values.
- No flakiness under CI.
- No-hang guarantee holds.

If deterministic blocking cannot be proven, do not export `BlockingSimulation`.
Keep it reserved in the spec and implement later.

## Version Targets

### `0.1.0`

Phase 1 complete:

- Async identify loopback.
- Deterministic semantic trace projection.
- No-hang guard.
- Minimal final-shaped public API.
- No incomplete modules exported.

### `0.2.x` to `0.4.x`

Phases 2 through 4, additive only:

- Multidrop.
- Timing fidelity.
- Faults.
- High-volume binary.
- Scaffolds.
- Conformance.
- Trace export.

### `1.0.0`

Required:

- Full async simulation matrix complete.
- Fault model complete.
- Trace model complete.
- Scaffolds and conformance kit complete.
- Documentation complete.
- Public API stable.
- Determinism and no-hang gates enforced.

Preferred:

- `BlockingSimulation` complete behind a real `blocking-loopback` feature.

If blocking loopback is not ready, it may remain absent or explicitly
experimental in `1.0`, provided the reserved API shape does not force future
renames.

## Documentation Requirements

The crate documentation must include:

- "What this proves" and "what this does not prove."
- A host-local development guide.
- BYO sensor example.
- BYO logger example.
- Trace interpretation guide.
- Fault injection guide.
- `TraceProjection` golden-test guide.
- `SelfEchoMode` guide explaining when a real adapter may echo local
  transmission.
- Hardware validation handoff linking to `docs/hardware.md` and
  `docs/platform_validation.md`.
- Explanation of why `FakeBus` still exists and how it differs from
  `sdi12-sim`.
- Explanation of async-first and blocking-loopback status.

## Review and Acceptance Gates

Every implementation phase must pass:

- `cargo test --workspace --all-features`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`

Because `sdi12-sim` intentionally enables async dependency features, workspace
feature unification means `cargo check --workspace --no-default-features` does
not by itself prove the lower-level crates compile without async. Preserve that
coverage with separate package checks:

- `cargo check -p sdi12-bus --no-default-features`
- `cargo check -p sdi12-recorder --no-default-features`
- `cargo check -p sdi12-sensor --no-default-features`

Simulator-specific gates:

- `cargo test -p sdi12-sim --all-features`
- Determinism test: equal `TraceProjection` across repeated runs.
- Cross-platform determinism test in CI for representative `sdi12-sim`
  projections on macOS, Linux, and Windows. Scope this job to
  `cargo test -p sdi12-sim`, because workspace all-features builds may include
  platform-specific adapter crates that are not portable across all runners.
- Once `serde` support exists, canonical serialized `TraceProjection` snapshots
  are byte-identical across repeated runs and supported host OSes.
- No-hang test: a stuck simulation returns a diagnostic error.
- Public API snapshot test once the crate is public.
- No real-time API usage in async engine.
- No floating-point time in timing path.
- No protocol response fabrication.
- No public executor/interior-mutability leakage.
- No duplicated timing constants.
- No dependency edges from `sdi12-recorder` or `sdi12-sensor` back to
  `sdi12-sim`, including dev-dependencies.
- No simulator calls directly into private/protocol-shortcut responder methods
  such as `handle_command`; simulator tests must communicate through bus traits.
- No wall-clock APIs such as `Instant::now`, `SystemTime`, `thread::sleep`, or
  host timers in `sdi12-core`, `sdi12-bus`, `sdi12-recorder`, or `sdi12-sensor`
  protocol state-machine paths.
- No empty feature or empty public module exported ahead of its implementation
  phase.

Before claiming `sdi12-sim` is ready for broad use, run an external review
focused on:

- API stability and Rust idioms.
- False confidence/hardware boundary language.
- Determinism and no-hang guarantees.
- Whether the simulator genuinely exercises real recorder/responder behavior.

## Adversarial Risks

### Risk: The simulator becomes a second protocol implementation.

Mitigation: only existing recorder/sensor/core crates may produce semantic
protocol bytes. The simulator operates at bus-event level.

### Risk: The public API exposes prototype machinery.

Mitigation: named opaque endpoints, public API snapshots, and no exported
executor/waker/shared-state types.

### Risk: Async-first leaves blocking users behind.

Mitigation: document the async-first choice, reserve `BlockingSimulation`, and
implement it only when deterministic. Existing `FakeBus` remains the blocking
one-sided test tool.

### Risk: The simulator gives false hardware confidence.

Mitigation: documentation repeatedly says logical/timing simulation is not
electrical validation. Conformance reports must include that caveat.

### Risk: Traces grow without bound.

Mitigation: provide bounded and streaming trace modes before high-volume or soak
tests become common.

### Risk: Determinism breaks across platforms.

Mitigation: integer time, deterministic event order, no `HashMap` iteration in
scheduling, no real time, multi-OS CI.

### Risk: Half-exported future modules become legacy baggage.

Mitigation: do not export a module until its contract is real. Reserve names in
this spec and docs only.

## Final Definition of Done

`sdi12-sim` is complete when:

- Real recorder and responder instances communicate through virtual endpoints
  for the full SDI-12 command families implemented by the workspace.
- The simulator supports one recorder and multiple sensors on a shared virtual
  multidrop bus.
- Timing, breaks, idles, service requests, retries, contention, frame modes,
  high-volume ASCII, high-volume binary, and metadata are covered by
  integration tests.
- Fault injection is deterministic.
- Traces are useful, bounded or streamable, and optionally serializable.
- Scaffolds and conformance helpers support downstream firmware development.
- The simulator never hangs silently.
- The simulator does not leak internals in public API.
- The simulator does not claim hardware/electrical validation.
