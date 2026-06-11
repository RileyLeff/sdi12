# Goal 3: ESP Receive Boundary And RMT-RX Probe

Date: 2026-06-11

## Software Scope Status

Implemented:

- `EspRmtTxBus` now has one receive-boundary lifecycle:
  `prepare_rx_after_local_tx`.
- `set_frame_mode` no longer flushes pending RMT TX or reconfigures the inner
  receiver immediately. RMT bytes are encoded with the mode active when they are
  appended; the inner RX frame mode is applied at the receive boundary.
- `release_line`, `read_byte`, `read_event`, `wait_for_break`, `wait_for_idle`,
  and `wait_for_event` all use the same boundary method.
- Local RMT TX echo data is retained through `ExpectedRmtEcho`, with truncation
  reporting, so future `EchoVerified` behavior can compare against an expected
  waveform without retrofitting the TX data path.
- `rmt-rx-edge-probe` was added for ESP32-S3. It uses RMT RX on GPIO5/RMT4,
  prints measured pulse durations, and feeds captured runs into the shared
  `EdgeDecoder` in ASCII 7E1 and binary 8N1 modes.
- ESP docs now explicitly label:
  - `RMT-TX + UART-RX` as a recorder path;
  - `RMT-TX + GPIO-RX` as the current ESP sensor flagship;
  - `RMT-RX + EdgeDecoder` as the candidate premium sensor/evidence path.

## Verification

Passed:

- `cargo fmt --all --check`
- `cargo test -p sdi12-adapter-esp --features std,evidence`
- `cargo check -p sdi12-adapter-esp --no-default-features --features evidence`
- `cargo check -p sdi12 --features std,recorder,sensor,bitbang,embedded-io,packed-uart,serialport,async,serde,defmt,waveform`
- ESP32-S3 facade check:
  `cargo check -Z build-std=core --release -p sdi12 --target xtensa-esp32s3-none-elf --no-default-features --features bringup,recorder,sensor,esp32s3`
- `cargo test --workspace --all-features --exclude sdi12-firmware-esp32-s3 --exclude sdi12-firmware-rp-pico --exclude sdi12-firmware-stm32-nucleo-h7s3l8`
- `cargo clippy --workspace --all-targets --all-features --exclude sdi12-firmware-esp32-s3 --exclude sdi12-firmware-rp-pico --exclude sdi12-firmware-stm32-nucleo-h7s3l8 -- -D warnings`
- Full ESP32-S3 firmware matrix target-build plus Xtensa ELF check:
  `recorder-preflight`, `sensor-preflight`, `recorder-gpio`, `sensor-gpio`,
  `recorder-rmt-tx`, `sensor-rmt-tx`, `recorder-rmt-uart-rx`,
  `recorder-uart-window-probe`, `rmt-response-probe`, `rmt-rx-edge-probe`,
  `line-level-probe`, `uart-listen-probe`, `uart-rx-probe`,
  `rmt-tx-line-probe`, and `sensor-rmt-manual-probe`.

## Hardware Gate B

Not run in this software pass. Remaining hardware evidence:

- Re-bench ESP `RMT-TX + UART-RX` recorder smoke.
- Re-bench ESP `RMT-TX + GPIO-RX` recorder/sensor smoke on the current harness.
- Include long data and binary high-volume rounds where supported.
- Run `rmt-rx-edge-probe` against a transmitting counterpart.
- Decide whether RMT-RX is promoted to a sensor-role adapter now or parked with
  evidence and a clear reason.

Current decision before Gate B: RMT-RX remains probe/evidence tooling, not a
production sensor-role adapter.
