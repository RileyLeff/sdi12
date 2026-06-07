# sdi12-sim Review Round 12

**Date:** 2026-06-07  
**Review type:** implementation milestone follow-up  
**Models:** Codex/GPT, Claude Opus, Gemini 3.1 Pro via Antigravity  
**Degraded:** no  
**Context:** full relevant repository snapshot, `docs/sdi12-sim.md`, round-11 fixes, validation trail  
**Clean result:** not clean

## Summary

Gemini marked the milestone clean. Claude marked the simulator clean but noted that the recorder's
service-request wait abandoned the first-byte wait before `ttt`. Codex identified that behavior as
a blocking correctness issue for `ServiceRequestReadiness::Disabled`: the simulator could preserve
data for a break-delimited `D0!` in the gap between the latest safe service-request start and the
advertised processing deadline.

The merged round is therefore not clean.

## Major Finding

### M1. Disabled service-request mode does not prove the recorder waits until `ttt`

**Source:** Codex

`ServiceRequestReadiness::Disabled` closed the pending service-request window at the latest safe
service-request start. Meanwhile, the recorder returned `Ok(false)` from service-request waiting as
soon as that shortened first-byte timeout expired. The combination could allow data collection
before `pending.started_at + processing_time`, especially with immediately-ready virtual scaffold
sensors.

**Fix:** `91c245d` changes blocking and async recorder service-request waits so a missing first
byte still waits out the remaining advertised processing interval before returning
`ProcessingTimeElapsed`. Recorder tests now assert the fake bus clock reaches the full `ttt`
deadline in both the no-response and too-late-first-byte paths.

## Clean Areas Verified

- `ReadyAfter` no longer emits before the declared readiness instant.
- Disabled service-request mode suppresses the service-request frame and preserves the pending
measurement for break-delimited data collection.
- Ordered inbox dispatch, long-lived responder tasks, no-break persistence, trace limits,
  protocol-sized capacities, semantic projection, contention, self-echo, and scaffolds remain
  materially implemented and tested.

## Notes

- Claude noted `wait_line_event` relies on the dispatcher invariant that the wanted line event is at
  the ordered inbox front. That remains a non-blocking internal invariant to document or harden in a
  future cleanup.
- Claude also noted a possible workspace MSRV mismatch around newer Rust syntax. This is outside
  the simulator milestone and should be handled in a separate release-readiness pass.

## Validation After Fix

- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo fmt --all --check`
- `cargo test -p sdi12-recorder --all-features`
- `cargo test -p sdi12-sim --all-features`

## Next Step

Run a fresh Round 13 review against commit `91c245d`. Since Round 12 was not clean, Round 13 can be
the first of the two required consecutive clean rounds if all reviewers agree.
