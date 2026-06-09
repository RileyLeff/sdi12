# Platform Adapter Validation Plan

This document records hardware-facing adapter subtasks that cannot be completed
to strict SDI-12 confidence from host-only tests. Each section names the
hardware, procedure, current confidence, and resume criteria.

The core protocol crates, fake-time recorder/sensor tests, and generic adapters
should continue independently of these hardware checkpoints.

## Shared Bring-Up Workload

The `sdi12-bringup` crate provides the reusable software workload for the
hardware phases:

- `run_recorder_smoke` drives a configurable recorder sequence over any
  `sdi12-recorder::Recorder<B>` where `B` is a real hardware bus.
- `run_async_recorder_smoke` drives the same sequence over
  `sdi12-recorder::AsyncRecorder<B>` for Embassy-style board firmware.
- `RecorderSmokeLog` is a bounded `no_std` observer for recording smoke events
  in board firmware. Use it, or a custom `RecorderSmokeObserver`, to correlate
  serial logs with scope or logic-analyzer captures.
- `RECORDER_SMOKE_STEP_ORDER` and `RecorderSmokeOptions::step_enabled` expose
  the canonical smoke-step checklist so board firmware can print the same step
  names it is about to run.
- `RecorderSmokeOptions::write_command_sequence` and
  `RecorderHilCase::write_command_sequence` produce the exact command sequence
  text expected by recorder evidence checks.
- `BringupDemoSensor` is a no-std responder profile that exposes acknowledge,
  identification, ordinary measurement, CRC measurement, continuous data,
  metadata, high-volume ASCII, and high-volume binary behavior. Its
  `write_command_sequence` method and
  `write_bringup_demo_sensor_command_sequence` produce the exact command text
  expected by demo-sensor evidence checks.
- `RecorderHilCase` and `SensorHilCase` wrap the recorder and responder smoke
  entry points so board firmware can share the same blocking or async HIL
  harness shape. Use `SensorHilCase::check_demo_sensor_evidence` when the
  responder firmware is `BringupDemoSensor`.
- `check_report`, `check_evidence_report`, and
  `check_demo_sensor_evidence_report` fill bounded issue buffers and return an
  `EvidenceReport`. Render it with `write_evidence_report` in firmware logs or
  host-side bench tools so missing fields, timing failures, and electrical
  failures use the same labels and measured-vs-limit details everywhere.
- Family adapter crates expose an opt-in `evidence` feature that maps their
  local RP, STM32, or ESP target profiles into the shared `HardwareProfile`
  type. Use that in board binaries to avoid duplicating board, role, backend,
  target-triple, data-pin, and counterpart metadata by hand.
- Those profiles also expose `recorder_hil_case` and `demo_sensor_hil_case`
  helpers behind the same `evidence` feature. Use these helpers in board
  binaries so recorder smoke command sequences, demo-sensor command sequences,
  and missing-evidence checks remain identical across RP, STM32, and ESP.
- CI checks those evidence feature bundles directly for the RP, STM32, and ESP
  adapter crates, and also checks the RP and STM32 bundles on stock rustup
  embedded targets.

Board-specific binaries should use these before adding custom application logic.
This keeps RP, STM32, ESP, Linux GPIO, and host-serial evidence comparable.

## Linux GPIO Adapter

Required hardware:

- Linux SBC with GPIO character-device support, such as a Raspberry Pi or other
  `/dev/gpiochipN` system.
- External SDI-12 interface circuit that provides negative logic, line release,
  current limiting, and protection.
- Known-good SDI-12 sensor and 12 V sensor supply.
- Logic analyzer or oscilloscope.

Tooling:

- Rust stable toolchain for the SBC target.
- `libgpiod` command-line tools or equivalent GPIO inspection utility.
- `sdi12-adapter-linux-gpio` with its Linux `gpiocdev` backend.

Validation procedure:

1. Confirm pinout and idle voltage before connecting a sensor.
2. Generate a recorder break and measure spacing duration and release behavior.
3. Send `?!`, `a!`, `aI!`, `aM!`, and `aD0!` against a real sensor.
4. Capture response timing and verify no line contention.
5. Repeat with long enough idle marking to require a fresh break.

Current confidence:

- `sdi12-adapter-gpio` has fake-time tests for semantic GPIO drive/release, 7E1
  transmit, 7E1 receive, parity/framing event mapping, and break/idle duration
  measurement.
- `sdi12-adapter-linux-gpio` compiles on host platforms as a Linux `gpiocdev`
  backend over the generic GPIO bus.
- The Linux `gpiocdev` backend is implemented behind `cfg(target_os = "linux")`
  and includes a recorder hardware example.
- Linux userspace scheduling and GPIO edge timing are not yet proven, and
  userspace bit-bang data timing should be expected to need measurement before
  any compliance claim.

Resume criteria:

- Run `cargo run -p sdi12-adapter-linux-gpio --example gpiocdev_recorder -- /dev/gpiochip0 <offset> <address>` on a Linux SBC with the external SDI-12 interface circuit.
- Record break, bit-period, release, and response timing captures.
- Update `SPEC_COMPLIANCE.md` with hardware evidence and decide whether the
  adapter is recorder-only or best-effort responder-capable on that target.

## Raspberry Pi `rppal` Adapter

Required hardware:

- Raspberry Pi 4, 5, Zero 2 W, or equivalent supported by `rppal`.
- External SDI-12 interface circuit.
- Known-good SDI-12 sensor and 12 V supply.
- Logic analyzer or oscilloscope.

Tooling:

- Rust stable on the Pi or cross-compile target.
- `sdi12-adapter-rppal`, which adapts `rppal::gpio::IoPin` to the shared
  `sdi12-adapter-gpio` semantic bus.

Validation procedure:

1. Open an `RppalBus` through `sdi12-adapter-rppal`.
2. Measure 1200-baud bit periods for `a!` and `aD0!` writes.
3. Measure break duration, input release, and idle behavior.
4. Communicate with a real sensor using the shared generic GPIO receive path.
5. Decide whether the adapter is recorder-only or can support best-effort
   responder mode.

Current confidence:

- `sdi12-adapter-rppal` exists as a thin `rppal` GPIO line backend over the
  shared generic GPIO bus.
- `sdi12-adapter-gpio` has fake-time tests for transmit, receive,
  parity/framing event mapping, release, and break/idle duration measurement.
- Pi userspace bit-bang timing and receive strategy require hardware
  measurement before any compliance claim.

Resume criteria:

- Run `cargo run -p sdi12-adapter-rppal --example recorder -- <bcm-pin> <address>` on Raspberry Pi Linux with the external SDI-12 interface circuit.
- Measure transmit bit periods, break duration, release behavior, and response
  sampling.
- Document whether responder mode is unsupported, best effort, or validated.

## Embassy RP PIO Adapter

Required hardware:

- Raspberry Pi Pico, Pico W, Pico 2, or another RP2040/RP2350 board.
- External SDI-12 interface circuit.
- Known-good SDI-12 sensor and 12 V supply.
- Debug probe compatible with `probe-rs`.
- Logic analyzer or oscilloscope.

Tooling:

- Current Embassy RP stack.
- PIO program for 1200-baud 7E1 transmit, 8N1 binary mode, break generation,
  break detection, and idle detection.
- `probe-rs` or equivalent flashing workflow.

Validation procedure:

1. Build a PIO transmit-only prototype and compare waveform captures with
   `sdi12-adapter-bitbang` expectations.
2. Add receive sampling and verify parity/framing error reporting.
3. Exercise recorder commands against a real sensor.
4. Exercise responder `serve_one` with real recorder traffic.
5. Measure response mark, first-byte latency, release timing, and inter-byte
   gaps.

Current confidence:

- RP PIO is a strong fit for strict recorder and responder timing.
- `sdi12-adapter-embassy-rp` now exists as a compile-checked bring-up crate with
  Pico-family profiles and validation steps.
- `sdi12-adapter-embassy-rp` exposes compile-time assembled PIO serial TX/RX
  building blocks behind `pio-programs`, plus SDI-12 negative-logic data-bit
  helpers and clock-divider tests. It includes RX blocks for data/parity-only
  capture and data/parity plus stop-bit capture; hardware framing-error
  reporting still needs board binding and measured stop-bit sample margins.
- The same feature exposes a timed PIO line-control program for spacing drive
  followed by active marking, with duration-to-loop-count helpers for recorder
  break bring-up. Explicit `release_line` calls still perform the post-command
  or post-response line release.
- The same feature exposes PIO spacing-run and marking-run detector programs
  for break and post-break idle detection, plus threshold-to-loop-count helpers.
  The detector state machines preload the threshold once and re-arm from OSR;
  the HAL binding must map both the PIO input-pin base and `jmp pin` selector
  to the SDI-12 data line.
- The current PIO program set fits recorder-oriented and detector-oriented
  subsets in one PIO instruction memory, but all TX/RX/line-control/detector
  programs together exceed one RP PIO block and must be split or reduced during
  board binding.
- Compact spacing and marking detector programs are now available for responder
  bring-up. The compact full-responder allocation fits TX, RX with stop-bit
  capture, line control, break detection, and marking-idle detection in one PIO
  block by omitting diagnostic detector-abort IRQs.
- `embassy-rp2040` and `embassy-rp235x` expose target-checked
  `embassy_rp::pio::Config` helpers for serial TX, serial RX with stop-bit
  capture, line control, and run detection. Select exactly one of those features
  for an ARM target build.
- The same target features expose `AsyncRpPioRecorderBus`, a recorder-mode
  async `sdi12-bus` implementation over Embassy RP PIO TX, RX, and
  line-control state machines. It uses the line-control PIO program for
  spacing-delay-to-marking timing and Embassy time for marking delays and
  byte-read timeouts.
- The same target features also expose `AsyncRpPioResponderBus`, a first
  responder-mode async `sdi12-bus` implementation over Embassy RP PIO TX, RX,
  line-control, and one shared compact detector state machine. The detector is
  reconfigured between break detection and marking-idle detection. Its compact
  detector results report the configured recognition threshold, not an
  independently measured elapsed run; scope or logic-analyzer captures remain
  required for `TimingEvidence::detected_break` and
  `TimingEvidence::detected_idle_before_command`.
- The facade compiles for Pico-class recorder/sensor bring-up feature sets on
  `thumbv6m-none-eabi` and `thumbv8m.main-none-eabihf` when Cargo is pinned to
  the rustup compiler:

  ```sh
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv6m-none-eabi --no-default-features --features bringup,recorder,sensor,async,embassy-rp2040
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv8m.main-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-rp235x
  ```

- `sdi12-bringup::evidence` and ignored HIL entrypoint tests provide the shared
  recorder smoke/evidence shape for the first real bench run.
- `RpPioProfile::recorder_hil_case` and `RpPioProfile::demo_sensor_hil_case`
  create typed recorder/sensor HIL cases from the selected Pico-family profile
  so board firmware does not duplicate evidence metadata or command sequence
  logic.
- `sdi12-adapter-embassy-rp` includes first flashable Pico-family waveform,
  recorder, and sensor examples for RP2040 and RP235x behind
  `firmware-rp2040-*` and `firmware-rp235x-*` features. They use Embassy, PIO0,
  GP16, PIO0 IRQ0, and RTT logs. The recorder examples run
  `sdi12-bringup::run_async_recorder_smoke`; the sensor examples run
  `sdi12-bringup::BringupDemoSensor` through `sdi12_sensor::AsyncResponder`.
  Both examples render the shared evidence report over RTT so the first board
  run lists the remaining missing fields and measured-limit evidence before any
  hardware-validation claim is made.
  The recorder and sensor examples can additionally enable
  `firmware-usb-supervision` to start an Embassy USB CDC serial log and wait for
  a host connection before the smoke sequence or demo-sensor loop begins.
- No target hardware timing capture is in the workspace yet; detector arming
  state, IRQ flag allocation, compact-detector no-abort behavior,
  stop-bit/framing margins, response first-byte latency, line release, and
  detector thresholds must be measured on hardware before claiming RP responder
  validation. The current responder detector reports the configured threshold as
  the detected duration until richer hardware timestamping is added.

Resume criteria:

- Build and flash waveform, recorder, then sensor firmware for the selected
  Pico-family chip using `rp_pico_waveform`, `rp_pico_recorder`, and
  `rp_pico_sensor` with the matching RP2040 or RP235x firmware feature, once
  GP16 wiring, interface circuit, and probe workflow are selected.
- For laptop observation without an extra UART adapter, build
  `rp_pico_recorder` and/or `rp_pico_sensor` with `firmware-usb-supervision`
  and open the enumerated USB CDC serial port before expecting SDI-12 traffic.
- Attach timing captures to the compliance row.

## Embassy STM32 Adapter

Required hardware:

- STM32 development board with UART, GPIO, and timer resources suitable for
  SDI-12.
- External SDI-12 interface circuit.
- Known-good SDI-12 sensor and 12 V supply.
- Debug probe and logic analyzer or oscilloscope.

Tooling:

- Current Embassy STM32 stack.
- Board-specific UART/GPIO/timer selection.
- `probe-rs` flashing workflow.

Validation procedure:

1. Confirm whether the chosen UART can produce true 7E1 and 8N1 at 1200 baud,
   or use the GPIO bitbang path for the first measured SDI-12 exchange.
2. Build and flash the GPIO recorder and demo-sensor firmware on PA9, or update
   the examples to the selected data pin before flashing.
3. Measure GPIO bit periods, break generation, marking handoff, and input
   release through the external interface circuit.
4. Validate recorder command/response timing against an owned demo sensor, then
   a known-good real sensor.
5. For responder mode, validate break detection, idle detection, and first-byte
   latency on the selected MCU family.

Current confidence:

- The bus traits are suitable for an Embassy STM32 adapter.
- `sdi12-adapter-embassy-stm32` now exists as a compile-checked bring-up crate
  with an STM32 NUCLEO-H7S3L8 profile and validation steps. Its evidence
  profiles require backend-matched USART/timer or timer-only details before
  bench evidence can pass.
- With `embassy-stm32-h7s3l8`, the adapter target-checks SDI-12 USART frame
  configurations against `embassy_stm32::usart::Config`: 1200-baud 7E1 for
  ASCII command/response traffic and 1200-baud 8N1 for high-volume binary
  traffic.
- With `embassy-stm32-gpio`, the adapter exposes `EmbassyStm32Line` and
  `EmbassyTimeTimer`, adapting `embassy_stm32::gpio::Flex` plus Embassy time to
  the shared semantic GPIO bus. The line can release as input with a selected
  pull or drive the marking level for circuits that require driven idle.
- `Stm32Profile::recorder_hil_case` and `Stm32Profile::demo_sensor_hil_case`
  create typed recorder/sensor HIL cases from the selected NUCLEO profile and
  ensure command sequences are checked through the shared evidence contract.
- `stm32_nucleo_recorder_preflight` and `stm32_nucleo_sensor_preflight` build
  for `thumbv7em-none-eabihf` behind `firmware-h7s3l8-*-preflight` features.
  They initialize Embassy STM32, compile-check the target USART frame configs,
  construct the typed HIL cases, and log the shared command sequence plus the
  shared evidence report. They do not yet bind a real SDI-12 bus.
- `stm32_nucleo_recorder_gpio` and `stm32_nucleo_sensor_gpio` build for
  `thumbv7em-none-eabihf` behind `firmware-h7s3l8-*-gpio` features. They bind
  PA9 through `gpio_bitbang_bus`, active-high spacing, low-speed GPIO drive, and
  input release, then run the shared recorder smoke workload or
  `BringupDemoSensor` responder loop. Both render the shared evidence report so
  the GPIO bus-binding run records the remaining timing/electrical proof gaps.
- The facade compiles for NUCLEO-H7S3L8-class recorder/sensor bring-up feature
  sets on `thumbv7em-none-eabihf` when Cargo is pinned to the rustup compiler:

  ```sh
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-uart
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-h7s3l8
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --no-default-features --features embassy-stm32-h7s3l8
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_recorder_preflight --no-default-features --features firmware-h7s3l8-recorder-preflight
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_sensor_preflight --no-default-features --features firmware-h7s3l8-sensor-preflight
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_recorder_gpio --no-default-features --features firmware-h7s3l8-recorder-gpio
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --example stm32_nucleo_sensor_gpio --no-default-features --features firmware-h7s3l8-sensor-gpio
  ```

- STM32 family differences still make a generic implementation unsafe to claim
  without validating specific USART/GPIO/timer resources, pin alternate
  functions, software bitbang jitter, electrical polarity, line release, and
  responder latency on the actual board.

Resume criteria:

- Use the NUCLEO-H7S3L8 as the first reference target unless hardware findings
  force a different board.
- Build and flash `stm32_nucleo_recorder_gpio` and
  `stm32_nucleo_sensor_gpio` on two owned boards after confirming PA9, the
  interface circuit, and probe workflow, then capture break, bit-period, idle,
  release, and responder-latency measurements.
- Decide after measurement whether GPIO bitbang is acceptable for the board or
  whether the next STM32 step should be USART byte transport plus GPIO/timer
  break/release and EXTI/timer break/idle detection.

## ESP GPIO/UART/RMT Adapter

Required hardware:

- ESP32-S3-WROOM-1 board with GPIO, UART, and/or RMT support.
- External SDI-12 interface circuit.
- Owned SDI-12 recorder/sensor counterpart first, then a known-good SDI-12
  sensor or recorder and 12 V supply.
- Logic analyzer or oscilloscope.

Tooling:

- `espup`-managed Espressif Rust toolchain for Xtensa targets.
- Current `esp-hal` stack for the selected chip. The GPIO `Flex` and RMT APIs
  used by the bring-up boundary are behind `esp-hal/unstable`.
- GPIO bitbang for the first flashable recorder/sensor pair, with UART and RMT
  approach kept as target-checked follow-on options.

Validation procedure:

1. Build and flash the GPIO recorder and demo-sensor firmware on GPIO4, or
   update the examples to the selected data pin before flashing.
2. Measure GPIO bit periods, break generation, marking handoff, and input
   release through the external interface circuit.
3. Exercise recorder commands against an owned demo sensor, then a known-good
   real sensor.
4. Validate UART 1200-baud frame modes, packed 8N1 wrapping, or RMT-assisted
   break/edge timing only after the GPIO path has provided a measured baseline.
5. For responder mode, validate break/idle detection and response latency under
   interrupts and peripheral load.

Current confidence:

- The packed UART adapter and bus traits should compose with ESP UART/RMT/GPIO
  peripherals.
- `sdi12-adapter-esp` now exists as a compile-checked bring-up crate with an
  ESP32-S3-WROOM-1 profile and validation steps. Its evidence profiles require
  backend-matched UART/timer, RMT-channel, or timer/GPIO details before bench
  evidence can pass.
- `esp32s3_recorder_preflight` and `esp32s3_sensor_preflight` build for
  `xtensa-esp32s3-none-elf` behind `firmware-esp32s3-*-preflight` features.
  They initialize `esp-hal`, compile-check UART/RMT SDI-12 configuration,
  construct typed HIL cases, and print the shared command sequence plus the
  shared evidence report. They remain resource/configuration checks, not the
  primary flashable bus path.
- With `esp-hal-gpio`, the adapter exposes `EspHalLine` and
  `EspHalDelayTimer`, adapting `esp_hal::gpio::Flex` plus `esp_hal::Delay` to
  the shared semantic GPIO bus. The line can release as input with a selected
  pull or drive the marking level for circuits that require driven idle.
- `esp32s3_recorder_gpio` and `esp32s3_sensor_gpio` build for
  `xtensa-esp32s3-none-elf` behind `firmware-esp32s3-*-gpio` features. They
  bind GPIO4 through `gpio_bitbang_bus`, active-high spacing, 5 mA output drive,
  and input release, then run the shared recorder smoke workload or
  `BringupDemoSensor` responder loop. Logs use `esp-println` over JTAG serial
  and include the shared evidence report.
- The local ESP toolchain has been updated with
  `espup update --targets esp32s3 --export-file ~/export-esp.sh`. Target checks
  and firmware builds require sourcing that export file, forcing Cargo to use
  the `esp` rustc, and building `core` from source. The repo-local
  `.cargo/config.toml` selects `linkall.x`, the aggregate ESP32-S3 linker script
  expected by `esp-hal 1.1.1`:

  ```sh
  . ~/export-esp.sh
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check -Z build-std=core -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --no-default-features --features esp32s3
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check -Z build-std=core -p sdi12 --target xtensa-esp32s3-none-elf --no-default-features --features bringup,recorder,sensor,esp32s3
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_recorder_preflight --no-default-features --features firmware-esp32s3-recorder-preflight
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_sensor_preflight --no-default-features --features firmware-esp32s3-sensor-preflight
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_recorder_gpio --no-default-features --features firmware-esp32s3-recorder-gpio
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --example esp32s3_sensor_gpio --no-default-features --features firmware-esp32s3-sensor-gpio
  ```

- With `esp32s3`, the adapter target-checks SDI-12 UART frame configurations
  against `esp_hal::uart::Config`: 1200-baud 7E1 for ASCII command/response
  traffic and 1200-baud 8N1 for high-volume binary traffic.
- With `esp32s3`, the adapter also target-checks `esp_hal::rmt` channel config
  and pulse-code types for a 1 MHz RMT tick plan, a 12.5 ms recorder break, and
  the required mark-before-command interval. The board wrapper still chooses
  the GPIO levels that correspond to physical spacing/marking through the
  selected interface circuit, and still must release the line after the RMT
  transaction.
- `EspProfile::recorder_hil_case` and `EspProfile::demo_sensor_hil_case`
  create typed recorder/sensor HIL cases from the selected ESP32-S3 profile and
  ensure command sequences are checked through the shared evidence contract.
- ESP family and board-runtime differences still make a generic implementation
  unsafe to claim without validating specific GPIO, UART, RMT, timer, pin mux,
  software bitbang jitter, electrical polarity, line release, interrupt load,
  and responder latency on the actual board.

Resume criteria:

- Use ESP32-S3-WROOM-1 as the first reference target unless hardware findings
  force a different board.
- Build and flash `esp32s3_recorder_gpio` and `esp32s3_sensor_gpio` on two
  owned boards after confirming GPIO4 or the selected replacement data pin, the
  interface circuit, and the JTAG serial/flashing workflow.
- Capture break, bit-period, idle, release, and responder-latency measurements
  for the GPIO path before deciding whether to keep GPIO bitbang or move byte
  transport and edge timing to UART/RMT.
