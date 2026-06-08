# ESP32-S3-WROOM-1

Board:

- ESP32-S3-WROOM-1 development board.

Roles:

- Recorder/logger.
- Sensor/responder after RMT/GPIO interrupt timing and release behavior are
  measured.

Adapter crate:

- `sdi12-adapter-esp`

Compile-checked bring-up example:

- `cargo run -p sdi12-adapter-esp --example esp_bringup`

Facade features:

- `esp-rmt` for RMT-assisted waveform work.
- `esp-uart` for UART-assisted frame work.
- `recorder` for logger firmware.
- `sensor` for responder firmware.
- `async` if the selected runtime uses async tasks.

Target triple:

- `xtensa-esp32s3-none-elf`

Future board-binary build shape:

These commands are templates for the eventual board firmware crates or binaries.
They are not directly runnable from the workspace root until a concrete ESP32-S3
board binary selects pins, UART/RMT resources, panic/probe setup, memory layout,
and the real ESP adapter implementation. The host-runnable `esp_bringup`
example only checks the profile plus shared smoke/demo wiring.

```sh
cargo build --target xtensa-esp32s3-none-elf --features esp-rmt,esp-uart,recorder
cargo build --target xtensa-esp32s3-none-elf --features esp-rmt,esp-uart,sensor
```

Toolchain note:

`xtensa-esp32s3-none-elf` is not available from the stock stable rustup
toolchain used for the RP/STM32 target checks on this machine. Install the ESP
Rust toolchain before converting these templates into real target checks.

Pinout:

- Choose one data GPIO connected through an external SDI-12 line interface.
- Select exact backend resources in the board binary after checking conflicts
  with USB, logging, and application peripherals. RMT profiles name the data
  GPIO plus RMT channel; UART profiles name the data GPIO, UART, and timer.

Circuit boundary:

- Do not connect ESP GPIO directly to a field SDI-12 bus.
- The external interface must provide negative logic, releasable drive,
  current-limited output, compliant source/release resistance, slew-rate
  limiting, and protection.

Validation steps:

- Validate UART 1200-baud 7E1 support or packed 8N1 operation.
- Run `sdi12-bringup`'s ignored recorder HIL entrypoint shape with the real ESP
  bus and record the result as `BringupEvidence`.
- Capture RMT/GPIO break generation and release timing.
- Capture ASCII and high-volume binary frame timing.
- Verify parity/framing event handling or document the retry fallback.
- Validate responder break/idle detection under interrupt load.
- Exercise basic, measurement, CRC, metadata, and high-volume command families.
