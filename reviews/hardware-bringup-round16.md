# Hardware Bring-Up Review Round 16

Scope: ESP32-S3 GPIO hardware bring-up slice.

Review panel: Codex/GPT and Gemini only. Claude was intentionally excluded to
honor the current review preference.

Context reviewed:

- ESP `esp-hal` GPIO adapter additions.
- ESP32-S3 GPIO recorder/sensor firmware examples.
- ESP evidence backend metadata and validation.
- Facade `esp-gpio`/`esp32s3` feature forwarding.
- CI ESP32-S3 target builds.
- Hardware capability, validation, and board bring-up docs.

Validation before review:

- `cargo fmt --all --check`
- `cargo check --workspace --no-default-features`
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo check -p sdi12 --features std,recorder,sensor,bitbang,embedded-io,packed-uart,serialport,async,serde,defmt`
- ESP32-S3 target builds for preflight recorder/sensor and GPIO recorder/sensor
- ESP32-S3 facade target check with `--features bringup,recorder,sensor,esp32s3`

## Findings

### P1: ESP Sensor No-Break Follow-Up Was Too Broad

Codex found that `esp32s3_sensor_gpio` called `serve_one_without_break` after
every responded command. That no-break path reads raw bytes without break
detection, so a following normal recorder command could have its fresh break
misread as command-byte noise.

Fix:

- Gate no-break follow-up to `ResponseAction::MeasurementStarted {
  service_request_required: false }`, which matches the immediate measurement
  window used by `BringupDemoSensor`.

### P2: CI Missed ESP Facade Target Check

Codex found that CI target-built ESP adapter examples but did not check the
public `sdi12` facade bundle for `esp32s3`.

Fix:

- Added an ESP32-S3 facade target check in the ESP CI job:
  `cargo check -Z build-std=core -p sdi12 --target xtensa-esp32s3-none-elf
  --no-default-features --features bringup,recorder,sensor,esp32s3`.

### P3: ESP Board Guide Mixed Facade And Adapter Firmware Features

Codex found that `examples/hardware/esp32-s3-wroom-1.md` listed adapter
firmware features under the facade-feature section.

Fix:

- Split the section into facade features and adapter firmware features.

### P3: Keep `spec.pdf` Untracked

Codex noted that `spec.pdf` is an unrelated untracked root file. It should stay
out of this ESP GPIO commit.

Fix:

- Do not stage `spec.pdf`.

## Gemini Result

Gemini marked the slice clean. It called out only residual hardware risks:

- Software bitbang jitter under interrupt, Wi-Fi, or Bluetooth load.
- Busy-loop/watchdog sensitivity in firmware examples if watchdog policy
  changes.

These are recorded as bench risks rather than blockers. The docs already state
that GPIO bit timing, interrupt load, release, and responder latency require
scope or logic-analyzer measurement before compliance claims.

## Post-Fix Validation

Passed after fixes:

- `cargo fmt --all --check`
- `cargo check -p sdi12-adapter-esp --no-default-features --features evidence`
- `cargo test -p sdi12-bringup --all-features`
- `cargo test -p sdi12-adapter-esp --no-default-features --features evidence`
- `git diff --check`
- ESP32-S3 target builds for preflight recorder/sensor and GPIO recorder/sensor
- ESP32-S3 facade target check with `--features bringup,recorder,sensor,esp32s3`
- `cargo check --workspace --no-default-features`
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo check -p sdi12 --features std,recorder,sensor,bitbang,embedded-io,packed-uart,serialport,async,serde,defmt`

Round status: findings fixed; follow-up no-Claude round required for a clean
post-fix pass.
