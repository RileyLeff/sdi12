# Hardware Bring-Up Review Round 2

Date: 2026-06-08

Review type: verification review after Round 1 fixes

Context: focused `dirgrab` snapshot excluding prior reviews, lock/build output,
`spec.pdf`, and unchanged large core/recorder/sensor/sim crates. Approximate
context size was 136k tokens.

Models:

- Codex/GPT: succeeded
- Claude Opus: succeeded
- Gemini 3.1 Pro via `agy`: succeeded

Clean result: clean

## Findings

No major findings.

No minor findings.

## Verification Notes

- [consensus] Round 1's bit-period evidence issue is fixed:
  `TimingEvidence::check_limits` now checks both `ascii_bit_period` and
  `binary_bit_period`, with regression tests covering out-of-range ASCII and
  binary periods.

- [consensus] Embedded RP/STM32 facade target checks are now in CI, with Rust
  targets installed and `cargo check` run for RP2040, RP2350, and
  STM32H7-class bring-up feature bundles.

- [consensus] RP PIO comments clarify RX sample centering and
  `line_control_loop_count` without changing behavior.

- [consensus] Hardware claims remain honest. Reviewers found no fake hardware
  validation claims; the workspace still clearly requires real waveform and
  electrical measurement before compliance claims.

## Non-Blocking Notes

- [claude-only] Consider an additional in-band bit-period test proving measured
  periods inside the allowed window produce no issues.

- [claude-only] Claude questioned whether the +/-0.40 ms timing tolerance should
  apply to individual bit periods. Local `spec.pdf` text says "SDI-12 timing is
  +/- 0.40 milliseconds" with only the inter-character time called out as an
  exception, so the current implementation keeps that spec-derived tolerance for
  evidence checks.

## Reviewer Context Sufficiency

All three usable reviewers reported enough context for the verification round.
