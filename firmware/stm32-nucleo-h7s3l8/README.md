# STM32 NUCLEO-H7S3L8 Firmware

Flashable SDI-12 bring-up firmware for the STM32 NUCLEO-H7S3L8 board.

Run commands from this directory so Cargo uses the board-local target and linker
configuration.

## Build

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin recorder-preflight
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin sensor-preflight
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin recorder-gpio
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin sensor-gpio
```

## Flash

```sh
probe-rs run --chip STM32H7S3L8 \
  ../../target/thumbv7em-none-eabihf/debug/recorder-gpio
```

## Pins

The GPIO recorder and sensor binaries currently use PA9 as the SDI-12 data pin
with active-high spacing and input release. The preflight binaries only check
target initialization, command/evidence logging, and USART frame configuration.
