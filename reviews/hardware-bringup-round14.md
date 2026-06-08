# Hardware Bring-Up Review Round 14

**Review Type**: implementation-slice
**Date**: 2026-06-08
**Models**: Codex/GPT, Gemini
**Claude**: excluded by user preference to conserve Claude limits
**Degraded**: no for the requested no-Claude panel
**Context**: focused STM32 adapter, shared GPIO/bus/bring-up APIs, hardware bring-up plan excerpts, hardware docs, and full diff
**Clean Result**: not clean before fixes

## Scope

Reviewed the STM32 NUCLEO-H7S3L8 GPIO bitbang bring-up slice:

- `embassy-stm32-gpio` feature and `EmbassyStm32Line`/`EmbassyTimeTimer`.
- GPIO recorder and demo-sensor examples.
- STM32 GPIO evidence/profile helpers.
- CI target builds and hardware docs.

The requested review questions were whether this materially implements the
hardware bring-up slice, whether the tests/builds are meaningful, and whether
the docs remain honest about requiring real hardware measurement.

## Findings

### Major

None.

### Minor

- [codex-only] Example `required-features` were broader than their firmware
  cfgs. `stm32_nucleo_recorder_gpio` and `stm32_nucleo_sensor_gpio` required
  only role-level features in `Cargo.toml`, while their embedded firmware is
  gated on H7-specific features. The documented and CI commands used the correct
  H7 features, so this was not a blocker, but Cargo metadata suggested a
  role-only feature was sufficient for a NUCLEO target example.

### Notes

- [consensus] The slice is a real implementation, not scaffolding. The STM32
  line adapter composes `embassy_stm32::gpio::Flex` and Embassy time with the
  existing semantic GPIO bus, and the examples instantiate real recorder and
  responder workloads.
- [consensus] The target builds are meaningful for this slice. They prove the
  HAL types, no-std firmware shape, trait composition, and bring-up workloads
  compile together for `thumbv7em-none-eabihf`. They do not prove timing or
  electrical compliance.
- [consensus] The docs preserve the hardware-proof boundary. Reviewers noted
  that bit-period jitter, release behavior, polarity, responder latency, and
  electrical behavior remain scope/logic-analyzer gates.
- [gemini-only] Setting the output level before switching `Flex` to output is
  the right glitch-minimizing order for STM32 GPIO.
- [gemini-only] Busy-waiting with `embassy_time::block_for` is appropriate for
  a first software-bitbang 1200-baud path, provided hardware measurement decides
  whether it is good enough.

## Reviewer Answers

1. The implementation materially satisfies this hardware bring-up slice.
2. The target builds are meaningful but not compliance proof.
3. No blockers or major issues were found. One minor metadata mismatch was
   fixed.
4. Both reviewers reported enough context to judge the slice. The next missing
   context is physical NUCLEO pin/circuit confirmation and measured timing,
   release, voltage, and responder-latency evidence.
