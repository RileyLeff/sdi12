# ESP32-S3 Firmware

Flashable SDI-12 bring-up firmware for ESP32-S3-WROOM-1 development boards.

Run commands from this directory so Cargo uses the board-local target and linker
configuration. ESP32-S3 builds require the Espressif Rust toolchain.

## Build

```sh
. ~/export-esp.sh
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --bin recorder-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --bin sensor-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --bin recorder-gpio
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release --bin sensor-gpio
```

## Pins

The GPIO recorder and sensor binaries currently use GPIO4 as the SDI-12 data pin
with active-high spacing and input release. The preflight binaries target-check
UART/RMT configuration and evidence logging without running a real SDI-12 bus.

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
