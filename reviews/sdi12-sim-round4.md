# sdi12-sim Spec Review Round 4

Date: 2026-06-07

Source: review workflow run against `docs/sdi12-sim.md` after the round 3
responder-lifecycle fixes, with repository context from `dirgrab`, excluding old
review artifacts, `spec.pdf`, `Cargo.lock`, and `target/`.

Temporary artifacts: `/tmp/sdi12-sim-spec-review4-kfBgVvfp`

Models:

- Codex/GPT via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Result: **clean**. All three reviewers had enough context. No major findings.

## Major Findings

None.

## Minor / Notes

### 1. Handler support matrix should mention sync handlers

Source: Claude-only. Non-blocking.

The spec focused on `AsyncSensorHandler`, but the workspace also has blocking
`SensorHandler`, and the existing responder bridge can drive sync handler logic
over an async bus. This is useful for host-local DX.

Resolution applied before round 5: documented that `sdi12-sim` is async-first
but should support both `AsyncSensorHandler` and blocking `SensorHandler` through
the existing async responder bridge when practical. If Phase 1 starts async-only,
blocking-handler support becomes an explicit early Phase 2 item.

### 2. Earliest-ready API should be as explicit as the `ttt` deadline

Source: Claude-only. Non-blocking.

The spec already required deterministic service-request scheduling, but the
earliest-ready/readiness-wake adapter deserved the same Phase 0 weight as the
latest-safe `ttt` deadline accessor.

Resolution applied before round 5: made earliest-ready/readiness-wake part of
the Phase 0 deliverable and added spin-avoidance guidance for idle sensor
drivers.

## Notes

Reviewers confirmed the round 3 responder lifecycle blocker is resolved: pending
responder operation futures must be polled to completion or cancelled only
through an explicit cancellation-safe API; break/no-break dispatch is selected
from the ordered virtual wire queue; and the deadline/readiness precondition is
now explicit enough to prevent arbitrary polling.
