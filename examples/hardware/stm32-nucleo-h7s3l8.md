# STM32 NUCLEO-H7S3L8

Board:

- NUCLEO-H7S3L8

Roles:

- Recorder/logger.
- Sensor/responder after break/idle detection and first-byte latency are
  measured.

Adapter crate:

- `sdi12-adapter-embassy-stm32`

Facade features:

- `embassy-stm32-uart`
- `recorder` for logger firmware.
- `sensor` for responder firmware.
- `async` when using Embassy tasks.

Target triple:

- `thumbv7em-none-eabihf`

Build shape:

```sh
cargo build --target thumbv7em-none-eabihf --features embassy-stm32-uart,recorder,async
cargo build --target thumbv7em-none-eabihf --features embassy-stm32-uart,sensor,async
```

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
- Capture break generation and release timing.
- Capture ASCII and binary frame switching.
- Verify parity/framing event reporting.
- Validate responder break/idle detection and first-byte latency.
- Exercise basic, measurement, CRC, metadata, and high-volume command families.
