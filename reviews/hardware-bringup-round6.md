# Hardware Bring-Up Round 6 Review

**Date**: 2026-06-08
**Review Type**: implementation-slice
**Backwards Compatibility Matters**: unknown
**Models**: Codex/GPT 5.5, Claude Opus, Gemini 3.1 Pro
**Degraded**: no
**Context**: focused RP adapter crate, hardware bring-up plan/docs, commits `859c143` and `89cce59`, and prior detector review findings
**Clean Result**: clean

## Scope

This confirmation round reviewed the RP2040/RP2350 PIO SDI-12 run-detector
slice after the fixes in `89cce59`.

The reviewers were asked to check:

- one-time threshold preload and repeated detector re-arm from OSR;
- wrap targets, loop counts, and `jmp x--` off-by-one behavior;
- `wait ... pin 0` versus `jmp pin` mapping documentation;
- PIO IRQ flag sharing and `RUN_ABORTED_IRQ` storm risk;
- RP PIO instruction-memory budget claims;
- `no_std` and feature-gate hygiene;
- whether the slice materially advances hardware bring-up without overclaiming
  HAL binding or hardware validation.

## Findings

No P0/P1/P2 findings.

All reviewers agreed that the detector FIFO-stall issue is fixed: both detector
programs now place `pull block` before `.wrap_target`, preload the threshold
once, and re-arm each candidate run with `mov x, osr`.

All reviewers also agreed that the loop-count arithmetic and wrap targets are
correct for the current source-ready PIO shape, with hardware/sample margins
properly deferred to real board measurement.

## Notes

- The docs now explicitly require mapping both the PIO input-pin base used by
  `wait ... pin 0` and the `jmp pin` selector to the SDI-12 data GPIO.
- `LINE_CONTROL_RELEASE_IRQ` and `RUN_DETECTED_IRQ` both use PIO IRQ flag 0;
  the source docs call this out as an intentional allocation issue for board
  firmware.
- `RUN_ABORTED_IRQ` remains a diagnostic bring-up signal and is documented as
  unsafe to route as an unfiltered CPU interrupt during normal traffic.
- The PIO instruction-memory tests prove the current recorder-oriented subset
  and detector-oriented subset fit one RP PIO block, while all five programs
  together exceed one block.
- Remaining risk is the expected hardware phase: Embassy state-machine binding,
  detector arming/masking behavior, logic-analyzer timing margins, and external
  SDI-12 interface-circuit validation.

## Reviewer Results

### Codex/GPT

Clean. Codex found no P0/P1/P2 issues and noted that the slice materially
advances the RP hardware bring-up plan without claiming HAL binding or hardware
validation.

### Claude Opus

Clean. Claude hand-traced the spacing and marking detector loops, confirmed
OSR preservation, IRQ documentation, instruction-memory counts, and no_std
feature hygiene. Non-blocking notes covered the lack of an in-tree PIO emulator,
208 us detector sample granularity, and future SM configuration assumptions.

### Gemini 3.1 Pro

Clean. Gemini explicitly confirmed the original `pull block` placement bug is
resolved and that docs/tests now cover pin mapping, IRQ sharing, abort-storm
risk, and PIO memory limits.

## Validation Already Run

- `cargo fmt --all --check`
- `git diff --check`
- `cargo test -p sdi12-adapter-embassy-rp --all-features`
- `cargo check -p sdi12-adapter-embassy-rp --no-default-features --features evidence,pio-programs`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --no-default-features --features evidence,pio-programs`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --no-default-features --features evidence,pio-programs`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
