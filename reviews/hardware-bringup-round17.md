# Hardware Bring-Up Review Round 17

Date: 2026-06-08

Scope: ESP32-S3 GPIO hardware bring-up follow-up after round 16 fixes.

Review panel: Codex/GPT and Gemini only. Claude was intentionally excluded to
honor the current review preference.

Context reviewed:

- Round 16 fixes for the ESP GPIO sensor no-break follow-up, CI facade target
  build, and ESP board guide feature sections.
- ESP `esp-hal` GPIO adapter additions and firmware examples.
- Responder/runtime behavior after high-volume binary transfers.
- Hardware validation and platform documentation.

## Findings

### P2: Responder Command Reads Could Stay In Binary Frame Mode

Codex found that after a high-volume binary response, the responder could leave
the bus in `FrameMode::Binary8N1`. The next command-read path did not
explicitly restore `FrameMode::Ascii7E1` before reading command bytes, which
could make a real modeful bus read a normal SDI-12 command as raw binary data.

Fix:

- Blocking `Responder::serve_command_after_start` now calls
  `set_frame_mode(FrameMode::Ascii7E1)` before reading command bytes.
- Async responder paths now call the async frame-mode setter before command
  reads.
- Added blocking and async runtime regression tests that assert `Ascii7E1` is
  selected before the first command byte read.
- Re-blessed simulator golden traces so the semantic projection records the
  explicit `Mode(Ascii7E1)` event.

### P3: ESP Documentation Understated GPIO's Unstable HAL Dependency

Codex found that the ESP docs called out `esp-hal/unstable` for RMT but did not
make clear that the GPIO `Flex` path also depends on unstable `esp-hal` APIs.

Fix:

- Updated ESP platform and board documentation to state that both GPIO `Flex`
  and RMT currently require `esp-hal/unstable`.

## Gemini Result

Gemini marked the round 16 fixes clean and reported only residual
hardware-measurement risks:

- Software bitbang timing under interrupt, Wi-Fi, or Bluetooth load.
- Release impedance and physical bus behavior requiring scope or logic-analyzer
  validation.
- Responder timing margins requiring bench measurement before compliance
  claims.

## Post-Fix Validation

Passed after fixes:

- `SDI12_SIM_BLESS_GOLDENS=1 cargo test -p sdi12-sim --all-features --test spec_traces -- --ignored --nocapture`
- `cargo fmt --all --check`
- `cargo check --workspace --no-default-features`
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo check -p sdi12 --features std,recorder,sensor,bitbang,embedded-io,packed-uart,serialport,async,serde,defmt`
- `git diff --check`
- ESP32-S3 target builds for preflight recorder/sensor and GPIO recorder/sensor
- ESP32-S3 facade target check with `--features bringup,recorder,sensor,esp32s3`

Round status: findings fixed; follow-up no-Claude round required for a clean
post-fix pass.
