# Hardware Bring-Up Review Round 7 Fixes

**Date**: 2026-06-08
**Review File**: `reviews/hardware-bringup-round7.md`
**Fix Commit**: `c7cccc8 Validate backend-specific bring-up evidence`

## Fixes

- Replaced broad STM32/ESP backend-detail variants with backend-specific
  variants:
  - `Stm32UsartGpioTimer`
  - `Stm32PackedUartGpioTimer`
  - `Stm32TimerGpioBitbang`
  - `EspUartGpioTimer`
  - `EspPackedUartGpioTimer`
  - `EspRmtGpio`
- Changed the evidence gate to validate board/backend/detail consistency and
  reject empty resource strings instead of merely requiring
  `backend_detail.is_some()`.
- Made STM32 and ESP profile backends carry the exact resources they require by
  construction, then mapped those variants into matching `BackendDetail`
  variants.
- Added STM32 tests for default USART/timer, packed UART/timer, and timer/GPIO
  bitbang evidence details.
- Added ESP tests for RMT/GPIO, UART/timer, and packed UART/timer evidence
  details.
- Updated ESP examples to use the concrete RMT profile helper shape.
- Added the missing `BackendDetail::RpPio` to the ignored RP recorder HIL
  template.
- Tightened docs so STM32/ESP evidence is described as backend-matched exact
  resource proof, while still requiring physical bench validation.

## Validation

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
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-uart`
