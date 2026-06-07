# sdi12-sim Review Round 14

**Date:** 2026-06-07  
**Review type:** implementation milestone follow-up  
**Models:** Codex/GPT, Gemini 3.1 Pro via Antigravity; Claude Opus smoke-tested  
**Degraded:** yes — Claude CLI still returned a usage-limit error on a one-line smoke test  
**Context:** focused repository snapshot, `docs/sdi12-sim.md`, post-round-13 no-break fix, validation trail  
**Clean result:** not clean

## Summary

Gemini marked the post-round-13 simulator state clean. Codex marked it not clean with two major
findings:

1. `ServiceRequestReadiness::Disabled` and too-late `ReadyAfter` closed the pending service-request
   state at the latest-safe service-request instant, before `ttt`, which could change break-abort
   semantics for non-concurrent delayed measurements.
2. Several simulator-level protocol matrix items were still proven mostly by lower-crate `FakeBus`
   tests instead of by real recorder/responder code through virtual endpoints.

Both findings were fixed after the review, so Round 14 does not count toward the two-clean-round
gate.

## Major Findings

### M1. Service-request closure before `ttt` changed pre-`ttt` break behavior

**Source:** Codex  
**Status:** fixed after review

The simulator used `ServiceRequestWake::Close` at the latest-safe instant when service requests were
disabled or an explicit readiness time was too late to emit safely. Calling
`close_pending_service_request()` before the advertised processing deadline made that internal
"cannot emit now" state indistinguishable from an actual service-request completion, so a break in
the gap before `ttt` could preserve data that should have been aborted.

**Fix:** `ServiceRequestReadiness::Disabled` and too-late `ReadyAfter` now schedule the close wake
at the advertised processing deadline instead of the latest-safe service-request start. A new
simulator integration test sends a raw recorder break after the latest-safe instant but before
`ttt`, then waits to `ttt` and verifies retained data was aborted.

### M2. Required retry/fault matrix needed more virtual-endpoint coverage

**Source:** Codex  
**Status:** fixed after review

The simulator had broad integration coverage but still leaned on lower-crate scripted tests for
several retry/fault cases called out in `docs/sdi12-sim.md`.

**Fixes:**

- Added virtual-endpoint retry tests for no response, framing error, contention, CRC corruption,
  and wrong-address binary packet.
- Added a `Fault::ReplaceByte { byte }` primitive with stable semantic trace projection support so
  CRC and wrong-address retry paths can be exercised by real byte corruption.
- Refined `Fault::ForceTimeout` to model an unobservable byte with no virtual wire occupancy or
  byte-time delay, which lets no-response scenarios retry without artificial contention from a
  "silent" response.
- Added simulator coverage for same-sensor concurrent abort and invalid metadata parameter
  responses.

## Clean Areas Verified

- The no-break command start-time boundary fix from Round 13 remains covered and green.
- Disabled service requests still allow collection after the full `ttt` deadline when no pre-`ttt`
  break occurs.
- Real recorder/responder paths now cover a wider retry/fault matrix through `SimEndpoint`.

## Validation After Fix

- `cargo fmt --all --check`
- `cargo test -p sdi12-sim --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
- `cargo check --workspace --no-default-features`
- `cargo test -p sdi12-sim --examples --all-features`
- `cargo doc -p sdi12-sim --all-features --no-deps`

## Next Step

Commit these fixes and run a fresh review round. Since Round 14 was not clean, the next clean round
will be the first of the two required consecutive clean rounds.
