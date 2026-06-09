# RP Pico-Family Firmware

Flashable SDI-12 bring-up firmware for Raspberry Pi Pico, Pico W, Pico 2, and
Pico 2 W boards.

Run commands from this directory so Cargo uses the board-local linker and memory
configuration.

## Pico / Pico W

Build a waveform diagnostic:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin waveform
```

Build recorder and demo-sensor firmware with USB CDC supervision:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin recorder --features usb-supervision
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin sensor --features usb-supervision
```

Convert an ELF to UF2 and copy it to a BOOTSEL-mounted Pico:

```sh
mkdir -p ../../target/uf2
elf2uf2-rs ../../target/thumbv6m-none-eabi/debug/waveform \
  ../../target/uf2/sdi12-pico-waveform.uf2
cp ../../target/uf2/sdi12-pico-waveform.uf2 /Volumes/RPI-RP2/
```

## Pico 2 / Pico 2 W

Use the RP235x feature and target:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --target thumbv8m.main-none-eabihf \
  --no-default-features --features rp235x --bin waveform
```

For supervised recorder/sensor builds, add `usb-supervision`.

## Pins

The firmware currently uses PIO0 and GP16 for SDI-12 data. USB CDC, when
enabled, is only a laptop supervision channel and does not carry SDI-12 traffic.
