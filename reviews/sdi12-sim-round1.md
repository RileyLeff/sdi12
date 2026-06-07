# sdi12-sim Spec Review Round 1

Date: 2026-06-07

Source: review workflow run against `docs/sdi12-sim.md` with repository context
from `dirgrab`, excluding old review artifacts, `spec.pdf`, `Cargo.lock`, and
`target/`.

Temporary artifacts: `/tmp/sdi12-sim-spec-review1-rxWXIFBT`

Models:

- Codex/GPT via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Result: **not clean**. Codex and Claude both had enough context and reported
blocking issues. Gemini reported clean with notes that overlapped the same
implementation traps.

## Major Findings

### 1. Async dependency features were underspecified

Source: Codex.

The spec required async bus/recorder/sensor traits but did not state that
`sdi12-sim` must explicitly enable dependency features
`sdi12-bus/async`, `sdi12-recorder/async`, and `sdi12-sensor/async`,
including under workspace `--no-default-features`.

Resolution: updated the crate graph and feature model to require explicit async
dependency feature forwarding and no public `async` feature on `sdi12-sim`.

### 2. Default `conformance` conflicted with Phase 1

Source: Codex, Claude.

The feature table made `conformance` default-on even though Phase 1 explicitly
exports no conformance module and the spec forbids placeholder modules/features.

Resolution: made `conformance` non-default and introduced only in Phase 4 when
the real conformance kit exists.

### 3. `Simulation::run` error and lifetime contract was not implementable

Source: Codex, Claude, Gemini note.

The examples used `?` on real recorder methods while only converting
`SimError`, and returned borrowed protocol views from `async move` futures. The
spec also did not define `SimEndpoint::Error`.

Resolution: specified `SimEndpoint::Error = SimError`, required closure errors
to absorb both `SimError` and `sdi12_recorder::Error<SimError>`, recommended
Rust 1.85 async closures or an equivalent compile-tested helper trait, and
changed examples to return owned summaries from non-`move` async closures.

### 4. Delayed service-request scheduling was implicit

Source: Codex, Claude.

The simulator needs deterministic wakeups for pending delayed measurements, but
the current responder API does not expose enough scheduling information to avoid
arbitrary polling.

Resolution: added a responder-driver contract requiring preserved responder
state, deterministic racing between break waits and due service requests, and a
Phase 0/2 precondition to expose service-request deadlines/readiness wake
sources before delayed-measurement support ships.

### 5. `sensor(address, handler)` split address ownership

Source: Codex, Claude.

The handler trait already owns the protocol address via `handler.address()`.
Passing a separate builder address could create split-brain traces and tests.

Resolution: changed the public shape to `sensor(handler)`, with duplicate
addresses represented by distinct handlers returning the same address. Address
changes flow through the real handler `set_address` path.

## Minor Fixes

- Replaced the general-purpose executor suggestion with a fixed-order simulator
  scheduler requirement.
- Clarified responder state persistence across `run` calls.
- Split `Trace::bounded(limit)` hard-overflow behavior from future lossy
  `Trace::ring(limit)`.
- Clarified `TraceSink` best-effort versus fallible modes.
- Reworded wrong-address response faults as wire-level corruption or deliberate
  real-handler fixtures, not duplicate-address shortcuts.
- Added missing break-recognition timing constants and release-bound semantics.
- Added acceptance gates for one-way dependency direction, no direct responder
  shortcut calls, no wall-clock APIs in protocol crates, and no empty features
  or modules.

## Notes

The reviewers agreed that the overall direction is sound: real
recorder/responder paths, deterministic virtual time, semantic trace
projections, strict no-hang behavior, and clear hardware-validation boundaries.
