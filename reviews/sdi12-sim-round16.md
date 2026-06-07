# sdi12-sim Review Round 16

**Date:** 2026-06-07  
**Review type:** implementation milestone confirmation  
**Models:** Codex/GPT, Gemini 3.1 Pro via Antigravity; Claude Opus unavailable  
**Degraded:** yes — Claude CLI was excluded after a usage-limit smoke-test failure  
**Context:** focused repository snapshot, `docs/sdi12-sim.md`, round-15 clean state, validation trail  
**Clean result:** clean

## Summary

Gemini and Codex both marked the simulator milestone clean. Round 16 is the second consecutive clean
pass after Round 15.

Reviewers agreed that the simulator materially satisfies `docs/sdi12-sim.md` for this milestone. The
implementation drives the real recorder and responder paths through `SimEndpoint`, deterministic
virtual time, finite limits, traces, and fault plans rather than scripting protocol responses or
using placeholder adapters.

## Gate Result

- The implementation materially satisfies the simulator spec and surrounding core, recorder, and
  sensor design.
- The tests and demos do not merely prove scaffolding; they exercise real recorder/responder
  behavior through virtual endpoints.
- No blocking shortcuts, fake adapters, reward-hacking fixtures, or TODO-shaped gaps were found.
- The production shape is consistent with the host-side Rust simulator goal: deterministic virtual
  time, stable traces, async-first endpoint traits, real handler integration, fault plans, and CI
  coverage.
- Reviewers had enough spec, code, plan, and validation context to make the judgment.

## Minor Finding

### m1. Contention traces do not include an explicit end event

**Source:** Codex

`TraceEvent::Contention` records the contention occurrence, but not a separate contention-end event.
The current behavior is enough for retry semantics and diagnosis, but the simulator spec's trace
language leaves room for richer start/end detail in a future trace-format pass.

## Additional Notes

- Service-request close timing remains aligned with the intended `started_at + processing_time`
  behavior for disabled or too-late readiness.
- The virtual endpoint coverage is meaningful across no response, framing/contention, CRC
  corruption, binary retry/address replacement, concurrent abort, metadata invalid-parameter,
  delayed/no-service-request paths, and no-break windows.
- `ForceTimeout` remains an explicit semantic fault abstraction rather than a physical line model,
  and it does not fake protocol responses.

## Validation Referenced By Review

- `cargo fmt --all --check`
- `cargo test -p sdi12-sim --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
- `cargo check --workspace --no-default-features`
- `cargo test -p sdi12-sim --examples --all-features`
- `cargo doc -p sdi12-sim --all-features --no-deps`

## Outcome

The requested review gate is satisfied: Round 15 and Round 16 are two consecutive clean passes for
the simulator milestone, with only non-blocking future polish noted.
