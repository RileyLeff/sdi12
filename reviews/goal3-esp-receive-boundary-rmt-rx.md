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

Run on June 11, 2026 with the two ESP32-S3-WROOM-1 boards visible as:

- sensor/transmitter side: `/dev/cu.usbmodem2101`
- recorder/probe side: `/dev/cu.usbmodem201101`

Results:

- Re-benched ESP `RMT-TX + GPIO-RX` with `sensor-rmt-tx` on `2101` and
  `recorder-rmt-tx` on `201101`. Two full recorder-smoke rounds passed with
  `attempted=9 succeeded=9 skipped=0`, including high-volume ASCII and binary.
- Bench-passed ESP `RMT-TX + UART-RX` with `sensor-rmt-tx` on `2101` and
  `recorder-rmt-uart-rx` on `201101`. Two full recorder-smoke rounds passed
  with `attempted=9 succeeded=9 skipped=0`, including high-volume ASCII and
  binary.
- Ran `rmt-rx-edge-probe` on `201101` against `rmt-response-probe` on `2101`.
  The probe captured real RMT RX pulse durations and decoded ASCII `0` plus CR,
  but consistently missed the final LF byte before idle.
- Ran `rmt-rx-edge-probe` on `201101` against `rmt-tx-line-probe` on `2101`.
  The probe captured the 12.5 ms break, 12 ms mark, and decoded `?`, but
  consistently missed the final `!` byte before idle.

Decision: RMT-RX remains probe/evidence tooling, not a production sensor-role
adapter. The first hardware captures prove that ESP RMT RX can measure useful
SDI-12 runs and feed the shared decoder, but the current capture lifecycle is
not complete enough for sensor-role promotion because final bytes are lost
before idle.
