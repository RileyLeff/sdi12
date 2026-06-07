# sdi12-sim Spec Review Round 5

Date: 2026-06-07

Source: review workflow run against `docs/sdi12-sim.md` after round 4
clarifications, with repository context from `dirgrab`, excluding old review
artifacts, `spec.pdf`, `Cargo.lock`, and `target/`.

Temporary artifacts: `/tmp/sdi12-sim-spec-review5-ayHprVGr`

Models:

- Codex/GPT via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Result: **clean**. All three reviewers had enough context. No major findings.

## Major Findings

None.

## Minor / Notes

### 1. Phase checklists should repeat readiness and blocking-handler bridge work

Source: Codex, Claude.

The body made earliest-ready/readiness-wake and blocking handler support clear,
but the implementation phase checklists should carry those items so they become
real gates.

Resolution applied before round 6:

- Added earliest-ready/readiness-wake adapter and tests to Phase 0 acceptance.
- Marked Phase 1 as async-handler-only unless the blocking handler bridge lands
  early.
- Added blocking `SensorHandler` support through `serve_one_async`,
  `serve_one_without_break_async`, and `serve_service_request_since_async` as an
  early Phase 2 deliverable if not completed in Phase 1.

### 2. Service-request and implementation guardrails

Source: Claude notes.

Resolution applied before round 6:

- Added `MARK_BEFORE_RESPONSE + 3 * BYTE_TIME_7E1_US` to the latest-safe
  service-request emission calculation.
- Clarified that opaque boolean `measurement_ready` handlers need a
  simulator-provided ready-at/readiness-wake adapter rather than arbitrary
  polling.
- Required an internal non-consuming inbox peek/wait primitive for dispatch.
- Required non-recursive `SimError` conversion from
  `sdi12_recorder::Error<SimError>`.
- Scoped cross-OS determinism CI to `cargo test -p sdi12-sim`.
- Added `heapless` to intended dependencies for examples, scaffolds, and
  recorder buffers.

## Round Status

This round was clean, but clarifications were folded in afterward. The final
two-clean streak restarts at round 6.
