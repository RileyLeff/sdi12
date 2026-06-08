# Overnight Plan Round 1 Fixes

Fixes applied after `reviews/overnight-round1.md`:

- Renamed family bring-up aliases:
  - `RpPioBus` -> `RpBringupBus`
  - `Stm32SemanticBus` -> `Stm32BringupBus`
  - `EspSemanticBus` -> `EspBringupBus`
- Renamed `TrackedDelayTimer` to `SyntheticDelayTimer` and documented that it is
  a delay-accumulating synthetic clock, not a real receive-timing clock.
- Added `recorder_embedded_io_not_full_bus.rs` trybuild coverage proving
  `EmbeddedIoBus` cannot be used with high-level recorder workflows because it
  lacks clock, drive, release, and delay capabilities.
- Sharpened `docs/adapter_capabilities.md`, `docs/hardware.md`, and
  `docs/platform_validation.md` to make Linux/Raspberry Pi userspace bit-bang
  timing limits explicit.

Validation after fixes:

- `cargo test -p sdi12-recorder --test capabilities`
- `cargo test -p sdi12-adapter-gpio --all-features`
- `cargo test -p sdi12-adapter-embassy-rp --all-targets --all-features`
- `cargo test -p sdi12-adapter-embassy-stm32 --all-targets --all-features`
- `cargo test -p sdi12-adapter-esp --all-targets --all-features`
- `cargo check --workspace --no-default-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace --all-features`

Next review gate:

- Run a fresh overnight review round. If clean, it can be the first of the two
  consecutive clean post-fix rounds required by the workflow gate.
