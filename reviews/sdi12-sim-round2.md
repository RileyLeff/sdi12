# sdi12-sim Spec Review Round 2

Date: 2026-06-07

Source: review workflow run against revised `docs/sdi12-sim.md` after round 1
fixes, with repository context from `dirgrab`, excluding old review artifacts,
`spec.pdf`, `Cargo.lock`, and `target/`.

Temporary artifacts: `/tmp/sdi12-sim-spec-review2-Timms6tP`

Models:

- Codex/GPT via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Result: **clean**. All three reviewers had enough context. No major findings.

## Major Findings

None.

## Minor / Notes

### 1. `scaffold` default feature should be documented as a deliberate exception

Source: Codex-only. Non-blocking.

The current workspace README says defaults are intentionally empty, while the
future `sdi12-sim` spec makes `scaffold` default-on. This is acceptable for a
host-side DX crate but should be reflected in workspace docs when the crate is
implemented.

### 2. Trace sink failure policy should be public in API names

Source: Codex, Gemini note. Non-blocking.

The spec's prose distinguishes best-effort and fallible sinks. The API should
make that explicit so users do not accidentally drop sink errors or accidentally
make trace persistence part of protocol results.

Resolution applied before round 3: changed the trace capability examples to
`Trace::to_best_effort_sink` and `Trace::to_fallible_sink`, or equivalent names.

### 3. Responder-driver race set should name no-break follow-up bytes

Source: Claude-only. Non-blocking but useful.

The responder loop needs to handle direct no-break data commands such as
immediate `D0!` and `D0!` after a service request.

Resolution applied before round 3: added no-break follow-up command bytes to
the responder-driver race set.

### 4. Preserve no-async lower-crate CI coverage despite feature unification

Source: Claude, Gemini note. Non-blocking but important for implementation.

Since `sdi12-sim` enables dependency async features, a workspace
`--no-default-features` check will build lower crates with async unified in.

Resolution applied before round 3: added separate package-level
`cargo check -p sdi12-bus --no-default-features`,
`cargo check -p sdi12-recorder --no-default-features`, and
`cargo check -p sdi12-sensor --no-default-features` gates.

### 5. Phase 0 should pin the service-request deadline/readiness API

Source: Claude, Gemini note. Non-blocking because the spec already gated the
risk, but worth making more explicit.

Resolution applied before round 3: made choosing and documenting the
deadline/readiness accessor or adapter a Phase 0 deliverable before Phase 2
delayed-service-request implementation.

### 6. Serialized `TraceProjection` determinism should wait for serde

Source: Claude-only. Non-blocking.

The spec required byte-identical serialized projections before serde is
available.

Resolution applied before round 3: early determinism is structural
`TraceProjection` equality; canonical serialized byte equality is required once
serde trace export exists.

## Round Status

This round counts as the first clean review pass, but clarifications above were
folded in before continuing. The clean-streak gate will be satisfied by two
additional clean passes against the clarified spec.
