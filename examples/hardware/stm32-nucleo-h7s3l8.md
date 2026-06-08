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
- `embassy-stm32-h7s3l8` when target-checking the exact NUCLEO-H7S3L8 chip
  support through Embassy STM32.
- `firmware-h7s3l8-recorder-preflight` for the target-built recorder preflight
  binary.
- `firmware-h7s3l8-sensor-preflight` for the target-built demo-sensor preflight
  binary.
- `firmware-h7s3l8-recorder-gpio` for the target-built GPIO bitbang recorder
  smoke binary.
- `firmware-h7s3l8-sensor-gpio` for the target-built GPIO bitbang demo-sensor
  binary.
- `recorder` for logger firmware.
- `sensor` for responder firmware.
- `async` when using Embassy tasks.

Target triple:

- `thumbv7em-none-eabihf`

Preflight and GPIO firmware build shape:

These examples are target-buildable from the workspace root. They initialize
Embassy STM32 for the NUCLEO-H7S3L8, compile-check the selected 1200-baud
USART frame configurations, construct the typed recorder or demo-sensor HIL
case, and log the exact command sequence expected by the shared bring-up
workload.

The preflight binaries do not bind a real SDI-12 bus. The GPIO binaries bind
PA9 through `sdi12_adapter_embassy_stm32::embassy_gpio::gpio_bitbang_bus` with
active-high spacing, low-speed GPIO drive, and input release after transmit.
They run the same recorder smoke workload and demo-sensor responder profile used
by the RP bring-up path.

They are ready to flash for controlled bench measurement, not yet compliance
proof. GPIO bit periods, break duration, release behavior, electrical polarity,
responder first-byte latency, and external interface behavior still need scope
or logic-analyzer evidence on the actual NUCLEO and circuit.

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_recorder_preflight --no-default-features --features firmware-h7s3l8-recorder-preflight
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_sensor_preflight --no-default-features --features firmware-h7s3l8-sensor-preflight
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_recorder_gpio --no-default-features --features firmware-h7s3l8-recorder-gpio
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_sensor_gpio --no-default-features --features firmware-h7s3l8-sensor-gpio
```

Facade and adapter target checks that compile today:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-uart
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-h7s3l8
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --no-default-features --features embassy-stm32-h7s3l8
```

The explicit `RUSTC=...` form avoids accidentally mixing rustup-installed
embedded targets with a non-rustup `rustc` earlier on `PATH`.

Typical first GPIO recorder flash command:

```sh
probe-rs run --chip STM32H7S3L8 \
  target/thumbv7em-none-eabihf/debug/examples/stm32_nucleo_recorder_gpio
```

Typical first GPIO demo-sensor flash command:

```sh
probe-rs run --chip STM32H7S3L8 \
  target/thumbv7em-none-eabihf/debug/examples/stm32_nucleo_sensor_gpio
```

USART frame modes:

- The `embassy-stm32-h7s3l8` adapter feature compiles
  `sdi12_adapter_embassy_stm32::embassy_usart::{ascii_7e1_config,
  binary_8n1_config}` against `embassy_stm32::usart::Config`.
- `ascii_7e1_config` selects 1200 baud, 7 data bits, even parity, and one stop
  bit for normal SDI-12 command/response traffic.
- `binary_8n1_config` selects 1200 baud, 8 data bits, no parity, and one stop
  bit for high-volume binary mode.
- This only proves the HAL-facing frame configuration compiles for the chip.
  Break generation, true line release, pin alternate-function handoff,
  electrical polarity, and responder break/idle timing still require the real
  bus binding and measured bench run.

GPIO bitbang path:

- `EmbassyStm32Line` adapts `embassy_stm32::gpio::Flex` to the shared
  `sdi12-adapter-gpio` semantic line abstraction.
- `ReleaseMode::Input { pull: Pull::None }` is the default for the NUCLEO GPIO
  examples so the pin stops driving the bus after command or response
  transmission. Use `DriveMarking` only for interface circuits that explicitly
  require driven idle.
- `EmbassyTimeTimer` uses Embassy time for blocking delays and monotonic
  timestamps. Measure the resulting 1200-baud bit periods under the actual
  firmware/runtime load before claiming compliance.

Supervision:

- Embassy USB CDC is acceptable as the preferred out-of-band supervision link if
  the selected NUCLEO USB pins, clocks, and debug workflow make it convenient.
  Use it for host-visible logs/control only; do not route SDI-12 bytes over USB.

Pinout:

- Select one USART that can be configured for 1200-baud 7E1 and 8N1, or use
  packed 8N1 with explicit parity packing.
- The initial GPIO examples use PA9 as the SDI-12 data GPIO. Change `DATA_PIN`
  and `p.PA9` in the examples together if the bench wiring uses another pin.
- Select a data GPIO/timer path for break generation, line release, and
  responder break/idle timing. The GPIO bitbang path can be the first measured
  path; a USART-assisted path remains useful if measurement shows GPIO software
  timing is not robust enough.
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
- Capture GPIO bit periods, inter-byte gaps, and input-release impedance for
  `stm32_nucleo_recorder_gpio` and `stm32_nucleo_sensor_gpio`.
- Capture ASCII and binary frame switching.
- Verify parity/framing event reporting.
- Validate responder break/idle detection and first-byte latency.
- Exercise basic, measurement, CRC, metadata, and high-volume command families.
