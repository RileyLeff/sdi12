# Round 1 Review Triage

Date: 2026-06-06

Source: external adversarial review of repository HEAD around `f8d7e92`,
followed by local spot checks.

Scope for this repair round: core protocol/runtime correctness, bus trait
semantics, production adapter behavior, and test/feature hygiene. Additional
hardware adapters such as RP PIO, ESP RMT, and STM32 family-specific adapters
are intentionally deferred until the core transport boundary is solid.

## Executive Summary

The core parser, CRC, command grammar, high-volume binary packet model,
feature-gated crate structure, and many recorder/sensor state-machine helpers
held up well. The main weakness is the boundary between protocol code and real
transports:

- `ReadByte::read_byte(timeout)` did not define whether `timeout` means
  "wait for the next start bit" or "complete an entire byte read before this
  deadline."
- Recorder code uses SDI-12 inter-character gaps as start-bit deadlines.
- Some adapters map those deadlines to blocking byte-read timeouts or hide
  parity/framing failures behind ordinary `Error::Bus`.
- FakeBus returns bytes immediately and therefore did not expose the mismatch.

This can make tests green while real serial/adapter paths fail on wire traffic.

## Fix First

### 1. Define Byte-Read Timeout Semantics

Status: confirmed.

Problem: `sdi12-bus::ReadByte::read_byte(timeout)` and async equivalent do not
say what `timeout` measures. Recorder code treats it as the maximum wait for
the next response byte to begin, excluding the byte's own transmission time.
Some adapters treat it as a whole blocking read deadline.

Why it matters: SDI-12's 1.66 ms inter-character marking limit is shorter than
one 1200-baud byte. Treating it as a total byte-read timeout makes ordinary
multi-byte responses fail.

Fix direction:

- Document the trait contract as a next-byte/start-bit availability deadline.
- Make adapters that cannot observe start bits approximate by adding one byte
  time to total byte-read deadlines.
- Add tests that model byte latency and exercise production adapter wrappers.

### 2. Fix Serialport Read Timing

Status: confirmed by code inspection.

Problem: `sdi12-adapter-serialport` maps protocol gap timeouts directly to the
OS serial read timeout. At 1200 baud, this is too short for normal bytes after
the first byte.

Fix direction:

- Convert protocol byte-wait deadlines to host total-read deadlines by adding
  an SDI-12 byte-time allowance.
- Add a host serial fake test that proves a 1.66 ms protocol gap still permits
  receiving a byte that completes after one byte time.

### 3. Surface Packed-UART Parity And Framing As Bus Events

Status: confirmed by code inspection.

Problem: `sdi12-adapter-packed-uart` currently decodes 7E1 parity failures as
protocol errors through `read_byte`. Recorder retry logic only sees
`Error::Bus` and treats that as non-retryable.

Fix direction:

- Override `read_event` and async `read_event` in `PackedUartBus`.
- Convert unpack parity failures to `BusEvent::ParityError`.
- Preserve inner bus parity/framing/contention events.
- Add recorder-through-packed-uart retry tests.

### 4. Fix Or Downgrade Embedded-IO Timeout Semantics

Status: confirmed by code inspection.

Problem: `sdi12-adapter-embedded-io` ignores read timeouts. Blocking and async
reads can wait forever or until EOF.

Fix direction:

- Do not present embedded-io as a spec-complete SDI-12 transport by itself.
- Either remove high-level timeout claims or add a timeout-capable wrapper type.
- Document it as a byte-stream building block that must be composed with
  line-control and timing capabilities for compliant recorder/sensor use.

### 5. Add Adapter-Engine Integration Tests

Status: confirmed test gap.

Problem: recorder and sensor tests primarily use `FakeBus`; adapter tests mostly
test adapters alone. That misses the interaction between frame modes, byte
timing, parity surfacing, retries, and real adapter wrappers.

Fix direction:

- Add recorder tests through `PackedUartBus` with a fake inner bus.
- Add serialport-host fake tests for timeout conversion.
- Prefer tests that fail on the current adapter behavior and pass after fixes.

## Runtime And State-Machine Repairs

### 6. Sensor No-Break Command Intake

Status: likely real design gap.

Problem: `Responder::serve_one` always waits for a break. SDI-12 permits some
same-sensor `D0` traffic without a new break after an immediate measurement or
recent service request. The recorder already emits such no-break commands.

Fix direction:

- Add an explicit responder entry point for command intake after a recent
  service request or immediate response.
- Keep `serve_one` as the break-woken path.
- Add fake-bus tests that feed `D0` without a preceding break.

### 7. Recorder Session Timing For Break Decisions

Status: likely real.

Problem: `collect_ascii_from_session` decides whether `D0` needs a break from
readiness state only. It does not know how much time elapsed after an immediate
response or service request.

Fix direction:

- Extend session/readiness state or add explicit timestamped collection APIs.
- Ensure `D0` is only sent without break inside the 87 ms no-break window.
- Preserve the current convenient helpers, but make conservative behavior
  explicit if timing context is unavailable.

### 8. Service-Request Lockout Interpretation

Status: needs careful spec reread.

Problem: the review argues that the recorder may allow other-sensor traffic
after service request but before data collection, while the compliance matrix
claimed no other communication during non-concurrent measurement waiting.

Fix direction:

- Reread the relevant SDI-12 measurement/service-request flow.
- Decide whether lockout lasts until service request or until data collection.
- Adjust `MeasurementSession`/`MeasurementScheduler` and tests accordingly.
- Update compliance notes so they do not overclaim.

## Feature And API Hygiene

### 9. `serde` And `defmt` Features Are Advertised But Empty

Status: confirmed by grep.

Problem: features exist and are documented, but no public types derive
`serde::{Serialize, Deserialize}` or `defmt::Format`.

Fix direction:

- Either implement derives for appropriate public value types with cfg_attr, or
  remove the features and claims before release.
- Add compile tests or feature-specific checks.

### 10. Per-Crate Default Tests

Status: confirmed.

Problem: `cargo test -p sdi12-core` currently fails because the test module uses
`to_string()` without importing `alloc::string::ToString` under default features.
Workspace all-feature tests hide this.

Fix direction:

- Fix the core test import or test shape.
- Add per-crate default/no-default CI checks.

### 11. Public Heapless And Const-Generic Capacity Ergonomics

Status: design risk, not immediate correctness bug.

Problem: public APIs expose `heapless` and many const generic capacities. This
may be acceptable for no-std control, but it creates API churn risk and user
friction.

Fix direction:

- Re-export `heapless` from facade/lower crates if public signatures keep using
  it.
- Document minimum buffer sizes for valid max-size frames.
- Consider higher-level owned/alloc helpers behind `alloc`.

## Other Confirmed Or Plausible Follow-Ups

- Sensor auto-fragmentation currently uses an internal 40-value aggregate
  buffer; this should be documented, made configurable, or avoided for large
  concurrent/high-volume measurements.
- Binary packet capacity constants should distinguish payload capacity from
  whole packet capacity.
- Inbound sensor command parsing should consider `read_event` so parity,
  framing, contention, and break events are represented consistently.
- Public enums likely need `#[non_exhaustive]` before a public release.
- Error types outside `sdi12-core` need `Display` and possibly
  `core::error::Error`/`std::error::Error` integration.
- Extended-text edge cases and metadata CRC interpretation need a focused spec
  reread before changing behavior.

## Deferred Adapter Work

These are valuable but deferred until the transport contract above is fixed:

- RP2040/RP235x PIO or Embassy RP adapter.
- ESP RMT adapter.
- STM32 UART/timer/input-capture adapter.
- Hardware-in-loop smoke tests.
- Additional Linux/Raspberry Pi responder validation.

## Acceptance Criteria For Round 1 Repairs

- `ReadByte`/`AsyncReadByte` contract is documented and tests encode it.
- Serialport and packed-uart no longer fail the core recorder model for normal
  byte timing or retryable parity faults.
- At least one recorder test runs through a production adapter wrapper.
- `cargo test -p sdi12-core` passes without relying on workspace feature
  unification.
- Feature claims are either implemented or removed.
- Compliance matrix is updated to distinguish fixed code, application policy,
  and hardware validation boundaries.
