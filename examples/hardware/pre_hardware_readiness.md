# Pre-Hardware Readiness

This file is the bench handoff checklist for the current hardware bring-up
state. It distinguishes host-verified bring-up code from firmware that is ready
to flash onto a connected board.

Use `first_bench_runbook.md` as the operator checklist for the first measured
RP owned-board recorder/sensor exchange once the bench hardware is connected.

## Host-Verified Today

- Core SDI-12 command/response parsing, recorder flows, responder flows, retry
  behavior, simulator integration, and spec-backed vectors are covered by the
  workspace test suite.
- `sdi12-bringup` provides the shared recorder smoke workload,
  `RecorderSmokeLog`, `RecorderHilCase`, `BringupDemoSensor`, and
  `SensorHilCase`.
- Recorder evidence can be checked against the exact
  `RecorderSmokeOptions` command sequence.
- Demo-sensor evidence can be checked against the exact
  `BringupDemoSensor` command sequence.
- RP, STM32, and ESP family adapter crates expose typed board profiles and
  evidence mappings.
- RP, STM32, and ESP profiles expose `recorder_hil_case` and
  `demo_sensor_hil_case` helpers behind their `evidence` features. These helpers
  build the shared `RecorderHilCase`/`SensorHilCase`, write the expected command
  sequence, and reject incomplete evidence records with the same missing-field
  vocabulary used by `sdi12-bringup`.
- RP PIO source programs assemble in host tests for serial TX, serial RX with
  stop-bit capture, line control, spacing-run detection, and marking-run
  detection.
- RP PIO program allocation and timing helpers expose which bring-up subsets fit
  in one PIO block plus the initial clock-divider and loop-count values for a
  selected system clock.
- RP PIO now also has compact spacing/marking detector programs and a compact
  full-responder allocation that fits TX, RX with stop-bit capture, line
  control, break detection, and marking-idle detection in one PIO block. The
  compact detectors omit diagnostic abort IRQs; their threshold margins still
  need hardware capture.
- Optional RP2040/RP235x Embassy bridge features compile target-checked
  `embassy_rp::pio::Config` helpers for those PIO programs.
- `AsyncRpPioRecorderBus` and `AsyncRpPioResponderBus` are target-checked
  against Embassy RP PIO state machines for recorder- and responder-mode
  bring-up. The responder bus uses one shared detector state machine and
  reconfigures it between spacing-run break detection and marking-idle
  detection.
- `sdi12-adapter-embassy-rp` includes opt-in Pico-family firmware examples:
  `rp_pico_waveform` behind `firmware-rp2040-waveform` for pre-sensor
  oscilloscope validation, `rp_pico_recorder` behind
  `firmware-rp2040-recorder` for the shared async recorder smoke workload, and
  `rp_pico_sensor` behind `firmware-rp2040-sensor` for the demo sensor
  responder workload. The same example names provide the same roles behind
  `firmware-rp235x-*` features for Pico 2 / 2 W. They initialize Embassy RP,
  bind PIO0 IRQ0, map GP16 into PIO state machines, and log over RTT.
- The Pico-family recorder and sensor examples also have an opt-in
  `firmware-usb-supervision` feature. With it enabled, the firmware starts an
  Embassy USB CDC serial device, waits for a host serial connection, and mirrors
  recorder smoke-step events or sensor serve outcomes to the laptop without
  changing the SDI-12 PIO bus.
- The RP and STM32 family crates compile on their stock embedded target triples
  when the rustup compiler is selected explicitly.
- The STM32 NUCLEO-H7S3L8 preflight recorder and demo-sensor examples build for
  `thumbv7em-none-eabihf`. They check Embassy STM32 initialization, USART frame
  configuration, typed HIL cases, and command-sequence logging, but they do not
  yet implement the real SDI-12 bus binding.
- The STM32 NUCLEO-H7S3L8 GPIO recorder and demo-sensor examples also build for
  `thumbv7em-none-eabihf`. They bind PA9 through a generic Embassy STM32 GPIO
  bitbang bus, use active-high spacing plus input release, and run the shared
  recorder smoke workload or `BringupDemoSensor` responder loop. They still
  need scope/logic-analyzer validation before any compliance claim.
- The ESP32-S3-WROOM-1 preflight recorder and demo-sensor examples build for
  `xtensa-esp32s3-none-elf`. They check `esp-hal` initialization, UART/RMT SDI-12
  configuration helpers, typed HIL cases, and command-sequence logging.
- The ESP32-S3-WROOM-1 GPIO recorder and demo-sensor examples also build for
  `xtensa-esp32s3-none-elf`. They bind GPIO4 through a generic `esp-hal` GPIO
  bitbang bus, use active-high spacing plus input release, and run the shared
  recorder smoke workload or `BringupDemoSensor` responder loop. They still
  need scope/logic-analyzer validation before any compliance claim.
- The RP, STM32, and ESP family bring-up examples run on the host and exercise
  profile mapping plus recorder/demo-sensor command sequence generation.

## Flashable Firmware Status

The RP, STM32, and ESP family crates now have first flashable recorder/sensor
bring-up binaries. They are bench bring-up firmware, not validated hardware
adapters until timing and electrical evidence is captured.

The RP examples select PIO0, GP16, SM0 for TX, SM1 for RX, SM2 for line
control, and IRQ0 for timed line-control completion or detector notification.
The sensor examples also use SM3 as a shared compact run-detector state
machine.

Build the waveform diagnostic first:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv6m-none-eabi --example rp_pico_waveform \
  --no-default-features --features firmware-rp2040-waveform
```

Build the recorder smoke firmware with:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv6m-none-eabi --example rp_pico_recorder \
  --no-default-features --features firmware-rp2040-recorder
```

Build a USB CDC supervised recorder or sensor with:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv6m-none-eabi --example rp_pico_recorder \
  --no-default-features \
  --features firmware-rp2040-recorder,firmware-usb-supervision
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv6m-none-eabi --example rp_pico_sensor \
  --no-default-features \
  --features firmware-rp2040-sensor,firmware-usb-supervision
```

Build the demo sensor firmware with:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv6m-none-eabi --example rp_pico_sensor \
  --no-default-features --features firmware-rp2040-sensor
```

For Pico 2 / 2 W, use the same role-specific commands with the RP235x target
and features:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv8m.main-none-eabihf --example rp_pico_waveform \
  --no-default-features --features firmware-rp235x-waveform
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv8m.main-none-eabihf --example rp_pico_recorder \
  --no-default-features --features firmware-rp235x-recorder
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-rp \
  --target thumbv8m.main-none-eabihf --example rp_pico_sensor \
  --no-default-features --features firmware-rp235x-sensor
```

For USB CDC supervision on Pico 2 / 2 W, use the RP235x recorder or sensor
commands with `firmware-usb-supervision`, for example
`--features firmware-rp235x-sensor,firmware-usb-supervision`.

Before plugging in a board and expecting an SDI-12 exchange, confirm or adjust
the selected pin and interface circuit, then flash this example with your chosen
`probe-rs` runner. The firmware logs over RTT through `defmt-rtt`. If
`firmware-usb-supervision` is enabled, open the board's USB CDC serial port
after flashing; the recorder smoke run or sensor loop starts only after the host
enables the CDC interface so the first exchange is captured.

Typical first waveform flash command:

```sh
probe-rs run --chip RP2040 \
  target/thumbv6m-none-eabi/debug/examples/rp_pico_waveform
```

Typical first recorder smoke flash command:

```sh
probe-rs run --chip RP2040 \
  target/thumbv6m-none-eabi/debug/examples/rp_pico_recorder
```

Typical first demo sensor flash command:

```sh
probe-rs run --chip RP2040 \
  target/thumbv6m-none-eabi/debug/examples/rp_pico_sensor
```

Use `--chip RP2350` and the `thumbv8m.main-none-eabihf` artifact paths for Pico
2 / 2 W, adjusting the probe chip name if your `probe-rs` installation uses a
more specific RP235x variant.

Build the STM32 NUCLEO-H7S3L8 preflight binaries with:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-stm32 \
  --target thumbv7em-none-eabihf \
  --example stm32_nucleo_recorder_preflight \
  --no-default-features --features firmware-h7s3l8-recorder-preflight
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-stm32 \
  --target thumbv7em-none-eabihf \
  --example stm32_nucleo_sensor_preflight \
  --no-default-features --features firmware-h7s3l8-sensor-preflight
```

Build the STM32 NUCLEO-H7S3L8 GPIO bitbang recorder and demo-sensor binaries
with:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-stm32 \
  --target thumbv7em-none-eabihf \
  --example stm32_nucleo_recorder_gpio \
  --no-default-features --features firmware-h7s3l8-recorder-gpio
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo build -p sdi12-adapter-embassy-stm32 \
  --target thumbv7em-none-eabihf \
  --example stm32_nucleo_sensor_gpio \
  --no-default-features --features firmware-h7s3l8-sensor-gpio
```

Build the ESP32-S3-WROOM-1 preflight binaries with:

```sh
. ~/export-esp.sh
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release \
  -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf \
  --example esp32s3_recorder_preflight \
  --no-default-features --features firmware-esp32s3-recorder-preflight
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release \
  -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf \
  --example esp32s3_sensor_preflight \
  --no-default-features --features firmware-esp32s3-sensor-preflight
```

Build the ESP32-S3-WROOM-1 GPIO bitbang recorder and demo-sensor binaries with:

```sh
. ~/export-esp.sh
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release \
  -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf \
  --example esp32s3_recorder_gpio \
  --no-default-features --features firmware-esp32s3-recorder-gpio
RUSTC=$(rustup which --toolchain esp rustc) RUSTC_WRAPPER= \
  rustup run esp cargo build -Z build-std=core --release \
  -p sdi12-adapter-esp --target xtensa-esp32s3-none-elf \
  --example esp32s3_sensor_gpio \
  --no-default-features --features firmware-esp32s3-sensor-gpio
```

For the remaining modes, extend the board binaries for the selected targets
that:

- Initializes the board HAL and clock tree.
- Selects the SDI-12 data pin and the external interface circuit revision.
- Binds RP PIO, STM32 USART/timer/GPIO, or ESP GPIO/UART/RMT resources to an
  adapter implementing the required `sdi12-bus` traits.
- Prints the recorder smoke command sequence and/or demo-sensor command
  sequence before the run. Prefer the adapter profile's `recorder_hil_case` or
  `demo_sensor_hil_case` helper so the printed sequence is the same sequence
  checked by the evidence record.
- Logs smoke-step events and the shared evidence report over a debug channel.
- Leaves enough timing markers in the log to correlate serial output with
  oscilloscope or logic-analyzer captures.

For RP sensor/responder mode, `rp_pico_sensor` binds the compact full-responder
allocation through `AsyncRpPioResponderBus` and runs `BringupDemoSensor` against
an RP recorder board first. Its detector returns the configured recognition
threshold as the protocol event duration until richer hardware timestamping is
added, so scope captures remain the authority for actual margins and should be
used for detected break/idle `TimingEvidence` fields.

For STM32 owned-board mode, `stm32_nucleo_recorder_gpio` and
`stm32_nucleo_sensor_gpio` are the first flashable pair. They use PA9 by
default and rely on Embassy time blocking delays, so the first bench pass should
measure bit-period jitter and line-release behavior before deciding whether to
keep GPIO bitbang or move byte transport to USART.

For ESP32-S3 owned-board mode, `esp32s3_recorder_gpio` and
`esp32s3_sensor_gpio` are the first flashable pair. They use GPIO4 by default,
`esp_hal::Delay` for blocking timing, active-high spacing, and `Flex` input
release. The first bench pass should measure bit-period jitter, responder
break/idle detection, first-byte latency, and line-release behavior before
deciding whether to keep GPIO bitbang or move byte transport and edge timing to
UART/RMT.

## First Board To Flash

Start with Raspberry Pi Pico-family recorder mode using RP PIO.

Use this first because the PIO programs already encode the strictest timing
building blocks and can be measured directly. Start the board binary from:

- `PioProgramAllocation::recorder_smoke` for the first PIO memory allocation.
- `PioTimingPlan::new(system_clock_hz)` for the initial clock divider and loop
  counts.

- `line_control_program` for break generation followed by active marking.
- `tx_serial_program` for transmitted 7E1 ASCII and 8N1 binary bytes.
- `rx_serial_with_stop_program` for response bytes and stop-bit classification.

The first board binary should be `rp_pico_waveform` with no real sensor
attached. Use it to measure break, mark, 7E1 ASCII, 8N1 binary, and release
behavior through the interface circuit. After that, run `rp_pico_recorder` with
`RecorderSmokeOptions::full` against `rp_pico_sensor` on a second owned
Pico-family board. Use Campbell/logger or field-sensor tests only after the
owned board-to-board path is stable and measured.

## Required Bench Inputs

Do not connect a board directly to a field SDI-12 bus.

Before flashing the first hardware binary, choose and write down:

- Board family and exact board variant.
- Data pin.
- Interface circuit revision.
- Known-good sensor or recorder model.
- 12 V supply and current limit.
- Debug/logging transport.
- Oscilloscope or logic-analyzer channel mapping.
- Grounding or isolation arrangement.

## First Evidence Record

The first successful owned-board recorder bench run should produce a
`BringupEvidence`
record checked through `RecorderHilCase::check_evidence` or
`RecorderHilCase::check_for_recorder_options` and should include:

- Git commit and firmware binary name.
- Target triple, HAL/runtime, pinout, wiring, and interface circuit.
- Exact command sequence printed by the firmware.
- Parsed output from the owned demo-sensor board.
- Recorder smoke summary.
- Break timing, mark-before-command timing, ASCII bit period, and recorder
  release timing.
- Data-line marking/spacing voltage, transmitter source/release resistance,
  slew rate, and loaded bus power.
- Scope-capture path or capture identifier.
- Limitations and next action.

High-volume binary validation additionally requires captured 8N1 binary bit
period evidence.

The Section 7 +/-0.40 ms timing tolerance applies to protocol intervals, not the
1200-baud bit-period gate. Capture bit periods directly and check them against
the tighter evidence band.

## Toolchain Note

On this machine, `cargo` may resolve to Homebrew `rustc` before rustup
`rustc`. The embedded target checks should use the explicit rustup compiler:

```sh
RUSTC=$(rustup which --toolchain stable rustc) RUSTC_WRAPPER= \
  rustup run stable cargo check -p sdi12-adapter-embassy-rp \
  --target thumbv6m-none-eabi --no-default-features --features evidence,embassy-rp2040
```
