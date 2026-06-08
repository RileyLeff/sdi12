# Hardware Bring-Up Review Round 1

Date: 2026-06-08

Review type: implementation-slice / workflow gate

Context: focused `dirgrab` snapshot excluding prior reviews, lock/build output,
`spec.pdf`, and unchanged large core/recorder/sensor/sim crates. Approximate
context size was 135k tokens.

Models:

- Codex/GPT: succeeded
- Claude Opus: succeeded
- Gemini 3.1 Pro via `agy`: degraded; process exited successfully but returned
  a non-review acknowledgement instead of findings

Clean result: not clean

## Major

- [codex-only, accepted] `TimingEvidence::check_limits` required
  `ascii_bit_period` evidence but did not validate either `ascii_bit_period` or
  `binary_bit_period`. A hardware run could record a wildly wrong 1200-baud bit
  period and still report no timing-limit issues. Fix: add explicit ASCII and
  binary bit-period bounds against `sdi12-bus::BIT_TIME_US` using the spec's
  +/-0.40 ms timing tolerance, with tests.

## Minor

- [consensus, accepted] Embedded target checks were documented but not enforced
  in CI. Fix: add CI target installation and facade checks for RP Pico,
  RP Pico 2, and STM32 NUCLEO-H7S3L8 bring-up feature bundles.

- [codex-only, deferred] `sdi12-bringup` has a blocking recorder smoke runner
  but no `run_async_recorder_smoke` equivalent. This is useful for future
  async-first board adapters, but it does not block the current pre-hardware
  milestone because the core smoke sequence and demo sensor are usable and
  target-independent.

## Notes

- [consensus] Reviewers agreed the pre-hardware milestone is materially
  implemented, not fake hardware support: shared smoke flow, demo sensor,
  evidence records, ignored HIL entrypoints, conservative board docs, and RP PIO
  building blocks are real and appropriately scoped.

- [consensus] RP PIO helpers are a reasonable source-ready starting point, but
  scope validation must still verify shift configuration, pin-base setup,
  framing behavior, and exact instruction-cycle timing.

- [claude-only, accepted] Add comments explaining the RX sample-centering delay
  and `line_control_loop_count`'s `saturating_sub(1)` so future edits do not
  accidentally shorten break timing.

- [claude-only] `RecorderSmokeOptions::minimal()` carries
  `require_address_query_match: true` while `address_query: false`. This is
  harmless because the flag is consulted only when address query runs.

## Reviewer Context Sufficiency

Codex reported enough context. Claude reported enough context for the milestone
with a minor limitation: the focused prompt omitted unchanged recorder/sensor
implementation internals, so Claude relied on tests and public use sites for
those APIs. Gemini did not produce a usable review.
