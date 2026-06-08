# Hardware Bring-Up Round 9 Review

**Date**: 2026-06-08
**Review Type**: implementation-slice, second no-edit pre-hardware confirmation
**Backwards Compatibility Matters**: unknown
**Models**: Codex/GPT-family subagent, Gemini 3.1 Pro
**Unavailable**: Claude Opus CLI returned an account usage-limit response
**Degraded**: yes
**Context**: focused hardware bring-up subset, extracted `spec.pdf` text,
hardware bring-up plan/docs, commit `c7cccc8`
**Clean Result**: clean

## Scope

This was the second consecutive no-edit confirmation pass after the Round 7
backend-detail evidence fix.

Reviewers were asked to look for anything Round 8 might have missed, especially:

- false-confidence paths in bring-up evidence;
- mismatches between docs and code;
- target and feature-gate issues;
- whether the hardware-facing work was materially implemented versus merely
  scaffolded;
- whether the distinction between simulator, generic traits, source-ready
  adapter blocks, and hardware-validated behavior remained clear.

## Findings

No P0/P1/P2 or major/minor issues.

## Reviewer Results

### Codex/GPT

Clean. Codex found no false-confidence path that should block the pre-hardware
gate. It confirmed that:

- the previous backend-detail P2 is fixed for RP, STM32, and ESP;
- STM32/ESP profile backends now carry concrete resources and map to matching
  evidence details;
- RP evidence validates `backend == pio` and a non-empty PIO detail;
- examples and docs remain clear that host checks are profile/smoke wiring
  checks, not bench proof;
- real timing, electrical behavior, HAL binding, and board flashing remain the
  correct hardware boundary.

Non-blocking note: most free-text evidence fields are presence-checked rather
than non-empty-checked. The new backend resource fields do reject empty strings.
Codex treated broader free-text validation as future bench-evidence hardening,
not a blocker for this gate.

### Gemini 3.1 Pro

Clean. Gemini confirmed the second consecutive no-edit pass and specifically
called out:

- data-bearing STM32 and ESP backend-detail variants;
- consistency validation and non-empty backend-resource checks;
- negative tests for incomplete and mismatched backend details;
- updated RP HIL templates;
- honest pre-hardware boundary language.

### Claude Opus

Not counted. The Claude CLI returned an account usage-limit response before
producing a review.

## Validation Already Run

- `cargo fmt --all --check`
- `git diff --check`
- `cargo test -p sdi12-bringup --all-features`
- `cargo test -p sdi12-adapter-embassy-stm32 --all-features`
- `cargo test -p sdi12-adapter-esp --all-features`
- `cargo run -p sdi12-adapter-esp --example esp_bringup --all-features`
- `cargo run -p sdi12-adapter-embassy-stm32 --example stm32_bringup --all-features`
- `cargo run -p sdi12-adapter-embassy-rp --example rp_bringup --all-features`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv6m-none-eabi --no-default-features --features bringup,recorder,sensor,async,embassy-rp-pio`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv8m.main-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-rp-pio`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --no-default-features --features evidence,pio-programs`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --no-default-features --features evidence,pio-programs`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-uart`

## Gate Status

Rounds 8 and 9 are two consecutive clean confirmation passes from the available
independent reviewer panel. The next proof boundary is real hardware:

- flash RP Pico/Pico W/Pico 2/Pico 2 W, ESP32-S3-WROOM-1, and STM32
  NUCLEO-H7S3L8 bring-up firmware;
- connect each board through an SDI-12 interface circuit;
- run recorder and sensor smoke/HIL cases;
- capture timing, release, frame-mode, voltage, resistance, slew-rate, and bus
  power evidence;
- record real `BringupEvidence` for each board/role/backend profile.
