# sdi12-sim Review Round 8

**Date:** 2026-06-07  
**Review type:** implementation milestone  
**Models:** Codex/GPT, Claude Opus, Gemini 3.1 Pro via Antigravity  
**Degraded:** no  
**Context:** full relevant repository snapshot, `docs/sdi12-sim.md`, implementation status, validation trail  
**Clean result:** not clean

## Summary

All three reviewers agreed that `sdi12-sim` is materially implemented: the crate drives real
`sdi12-recorder` and `sdi12-sensor` state machines over a deterministic virtual bus rather than
fabricating protocol responses. Gemini found no issues. Codex and Claude both identified a real
delayed service-request bug; Codex also flagged several simulator-quality gaps that should be
fixed before calling the milestone clean.

## Major Findings

### M1. Delayed service request is scheduled at an expired boundary

**Sources:** Codex, Claude

`latest_service_request_start` schedules the service-request attempt at exactly:

```text
started_at + processing_time - (MARK_BEFORE_RESPONSE + 3 * BYTE_TIME_7E1_US)
```

But `sdi12-sensor` treats the service request as expired when:

```text
elapsed + MARK_BEFORE_RESPONSE + 3 * BYTE_TIME_7E1_US >= processing_time
```

The equality means the simulated responder returns `Expired`, so delayed-measurement tests can
pass by falling back to recorder `ttt` expiry and a break-delimited `D0!` instead of proving the
service-request frame was emitted and followed by no-break data retrieval.

**Required fixes:**

- Schedule strictly before the boundary, mirroring the recorder-side one-microsecond margin.
- Add a trace-level test proving the service-request bytes cross the virtual wire.
- Add a trace-level test proving the follow-up `D0!` occurs without an intervening recorder break.

### M2. Responder buffer capacities are too small for protocol maxima

**Source:** Codex

The simulator currently drives responders with `serve_one::<_, 64, 128, 128>`, which is too small
for max high-volume binary packets and large extended-text responses. The simulator should use
protocol-sized const capacities so host-local virtual sensors are not artificially narrower than
real protocol support.

**Required fixes:**

- Use simulator constants based on `sdi12-core` protocol maxima.
- Add coverage for a max-size high-volume binary packet.
- Add coverage for an extended-text response larger than the previous 128-byte response buffer.

### M3. No-break dispatch is too permissive

**Source:** Codex

`outcome_allows_no_break` enables no-break command handling after any ordinary response or
measurement-start response. That can mask logger bugs where a break should have been required
after identification, metadata, continuous reads, or delayed/concurrent measurement starts that do
not yet have a valid immediate data window.

**Required fixes:**

- Replace the boolean with a deadline-bounded no-break window.
- Open that window only after immediate measurement starts or after a service request is actually
  sent.
- Expire the window using `IDLE_BEFORE_BREAK_REQUIRED`.
- Add tests for the helper behavior and the service-request no-break path.

## Minor Findings

### m1. `RunLimits::max_trace_events` is public but not enforced

**Source:** Codex

`Trace::bounded(limit)` enforces a trace cap, but `RunLimits::max_trace_events` is currently a
no-op. Either remove it or enforce it. Since finite run limits are part of the simulator contract,
enforce it directly.

### m2. Semantic trace projection creates duplicate bytes and fake timeouts

**Sources:** Codex, Claude

`SemanticTraceEvent::from` maps both `ByteStarted` and `ByteCompleted` to `Byte`, and maps
`ReadStarted` to `Read(...Timeout)`. This is misleading for golden trace snapshots.

**Required fixes:**

- Omit diagnostic start events from semantic projections or represent them distinctly.
- Ensure semantic `Byte` events correspond to completed transmitted bytes only.
- Ensure semantic `Read` events correspond to actual read completions only.
- Bump the projection format version.

### m3. Contention modeling misses line-drive conflicts

**Source:** Codex

Byte overlap contention is covered, but `drive_line` does not detect conflicting line drivers or a
break/mark drive during another endpoint's active byte. The virtual wire should at least trace and
deliver contention for those cases, while still leaving electrical collision realism to hardware
tests.

### m4. CI and examples are not yet review-gated

**Source:** Claude

The local validation trail is strong, but CI does not yet enforce the full simulator gate:
per-package no-default checks, `sdi12-sim` all-feature tests, example builds, and cross-OS
determinism. This should be handled in a later CI/docs pass unless the milestone explicitly
includes repository CI.

### m5. Conformance remains intentionally thin

**Sources:** Codex, Claude

The conformance module is useful but narrow: identification plus one configured ASCII measurement.
This is acceptable as a starter software conformance kit, but not full SDI-12 conformance.

## Notes

- The two-queue endpoint model (`inbox` plus `line_events`) diverges from the spec's ideal
  "single ordered inbox"; break-clears-inbox mitigates the known stale-byte issue, but future work
  should keep ordering under review.
- `SelfEchoMode::Echo`, `FlakySensor`, and the `Stalled` no-hang path need direct tests.
- Gemini reported the milestone clean, but the Codex/Claude service-request finding is concrete
  and reproducible by code inspection, so the merged round is not clean.

## Planned Fix Pass

1. Fix service-request timing and no-break window semantics.
2. Raise responder capacities to protocol maxima and add max-payload tests.
3. Enforce `RunLimits::max_trace_events`.
4. Clean up `TraceProjection` semantics and bump the projection version.
5. Add line-drive contention coverage.
6. Re-run the full validation suite and start the next review round.
