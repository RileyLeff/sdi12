# Goal 2 Evidence: Contracts, Provenance, Waveform Decoder

Date: 2026-06-11

Scope: `hardware_implementation_plan.md` Goal 2A and Goal 2B.

## Implemented

- Added bus capability provenance for TX timing, RX timing, break detection,
  idle detection, line release, and echo handling.
- Threaded provenance through hardware profiles and evidence reports.
- Updated GPIO, RP PIO/GPIO, ESP UART/RMT/GPIO, STM32 USART/GPIO, serialport,
  embedded-io, bitbang, and simulator surfaces to report capabilities without
  claiming stronger timing than their backend provides.
- Added `sdi12-waveform` with hardware-neutral timed-run encoding and a
  time-aware edge decoder.
- Moved ESP RMT symbol encoding and edge decoding onto the shared waveform
  crate while keeping RMT pulse-code conversion in the ESP adapter.
- Added waveform decoder tests for break/idle absence detection, open-ended
  final runs, parity/framing errors, short-break behavior, inter-character gaps,
  glitches, and jittered encode/decode round trips.
- Kept command-start mark validation at the protocol layer, with existing
  sensor/sim tests covering short-break and missing/insufficient-mark recovery.
- Added simulator tests that exercise the shared waveform decoder for sub-byte
  timing faults, plus a 7E1 command to 8N1 binary response boundary test.
- Updated CI shape so host library sweeps exclude firmware crates, while
  firmware crates are covered by explicit target builds/checks with concrete
  chip features.

## Verification

- `cargo fmt --all --check`
- `cargo test -p sdi12-waveform`
- `cargo test -p sdi12-adapter-esp --features std,evidence`
- `cargo test -p sdi12-adapter-embassy-rp --features std,evidence,pio-programs -p sdi12-adapter-embassy-stm32 --features std,evidence -p sdi12-adapter-gpio -p sdi12-adapter-bitbang -p sdi12-adapter-embedded-io --features std -p sdi12-adapter-serialport`
- `cargo test -p sdi12-adapter-esp --features std,evidence -p sdi12-adapter-embassy-rp --features std,evidence,pio-programs -p sdi12-adapter-embassy-stm32 --features std,evidence -p sdi12-sim --all-features`
- `cargo test --workspace --exclude sdi12-firmware-esp32-s3 --exclude sdi12-firmware-rp-pico --exclude sdi12-firmware-stm32-nucleo-h7s3l8 --all-features`
- `cargo check -p sdi12 --features std,waveform,recorder,sensor,bitbang,embedded-io,packed-uart,serialport,async,serde,defmt`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check --workspace --no-default-features --exclude sdi12-firmware-esp32-s3 --exclude sdi12-firmware-rp-pico --exclude sdi12-firmware-stm32-nucleo-h7s3l8`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-rp --target thumbv6m-none-eabi --no-default-features --features evidence,pio-programs`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-rp --target thumbv8m.main-none-eabihf --no-default-features --features evidence,pio-programs`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --no-default-features --features evidence`
- `RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-esp --no-default-features --features evidence`
- RP firmware release builds for all bins on `thumbv6m-none-eabi` with
  `rp2040,usb-supervision` and `thumbv8m.main-none-eabihf` with
  `rp235x,usb-supervision`.
- STM32 NUCLEO-H7S3L8 firmware target checks for `recorder-preflight`,
  `sensor-preflight`, `recorder-gpio`, and `sensor-gpio`.
- ESP32-S3 release builds and Xtensa ELF checks for `recorder-preflight`,
  `sensor-preflight`, `recorder-gpio`, `sensor-gpio`, `recorder-rmt-tx`,
  `sensor-rmt-tx`, `recorder-rmt-uart-rx`, `recorder-uart-window-probe`,
  `rmt-response-probe`, `line-level-probe`, `uart-listen-probe`, and
  `uart-rx-probe`.
- ESP32-S3 facade release check for
  `bringup,recorder,sensor,esp32s3`.
- `cargo clippy --workspace --all-targets --all-features --exclude sdi12-firmware-esp32-s3 --exclude sdi12-firmware-rp-pico --exclude sdi12-firmware-stm32-nucleo-h7s3l8 -- -D warnings`

## Notes

- Local rustup-stable ARM target checks must be run through rustup stable,
  because this Mac's default Homebrew rustc does not own the embedded target
  standard libraries.
- STM32 GPIO firmware type-checks for the H7S3L8 target. Release linking of
  `recorder-gpio` currently exceeds the configured flash region by a small
  amount; this is a Goal 4 firmware-size/linker-script issue, not a Goal 2
  contract or waveform-blocker.
