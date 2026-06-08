# Hardware Bring-Up Review Round 4

Date: 2026-06-08

Review type: focused implementation-slice review after post-clean-review
hardware bring-up changes.

Context: focused `dirgrab` snapshot plus recent diff from the prior clean
hardware bring-up state. The prompt included SDI-12 v1.4 excerpts for data-line
voltage, impedance, slew rate, break timing, release timing, and response
latency. Approximate prompt size was 370 KB.

Models:

- Codex/GPT: succeeded
- Claude Opus: succeeded
- Gemini 3.1 Pro via `agy`: succeeded

Clean result: not clean before fixes; one P2 and one naming honesty issue were
accepted for follow-up.

## Findings

### P2

- [codex-only] The hardware bring-up examples used placeholder strings inside
  `Counterpart::KnownGoodSensor` and `Counterpart::KnownGoodRecorder`. Because
  those variants satisfy the required counterpart field, copied skeleton code
  could accidentally pass that evidence check with fake counterpart metadata.
  Use `Counterpart::Unknown` or another fail-closed placeholder in host
  skeleton examples.

### Minor

- [consensus] The CI step name `Run hardware bring-up examples` overstated what
  the command does. The commands run host-side skeleton examples that construct
  profiles and evidence checks; they do not perform real HIL, target firmware,
  board flashing, or physical SDI-12 validation. Rename the step to make the
  boundary obvious.

## Positive Confirmation

- [consensus] The new marking and spacing voltage fields materially improve
  pre-hardware readiness by closing a real SDI-12 electrical evidence gap.
- [consensus] The voltage constants match the SDI-12 v1.4 ranges: marking
  -0.5 V to 1.0 V and spacing 3.5 V to 5.5 V.
- [claude-only] Inclusive voltage-bound checks and exclusive transmitter-on
  resistance checks match the different wording in the spec.
- [consensus] The evidence feature-bundle CI checks are useful compile and
  no-std guardrails. They do not claim to validate hardware timing or
  electrical behavior.
- [consensus] The milestone remains aligned with pre-hardware readiness once
  the accepted follow-up items are fixed.

## Reviewer Context Sufficiency

All three reviewers reported enough context for this focused gate. Reviewers
did not need unchanged core recorder/sensor/simulator internals for this slice.
