# sdi12-sim Review Round 10

**Date:** 2026-06-07  
**Review type:** implementation milestone follow-up  
**Models:** Codex/GPT, Claude Opus, Gemini 3.1 Pro via Antigravity  
**Degraded:** no  
**Context:** full relevant repository snapshot, `docs/sdi12-sim.md`, round-9 fixes, validation trail  
**Clean result:** not clean

## Summary

Gemini and Claude both marked the milestone clean and verified the round-9 fixes. Codex found three
spec-completeness issues in the simulator scheduler and responder driver. Two were concrete
implementation gaps: responder operation futures were still recreated per `Simulation::run`, and
endpoint delivery still used separate queues for bytes versus break/idle events. The third was the
readiness side of delayed service-request scheduling: the simulator had a latest-safe wakeup but no
explicit opt-in earliest-ready source.

Because the Codex findings were grounded in the simulator spec and current code, the merged round
is not clean.

## Major Findings

### M1. Endpoint events are not represented as one ordered inbox

**Source:** Codex

The simulator kept byte/fault events in `EndpointState::inbox` and break/idle events in
`line_events`. That made it possible for `wait_for_break`, `wait_for_idle`, `read_event`, and the
responder dispatcher to observe different event orderings. The simulator spec explicitly requires
one ordered per-endpoint inbox so wrong dispatch attempts cannot consume, skip, or reorder break,
idle, byte, timeout, contention, or corruption events.

**Fix:** `ed2d9a2` removes the separate `line_events` queue and delivers break/idle markers into
the same ordered endpoint inbox as bytes and wire faults. Byte reads and responder dispatch consume
idle markers as line-state bookkeeping so recorder reads do not treat pre-response/pre-command idle
as protocol data.

### M2. Responder operation futures are recreated across host `run` calls

**Source:** Codex

Round 9 persisted `no_break_until`, but the simulator still rebuilt borrowed responder futures
inside every `Simulation::run` call. If a host closure completed while a responder operation had
partially read a command, registered a wait, or begun a response write, the operation-local future
state would be dropped. The simulator spec requires cancellation safety for pending responder
operations.

**Fix:** `ed2d9a2` stores one long-lived owning task future per attached sensor. Each task owns the
real responder and `SimEndpoint`, and `Simulation::run` polls those stored tasks instead of
recreating temporary borrowed futures.

### M3. Service-request scheduling lacks an explicit earliest-ready source

**Source:** Codex

The simulator scheduled delayed service-request attempts at the latest safe instant derived from
the advertised `ttt` deadline. That avoids arbitrary polling, but it could not represent a virtual
sensor that is known ready earlier than the latest safe fallback.

**Fix:** `ed2d9a2` adds `ServiceRequestReadiness` and builder methods for async and blocking
sensors. The default remains `LatestSafe` for opaque handlers; opt-in `ReadyAfter(Duration)` gives
the simulator an explicit earliest-ready wake source. The new test
`public_api_service_request_readiness_can_emit_before_latest_safe_deadline` proves early service
request emission through the real recorder/responder path.

## Minor Findings

### m1. Contention remains deterministic rather than electrically realistic

**Sources:** Codex, carried from previous rounds

The simulator still reports clean `BusEvent::BusContention` for collisions by default. This is a
deliberate deterministic protocol-test behavior, not electrical validation. It remains a future
refinement area if the spec wants separate contention realism modes.

### m2. Fault delay does not extend the physical contention window

**Source:** Claude

`Fault::DelayByte` shifts delivered byte visibility but does not extend `transmitting_until`.
This only matters when a delayed byte overlaps another deliberate collision scenario.

**Disposition:** Track as a future fault-model refinement. It is not blocking the virtual
recorder/sensor integration milestone.

## Clean Areas Verified

- Round 9 split-run no-break persistence and per-run virtual-time fixes were verified correct by
  Claude and Gemini and regression-tested locally.
- The simulator materially drives real `AsyncRecorder`, `AsyncResponder`, and `Responder` paths.
- Protocol-sized responder capacities, semantic trace projection, trace caps, self-echo, flaky
  scaffolds, and simulator examples remain implemented and tested.

## Validation After Fix

- `cargo test -p sdi12-sim --all-features`
- `cargo clippy -p sdi12-sim --all-targets --all-features -- -D warnings`
- `cargo fmt --all --check`

## Next Step

Run a fresh Round 11 review against commit `ed2d9a2`. Since Round 10 was not clean, Round 11 can be
the first of the two required consecutive clean rounds if all reviewers agree.
