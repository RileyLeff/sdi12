# sdi12-sim Review Round 15

**Date:** 2026-06-07  
**Review type:** implementation milestone follow-up  
**Models:** Codex/GPT, Gemini 3.1 Pro via Antigravity; Claude Opus unavailable  
**Degraded:** yes — Claude CLI was excluded after a usage-limit smoke-test failure  
**Context:** focused repository snapshot, `docs/sdi12-sim.md`, round-14 fixes, validation trail  
**Clean result:** clean

## Summary

Gemini and Codex both marked the simulator milestone clean. Round 15 is the first clean pass after
the Round 14 fixes.

Reviewers agreed that the implementation is materially real rather than scaffolded: the simulator
drives the actual recorder and responder state machines through `SimEndpoint`, deterministic virtual
time, ordered endpoint inboxes, traces, faults, and finite run limits.

## Clean Areas Verified

- Disabled-service-request and too-late-readiness closure now happen at the advertised processing
  deadline instead of the latest-safe service-request instant.
- The pre-`ttt` break-abort regression is covered by a simulator-level integration test.
- The simulator-level retry/fault matrix now includes virtual endpoint coverage for no response,
  framing error, contention, CRC corruption, wrong-address/corrupted binary retry, same-sensor
  concurrent abort, and invalid metadata parameter response.
- `Fault::ReplaceByte` and immediate/no-wire `Fault::ForceTimeout` are integrated without
  fabricating protocol responses.

## Minor Findings

### m1. Wrong-address binary test name overclaims

**Source:** Codex

`public_api_retries_after_virtual_wrong_address_binary_packet` corrupts the binary packet address
byte with `ReplaceByte`, but the parser checks packet CRC before address. This still exercises an
important binary retry path through the simulator, but it is not a pure valid-wrong-address packet
test. Lower recorder tests continue to cover the valid wrong-address case.

### m2. ForceTimeout semantic projection is a trace-format decision

**Source:** Codex

`ForceTimeout` now suppresses delivered wire occupancy and byte time, but `ByteCompleted` still
projects to a semantic byte event. This is non-blocking for the milestone, but should be considered
before treating `TraceProjection` as a long-term compatibility contract for suppressed writes.

### m3. Matrix can still be hardened further

**Source:** Codex

Simulator-level coverage is materially strong, but future rounds can add even more virtual endpoint
coverage for high-volume ASCII fragmentation/no-padded-index behavior and multi-packet or invalid
request high-volume binary paths.

## Validation Referenced By Review

- `cargo fmt --all --check`
- `cargo test -p sdi12-sim --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
- `cargo check --workspace --no-default-features`
- `cargo test -p sdi12-sim --examples --all-features`
- `cargo doc -p sdi12-sim --all-features --no-deps`

## Next Step

Run Round 16 against the same committed code. If Round 16 is also clean, the simulator milestone has
the requested two consecutive clean review passes, subject to the degraded-review note about Claude
availability.
