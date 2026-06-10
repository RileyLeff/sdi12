# ESP32-S3 Firmware

Flashable SDI-12 bring-up firmware for ESP32-S3-WROOM-1 development boards.

ESP32-S3 builds require the Espressif Rust toolchain. Always pass the explicit
ESP target when building flashable firmware; otherwise Cargo may build the host
fallback binary, leaving the last ESP ELF stale.

## Build

```sh
. ~/export-esp.sh
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-gpio
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-gpio
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-tx
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-uart-rx
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-rmt-tx
```

## Pins

The GPIO recorder and sensor binaries currently use GPIO4 as the SDI-12 data pin
with active-high spacing and input release. The preflight binaries target-check
UART/RMT configuration and evidence logging without running a real SDI-12 bus.

The RMT-TX recorder and sensor binaries use GPIO4 as the RMT transmit pin and
GPIO5 as a separate receive/detect tap. For the owned-board harness, connect
GPIO4 through a 1 kOhm series resistor to the shared data node, connect GPIO5 to
the same shared node as a high-impedance receive tap, bias the shared node to
3V3 with a 4.7 kOhm pull-up, and share ground. The RMT output is configured
open-drain with high/marking idle. This avoids unsafe pin sharing while giving
RMT ownership of the outbound waveform and GPIO ownership of receive timing.

`recorder-rmt-uart-rx` uses the same GPIO4 RMT transmit wiring, but listens with
UART1 RX on GPIO5 instead of the GPIO bitbang receiver. This is intended as the
next recorder/logger robustness path under interrupt load. It target-builds, but
still needs an owned-board smoke run before being marked bench-passed.

For the YEJMKJ ESP32-S3-WROOM-1 board, use the native USB/JTAG `USB` connector
for flashing and logs. The CH34x-style `COM` connector can enumerate, but it did
not reliably flash app images during the first bench run.

## Owned-Board GPIO Smoke

On June 10, 2026, two ESP32-S3-WROOM-1 boards completed the full recorder smoke
over GPIO4 using the GPIO bitbang adapter. Each GPIO4 pin connected through a
1 kOhm series resistor to a shared data node; the shared node used a 4.7 kOhm
pulldown to common ground. This is a 3.3 V owned-board harness, not a 12 V field
SDI-12 electrical interface.

The recorder smoke passed two full rounds with `attempted=9 succeeded=9
skipped=0`, covering address query, acknowledge active, identify, ordinary and
CRC measurement flows, continuous data, metadata, high-volume ASCII, and
high-volume binary frame switching. The evidence report may still say
`hardware evidence: INCOMPLETE` until scope timing, release impedance, voltage,
slew-rate, and bus-power evidence are attached.

## RMT-TX/GPIO-RX Smoke

`recorder-rmt-tx` and `sensor-rmt-tx` are the first ESP RMT-assisted firmware
paths. They keep receive, break detection, and idle detection on the generic
GPIO bitbang adapter through GPIO5, while all outbound break/mark/byte
waveforms are accumulated into RMT `PulseCode`s and transmitted on GPIO4.

On June 10, 2026, two ESP32-S3-WROOM-1 boards completed ten consecutive full
recorder-smoke rounds with `recorder-rmt-tx` talking to `sensor-rmt-tx` on the
rev B pull-up/open-drain harness. The smoke covered address query, acknowledge
active, identify, ordinary and CRC measurement flows, continuous data,
metadata, high-volume ASCII, and high-volume binary frame switching. This is an
owned 3.3 V protocol pass; scope timing, release impedance, voltage, slew-rate,
12 V bus power, and field SDI-12 electrical behavior still need measured
evidence before claiming field-bus compliance.

## RMT-TX/UART-RX Recorder

`recorder-rmt-uart-rx` composes RMT waveform generation with the ESP UART RX
FIFO/error path. The UART adapter maps parity, framing, glitch, and FIFO
overflow conditions into SDI-12 bus events so the recorder retry machinery can
distinguish garbled bytes from silence.

This path has target-build coverage for ESP32-S3 and shares the rev B wiring
above: GPIO4 through 1 kOhm to the shared node, GPIO5 as the UART RX tap, shared
4.7 kOhm pull-up to 3V3, and common ground. Hardware smoke validation is still
pending.
