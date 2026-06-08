# STM32 NUCLEO-H7S3L8

Board:

- NUCLEO-H7S3L8

Roles:

- Recorder/logger.
- Sensor/responder after break/idle detection and first-byte latency are
  measured.

Adapter crate:

- `sdi12-adapter-embassy-stm32`

Compile-checked bring-up example:

- `cargo run -p sdi12-adapter-embassy-stm32 --example stm32_bringup`

Facade features:

- `embassy-stm32-uart`
- `recorder` for logger firmware.
- `sensor` for responder firmware.
- `async` when using Embassy tasks.

Target triple:

- `thumbv7em-none-eabihf`

Future board-binary build shape:

These commands are templates for the eventual board firmware crates or binaries.
They are not directly runnable from the workspace root until a concrete
Embassy-STM32 board binary selects pins, USART/timer resources, panic/probe
setup, memory layout, and the real STM32 adapter implementation. The
host-runnable `stm32_bringup` example only checks the profile plus shared
smoke/demo wiring.

```sh
cargo build --target thumbv7em-none-eabihf --features embassy-stm32-uart,recorder,async
cargo build --target thumbv7em-none-eabihf --features embassy-stm32-uart,sensor,async
```

Facade target checks that compile today:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-uart
```

The explicit `RUSTC=...` form avoids accidentally mixing rustup-installed
embedded targets with a non-rustup `rustc` earlier on `PATH`.

Pinout:

- Select one USART that can be configured for 1200-baud 7E1 and 8N1, or use
  packed 8N1 with explicit parity packing.
- Select a data GPIO/timer path for break generation, line release, and
  responder break/idle timing.
- Record the exact USART, timer, alternate function, and data pin in the board
  binary.

Circuit boundary:

- Do not connect STM32 GPIO directly to a field SDI-12 bus.
- The external interface must provide negative logic, releasable drive,
  current-limited output, compliant source/release resistance, slew-rate
  limiting, and protection.

Validation steps:

- Confirm selected USART frame modes at 1200 baud.
- Run `sdi12-bringup`'s ignored recorder HIL entrypoint shape with the real
  STM32 bus and record the result as `BringupEvidence`.
- Capture break generation and release timing.
- Capture ASCII and binary frame switching.
- Verify parity/framing event reporting.
- Validate responder break/idle detection and first-byte latency.
- Exercise basic, measurement, CRC, metadata, and high-volume command families.
