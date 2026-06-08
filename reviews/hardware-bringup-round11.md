# Hardware Bring-Up Round 11

Date: 2026-06-08

Review panel: Codex/GPT and Gemini. Claude was intentionally excluded per Riley's
current review preference to conserve Claude limits.

Context: hardware-bringup slice after RP Pico-family firmware examples, STM32
NUCLEO-H7S3L8 preflight examples, and ESP32-S3 preflight examples were added.

## Findings

- Major: `TimingEvidence` used a strict 40 us bit-period gate while
  `SPEC_COMPLIANCE.md` mentioned the SDI-12 Section 7 +/-0.40 ms timing
  tolerance without distinguishing protocol intervals from 1200-baud bit-period
  evidence.
- Major: RP compact detector APIs returned the configured break/idle recognition
  threshold as the duration. That is useful for responder control flow but can
  be mistaken for measured HIL timing evidence.
- Major: CI did not target-build the flashable/preflight firmware examples for
  RP, STM32, or ESP32-S3.
- Major: RP recorder line control could release between the timed break pulse
  and the subsequent software-driven mark-before-command phase.
- Minor: RP docs/profile notes should be clearer about PIO state-machine and IRQ
  allocation.
- Minor: ESP RMT helpers remain preflight scaffolding until measured on the
  selected board/clock/pin/interface circuit.

## Fix Plan

- Keep the strict project bit-period gate, but add
  `SECTION_7_TIMING_TOLERANCE` and document that the Section 7 +/-0.40 ms
  tolerance is not the bit-period acceptance band.
- Document `TimingEvidence::detected_break` and
  `TimingEvidence::detected_idle_before_command` as measured fields that should
  not be populated from threshold-only detectors.
- Add an RP constant documenting that compact PIO detectors report recognition
  thresholds only.
- Change core `send_break` semantics to drive spacing, wait, then drive marking;
  release remains an explicit post-command/post-response operation.
- Update the simulator to deliver a break on spacing-to-marking transitions as
  well as spacing-to-release transitions.
- Change the RP PIO line-control program to end in active marking and rename the
  line-control IRQ concept from release to completion.
- Add CI target-build steps for RP Pico-family firmware examples and STM32
  NUCLEO-H7S3L8 preflight examples, plus a separate ESP32-S3 preflight job using
  `espup`.

## Follow-Up Boundary

Real board validation is still required for timing margins, electrical levels,
line-release impedance, stop-bit margins, compact-detector noise behavior, and
ESP/STM32 real bus implementations.
