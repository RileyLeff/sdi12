# Integration Test Spec Review Round 2

**Date:** 2026-06-07
**Artifact reviewed:** revised `docs/integration-test-spec.md`
**Reviewers:** Codex/GPT, Claude Opus, Gemini 3.1 Pro via Antigravity
**Result:** needs revision; feedback merged

## Summary

The second review found fewer structural issues than round 1, but reviewers
still identified several places where the spec needed sharper protocol
decisions before implementation. The major theme was pinning edge-case behavior
so the eventual integration suite cannot quietly pass with simulator-shaped
assumptions.

## Must-Fix Feedback Merged

- Same-sensor malformed or invalid commands during an active concurrent
  measurement now explicitly do not abort the measurement. Only valid addressed
  commands are treated as the SDI-12 abort trigger.
- Continuous `R`/`RC` commands are no longer listed as identify-measurement
  command families. The spec now distinguishes continuous metadata parameter
  commands from identify-measurement commands.
- The undefined break-recognition band is no longer described as a short-break
  ignore rule. Tests must assert only guaranteed-ignore and
  guaranteed-recognition boundaries.
- The exact 87 ms no-break boundary is pinned to the project convention already
  documented in `SPEC_COMPLIANCE.md`: 86 ms may use no-break; 87 ms and 88 ms
  require a fresh break.
- The 87 ms tests must compute eligibility from public constants and observed
  byte-start times, not simulator private deadline helpers.

## Should-Improve Feedback Merged

- Continuous-read oracles now require a direct command/data wire sequence with
  no intermediate status response and no service-request frame.
- Multi-sensor concurrent sweeps and cross-family scheduler stress were added,
  including concurrent work on one sensor while another performs high-volume
  ASCII or binary collection.
- High-volume ASCII now includes high-volume-as-concurrent scenarios and
  clarifies that successful collection need not emit a data-bearing `D999`.
- High-volume binary now includes 0-byte, 1000-byte, and 1001-byte payload
  boundary tests.
- Delayed `M`/`MC`/`V` cases with `ttt >= 1` and no service request are labeled
  recorder-tolerance fixtures for non-compliant sensors, not positive
  sensor-compliance claims.
- Break behavior now includes the contrast between immediate `ttt == 000` data,
  which is already available, and delayed ready-but-unannounced data, which can
  be aborted by break.
- Retry coverage now includes retry-budget exhaustion, sensor under-delivery,
  and Appendix-B-style restart shape for failed breakless `D0` collection.
- Golden trace serialization tests that require `serde` or snapshot tooling must
  be feature-gated while still running under `--all-features`.
- Helper extraction now includes an explicit audit step for timing helpers that
  must use observed timestamps and public constants.
- Extended address ranges `A..Z` and `a..z` were added to the basic command
  coverage, with numeric `0..9` retained as the required baseline.
- Self-echo coverage now includes break, mark, and no-break edge cases.

## Deferred Or Implementation-Time Ideas

- A generated coverage map from Rust attributes could be useful later, but the
  implementation should start with a maintained document so it can move quickly.
- Version-profile fixtures for v1.2/v1.3/v1.4 behavior are useful once the
  command-family coverage is in place.
- Seeded fragmentation and fuzz-like no-break window tests are valuable only if
  the generated schedule is deterministic and reported on failure.

## Outcome

The blockers from round 2 were merged into `docs/integration-test-spec.md`.
Because round 2 still returned "needs revision," the next step is a final
external confirmation pass over the revised draft before treating it as ready
for implementation.
