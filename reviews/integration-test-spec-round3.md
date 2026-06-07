# Integration Test Spec Review Round 3

**Date:** 2026-06-07
**Artifact reviewed:** revised `docs/integration-test-spec.md` after round 2 fixes
**Reviewers:** Codex/GPT, Claude Opus, Gemini 3.1 Pro via Antigravity
**Result:** ready after source-checked clarifications; feedback merged

## Summary

The third pass was a confirmation review. Codex and Claude returned `READY`.
Gemini returned `NEEDS REVISION`, but its four claimed blockers were checked
against `spec.pdf` before editing the document:

- SDI-12 v1.4 section 5.3 explicitly says high-volume commands are concurrent
  commands, and section 5.1.1 gives a high-volume ASCII/concurrent overlap
  example. The spec was clarified to name this rule directly.
- Continuous metadata parameter ranges in the PDF are `aIR0_001! ... aIR0_099!`
  and `aIRC0_001! ... aIRC0_099!`, so the `_001.._099` range is retained.
- Multi-line extended text in section 4.4.13.1 uses STX and ETX, and also has a
  150 ms interline timeout. The ETX coverage is retained.

The remaining useful feedback was merged as clarifications and implementation
guardrails.

## Feedback Merged

- High-volume tests now explicitly cite SDI-12 v1.4 section 5.3 and describe
  `HA`/`HB` as concurrent-style commands, not service-request workflows.
- Scheduler stress now distinguishes permitted concurrent/high-volume
  interleavings from ambiguous or non-concurrent service-request workflows. Any
  `M`/`MC`/`V` interleaving while concurrent/high-volume work is pending must be
  an explicit recorder policy test: reject, queue, or serialize.
- Continuous unsupported-response expectations now distinguish plain `R`
  address-only responses from CRC `RC` address-plus-CRC responses.
- Optional non-`?!` wildcard behavior is labeled as a non-standard extension,
  and the suite must prove a strict recorder refuses to emit wildcard commands
  other than `?!`.
- No-break coverage now includes later ordinary, high-volume ASCII, and binary
  fragments, not just `D0`.
- The support layout now accounts for separate Rust test binaries under
  `clippy -D warnings` by requiring dead-code hygiene in shared helpers.
- Existing `protocol.rs` scenarios must be migrated or deleted as equivalent
  `spec_*.rs` coverage lands.
- Timing oracles now name public constants and mark the exact 87 ms boundary
  and LF-anchored `ttt` cases as project-convention tests tied to
  `SPEC_COMPLIANCE.md`.
- Golden trace guidance now includes LF line-ending control for Windows,
  optional `insta` usage, a negative corrupted-snapshot check, and `serde`
  feature gating.
- Fault goldens now require explicit deterministic fault placement until seeded
  ordinal semantics are deliberately pinned.
- Async goldens now require a deterministic executor or harness with fixed poll
  ordering.
- Pass 5 now lists concrete API preconditions for canonical trace
  serialization, `format_version`, and opt-in snapshot support.
- `SPEC_COMPLIANCE.md` now states the 35/75 values-field rule explicitly for
  continuous `R` responses.

## Deferred Ideas

- Version-profile fixtures for v1.2, v1.3, and v1.4 behavior.
- Deterministic fragmentation/value generators for 35/75-character boundaries.
- Coverage-map linting for missing SDI-12 section, oracle type, or
  simulator-artifact risk.
- Silent-bus terminal timeout and wrong-address response integration scenarios.
- Compile-time checks that test-support helpers do not leak into public APIs.

## Outcome

The document is ready to use as the implementation guide for the integration
test suite. Remaining items are implementation details or future coverage ideas,
not blockers to starting the suite.
