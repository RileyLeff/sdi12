# sdi12-sim Claude HEAD Review

**Date:** 2026-06-07  
**Reviewer:** Claude Opus via Claude CLI  
**Reviewed commit:** `b98508c`  
**Review type:** focused read-only review of current HEAD against `docs/sdi12-sim.md`  
**Result:** clean

## Summary

Claude reviewed current `HEAD` after the public API guard and completion audit were added. It marked
the implementation clean for the async simulator plan and found no major correctness, protocol,
determinism, hang, or spec-parity blockers.

Claude specifically agreed that `sdi12-sim` is suitable as a rigorous integration-style harness:
the simulator drives real `AsyncRecorder<SimEndpoint>` logic against real
`AsyncResponder`/`Responder` tasks through the virtual bus, while protocol bytes remain produced by
`sdi12-core`, `sdi12-recorder`, and `sdi12-sensor`.

## Major Findings

None.

## Notable Clean Areas

- No protocol-response fabrication or shortcut calls into responder command handlers were found.
- The responder dispatch path uses a non-consuming inbox classification step, then lets the real
  responder consume bus events.
- Finite `RunLimits`, stalled-future detection, trace caps, and virtual-time deadlines provide the
  no-hang behavior the spec requires.
- Sensor/responder state persists across `Simulation::run` calls, including pending no-break and
  service-request state.
- Determinism is based on integer `Duration`, fixed task order, stable vectors/queues, and a pinned
  `SplitMix64V1` seeded fault generator.
- Service-request scheduling is driven from real responder `PendingTransferInfo` plus the simulator's
  explicit `ServiceRequestReadiness` adapter.
- The public API guard proves intended names compile and reserved/prohibited future APIs are not
  exported.

## Minor Findings

### m1. Conformance reports omit an explicit hardware-validation disclaimer

Claude noted that `conformance::SensorReport` carries only checks. The crate-level docs clearly
describe the simulator boundary, and conformance check names use a `software-*` prefix, but the report
type itself does not embed the spec-requested software-conformance/hardware-validation disclaimer.

### m2. Cross-OS determinism is verified indirectly

The CI matrix runs `cargo test -p sdi12-sim --all-features` on Linux, macOS, and Windows, and tests
compare trace projections within a run. Claude suggested a committed canonical `TraceProjection`
snapshot would more directly prove byte-identical cross-OS semantics.

### m3. Seeded endpoint-specific fault plans use global ordinals

`FaultPlan::seeded_from(endpoint, ...)` generates global wire-event ordinals, then filters by
endpoint at application time. This is deterministic, but a chosen ordinal may not correspond to a
byte sent by that endpoint. Claude also noted that serialized seeded plans currently serialize the
resolved schedule rather than an algorithm/version marker.

### m4. Recorder retry policy is not configurable through the simulator builder

`Simulation::run` constructs `AsyncRecorder::new(...)` with default retry policy. The spec describes
recorder-policy configuration as optional, so this is not a blocker.

### m5. A few matrix rows could use more direct assertions

Claude called out dedicated tests for non-addressed sensor silence and timeout-bounded
`wait_for_break`/`wait_for_idle` behavior as useful confidence improvements, even though surrounding
tests already exercise those paths indirectly.

### m6. Documentation guides are present but thin

Crate docs cover the boundaries, self echo, FakeBus comparison, examples, and async/blocking status,
but the trace interpretation, golden-trace, and hardware handoff guides could become fuller over
time. `Trace::pretty()` is functional debug output rather than a polished protocol conversation.

### m7. Idle sensor futures rely on engine polling rather than registering a wake source

When a sensor waits for a break with an empty inbox and no service-request/no-break deadline,
`wait_for_responder_input` can return `Poll::Pending` without registering a wake source. This is safe
in the current deterministic scheduler because sensors are polled each step and recorder activity
registers deadlines, but it slightly differs from the spec's literal wake-source language and merits
a future comment or explicit test if the scheduler changes.

### m8. Recorder endpoint receive state persists across runs

Claude noted that recorder endpoint inbox and frame mode persist across `run` calls. This is faithful
to a real recorder receive path rather than a simulator bug, but test authors should understand that
splitting logic across runs does not imply an automatic RX flush.

## Claude's Spec-Parity Assessment

Claude's conclusion:

- The implementation materially satisfies the async simulator definition of done.
- It genuinely exercises real recorder/responder behavior rather than scripting or fabricating
  responses.
- It is suitable as a rigorous integration-style harness for recorder, sensor, and core behavior.
- `BlockingSimulation` remaining absent is legitimate because the spec permits it to remain reserved
  until deterministic blocking behavior can be proven.

## Confidence Notes

Claude had enough context for a high-confidence simulator review: the full simulator source, tests,
examples, CI workflow, completion audit, and simulator spec were provided. Its only caveats were that
it did not run the local validation commands itself and only received excerpts of the lower
recorder/sensor implementations.
