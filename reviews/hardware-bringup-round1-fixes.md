# Hardware Bring-Up Round 1 Fixes

Date: 2026-06-08

## Fixes Applied

- Added ASCII and binary bit-period limit checks to
  `sdi12-bringup::evidence::TimingEvidence` using the spec's +/-0.40 ms timing
  tolerance around `sdi12-bus::BIT_TIME_US`.
- Added test coverage proving out-of-range ASCII and binary bit periods are
  reported as timing issues.
- Added CI installation for embedded Rust targets and CI checks for RP Pico,
  RP Pico 2, and STM32 NUCLEO-H7S3L8 facade bring-up bundles.
- Added RP PIO source comments explaining RX sample centering and
  `line_control_loop_count`'s loop-counter adjustment.

## Deferred

- `run_async_recorder_smoke` remains deferred. The current blocking smoke
  runner is enough for the pre-hardware milestone; an async mirror is useful
  once an async-only board adapter appears.

## Validation

- `cargo test -p sdi12-bringup --all-features`
- `cargo test -p sdi12-adapter-embassy-rp --all-features`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv6m-none-eabi --no-default-features --features bringup,recorder,sensor,async,embassy-rp-pio`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv8m.main-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-rp-pio`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-uart`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
