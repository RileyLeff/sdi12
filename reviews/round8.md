# Round 8 Parallel Review

Date: 2026-06-06

Source: review workflow run against repository HEAD `4b0c8d2` with full
SDI-12 v1.4 spec text from `spec.pdf`, `implementation_plan.md`, current
code/docs snapshot from `dirgrab`, `SPEC_COMPLIANCE.md`, and round 7 clean
review context.

Temporary artifacts: `/tmp/sdi12-review8-QJ8tjPSK`

Models:

- Codex/GPT 5.5 via fresh Codex subagent
- Claude Opus via `claude --model opus`
- Gemini 3.1 Pro High via `agy`

Note: the first Claude CLI output attempted to emit a textual `Task` call
instead of a review. It was not counted. Claude was rerun with explicit
no-tools/no-delegation instructions and produced a substantive clean review.

Validation before the round:

- `env -u RUSTC_WRAPPER cargo test --workspace --all-features`
- `env -u RUSTC_WRAPPER cargo check --workspace --no-default-features`
- `env -u RUSTC_WRAPPER cargo clippy --workspace --all-targets --all-features -- -D warnings`

Result: validation passed before review. Review result is **clean**.

## Major

None.

## Minor / Should Fix

None blocking the clean-round gate.

### 1. Redundant `allow_parameter_only` gating in continuous measurement parsing

Source: Claude-only. Gemini and Codex did not report this as a finding.

Claude noted that `parse_measurement_kind` has `allow_parameter_only` guarded
`R` parsing arms followed by identical unguarded arms, so the flag itself does
not affect `R` parsing. Current behavior is still correct because
`parse_basic_command_parts` separately rejects continuous commands that include
metadata parameters.

Evidence:

- `crates/sdi12-core/src/lib.rs`
- `parse_measurement_kind`
- `parse_basic_command_parts`

Suggested future fix direction:

- Collapse the redundant guarded/unguarded `R` arms or otherwise make the flag's
  purpose explicit.

This is a clarity/maintainability cleanup, not a protocol defect.

### 2. Idle/break detection timeout contract should be tightened before relying on Linux GPIO responder timing

Source: Claude-only, carried from round 7. Gemini and Codex did not report this
as a finding.

`FakeBus::wait_for_idle` / `wait_for_break` return queued durations regardless
of the supplied timeout, while `LinuxGpioBus::wait_for_run` bounds measurement
to the timeout. This can make fake runtime tests cover branches, such as
low-power idle measurement in `serve_one`, that a timeout-bounded real adapter
may reach only by looping back through standby behavior.

Evidence:

- `crates/sdi12-bus/src/lib.rs`
- `crates/sdi12-adapter-linux-gpio/src/lib.rs`
- `crates/sdi12-sensor/src/lib.rs`
- `serve_one` / `serve_one_async`

Suggested future fix direction:

- Document the `DetectIdle` and `DetectBreak` timeout semantics explicitly.
- Add an adapter-faithful timeout-bounded fake/runtime test.

This was treated as non-blocking because reviewers agreed it sits at the
adapter/runtime timing seam already earmarked for hardware validation and does
not indicate a core protocol/spec-parity defect.

## Notes

- All reviewers judged the implementation materially complete rather than
  scaffolded.
- Gemini's final verdict was **CLEAN** with residual hardware-validation notes.
- Claude retry's final verdict was **CLEAN**, with the two non-blocking cleanup
  notes above.
- Codex/GPT's final verdict was **CLEAN**, with no major or minor
  software/spec-compliance findings.
- Residual hardware-validation items: electrical bus behavior, real break/mark
  timing, line release/contention, high-volume binary frame switching on target
  adapters, Linux/Raspberry Pi userspace timing jitter, and target-specific
  adapter validation for future Embassy RP/STM32/ESP work.

## Clean Round Status

This is clean round **2 of 2** required by the current goal.
