# Hardware Bring-Up Review Round 18

Date: 2026-06-08

Scope: Clean follow-up review of the ESP32-S3 GPIO hardware bring-up slice and
the responder frame-mode fix from round 17.

Review panel: Codex/GPT and Gemini only. Claude was intentionally excluded to
honor the current review preference.

Context reviewed:

- ESP32-S3 GPIO recorder and sensor firmware examples.
- ESP `esp-hal` GPIO adapter implementation and feature gates.
- Facade `esp-gpio`/`esp32s3` feature wiring.
- Shared bring-up evidence backend details and validation.
- Blocking and async responder command-read frame-mode restoration.
- Simulator golden traces updated for the new semantic frame-mode event.
- Hardware capability matrix, platform validation docs, board guide, and
  runbooks.

## Findings

### Major

None.

### Minor

None.

### Notes

- Codex and Gemini both classified the remaining risks as hardware-only bench
  validation: bit timing, release impedance, polarity, break/idle detection,
  responder latency, interrupt-load behavior, and watchdog/load behavior.
- Codex noted that `README.md` and `SPEC_COMPLIANCE.md` understated the new ESP
  GPIO path by describing ESP mainly as UART/RMT-focused.

Fix:

- Updated `README.md` and `SPEC_COMPLIANCE.md` to describe ESP as a
  GPIO/UART/RMT bring-up boundary and to list the target-built ESP32-S3 GPIO
  recorder/sensor firmware examples.

## Reviewer Conclusions

Gemini:

- Marked the implementation clean.
- Confirmed that the ESP GPIO path uses the real generic semantic GPIO bus with
  `esp-hal` `Flex` and `Delay`, not a mock backend.
- Confirmed that round 16 fixes and the round 17 responder frame-mode fix were
  complete.

Codex:

- Marked the implementation clean with no major or minor findings.
- Confirmed that the examples run real recorder/responder paths rather than
  scaffolding.
- Confirmed that feature gates are opt-in and do not pull ESP HAL dependencies
  into unrelated users.
- Confirmed that it had enough context for the judgment.

## Validation

Passed before the round:

- `cargo fmt --all --check`
- `cargo check --workspace --no-default-features`
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo check -p sdi12 --features std,recorder,sensor,bitbang,embedded-io,packed-uart,serialport,async,serde,defmt`
- `git diff --check`
- ESP32-S3 target builds for preflight recorder/sensor and GPIO recorder/sensor
- ESP32-S3 facade target check with `--features bringup,recorder,sensor,esp32s3`

Passed after the documentation cleanup:

- `cargo fmt --all --check`
- `git diff --check`

Round status: clean.
