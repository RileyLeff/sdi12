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
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin recorder-usart-rx
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin sensor-usart-rx
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin recorder-usart-window-probe
```

## Flash

```sh
probe-rs run --chip STM32H7S3L8 \
  ../../target/thumbv7em-none-eabihf/debug/recorder-usart-rx
```

## Pins

The GPIO recorder and sensor binaries use PB14 as the SDI-12 data pin with
active-high spacing and input release.

The USART-RX composition binaries use PB14 as the line-control GPIO pin and PA10
as the USART1 RX tap. Connect PB14 through the bench series resistor to the
shared SDI-12 data node. Connect PA10 as a high-impedance receive tap to the same
node. Keep common ground with the counterpart board.

The preflight binaries only check target initialization, command/evidence
logging, and USART frame configuration.
