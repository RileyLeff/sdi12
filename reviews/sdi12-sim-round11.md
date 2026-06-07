# sdi12-sim Review Round 11

**Date:** 2026-06-07  
**Review type:** implementation milestone follow-up  
**Models:** Codex/GPT, Gemini 3.1 Pro via Antigravity, Claude Opus attempted  
**Degraded:** yes; Claude CLI returned no usable verdict  
**Context:** full relevant repository snapshot, `docs/sdi12-sim.md`, round-10 fixes, validation trail  
**Clean result:** not clean

## Summary

Gemini marked the milestone clean and verified the round-10 scheduler fixes. Claude did not return
a usable review verdict. Codex found two concrete service-request readiness gaps plus one ordered
inbox cleanup issue. The findings were reproducible and aligned with the simulator spec, so the
merged round is not clean.

## Major Findings

### M1. `ReadyAfter` can emit before the declared ready time

**Source:** Codex

The first `ServiceRequestReadiness::ReadyAfter` implementation clamped a readiness instant later
than the last safe service-request start back to the last safe instant. That could emit a service
request before the configured readiness source said the virtual sensor was ready.

**Fix:** `a14aa07` keeps `ReadyAfter` truthful. If `ready_at` is before the latest safe instant,
the simulator emits there. If `ready_at` is later than the latest safe instant, the simulator closes
the service-request window at the latest safe instant without emitting an early service-request
frame.

### M2. Delayed non-concurrent measurement without service request is unsupported

**Source:** Codex

The simulator spec includes the common path where a delayed non-concurrent measurement does not
emit a service request and the recorder waits until `ttt` before sending a break-delimited data
command. The round-10 readiness enum only covered latest-safe and explicit-ready emission.

**Fix:** `a14aa07` adds `ServiceRequestReadiness::Disabled`. The simulator closes the responder's
pending service-request obligation without writing a service-request frame, allowing the real
responder to preserve data for the recorder's later `D0!` request. The new test
`public_api_delayed_measurement_can_wait_ttt_without_service_request` covers this path.

### M3. Completed non-actionable events can park at the responder inbox front

**Source:** Codex

After the ordered-inbox refactor, a completed byte/fault outside a no-break window could remain at
the front of the responder inbox without registering a future deadline. That made the ordered queue
more correct than before but not fully clean.

**Fix:** `a14aa07` has responder dispatch drain completed non-actionable front events while still
preserving break priority and dispatching valid no-break command bytes through the real no-break
responder path.

## Minor Findings

No new blocking minor findings were merged from this round. Earlier non-blocking notes about
deterministic contention realism and delayed-fault contention windows remain future refinement
items.

## Validation After Fix

- `cargo test -p sdi12-sim --all-features`
- `cargo clippy -p sdi12-sim --all-targets --all-features -- -D warnings`
- `cargo test -p sdi12-sensor --all-features`

## Next Step

Run a fresh Round 12 review against commit `a14aa07`. Since Round 11 was not clean, Round 12 can be
the first of the two required consecutive clean rounds if all usable reviewers agree.
