# sdi12-sim Review Round 9

**Date:** 2026-06-07  
**Review type:** implementation milestone follow-up  
**Models:** Codex/GPT, Claude Opus, Gemini 3.1 Pro via Antigravity  
**Degraded:** no  
**Context:** full relevant repository snapshot, `docs/sdi12-sim.md`, round-8 fixes, validation trail  
**Clean result:** not clean

## Summary

Round 9 verified that the round-8 fixes moved the simulator substantially closer to the intended
production shape. Gemini reported the milestone clean. Claude reported no major issues and only
minor follow-ups. Codex found one concrete correctness bug in the persisted simulation contract:
the responder's no-break window was stored inside a short-lived future and was lost between
`Simulation::run` calls.

Because the split-run no-break loss affects a legitimate host-development workflow, this round is
not clean.

## Major Findings

### M1. Service-request no-break state is lost across `Simulation::run` boundaries

**Source:** Codex

`Simulation::run` rebuilds responder futures on every invocation and drops them when the recorder
future completes. Before the fix, the responder's no-break deadline lived inside those futures, so
it did not survive a host program that starts a measurement session in one `run`, waits for the
service request, then collects data from the returned session in a second `run`.

The recorder correctly omits the break for that `D0!` collection, but the sensor driver had
forgotten that no-break dispatch was still valid.

**Fix:** `7c3e420` persists `no_break_until` in each sensor slot instead of in the per-run future,
and adds `public_api_preserves_service_request_no_break_window_across_runs`.

## Minor Findings

### m1. `RunLimits::max_virtual_time` is absolute instead of per-run

**Sources:** Codex, Claude

The simulator treated `max_virtual_time` as an absolute timestamp. A long-lived simulation could
therefore fail later short runs only because cumulative `elapsed()` exceeded the configured
budget. The simulator spec frames run limits as no-hang guards for each invocation.

**Fix:** `7c3e420` computes a per-run deadline from the current simulation time and adds
`max_virtual_time_is_per_run_not_absolute_elapsed`.

### m2. Contention default semantics are still simplified

**Sources:** Codex, Claude

The simulator now detects byte and line-drive contention, but contention is still surfaced as a
clean `BusEvent::BusContention` by default. The current sim spec describes clean contention as an
explicit deterministic mode, with more realistic corrupted or missing frames as possible future
behavior. This is deterministic and useful for protocol tests, but it should either be made an
explicit mode or the spec should document the clean default as the production baseline.

**Disposition:** Track as a design follow-up for the next simulator refinement pass. It is not a
core-protocol blocker for the virtual recorder/sensor integration milestone.

### m3. Golden projection determinism could be pinned more tightly

**Source:** Claude

CI now runs simulator tests on multiple operating systems, and the semantic projection has a
byte-stability test, but there is not yet a committed golden projection fixture.

**Disposition:** Track as a future quality improvement. Existing deterministic tests and
cross-platform CI are sufficient for the current milestone.

### m4. `SelfEchoMode::Echo` ordering coverage is thin

**Source:** Claude

The echo test proves recorder-observable local bytes exist, but it does not deeply assert
interleaving relative to responder bytes.

**Disposition:** Track as a future quality improvement. The current coverage is enough to prove
the mode is wired into the virtual bus.

## Clean Areas Verified

- Delayed service requests now emit real service-request bytes before recorder timeout.
- The single-run service-request path is followed by a no-break `D0!` data retrieval.
- Responder buffer capacities cover protocol-sized extended text and high-volume binary payloads.
- Semantic projection emits completed facts only and uses format version 2.
- `RunLimits::max_trace_events` is enforced at build and runtime.
- The simulator materially drives real `AsyncRecorder`, `AsyncResponder`, and `Responder` paths,
  not scripted protocol responses.
- CI includes simulator-specific feature, example, and cross-platform gates.

## Validation After Fix

- `cargo test -p sdi12-sim --all-features`
- `cargo clippy -p sdi12-sim --all-targets --all-features -- -D warnings`

## Next Step

Run a fresh Round 10 review against commit `7c3e420`. Since Round 9 was not clean, Round 10 can be
the first of the two required consecutive clean rounds if all reviewers agree.
