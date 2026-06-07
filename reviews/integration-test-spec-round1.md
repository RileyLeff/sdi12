# Integration Test Spec Review Round 1

**Date:** 2026-06-07
**Artifact reviewed:** `docs/integration-test-spec.md` draft
**Reviewers:** Codex/GPT, Claude Opus, Gemini 3.1 Pro via Antigravity
**Result:** needs revision; feedback merged

## Summary

All reviewers agreed the draft was a strong foundation, but not ready to
implement without tightening several SDI-12-specific requirements and oracle
definitions. The most important theme was avoiding circular tests where the
simulator's own timing calculations become the oracle.

## Must-Fix Feedback Merged

- Timing oracles must be computed independently from public `sdi12-bus`
  constants and observed wire timestamps, not from simulator internals.
- The spec now distinguishes stable `TraceProjection` goldens from full
  `TraceEvent` timing assertions.
- `ttt` is anchored to completion of the status-response LF character.
- Continuous measurements no longer imply identify-measurement commands; only
  continuous metadata parameter commands are listed.
- High-volume ASCII data responses are specified as always CRC-bearing.
- Base `M!`/`C!` zero-count statuses are distinguished from unsupported
  additional `M1..M9`/`C1..C9` zero-count statuses.
- Service-request coverage now explicitly includes `V!`, `MC`, `MCn`, and CRC
  abort responses.
- Wildcard address support is scoped to mandatory `?!`; other wildcard commands
  are optional handler behavior.
- Change-address refusal is covered as a first-class path.
- High-volume binary invalid `DBn` requests now require the empty-packet shape.
- Multi-line extended text now includes the 150 ms interline-timeout path.
- Ordinary `M` 35-character values limit and `C`/`R`/high-volume 75-character
  limits are called out as end-to-end tests.
- Contention oracles prioritize recorder-visible behavior, with clean
  `BusEvent::BusContention` treated as simulator taxonomy rather than physical
  collision proof.

## Should-Improve Feedback Merged

- Literal SDI-12 PDF transcripts were added as golden scenarios.
- Golden trace serialization rules now include internal `format_version`, stable
  endpoint IDs, deterministic fields, LF newlines, and no platform-dependent
  data.
- Coverage-map rows now include oracle type and simulator-artifact risk.
- Recorder-side inter-character timeout and response-start-then-stalled retry
  coverage were added.
- Switching sensors forcing fresh break and 87 ms boundary triplet were added.
- Hardware-boundary notes were strengthened for line release and the undefined
  break-recognition band.
- `SelfEchoMode` received its own matrix section.
- Simulator self-checks were separated from SDI-12 compliance tests.

## Deferred Ideas

- Generating the coverage map from custom Rust attributes remains optional; the
  revised spec keeps the map as a document first.
- Randomized delay/fault plans are allowed only when deterministic and
  reproducible.
- `FakeBus` parity is allowed only as a comparison of substrates, not as a
  simulator oracle.

## Outcome

The draft was revised in `docs/integration-test-spec.md`. Round 2 should check
whether the normative SDI-12 corrections are now accurate and whether the spec
is implementable without overfitting to simulator artifacts.
