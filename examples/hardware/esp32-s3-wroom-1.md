# ESP32-S3-WROOM-1

Board:

- ESP32-S3-WROOM-1 development board.

Roles:

- Recorder/logger.
- Sensor/responder after GPIO break/idle timing and release behavior are
  measured.

Adapter crate:

- `sdi12-adapter-esp`

Compile-checked bring-up example:

- `cargo run -p sdi12-adapter-esp --example esp_bringup`

Target-built preflight firmware examples:

- `esp32s3_recorder_preflight` behind
  `firmware-esp32s3-recorder-preflight`.
- `esp32s3_sensor_preflight` behind `firmware-esp32s3-sensor-preflight`.

Target-built GPIO firmware examples:

- `esp32s3_recorder_gpio` behind `firmware-esp32s3-recorder-gpio`.
- `esp32s3_sensor_gpio` behind `firmware-esp32s3-sensor-gpio`.

Facade features:

- `esp-gpio` for timer-backed GPIO bitbang work.
- `esp-rmt` for RMT-assisted waveform work.
- `esp-uart` for UART-assisted frame work.
- `esp32s3` when target-checking the exact ESP32-S3 chip support through
  `esp-hal`.
- `recorder` for logger firmware.
- `sensor` for responder firmware.
- `async` if the selected runtime uses async tasks.

Adapter firmware features:

- `firmware-esp32s3-recorder-preflight` for the target-built recorder
  preflight binary.
- `firmware-esp32s3-sensor-preflight` for the target-built demo-sensor
  preflight binary.
- `firmware-esp32s3-recorder-gpio` for the target-built GPIO recorder binary.
- `firmware-esp32s3-sensor-gpio` for the target-built GPIO demo-sensor binary.

Target triple:

- `xtensa-esp32s3-none-elf`

Preflight and GPIO firmware build shape:

These commands build concrete ESP32-S3 no-std examples from this workspace.
They initialize `esp-hal`, compile-check UART and RMT SDI-12 configuration
helpers, construct the typed recorder or demo-sensor HIL case, and print the
shared smoke command sequence over `esp-println`.

The preflight binaries are resource/configuration checks. The GPIO binaries bind
a real timer-backed GPIO bitbang bus on GPIO4 with active-high spacing,
input-release, and 5 mA output drive. They are flashable recorder/sensor
bring-up firmware, but bit timing, GPIO release impedance, polarity, interrupt
latency, and electrical evidence still need the bench circuit.

The repo-local `.cargo/config.toml` selects the ESP32-S3 linker script expected
by `esp-hal 1.1.1`.

```sh
. ~/export-esp.sh
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_recorder_preflight --no-default-features --features firmware-esp32s3-recorder-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_sensor_preflight --no-default-features --features firmware-esp32s3-sensor-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_recorder_gpio --no-default-features --features firmware-esp32s3-recorder-gpio
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_sensor_gpio --no-default-features --features firmware-esp32s3-sensor-gpio
```

Toolchain:

`xtensa-esp32s3-none-elf` requires the Espressif Rust toolchain. On this
machine it is managed by `espup`:

```sh
espup update --targets esp32s3 --export-file ~/export-esp.sh
. ~/export-esp.sh
```

Force Cargo to use the `esp` rustc. A plain `cargo check --target
xtensa-esp32s3-none-elf` can accidentally use another `rustc` on `PATH`.
Xtensa no-std checks also build `core` from source:

```sh
. ~/export-esp.sh
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check -Z build-std=core -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --no-default-features --features esp32s3
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check -Z build-std=core -p sdi12 --target xtensa-esp32s3-none-elf --no-default-features --features bringup,recorder,sensor,esp32s3
```

GPIO, UART, and RMT target checks:

- The `esp-hal-gpio` feature compiles
  `sdi12_adapter_esp::esp_hal_gpio::{EspHalLine, EspHalDelayTimer,
  gpio_bitbang_bus}` against `esp_hal::gpio::Flex` and `esp_hal::Delay`.
- `esp32s3_recorder_gpio` runs the shared blocking recorder smoke workload
  through `sdi12_bringup::recorder::Recorder` over GPIO4.
- `esp32s3_sensor_gpio` runs `BringupDemoSensor` through
  `sdi12_bringup::sensor::Responder` over GPIO4.
- The GPIO path is a software bitbang baseline. Treat the first bench captures
  as the authority for 1200-baud bit period, break duration, release behavior,
  and responder first-byte latency.

- The `esp32s3` feature compiles
  `sdi12_adapter_esp::esp_hal_uart::{ascii_7e1_config, binary_8n1_config}`
  against `esp_hal::uart::Config`.
- `ascii_7e1_config` selects 1200 baud, 7 data bits, even parity, and one stop
  bit for normal SDI-12 command/response traffic.
- `binary_8n1_config` selects 1200 baud, 8 data bits, no parity, and one stop
  bit for high-volume binary mode.
- The same feature compiles `sdi12_adapter_esp::esp_hal_rmt` against
  `esp_hal::rmt` with a 1 MHz tick plan, a 12.5 ms recorder break, and an
  8.33 ms mark-before-command interval.
- GPIO `Flex` and RMT are behind `esp-hal/unstable` in `esp-hal 1.1.1`.
- `esp32s3_recorder_preflight` and `esp32s3_sensor_preflight` target-build the
  same profile/config/HIL-case wiring into no-std ESP32-S3 firmware examples.
- These checks prove the HAL-facing symbols compile for ESP32-S3. They do not
  prove pin mux, GPIO release, physical polarity, interrupt latency, or
  electrical compliance.

Pinout:

- Choose one data GPIO connected through an external SDI-12 line interface.
- The first GPIO examples use GPIO4. Change the board binary if GPIO4 conflicts
  with your dev board, USB/JTAG serial, boot strapping, or interface circuit.
- Select exact backend resources in the board binary after checking conflicts
  with USB, logging, and application peripherals. RMT profiles name the data
  GPIO plus RMT channel; UART profiles name the data GPIO, UART, and timer; GPIO
  bitbang profiles name the data GPIO and timer.
- The GPIO examples use active-high spacing at the MCU pin. The external
  interface circuit determines whether that maps to the physical SDI-12
  negative-logic spacing state.
- The GPIO examples release by switching the `Flex` pin to input with no pull.
  If the interface circuit requires driven marking instead, use
  `ReleaseMode::DriveMarking` and record that choice in evidence.
- The RMT pulse helper takes explicit spacing and marking levels because the
  external interface circuit determines whether the MCU-side GPIO polarity is
  inverted relative to the physical SDI-12 line.
- RMT can generate a timed break/mark waveform, but true bus release is still a
  GPIO/interface-circuit operation after the transaction.

Circuit boundary:

- Do not connect ESP GPIO directly to a field SDI-12 bus.
- The external interface must provide negative logic, releasable drive,
  current-limited output, compliant source/release resistance, slew-rate
  limiting, and protection.

Validation steps:

- Target-check `esp-hal` GPIO, UART frame configs, and RMT pulse/config types
  for ESP32-S3.
- Build and flash `esp32s3_recorder_preflight` and
  `esp32s3_sensor_preflight` as configuration smoke checks.
- Build and flash `esp32s3_recorder_gpio` and `esp32s3_sensor_gpio` on two owned
  boards after selecting the exact data GPIO and supervision channel.
- Measure the GPIO bitbang path first: break duration, mark-before-command,
  ASCII bit period, release timing, responder break/idle detection, and
  first-byte latency.
- Then decide whether to validate UART 1200-baud 7E1 support, packed 8N1
  operation, or RMT-assisted timing.
- Run `sdi12-bringup`'s ignored recorder HIL entrypoint shape with the real ESP
  bus and record the result as `BringupEvidence`.
- Capture RMT/GPIO break generation and release timing.
- Capture ASCII and high-volume binary frame timing.
- Verify parity/framing event handling or document the retry fallback.
- Validate responder break/idle detection under interrupt load.
- Exercise basic, measurement, CRC, metadata, and high-volume command families.
