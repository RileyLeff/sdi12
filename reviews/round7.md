# Round 7 Parallel Review

Date: 2026-06-06

Source: review workflow run against repository HEAD `3c54ef8` with full
SDI-12 v1.4 spec text from `spec.pdf`, `implementation_plan.md`, current
code/docs snapshot from `dirgrab`, `SPEC_COMPLIANCE.md`, and round 6
review/resolution context.

Temporary artifacts: `/tmp/sdi12-review7-g7hnj42I`

Models:

- Codex/GPT 5.5 via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Note: the initial Codex CLI process became inert during local repo exploration
and was stopped. The Codex/GPT family slot was filled by a fresh Codex subagent
using the same prompt. The round is not considered degraded because all three
model families produced substantive reviews.

Validation before the round:

- `env -u RUSTC_WRAPPER cargo test --workspace --all-features`
- `env -u RUSTC_WRAPPER cargo check --workspace --no-default-features`
- `env -u RUSTC_WRAPPER cargo clippy --workspace --all-targets --all-features -- -D warnings`

Result: validation passed before review. Review result is **clean**.

## Major

None.

## Minor / Should Fix

### 1. Idle/break detection timeout contract should be tightened before relying on Linux GPIO responder timing

Source: Claude-only. Gemini and Codex did not report this as a finding.

Claude noted that `DetectIdle::wait_for_idle` and `DetectBreak::wait_for_break`
do not document timeout semantics tightly enough. `FakeBus::wait_for_idle`
returns the queued idle duration even when it exceeds the supplied timeout, while
the Linux GPIO adapter measures within the passed timeout window. Sensor runtime
tests therefore exercise a more lenient fake behavior than a real GPIO adapter
may provide, especially for low-power idle and command-start window decisions.

Evidence:

- `crates/sdi12-bus/src/lib.rs`
- `crates/sdi12-adapter-linux-gpio/src/lib.rs`
- `crates/sdi12-sensor/src/lib.rs`
- `serve_one` / `serve_one_async`

Suggested future fix direction:

- Document `DetectIdle` and `DetectBreak` timeout semantics explicitly.
- Make `FakeBus`, Linux GPIO, and sensor runtime calls agree on whether the
  timeout bounds waiting for a run to begin or bounds the whole measurable run.
- Add an adapter-faithful fake/runtime test for timeout-bounded idle detection.

This was treated as non-blocking for the clean round because it sits at the
adapter/runtime timing seam already earmarked for hardware validation, and the
reviewers did not identify a core protocol/spec-parity defect.

## Notes

- All reviewers judged the implementation materially complete rather than
  scaffolded.
- All reviewers verified the round 6 fixes:
  - pending state is committed only after measurement status validation/encoding;
  - base `M!` and base `C!` zero-count statuses are rejected while unsupported
    indexed/high-volume zero-count paths remain allowed;
  - high-volume binary reads retry wrong-address packets;
  - always-false public `aborted` request fields and unused
    `MeasurementPlan::unavailable(width)` were removed.
- Gemini's final verdict was **CLEAN** with residual hardware-validation notes.
- Claude's final verdict was **CLEAN** for the protocol core, with the
  idle/break timeout-contract item above as the headline should-fix.
- Codex/GPT's final verdict was **CLEAN**, with no major or minor software/spec
  findings.
- Residual hardware-validation items: electrical bus behavior, real break/mark
  timing, line release/contention, high-volume binary frame switching on target
  adapters, Linux scheduling jitter, and target-specific adapter validation.

## Clean Round Status

This is clean round **1 of 2** required by the current goal.
