# sdi12-sim Review Round 13

**Date:** 2026-06-07  
**Review type:** implementation milestone follow-up  
**Models:** Codex/GPT, Gemini 3.1 Pro via Antigravity; Claude Opus attempted  
**Degraded:** yes — Claude CLI returned `You've hit your monthly spend limit · raise it at claude.ai/settings/usage`  
**Context:** focused repository snapshot, `docs/sdi12-sim.md`, round-12 fix notes, validation trail  
**Clean result:** clean, but not counted toward the next post-fix clean streak

## Summary

Codex and Gemini both marked the simulator milestone clean. Gemini reported no findings. Codex
reported no major findings and confirmed the Round 12 `ttt` wait issue was addressed, but it found
one concrete no-break boundary edge worth fixing before declaring the implementation done.

Because that no-break edge was fixed immediately after the review, Round 13 is filed as a degraded
clean review of the pre-fix snapshot rather than the first round in the next two-clean-round gate.

## Minor Findings

### m1. No-break dispatch used completion time instead of command-byte start time

**Source:** Codex  
**Status:** fixed after review

`wait_for_responder_input` accepted no-break commands only while the current virtual time was still
inside the no-break window. A command byte that started inside the window but completed just after it
could be discarded when the responder loop woke at the no-break deadline.

The fix compares the candidate inbox event's `started_at` with the no-break deadline and waits for
an already-started no-break command event to complete before returning `NoBreakCommand`. A focused
internal regression covers the boundary where the byte starts before the deadline and completes
after it.

### m2. `conformance` remains an early smoke-test surface

**Source:** Codex  
**Status:** accepted as non-blocking

The `conformance` feature exposes a small identification plus optional ASCII measurement check. It
should not yet be described as a complete conformance suite. This is non-blocking for the simulator
milestone because the feature is additive and the broader protocol conformance work remains tracked
separately.

### m3. Simulator integration matrix can continue growing

**Source:** Codex  
**Status:** accepted as non-blocking

Codex noted additional useful simulator-level coverage areas, including concurrent abort through the
simulator, invalid metadata parameter response, high-volume ASCII fragmentation, wrong-address binary
retry, and timeout-bounded break/idle behavior. Existing lower-crate tests cover several of these,
and the simulator has broad integration coverage, but these remain good future hardening targets.

## Clean Areas Verified

- The simulator drives real recorder and responder state machines through virtual endpoints rather
  than fabricating protocol responses.
- Ordered inbox dispatch, long-lived responder futures, service-request readiness modes, full-`ttt`
  waiting without service requests, split-run no-break persistence, virtual time, traces, faults,
  scaffolds, and examples are materially implemented.
- Gemini found no scaffolding, fake adapters, reward-hacking fixtures, or TODO-shaped blockers.

## Validation During/After Round

- `cargo check --workspace --no-default-features`
- `cargo test -p sdi12-sim --examples --all-features`
- `cargo doc -p sdi12-sim --all-features --no-deps`
- `cargo test -p sdi12-sim no_break_dispatch_honors_byte_start_time_at_window_boundary --all-features`

## Next Step

Commit the no-break boundary fix, rerun the full validation gate, then run a fresh review round on
the improved code. That next clean round can be the first of the two required consecutive clean
rounds.
