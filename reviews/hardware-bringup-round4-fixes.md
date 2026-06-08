# Hardware Bring-Up Review Round 4 Fixes

Date: 2026-06-08

Review file: `reviews/hardware-bringup-round4.md`

## Fixes

- Fixed the P2 fail-open example metadata issue by changing RP, STM32, and ESP
  host skeleton examples to use `Counterpart::Unknown` for placeholder
  recorder/sensor counterparts. The examples now assert that
  `EvidenceField::Counterpart` remains missing until real bench metadata is
  supplied.
- Renamed the CI step from `Run hardware bring-up examples` to
  `Run host bring-up skeleton examples` so the workflow log does not imply real
  hardware validation.

## Validation

- `cargo run -p sdi12-adapter-embassy-rp --example rp_bringup --all-features`
- `cargo run -p sdi12-adapter-embassy-stm32 --example stm32_bringup --all-features`
- `cargo run -p sdi12-adapter-esp --example esp_bringup --all-features`
- `cargo fmt --all --check`
- `git diff --check`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`
