# SDI-12 Integration Test Specification

Status: design specification for the integration-style test suite that uses
`sdi12-sim` as the virtual field bus for the workspace.

This document is not a replacement for `SPEC_COMPLIANCE.md`. The compliance
matrix says what the project claims against SDI-12 v1.4. This specification says
how to prove those claims with end-to-end tests where real recorder and sensor
state machines talk to each other through the simulator.

## Purpose

The integration suite should make `sdi12-sim` the workspace's primary logical
protocol harness:

- A real `sdi12_recorder::AsyncRecorder<SimEndpoint>` drives the recorder side.
- Real `sdi12_sensor::AsyncResponder` or blocking `Responder` tasks drive the
  sensor side.
- `sdi12-core` remains the source of truth for command, response, CRC, metadata,
  high-volume, and value parsing/encoding.
- `sdi12-sim` supplies only the virtual bus, deterministic virtual time, traces,
  contention, and wire-level faults.

The suite should be good enough to reveal both protocol bugs and simulator
modeling bugs. A passing integration suite means the logical SDI-12 protocol and
timing model are coherent across crates. It does not prove electrical behavior,
target adapter timing, interrupt latency, Linux scheduling, voltage thresholds,
or collision physics on real hardware.

## Sources Of Truth

The test suite must be grounded in:

- `spec.pdf`: SDI-12 v1.4 normative command, response, timing, retry,
  high-volume, metadata, and flowchart behavior.
- `SPEC_COMPLIANCE.md`: the living requirement matrix and current status notes.
- `docs/sdi12-sim.md`: simulator scope, public API, determinism, trace, fault,
  and no-hang contracts.
- `docs/hardware.md` and `docs/platform_validation.md`: boundaries for behavior
  that cannot be proven by simulation.
- Existing unit, property, fake-time, and trybuild tests in the lower crates.

Every new integration test should cite the SDI-12 section or compliance-matrix
row it covers in its test name, local comment, or the coverage map described
below.

## Non-Goals

- Do not replace unit tests in `sdi12-core`, `sdi12-recorder`, `sdi12-sensor`, or
  `sdi12-bus`.
- Do not use scripted protocol responses as the integration oracle.
- Do not use `FakeBus` for these tests except when comparing an intentionally
  lower-level unit-test behavior to the simulator.
- Do not claim hardware, electrical, or platform timing compliance.
- Do not build CLI or GUI products.
- Do not freeze full diagnostic traces as public compatibility artifacts.
  Golden tests use `TraceProjection`.

## Test Principles

1. Real protocol paths only.
   Sensors under test must be real `AsyncSensorHandler` or `SensorHandler`
   implementations attached to `SimulationBuilder::sensor`,
   `sensor_with_error_map`, `blocking_sensor`, or their readiness variants.
   Recorder logic must use the recorder provided by `Simulation::run`.

2. Assert protocol facts, not merely success.
   A test that only checks a returned value is too weak for most command-family
   rows. Tests should also assert trace-level facts such as breaks, no-break data
   windows, frame-mode transitions, service-request timing, contention, retries,
   and endpoint silence where those facts matter.

3. Prefer semantic traces for long-term assertions.
   `TraceProjection` is the stable golden-test surface. Full `TraceEvent` values
   are acceptable for precise internal simulator invariants, but should not
   become cross-version compatibility snapshots.

4. Use independent timing oracles.
   Timing tests must compute expected bounds from public `sdi12-bus` constants
   and observed wire timestamps. They must not import or mirror private
   simulator helpers such as latest-service-request, no-break-window, or
   service-request-close calculations. This keeps the suite from proving only
   that the simulator agrees with itself.

5. Choose the right assertion surface.
   Stable protocol-sequence and golden tests should use `TraceProjection`.
   Timing-boundary tests may use full `TraceEvent` values because the current
   semantic projection is intentionally compact and does not preserve every
   timestamp needed to prove byte-start, byte-completion, break, idle, and
   interline timing. Tests that use full traces should assert protocol outcomes
   as well, so they do not pass only because diagnostic traces mirror simulator
   internals.

6. Keep simulator and protocol failure distinguishable.
   If a test fails because the recorder rejected a response, the assertion
   should make clear whether the expected failure is recorder policy, sensor
   behavior, bus fault, or simulator infrastructure.

7. Cover both happy paths and spec-shaped adversarial paths.
   The high-value cases are often timing boundaries, abort rules, retries,
   unsupported command responses, and multi-fragment/multi-packet collection.

8. Determinism is part of correctness.
   Representative tests should prove repeated runs produce identical semantic
   traces. CI should run the simulator suite on Linux, macOS, and Windows.

9. Hardware boundaries stay explicit.
   When a spec row is not provable in simulation, the integration suite should
   assert the logical part and link to the hardware/platform validation row for
   the physical part.

## Proposed File Layout

Current simulator integration tests live in `crates/sdi12-sim/tests/protocol.rs`.
That file can remain while the new suite grows, but long-term coverage should be
split by behavior:

```text
crates/sdi12-sim/tests/
  support/
    mod.rs
    sensors.rs
    traces.rs
    assertions.rs
  spec_basic.rs
  spec_measurements.rs
  spec_concurrent.rs
  spec_continuous.rs
  spec_crc.rs
  spec_high_volume.rs
  spec_metadata.rs
  spec_extended_transparent.rs
  spec_timing_retries.rs
  spec_faults.rs
  spec_traces.rs
  spec_conformance.rs
  public_api.rs
```

Suggested support responsibilities:

- `sensors.rs`: small real handlers for static, delayed, fragmenting,
  continuous, high-volume, extended text, address-quiet, failing, and
  instrumentation scenarios.
- `traces.rs`: helpers for extracting semantic command/response windows,
  service-request bytes, frame-mode changes, retry attempts, and endpoint
  silence.
- `assertions.rs`: named assertions such as `assert_no_break_between`,
  `assert_break_before_command`, `assert_binary_frame_window`,
  `assert_endpoint_silent`, and `assert_projection_stable`.

The support module must not expose a protocol-response scripting API.
Because each `spec_*.rs` file is a separate test binary, shared support helpers
should either live in a support crate/module configured to tolerate unused
scenario helpers, for example `#![allow(dead_code)]` with focused local
`#[expect(dead_code)]` where appropriate, or be split narrowly enough that
`cargo clippy --all-targets --all-features -- -D warnings` stays clean.
Every existing `protocol.rs` scenario should be migrated or deleted once a
named `spec_*.rs` test covers the same behavior, so broad legacy tests do not
drift beside the spec-shaped suite.

## Coverage Map Artifact

Add a durable coverage map, preferably:

```text
reviews/integration-test-coverage.md
```

or, if it should graduate from review artifact to maintained docs:

```text
docs/integration-test-coverage.md
```

Each row should include:

```text
SDI-12 section | Requirement | Current lower-crate evidence |
Simulator integration test | Oracle type | Simulator-artifact risk |
Trace/golden oracle | Hardware boundary notes
```

Rows should be marked:

- `Covered`: direct integration test exists.
- `Indirect`: lower-crate tests exist and simulator coverage is adjacent but not
  exact.
- `Planned`: expected integration test not yet written.
- `Hardware`: simulation can only cover the logical portion.
- `Not applicable`: explicitly outside simulator scope.

The map should reference `SPEC_COMPLIANCE.md` row names where possible.
Rows currently marked `Partial` because they have only unit, fake-time, or
scripted-bus evidence should be prioritized before rows that already have direct
simulator integration coverage.

## Command Matrix

### Basic Commands

Cover:

- Acknowledge active `a!`.
- Send identification `aI!`.
- Address query `?!`.
- Change address `aAb!`.
- Extended address ranges `A..Z` and `a..z` in at least one
  recorder/responder conversation; numeric `0..9` remains the baseline required
  address range.
- Mandatory wildcard address query support for `?!`.
- Optional wildcard support for other command families only when a handler
  explicitly opts into that non-standard extension behavior.
- Wrong-address traffic, including explicit proof that non-addressed sensors hear
  the bus activity but remain silent.

Required oracles:

- Recorder receives and parses the correct address-bearing response.
- Non-addressed endpoints do not emit response bytes.
- Duplicate-address address query produces contention or retryable no-response
  behavior through the virtual wire.
- Address change updates the real handler through `set_address`.
- Change-address refusal is covered: a handler may return the original address,
  and the recorder must accept that response while the handler remains reachable
  only at the old address.
- Address-change quiet-period handlers ignore commands until their quiet window
  expires, then answer at the new address.
- A strictly compliant recorder refuses to emit wildcard-address commands other
  than `?!` on the bus, even if a permissive handler could respond to them.

### Measurements

Cover:

- Immediate base measurement `aM!` followed by no-break `aD0!`.
- Delayed base measurement `aM!` with service request.
- Delayed base measurement `aM!` without service request, where recorder waits
  until `ttt` and sends a break-delimited `D0`.
- CRC measurement `aMC!` and `aMCn!`, including the same service-request,
  no-service-request, abort, and no-break `D0` timing paths as non-CRC
  measurement.
- Additional measurements `aM1! ... aM9!`.
- Unsupported additional measurements returning zero-count status.
- Base `aM!` zero-count status treated as invalid for a claimed supported
  measurement, while unsupported additional `aM1! ... aM9!` may validly report
  zero values.
- Verification `aV!` and diagnostic data.
- Delayed verification `aV!`, including service request, no-service-request,
  abort, and no-break `D0` timing paths.
- Fragmented `D0..D9` ordinary data, including "do not split an individual
  value" behavior.
- Empty valid data response after nonzero status means measurement aborted.
- CRC abort responses after `aMC!` return address plus CRC plus CR/LF and are
  classified as aborted/no data, not CRC failure.

Required oracles:

- Immediate `D0` retrieval occurs inside the no-break window.
- Delayed service request completes before the advertised `ttt` deadline.
- `ttt` is anchored to completion of the status-response LF character, not to
  command start.
- A disabled or missing service request causes collection after `ttt`, not
  arbitrary polling.
- Break before a non-concurrent service request aborts retained data.
- Data values and advertised counts agree.
- Fragment ordering and value grouping are preserved across `D` commands.
- Ordinary `M` data fragments obey the 35-character values-field limit.
- No-break eligibility is tested for later data fragments as well as `D0`:
  ordinary `D1..D9`, high-volume ASCII `D1..D999`, and binary `DB1..DB999`
  should use or refuse no-break according to the same same-sensor timing window.

### Concurrent Measurements

Cover:

- Base concurrent `aC!`.
- Additional concurrent `aC1! ... aC9!`.
- Concurrent CRC `aCC!` and `aCCn!`.
- Other-sensor traffic while a concurrent measurement is active.
- Multi-sensor concurrent sweep: start `C`/`CC` work on several sensors, perform
  unrelated traffic while they are processing, then collect each sensor's ready
  data without cross-contaminating sessions.
- Cross-family scheduler stress using permitted concurrent-style traffic: one
  sensor has concurrent or high-volume work pending while a different sensor
  performs continuous reads, concurrent work, high-volume ASCII, or high-volume
  binary collection.
- Non-concurrent service-request workflows (`M`, `MC`, `V`) while concurrent or
  high-volume work is pending should be covered only as explicit recorder policy
  tests: reject, queue, or serialize them rather than silently blessing an
  ambiguous interleaving as normative SDI-12 behavior.
- Same-sensor valid command aborting an active concurrent measurement.
- Same-sensor malformed or invalid command during active concurrent measurement
  does not abort the measurement. SDI-12 v1.4 names valid addressed commands as
  the abort trigger, so malformed or invalid noise should be ignored or rejected
  without corrupting later valid traffic.
- `D0` after ready concurrent measurement preserving data.
- Unsupported additional concurrent commands returning zero-count status.
- Base `aC!` zero-count status treated as invalid for a claimed supported
  concurrent measurement, while unsupported additional `aC1! ... aC9!` may
  validly report zero values.

Required oracles:

- The recorder may communicate with other sensors before the original concurrent
  measurement is ready.
- No service request is emitted for concurrent measurements.
- Same-address commands abort only while processing, not after data are ready.
- Ready data survives unrelated same-address metadata or extended command
  traffic until superseded by another data-returning command.
- Concurrent and continuous data contexts obey the 75-character values-field
  limit.

### Continuous Measurements

Cover:

- `aR0! ... aR9!` without prior `M`.
- CRC continuous reads `aRC0! ... aRC9!`.
- Unsupported continuous reads returning address-only valid responses.
- Independent indexed continuous reads, where `R5` does not depend on `R0..R4`.

Required oracles:

- No measurement session is created for continuous reads.
- The sensor does not emit a service request for continuous reads.
- The recorder parses the immediate response directly as values without
  materializing `ttt` or count state.
- Wire-visible command/response sequence is direct: `R`/`RC` command followed
  by the data response. There is no intermediate `atttn` or `atttnn` status
  response and no service-request frame.
- CRC and non-CRC variants return the same logical values.
- Unsupported continuous readings surface as zero/no values rather than retries
  or invalid protocol. Plain `R` returns address-only plus CR/LF; CRC `RC`
  returns address plus CRC plus CR/LF.

### CRC

Cover:

- Measurement CRC `aMC!` and `aMCn!`.
- Concurrent CRC `aCC!` and `aCCn!`.
- Continuous CRC `aRCn!`.
- CRC corruption retry behavior.
- CRC second/third character values in the full SDI-12 encoding range.
- CRC abort responses for `MC` and `CC` command families.

Required oracles:

- CRC response bytes come from `sdi12-core` encoding.
- Recorder retries wire-originated CRC mismatch and eventually succeeds when a
  later response is valid.
- Local caller buffer/value-capacity failures do not look like retryable wire
  failures.
- Aborted CRC data responses validate structurally and then surface as aborted
  data, not as CRC mismatch.

### Extended Text And Manufacturer Commands

Cover:

- Explicit extended commands.
- Reserved-letter commands that are strict by default.
- Handler opt-in for reserved-letter manufacturer commands.
- Transparent extended text.
- Multi-line extended text with ETX termination.
- Multi-line extended text ending by interline timeout when the next line does
  not start within the SDI-12 extended-text interline window.
- Missing-ETX or late-line adversarial cases.
- Line length limits.

Required oracles:

- Extended and transparent responses are produced by handler methods through the
  real responder path.
- The recorder reads until the correct terminator.
- The recorder stops on the normative interline timeout without waiting forever
  or consuming later unrelated traffic.
- Multi-line text parsing does not confuse CRC/data-response parsing.
- Unsupported reserved-letter commands remain strict unless a handler opts in.

### Metadata

Cover:

- Identify measurement commands for ordinary, concurrent, high-volume ASCII,
  high-volume binary, and verification families. Continuous `R0..R9` /
  `RC0..RC9` do not have identify-measurement commands.
- Identify measurement parameter commands.
- Continuous metadata parameter commands such as `aIR0_001!` and `aIRC0_001!`.
- Metadata CRC variants.
- Invalid parameter responses.
- Parameter range rules: `_000` is invalid; M/V parameters use `_001.._009`;
  concurrent and continuous parameters use `_001.._099`; high-volume parameters
  use `_001.._999`.
- Version-gated expectations for v1.3+ CRC and v1.4+ metadata support.

Required oracles:

- Metadata field CSV parsing matches `sdi12-core`.
- Empty metadata fields for invalid parameter are valid and do not trigger
  retries.
- CRC-bearing metadata commands return CRC for both valid and invalid-parameter
  responses.
- Parameter polling stops on invalid parameter.
- Metadata queries do not corrupt pending ready concurrent/high-volume data.
- Parameter-range tests should distinguish syntactic command acceptance from
  semantic validity. Core may parse broad `_001.._999` forms, while the responder
  returns invalid-parameter metadata when the requested field exceeds the
  measurement's actual advertised values. Literal PDF table artifacts should not
  force a stricter cap than the implemented semantic command family requires
  without a matching spec decision.

### High-Volume ASCII

Cover:

- `aHA!`.
- Status width and count behavior.
- `D0..D999` collection with no padded indices.
- High-volume ASCII data responses always include CRC.
- Fragmentation across many `D` commands.
- Boundary values near the 75-character values-field limit.
- Unsupported high-volume ASCII zero-count response.
- High-volume-as-concurrent scenarios, per SDI-12 v1.4 section 5.3:
  other-sensor concurrent-style traffic while processing, same-sensor abort
  while processing, and ready-data retention.
- Proof that high-volume commands do not emit service requests; their
  `atttnnn` response is a concurrent-style status response, not a service
  request promise.

Required oracles:

- Recorder uses three-digit `D` indices for high-volume collection.
- Values are not split across fragments.
- CRC is validated for every high-volume ASCII data response.
- Trace proves the command sequence is `D0`, `D1`, ..., `D999` as needed, with
  no `D001` style padding.
- A successful collection normally stops once the advertised values are
  collected; it need not produce a data-bearing `D999`. Test unpadded legal
  boundary indices separately from invalid or higher-than-needed `D999`
  requests.
- High-volume trace capture uses bounded or semantic-trace-friendly assertions
  so the suite does not require unbounded memory.

### High-Volume Binary

Cover:

- `aHB!`.
- `DB0..DB999`.
- `DBn` request commands are sent as ASCII 7E1.
- Switch to `FrameMode::Binary8N1` for binary response packets and back to ASCII
  when appropriate.
- All implemented binary value types.
- Maximum 1000-byte payload.
- Invalid request packet.
- Invalid or higher-than-needed `DBn` requests return the empty-packet shape:
  address, size `0`, type `0`, binary CRC.
- Wrong-address packet retry.
- CRC, framing, parity, oversized header, and misaligned payload retries.
- Mixed packet types if supported by the recorder.
- High-volume-as-concurrent scenarios for both `HA` and `HB`, per SDI-12 v1.4
  section 5.3: other-sensor concurrent-style traffic while processing,
  same-sensor abort while processing, and ready-data retention.

Required oracles:

- Trace contains the binary frame-mode window around packet transfer.
- Typed decoded values match the source handler values.
- Wrong-address and CRC-corrupt packets are rejected by the recorder and retried
  through the real retry path.
- Invalid request packets are surfaced as protocol-level unsupported/no-data
  behavior, not parser panics.
- Boundary payloads are tested directly: 0-byte empty valid packet, 1000-byte
  maximum valid payload, and 1001-byte oversized/rejected payload.

## Timing And Flowchart Matrix

### Break, Mark, Idle

Cover:

- Valid break wakes sensors.
- Break spacing below the SDI-12 guaranteed-ignore threshold is never
  recognized.
- Break spacing above the SDI-12 guaranteed-recognition threshold wakes sensors.
- The undefined break-recognition band must not be asserted as one specific
  behavior; any simulator choice inside that band is a model choice, not a spec
  claim.
- Mark-before-command is required.
- Mark-before-response is present.
- `wait_for_break(timeout)` and `wait_for_idle(timeout)` are timeout-bounded.
- Standalone command paths send a break.
- Switching addressed sensors always requires a fresh break, even if the bus is
  otherwise inside an 87 ms no-break window.
- Immediate `D0` and service-request `D0` may omit break only within the no-break
  window.
- Stale no-break windows require a fresh break.
- An 87 ms no-break boundary triplet should exercise `D0` at 86 ms, exactly
  87 ms, and 88 ms after the relevant prior response/service-request boundary.
  This project pins the ambiguous exact boundary conservatively: 86 ms may use
  no-break, 87 ms requires a fresh break, and 88 ms requires a fresh break.

Required oracles:

- Trace distinguishes `BreakDelivered`, `IdleDelivered`, line drive/release, and
  command bytes.
- Boundary tests around the 87 ms no-break window use byte start times as the
  eligibility fact.
- Timeout tests assert both the returned value and virtual elapsed time.
- Line-release timing is treated as an adapter/hardware validation boundary
  unless a configured simulator latency model is under test.
- Concrete timing boundaries should be named in tests from public constants
  rather than copied numerals: short-break rejection, guaranteed break
  recognition, post-break mark-before-command, command-start window,
  response-start window, and inter-character maximum.
- Timing tests should use named public constants such as
  `IDLE_BEFORE_BREAK_REQUIRED`, `INTER_CHARACTER_MAX`, `SENSOR_WAKE_MAX`,
  `EXTENDED_TEXT_INTERLINE_MAX`, and byte-time constants derived from
  `BAUD_RATE` or the public frame-mode timing API.
- The 87 ms project convention should be computed from public constants and
  observed byte-start times, not from recorder or simulator private deadline
  helpers.
- Tests for the exact 87 ms boundary and LF-anchored `ttt` should be named or
  commented as project-convention tests tied to `SPEC_COMPLIANCE.md`, because
  they pin reasonable interpretations more tightly than the PDF's prose alone.

### Service Request Timing

Cover:

- Service request required for non-concurrent `ttt >= 1`.
- Service request forbidden for `ttt == 000`.
- Service request is one-shot.
- Entire service request must finish before `ttt`.
- `ttt` starts when the status-response LF character has completed
  transmission.
- Latest-safe service-request scheduling leaves enough wire time for mark and
  bytes.
- Earliest-ready scheduling can emit before latest-safe fallback.
- Late readiness closes service-request opportunity and requires recorder `ttt`
  wait.
- Break before service request aborts non-concurrent measurement.
- Break does not abort immediate `ttt == 000` data that is already available.
- Break does abort delayed ready-but-unannounced data when a service request has
  not yet been sent or closed.
- Sensor and recorder silence while waiting for service request: after the `M`,
  `MC`, or `V` status response and before service request or `ttt`, neither side
  should drive the line except for the service request itself or an explicit
  aborting break.

Required oracles:

- Service-request bytes are visible in trace as address, CR, LF from the sensor.
- Tests assert the completion time, not just the start time.
- A service request that cannot complete all required mark and byte time before
  `ttt` is not partially emitted.
- Disabled/late readiness closes the pending service request at processing
  deadline without premature abort.
- Recorder lockout prevents other-sensor traffic while waiting on
  non-concurrent service request.
- Cases where `ttt >= 1` and no service request is emitted are
  recorder-tolerance fixtures for non-compliant sensors, not positive
  sensor-compliance claims.

### Retries

Cover:

- No response.
- Timeout.
- Parity error.
- Framing error.
- Bus contention.
- Invalid response format.
- CRC mismatch.
- Binary packet wrong address.
- Retry timing: at least one retry inside the response/retry window and at least
  one retry more than 100 ms after break falling edge where applicable.
- Breakless `D0` retry restarts the outer sequence with a break.
- Nested Appendix-B-style retry shape: a no-break `D0` failure should restart the
  data-collection sequence as `Break -> Mark -> D0`, rather than retrying the
  original measurement command or looping forever on breakless data requests.
- Persistent retryable faults exhaust the recorder retry budget and surface a
  terminal recorder/protocol error distinct from `SimError::Stalled`,
  `StepLimitExceeded`, or `RunLimits` exhaustion.
- Recorder-side inter-character timeout: an over-long gap inside a response is
  retryable as a wire/protocol read failure.
- Response-start-then-stalled behavior: the logical truncate/silence part is
  simulatable, while physical start-bit/8.33 ms marking-edge detection remains
  an adapter/event-model boundary.

Required oracles:

- Trace counts retry attempts and break attempts.
- Retryable wire faults eventually succeed when the fault plan is exhausted.
- Non-retryable local errors, such as too-small caller buffers or too many
  advertised values, surface immediately.
- Sensor under-delivery is terminal: if a sensor advertises `n` values and then
  returns a valid empty data response before the count is satisfied, the
  recorder surfaces measurement-aborted/no-data rather than stalling. If a
  command family has a valid wire shape for exhausting all legal fragments with
  fewer non-empty values than advertised, the recorder should surface
  incomplete-data rather than an infinite data loop.
- Both recorder/sensor-visible outcomes and trace evidence are asserted; trace
  events alone are not sufficient.

### Sensor Flowchart

Cover:

- Standby after low-power idle.
- Command start timeout.
- Inter-character timeout.
- Wrong-address command returns to quiet without consuming future valid traffic.
- Address-change quiet period.
- Break-abort paths for non-concurrent measurement.
- Concurrent abort paths.
- Service request pending/ready/expired paths.

Required oracles:

- The sensor task continues across `Simulation::run` calls.
- Pending responder operations are not dropped and recreated after partial
  progress.
- Handler errors are surfaced deterministically as `SimError` through configured
  maps.

### Contention And Collision

Cover:

- Duplicate-address address query.
- Duplicate-address addressed command.
- Overlapping response bytes from two sensors.
- Clean `BusEvent::BusContention` delivery if the simulator exposes that
  convenience mode.
- Garbled/no-valid-frame behavior that causes recorder retry or no-response.

Required oracles:

- The primary oracle is recorder-visible behavior: retryable contention,
  corruption, or no valid frame. A clean simulator `Contention` trace event is
  supporting evidence, not the only protocol assertion.
- Tests that intentionally assert clean `BusEvent::BusContention` should label
  it as simulator bus-event taxonomy, because physical collision detection is
  adapter and hardware dependent.
- Duplicate-address scenarios should not shortcut through fake wrong-address
  responses.

### Self Echo

Cover:

- Default self-echo suppression.
- `SelfEchoMode::Echo` where an endpoint hears its own transmitted bytes.
- Recorder behavior under default suppression, proving local transmitted bytes
  do not get mistaken for sensor responses in representative transactions.
- Raw echo-on behavior as an adapter boundary: without adapter-level echo
  filtering or a future explicit echo-aware recorder surface, the generic
  recorder is allowed to see local echo as ordinary bus input and fail/retry.
- Echo behavior near break, mark, and no-break data windows, especially that
  local echo changes endpoint receive events without creating fake service
  requests or data responses.

Required oracles:

- Default suppression keeps representative recorder/sensor conversations
  successful and free of trace-visible recorder-local break/command echo.
- Echo mode changes receive-path behavior and surfaces trace-visible local echo.
- Tests must not claim that the plain generic recorder can distinguish local
  echo from an identical remote byte without adapter help.

## Fault And Adversarial Matrix

Each fault test should identify:

- The injected fault.
- Which endpoint/direction it affects.
- Why the recorder or sensor should treat it as retryable or terminal.
- The trace event proving the fault happened at the wire/event level.

Fault families:

- Drop byte/event.
- Delay byte/event.
- Replace byte.
- Parity error.
- Framing error.
- Forced timeout/silence.
- Forced contention.
- Duplicate address contention.
- Truncated or split response timing.
- Binary packet corruption.
- Non-compliant sensor fixtures for recorder robustness: missing service
  request, early line drive, more values than advertised, malformed status, and
  truncated responses. These must be labeled recorder-tolerance tests, not
  sensor-compliance tests.

Add at least one seeded-fault reproducibility test that proves:

- The generated schedule is stable.
- The generated schedule actually fires in a representative simulation.
- The resulting `TraceProjection` is stable across repeated runs.

Endpoint-specific seeded faults should either be documented as using global
wire-event ordinals or moved toward endpoint-local ordinal semantics before
their behavior becomes a public compatibility promise.

Randomized or generated fault plans may be used only when deterministic. Pin the
seed, report the generated schedule on failure, and keep the expected semantic
trace reproducible.

Committed golden fault fixtures should use explicit deterministic fault
placement, such as a byte predicate, frame-mode predicate, or named
command/response window. Seeded or generated schedules may assert
intra-version reproducibility, but should not become cross-version golden
artifacts until global-versus-endpoint-local ordinal semantics are deliberately
pinned.

## Golden Trace Matrix

Golden tests should serialize `TraceProjection`, not full diagnostic traces.
They should use canonical JSON or another deterministic representation with:

- `format_version` stored inside the artifact and asserted against
  `TraceProjection::format_version()`.
- Stable endpoint IDs.
- LF newlines.
- Deterministic object-field order.
- No host paths, debug object addresses, wall-clock timestamps, floating-point
  formatting, or other platform-dependent data.

Minimum golden scenarios:

- Identify one static sensor.
- Address query with one sensor.
- Duplicate-address address query/contention.
- Immediate measurement with no-break `D0`.
- Delayed measurement with service request.
- Delayed measurement without service request.
- Concurrent measurement while polling another sensor.
- Same-sensor concurrent abort.
- Metadata parameter polling ending at invalid parameter.
- Transparent multi-line extended text.
- High-volume ASCII multi-fragment collection.
- High-volume binary frame switch and typed decode.
- Retry after CRC corruption.
- Retry after no response.
- Stalled future/no-hang diagnostic.
- Literal spec transcripts from the SDI-12 PDF where practical, including
  ordinary measurement examples, CRC examples, high-volume ASCII examples,
  high-volume binary packet examples, and metadata examples.

Golden artifacts should live under a clearly named fixture directory, for
example:

```text
crates/sdi12-sim/tests/golden/
  identify_static.v2.json
  delayed_service_request.v2.json
  high_volume_binary.v2.json
```

Filenames may include the projection format version for readability, but the
artifact's internal `format_version` is authoritative. Snapshot updates should
require an explicit bless/update workflow and a human-readable explanation of
the semantic behavior change.

Golden serialization tests that require `serde` or snapshot tooling should be
feature-gated, for example with `#[cfg(feature = "serde")]`, so no-default and
default-feature checks remain meaningful while `--all-features` still exercises
the canonical artifacts.

If snapshot tooling is used, prefer a Rust-native explicit bless workflow such
as `insta`. Add a negative golden test or CI check proving that a corrupted
snapshot fails closed. Configure `.gitattributes` so golden fixtures keep LF
line endings on Windows, for example by forcing `text eol=lf` or disabling text
normalization for the golden fixture directory.

## Literal Spec Transcript Scenarios

The suite should include named scenarios that reproduce bytes from the SDI-12
PDF examples with real handlers:

- Ordinary measurement examples from section 4.4.8.4, including one-value,
  three-value, multi-fragment, no-service-request, and service-request cases.
- Concurrent overlap example from section 4.4.8.5, including the 45 second and
  15 second overlapping measurements.
- CRC examples from section 4.4.12.3.
- High-volume ASCII examples from section 5.1.1.
- High-volume binary command and packet examples from section 5.2.2, including
  the empty invalid-request packet.
- Metadata examples from section 6.2.4.

These tests should compare the literal command/response bytes where the spec
provides exact bytes, then also assert decoded values and semantic trace facts.
They are the strongest protection against accidentally testing only simulator
artifacts.

## Coverage Of Lower Crates

The simulator suite should reveal integration issues in these lower crates:

- `sdi12-core`: command and response grammars, CRC, data values, metadata,
  extended text, high-volume packet parsing/encoding.
- `sdi12-recorder`: break/no-break decisions, retry policy, session state,
  scheduler lockout, data collection, high-volume frame switching, error
  taxonomy.
- `sdi12-sensor`: responder runtime, handler dispatch, address changes,
  service requests, abort rules, metadata/high-volume/extended response
  construction.
- `sdi12-bus`: async trait capability boundaries, timing constants, frame modes,
  line events.
- `sdi12-sim`: virtual wire ordering, endpoint inbox semantics, contention,
  fault delivery, traces, determinism, no-hang limits.

When an integration test fails, the diagnosis should decide which crate owns the
fix. Avoid pushing protocol semantics into the simulator just to make an
integration test pass.

Async integration scenarios that drive recorder and responder tasks together
should run under a deterministic executor or harness with fixed poll ordering.
The suite should include a hard determinism self-check before committing async
goldens or cross-platform trace fixtures.

## Simulator Self-Checks

Most tests should exercise recorder and responder behavior. A small simulator
self-check subset should validate wire mechanics directly so protocol failures
can be diagnosed:

- Broadcast delivery and self-echo modes.
- Break and idle delivery to endpoint inboxes.
- Frame-mode changes and binary response windows.
- Contention/corruption delivery modes.
- Fault delivery by ordinal, endpoint, virtual time, frame mode, and byte
  predicate.
- Stalled-future and trace-limit diagnostics.

These tests should stay clearly labeled as simulator contract tests, not SDI-12
protocol compliance tests.

A small parity comparison against `FakeBus` may be useful for one representative
scenario, but only to document intentional substrate differences. `FakeBus`
remains scripted and one-sided; parity with it is not a simulator correctness
oracle.

## Test Naming

Prefer names that encode the spec behavior:

```rust
#[test]
fn spec_4_4_5_delayed_measurement_waits_for_service_request_then_uses_no_break_d0()

#[test]
fn spec_4_4_7_concurrent_measurement_allows_other_sensor_traffic_without_abort()

#[test]
fn spec_5_2_high_volume_binary_switches_to_8n1_and_retries_wrong_address_packet()
```

If exact section numbers become awkward, use command-family names but preserve
the behavior:

```rust
#[test]
fn high_volume_ascii_uses_unpadded_d999_indices()
```

## Acceptance Gates

Every integration-suite implementation pass should run:

```text
cargo fmt --all --check
cargo test -p sdi12-sim --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo check --workspace --no-default-features
cargo check -p sdi12-bus --no-default-features
cargo check -p sdi12-recorder --no-default-features
cargo check -p sdi12-sensor --no-default-features
cargo test -p sdi12-sim --examples --all-features
```

For trace/golden changes, also run:

```text
cargo test -p sdi12-sim --test spec_traces --all-features
```

CI should continue running `cargo test -p sdi12-sim --all-features` on Linux,
macOS, and Windows. Once committed golden semantic trace snapshots exist, the
cross-platform job should compare those canonical snapshots on every supported
host OS.

## Implementation Order

### Pass 1: Coverage Map And Support Helpers

- Create the coverage map.
- Move reusable test sensors and trace helpers into `tests/support`.
- During helper extraction, audit service-request, no-break, and timing helpers
  to ensure they use observed timestamps and public constants rather than
  private simulator deadline helpers.
- Preserve existing `protocol.rs` behavior while extracting helpers.
- Add direct tests for the minor gaps already identified by review:
  non-addressed sensor silence, timeout-bounded break/idle, conformance report
  disclaimer, seeded fault actually firing, and committed golden trace snapshot.
- Add direct tests for change-address refusal, high-volume ASCII always-CRC
  behavior, continuous metadata parameter commands, and base-versus-additional
  zero-count rules.

### Pass 2: Command Family Matrix

- Basic commands and address behavior.
- Measurement, verification, and ordinary `D0..D9`.
- Concurrent and continuous commands.
- Metadata.
- Extended and transparent text.

### Pass 3: High-Volume Matrix

- High-volume ASCII fragmentation and unpadded `D` indices.
- High-volume binary frame switching, typed packets, maximum payload, invalid
  request, wrong-address and corrupted-packet retries.

### Pass 4: Timing, Flowchart, And Retry Matrix

- Break/mark/idle boundaries.
- Service-request timing and abort boundaries.
- Recorder retry timing and retry classification.
- Sensor flowchart standby, wrong-address, quiet-period, and inter-character
  timeouts.
- Literal spec transcript scenarios that depend on timing and overlap.

### Pass 5: Golden Traces And Conformance Harness

- Add canonical semantic trace snapshots.
- Expand `conformance::*` helpers only after their public API preconditions are
  named and available.
- Add dataset-style `MemoryLogger` regression tests only after the logger shape
  is defined as a public or test-support API.
- Update docs to explain how downstream users can reuse the harness.

Pass 5 requires the following concrete API preconditions before implementation:
canonical `TraceProjection` serialization, stable field ordering, an internal
`format_version` field, a public `TraceProjection::format_version()` or
equivalent assertion hook, and an opt-in `serde`/snapshot feature path that
does not break no-default-feature builds.

Each pass should state its simulator API preconditions. If a pass needs an API
that does not exist yet, mark that row `Planned` rather than exporting or
testing a placeholder.

Each pass should be reviewed for two questions:

1. Does it increase true SDI-12 spec coverage, or merely add tests that flatter
   the current implementation?
2. Does it reveal any simulator assumption that should be fixed before using the
   harness as a trusted oracle?

## Review Protocol For The Test Suite

After the first complete implementation of this spec, run a multi-model review
focused on:

- Missing normative SDI-12 behavior.
- Tests that only check happy-path return values.
- Tests that encode simulator artifacts instead of protocol requirements.
- Gaps between `SPEC_COMPLIANCE.md` and the integration coverage map.
- Hardware/electrical claims that simulation cannot prove.
- Whether any failure would be hard to diagnose to the owning crate.

The desired reviewer verdict is not "many tests exist." The desired verdict is:

> The integration suite gives high confidence that the recorder, sensor, core,
> bus, and simulator crates compose correctly for all logical SDI-12 v1.4
> behavior that can be proven without physical hardware.
