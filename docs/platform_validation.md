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
  host-side bench tools so missing fields, timing failures, and
  hardware-integration failures use the same labels and measured-vs-limit
  details everywhere.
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
- Known-good SDI-12 sensor through the selected interface hardware.
- Logic analyzer or oscilloscope.

Tooling:

- Rust stable toolchain for the SBC target.
- `libgpiod` command-line tools or equivalent GPIO inspection utility.
- `sdi12-adapter-linux-gpio` with its Linux `gpiocdev` backend.

Validation procedure:

1. Confirm pinout and idle line state before connecting a sensor.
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
- Known-good SDI-12 sensor through the selected interface hardware.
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
- Known-good SDI-12 sensor through the selected interface hardware.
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
  recorder smoke/evidence shape for bench runs.
- `RpPioProfile::recorder_hil_case` and `RpPioProfile::demo_sensor_hil_case`
  create typed recorder/sensor HIL cases from the selected Pico-family profile
  so board firmware does not duplicate evidence metadata or command sequence
  logic.
- `firmware/rp-pico` includes flashable Pico-family waveform, PIO recorder, PIO
  sensor, GPIO recorder, and GPIO sensor binaries for RP2040 and RP235x. They
  use Embassy, GP16, and RTT logs. The PIO binaries use PIO0 and PIO0 IRQ0; the
  GPIO binaries use the shared semantic GPIO bus with Embassy time. Recorder
  binaries run `sdi12-bringup::run_async_recorder_smoke`; sensor examples run
  `sdi12-bringup::BringupDemoSensor` through the responder runtime. The
  recorder and sensor binaries can additionally enable `usb-supervision` to
  start an Embassy USB CDC serial log and wait for a host connection before the
  smoke sequence or demo-sensor loop begins.
- A logic-level owned-board bench run on June 10, 2026 used an RP2040 Pico as
  the GPIO demo sensor and an RP235x Pico-family board as the recorder. GP16 on
  each board was connected through 1 kOhm series resistance to a shared data
  node with a 4.7 kOhm pulldown and common ground. This is a Pico-to-Pico
  owned-board protocol harness.
- The full recorder smoke sequence passed repeatedly over USB supervision for:
  PIO recorder to GPIO sensor, and GPIO recorder to GPIO sensor. The sequence
  covered address query, acknowledge active, identification, ordinary
  measurement plus no-break `D0`, CRC measurement, continuous data, metadata,
  high-volume ASCII, and high-volume binary with the 8N1 frame switch.
- The generic GPIO receive path was hardened after the bench finding: run
  detection now estimates transition edges between poll samples, and demo sensor
  loops no longer insert an artificial 1 ms blind delay between serve attempts.
- Target builds cover RP2040 and RP235x PIO and GPIO recorder/sensor firmware.
  Before claiming a final Pico-family two-by-two matrix, rerun the latest PIO
  sensor firmware with both PIO and GPIO recorders and record the same smoke
  summary.
- Oscilloscope or logic-analyzer timing capture is still required for formal
  hardware evidence: stop-bit/framing margins, response first-byte latency, line
  release, inter-byte gaps, and detector thresholds. The current compact
  responder detector reports the configured recognition threshold as the
  detected duration until richer hardware timestamping is added.

Resume criteria:

- For the final owned-board RP matrix, run the latest `sensor` PIO firmware
  against both `recorder` and `recorder-gpio`, then preserve the USB supervision
  smoke summaries next to the existing GPIO-sensor results.
- Attach scope or logic-analyzer timing and release captures before upgrading
  this from bring-up success to hardware-complete protocol evidence.
- After the owned Pico-family harness is stable and measured, repeat recorder
  mode against a known-good commercial SDI-12 sensor and responder mode against
  a known-good commercial logger.

## Embassy STM32 Adapter

Required hardware:

- STM32 development board with UART, GPIO, and timer resources suitable for
  SDI-12.
- External SDI-12 interface circuit.
- Known-good SDI-12 sensor through the selected interface hardware.
- Debug probe and logic analyzer or oscilloscope.

Tooling:

- Current Embassy STM32 stack.
- Board-specific UART/GPIO/timer selection.
- `probe-rs` flashing workflow.

Validation procedure:

1. Confirm whether the chosen USART RX pin can receive true 7E1 and 8N1 at
   1200 baud, or use the GPIO bitbang path for the first measured SDI-12
   exchange.
2. Build and flash the GPIO recorder/demo-sensor firmware on PB14, or the
   GPIO-TX/USART-RX recorder/demo-sensor firmware on PB14 plus PA10, or update
   the examples to the selected pins before flashing.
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
- With `embassy-stm32-usart`, the adapter exposes a blocking USART RX tap bus
  for `embassy_stm32::usart::UartRx`. Its read deadlines add one SDI-12 byte
  time because USART FIFOs surface complete bytes, and its event path maps
  parity/framing/noise/overrun status into SDI-12 bus events.
- The `Stm32GpioTxUsartRxBus` composition delegates break, mark, byte TX, line
  release, break detection, and idle detection to the GPIO/timer half while
  delegating byte/event receive to the USART RX tap. It drains local GPIO TX
  echo before receive windows.
- With `embassy-stm32-gpio`, the adapter exposes `EmbassyStm32Line` and
  `EmbassyTimeTimer`, adapting `embassy_stm32::gpio::Flex` plus Embassy time to
  the shared semantic GPIO bus. The line can release as input with a selected
  pull or drive the marking level for circuits that require driven idle.
- `Stm32Profile::recorder_hil_case` and `Stm32Profile::demo_sensor_hil_case`
  create typed recorder/sensor HIL cases from the selected NUCLEO profile and
  ensure command sequences are checked through the shared evidence contract.
- `firmware/stm32-nucleo-h7s3l8` builds `recorder-preflight` and
  `sensor-preflight` for `thumbv7em-none-eabihf`.
  They initialize Embassy STM32, compile-check the target USART frame configs,
  construct the typed HIL cases, and log the shared command sequence plus the
  shared evidence report. They do not yet bind a real SDI-12 bus.
- `firmware/stm32-nucleo-h7s3l8` also builds `recorder-gpio` and `sensor-gpio`
  for `thumbv7em-none-eabihf`. They bind
  PB14 through `gpio_bitbang_bus`, active-high spacing, low-speed GPIO drive, and
  input release, then run the shared recorder smoke workload or
  `BringupDemoSensor` responder loop. Both render the shared evidence report so
  the GPIO bus-binding run records the remaining timing/electrical proof gaps.
- `firmware/stm32-nucleo-h7s3l8` also builds `recorder-usart-rx`,
  `sensor-usart-rx`, and `recorder-usart-window-probe` for
  `thumbv7em-none-eabihf`. They use PB14 as the line-control GPIO pin and PA10 as
  the USART1 RX tap, exercising the two-pin GPIO-TX/USART-RX composition. The
  window probe sends `?!`, releases the line, and logs USART byte/error events
  in the response window.
- The facade compiles for NUCLEO-H7S3L8-class recorder/sensor bring-up feature
  sets on `thumbv7em-none-eabihf` when Cargo is pinned to the rustup compiler:

  ```sh
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12 --target thumbv7em-none-eabihf --no-default-features --features bringup,recorder,sensor,async,embassy-stm32-h7s3l8
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo check -p sdi12-adapter-embassy-stm32 --target thumbv7em-none-eabihf --no-default-features --features evidence,embassy-stm32-h7s3l8
  cd firmware/stm32-nucleo-h7s3l8
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --release --bin recorder-preflight
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --release --bin sensor-preflight
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --release --bin recorder-gpio
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --release --bin sensor-gpio
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --release --bin recorder-usart-rx
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --release --bin sensor-usart-rx
  RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= rustup run stable cargo build --release --bin recorder-usart-window-probe
  ```

- On June 11, 2026, the software-only STM32 Goal 4 slice passed the host
  workspace all-features test suite excluding firmware crates, the target-gated
  `sdi12-adapter-embassy-stm32` H7 check, both STM32 facade target checks, and
  target checks for all seven NUCLEO-H7S3L8 firmware bins listed above. No
  STM32 hardware-bench result is claimed by this software verification.

- STM32 family differences still make a generic implementation unsafe to claim
  without validating specific USART/GPIO/timer resources, pin alternate
  functions, software bitbang jitter, electrical polarity, line release, and
  responder latency on the actual board.

Resume criteria:

- Use the NUCLEO-H7S3L8 as the first reference target unless hardware findings
  force a different board.
- Build and flash `recorder-usart-rx`, `sensor-usart-rx`, and
  `recorder-usart-window-probe` after confirming PB14, PA10, the interface
  circuit, and probe workflow, then capture break, bit-period, idle, release,
  USART event, and responder-latency measurements.
- Decide after measurement whether the two-pin USART RX tap is sufficient for
  byte receive or whether the next STM32 step should be timer input capture plus
  the shared edge decoder.

## ESP GPIO/UART/RMT Adapter

Required hardware:

- Two ESP32-S3-WROOM-1 boards with GPIO, UART, and/or RMT support for the
  owned-board protocol harness.
- Optional selected SDI-12 interface circuit for later integration with
  commercial sensors or recorders.
- Owned SDI-12 recorder/sensor counterpart first, then a known-good SDI-12
  sensor or recorder through the selected interface hardware.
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
   release on the selected owned-board harness.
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
- `firmware/esp32-s3` builds `recorder-preflight` and `sensor-preflight` for
  `xtensa-esp32s3-none-elf`.
  They initialize `esp-hal`, compile-check UART/RMT SDI-12 configuration,
  construct typed HIL cases, and print the shared command sequence plus the
  shared evidence report. They remain resource/configuration checks, not the
  primary flashable bus path.
- With `esp-hal-gpio`, the adapter exposes `EspHalLine` and
  `EspHalDelayTimer`, adapting `esp_hal::gpio::Flex` plus `esp_hal::Delay` to
  the shared semantic GPIO bus. The line can release as input with a selected
  pull or drive the marking level for circuits that require driven idle.
- `firmware/esp32-s3` also builds `recorder-gpio` and `sensor-gpio` for
  `xtensa-esp32s3-none-elf`. They
  bind GPIO4 through `gpio_bitbang_bus`, active-high spacing, 5 mA output drive,
  and input release, then run the shared recorder smoke workload or
  `BringupDemoSensor` responder loop. Logs use `esp-println` over JTAG serial
  and include the shared evidence report.
- `sdi12-adapter-esp` includes a host-tested RMT symbol encoder for the 1 MHz
  ESP RMT tick plan. It accumulates recorder break, mark-before-command,
  sensor mark-before-response, ASCII 7E1 bytes, and high-volume binary 8N1
  bytes into RMT-style pulse symbols, then target-checks conversion to
  `esp_hal::rmt::PulseCode`. The encoder now sizes worst-case symbol capacity,
  keeps appends transactional, splits over-long pulses into legal RMT halves,
  and flushes at byte boundaries if a staging buffer fills.
- `sdi12-adapter-esp` includes a shared edge-stream decoder for RMT RX. It
  consumes semantic marking/spacing runs, emits break, byte, parity, and
  framing events for ASCII 7E1 and binary 8N1, and converts RMT half-pulses
  through the selected line-level mapping. Earlier one-shot RMT RX captures
  could lose the final data pulse before terminal marking idle; the repo-local
  streaming `esp-hal` patch fixes that by draining finite RMT buffers at
  threshold, end, error, and observed write-pointer progress.
- `firmware/esp32-s3` builds `recorder-rmt-tx` and `sensor-rmt-tx` for
  `xtensa-esp32s3-none-elf`. These are hybrid RMT-TX/GPIO-RX examples: GPIO4
  is owned by RMT channel 0 for outbound waveforms, while GPIO5 is a separate
  receive/detect tap using the generic GPIO bus. The RMT output is configured
  open-drain with high/marking idle on the rev B pull-up harness. This avoids
  unsafe pin cloning while giving RMT ownership of outbound timing and the
  generic GPIO adapter ownership of receive timing.
- `firmware/esp32-s3` builds `recorder-rmt-uart-rx` for
  `xtensa-esp32s3-none-elf`. It keeps RMT TX on GPIO4 but uses UART1 RX on
  GPIO5 for recorder byte reception and error events. It passed owned-board
  recorder smoke on June 11, 2026 and was reconfirmed on June 20, 2026.
- `firmware/esp32-s3` builds `recorder-rmt-rx`, `sensor-rmt-rx`,
  `recorder-rmt-rx-async`, and `sensor-rmt-rx-async` for
  `xtensa-esp32s3-none-elf`. These use streaming RMT RX on GPIO5 plus RMT TX on
  GPIO4, with async variants running under `esp-rtos` and Embassy time.
- `firmware/esp32-s3` also builds `uart-rx-probe`, which sends `?!` with RMT on
  GPIO4 and prints raw UART RX events from GPIO5 after clearing local echo and
  UART error state.
- A logic-level owned-board bench run on June 10, 2026 used two ESP32-S3-WROOM-1
  boards over GPIO4. Each GPIO4 connected through 1 kOhm series resistance to a
  shared data node with a 4.7 kOhm pulldown and common ground. The recorder
  smoke passed two full rounds with `attempted=9 succeeded=9 skipped=0`,
  covering address query, acknowledge active, identify, ordinary and CRC
  measurement collection, continuous data, metadata, high-volume ASCII, and
  high-volume binary frame switching. This proves the ESP GPIO protocol path on
  the owned-board harness; downstream voltage, power, protection, and
  field-interface-circuit design remain outside the Rust protocol milestone.
- A second logic-level owned-board bench run on June 10, 2026 used
  `recorder-rmt-tx` and `sensor-rmt-tx` on two ESP32-S3-WROOM-1 boards. Each
  GPIO4 connected through 1 kOhm series resistance to the shared data node,
  each GPIO5 tapped that same node as a receive input, the shared node used a
  4.7 kOhm pull-up to 3V3, and grounds were common. After fixing RMT open-drain
  idle, frame-mode propagation into the GPIO receive tap, high-volume binary
  no-break session reads, and recorder fresh-break pacing after responses, the
  pair completed ten consecutive full recorder-smoke rounds with
  `attempted=9 succeeded=9 skipped=0`, including high-volume binary. This proves
  the ESP RMT-TX/GPIO-RX protocol path on the owned-board harness; downstream
  voltage, power, protection, and field-interface-circuit design remain outside
  the Rust protocol milestone.
- On June 20, 2026, the same two ESP32-S3-WROOM-1 boards were reconnected on
  native USB ports `/dev/cu.usbmodem1101` and `/dev/cu.usbmodem201101`.
  `recorder-rmt-tx` again passed multiple full smoke rounds against
  `sensor-rmt-tx`, and `recorder-rmt-uart-rx` also passed multiple full smoke
  rounds, both including high-volume ASCII and binary frame switching. The
  same session ran `rmt-response-probe` against `uart-listen-probe` and
  `rmt-rx-edge-probe`: UART decoded `0x30 0x0d 0x0a` on GPIO5, while RMT RX
  with four memory blocks still lost the final data pulse code in steady state
  and decoded the final byte as `0x7a`. This parks RMT-RX as evidence tooling
  until a lower-level streaming/threshold reader or HAL fix can prove complete
  captures.
- On June 22, 2026, the repo-local streaming RMT RX patch replaced the lossy
  one-shot capture lifecycle. Short ASCII, long ASCII, recorder command, and
  binary probes preserved final bytes. `recorder-rmt-rx`/`sensor-rmt-rx` passed
  repeated blocking full protocol smoke, mixed blocking/async RMT-RX pairs
  passed, and `recorder-rmt-rx-async`/`sensor-rmt-rx-async` passed a
  five-minute, sixteen-round full async smoke with `attempted=9 succeeded=9
  skipped=0` on every round. This promotes ESP32-S3 RMT RX to an owned-board
  protocol path, while the local HAL patch still needs upstream-quality review.
- For the YEJMKJ ESP32-S3-WROOM-1 dev boards used in that run, the native
  USB/JTAG `USB` connector reliably flashed and logged firmware. The `COM`
  connector enumerated through a CH34x-style path but failed app flash writes in
  this setup.
- The local ESP toolchain has been updated with
  `espup update --targets esp32s3 --export-file ~/export-esp.sh`. Target checks
  and firmware builds require sourcing that export file, forcing Cargo to use
  the `esp` rustc, and building `core` from source. The repo-local
  `firmware/esp32-s3/.cargo/config.toml` selects `linkall.x`, the aggregate
  ESP32-S3 linker script expected by `esp-hal 1.1.1`:

  ```sh
  . ~/export-esp.sh
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check -Z build-std=core -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf --no-default-features --features esp32s3
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo check -Z build-std=core -p sdi12 --target xtensa-esp32s3-none-elf --no-default-features --features bringup,recorder,sensor,esp32s3
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-preflight
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-preflight
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-gpio
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-gpio
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-tx
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-uart-rx
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-rmt-tx
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-rx
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-rmt-rx
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin recorder-rmt-rx-async
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin sensor-rmt-rx-async
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin rmt-tx-line-probe
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin rmt-response-probe
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin rmt-rx-edge-probe
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin uart-listen-probe
  RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= rustup run esp cargo build -Z build-std=core --release --target xtensa-esp32s3-none-elf -p sdi12-firmware-esp32-s3 --bin uart-rx-probe
  ```

- With `esp32s3`, the adapter target-checks SDI-12 UART frame configurations
  against `esp_hal::uart::Config`: 1200-baud 7E1 for ASCII command/response
  traffic and 1200-baud 8N1 for high-volume binary traffic. The UART RX tap
  adapter maps HAL parity, framing, glitch, and FIFO-overflow reports to SDI-12
  bus events for recorder retry diagnostics.
- With `esp32s3`, the adapter also target-checks `esp_hal::rmt` channel config
  and pulse-code types for a 1 MHz RMT tick plan, a 12.5 ms recorder break, and
  the required mark-before-command interval. The board wrapper still chooses
  the GPIO levels that correspond to the selected line-level mapping and still
  must release the line after the RMT transaction.
- `EspProfile::recorder_hil_case` and `EspProfile::demo_sensor_hil_case`
  create typed recorder/sensor HIL cases from the selected ESP32-S3 profile and
  ensure command sequences are checked through the shared evidence contract.
- ESP family and board-runtime differences still make a generic implementation
  unsafe to claim without validating specific GPIO, UART, RMT, timer, pin mux,
  software bitbang jitter, line-level polarity, line release, interrupt load,
  and responder latency on the actual board.

Resume criteria:

- Use ESP32-S3-WROOM-1 as the first reference target unless hardware findings
  force a different board.
- Capture break, bit-period, idle, release, and responder-latency measurements
  for the GPIO path before upgrading the owned-board smoke from protocol pass to
  hardware-complete evidence.
- Capture scope evidence for the RMT-TX/GPIO-RX rev B harness before upgrading
  the owned-board RMT smoke from protocol pass to hardware-complete evidence.
  Measure RMT idle output, break duration, bit periods, release behavior,
  inter-byte gaps, and responder latency.
- Keep `recorder-rmt-uart-rx` in the bench regression set when changing ESP RMT
  TX or receive-boundary code; it is now a smoke-passed recorder path.
- Keep the streaming RMT RX paths in the bench regression set when changing ESP
  RMT code. The final-pulse-code loss is resolved by the repo-local streaming
  HAL path, and host tests now cover the pure hardware-offset, wraparound, and
  terminal end-marker accounting. The HAL patch still needs upstream-quality
  review of target-only interrupt status/debug behavior and repeat hardware
  evidence after substantial receive-lifecycle changes.
