# RP Pico-Family Firmware

Flashable SDI-12 bring-up firmware for Raspberry Pi Pico, Pico W, Pico 2, and
Pico 2 W boards.

Run commands from this directory so Cargo uses the board-local linker and memory
configuration.

## Firmware Binaries

- `recorder`: PIO recorder/logger smoke harness.
- `sensor`: PIO demo sensor/responder.
- `recorder-gpio`: generic semantic GPIO recorder/logger smoke harness.
- `sensor-gpio`: generic semantic GPIO demo sensor/responder.
- `waveform`, `line-smoke`, `pio-self-test`, `gpio-listen`, `usb-smoke`, and
  `blink-smoke`: bring-up diagnostics.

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
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin recorder-gpio --features usb-supervision
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build --bin sensor-gpio --features usb-supervision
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

For the current Pico-to-Pico logic-level bench harness, each board's GP16 was
connected through 1 kOhm series resistance to the shared data node, with a
4.7 kOhm pulldown from the node to common ground. This harness is useful for
owned-board protocol bring-up; it is not a 12 V field SDI-12 electrical
interface.

## Bench Status

On June 10, 2026, the full recorder smoke sequence passed repeatedly over the
logic-level GP16 harness for:

- `recorder` on RP235x to `sensor-gpio` on RP2040.
- `recorder-gpio` on RP235x to `sensor-gpio` on RP2040.

Those runs covered address query, acknowledge active, identification, ordinary
measurement and no-break data, CRC measurement, continuous data, metadata,
high-volume ASCII, and high-volume binary frame switching. Before treating the
Pico-family matrix as final hardware evidence, rerun the latest PIO `sensor`
firmware against both recorder binaries and attach scope or logic-analyzer
timing/electrical captures.
