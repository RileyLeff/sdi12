# Hardware Bring-Up Round 14 Fixes

## Fixed

- Tightened STM32 example `required-features` in
  `crates/sdi12-adapter-embassy-stm32/Cargo.toml` so all NUCLEO H7 examples now
  require the matching `firmware-h7s3l8-*` feature. This aligns Cargo metadata
  with the examples' embedded firmware cfgs and the documented target-build
  commands.

## Validation

Validation rerun after the fix:

- `cargo fmt --all --check`
- `cargo check --workspace --no-default-features`
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_recorder_preflight --no-default-features --features firmware-h7s3l8-recorder-preflight`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_sensor_preflight --no-default-features --features firmware-h7s3l8-sensor-preflight`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_recorder_gpio --no-default-features --features firmware-h7s3l8-recorder-gpio`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_sensor_gpio --no-default-features --features firmware-h7s3l8-sensor-gpio`

Follow-up no-Claude review with Codex/GPT and Gemini reported a clean pass for
the metadata fix.
