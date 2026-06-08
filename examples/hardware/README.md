# Hardware Example Notes

These notes are bring-up guides for real boards. They are intentionally separate
from the simulator and host examples because they require an SDI-12 interface
circuit, target toolchain, and timing measurements.

The board examples use the same core recorder/sensor application shape:

- Put protocol logic in a shared `no_std` library.
- Use `sdi12-sim` or fake buses on the host while developing.
- Use `sdi12-bringup::run_recorder_smoke` or
  `sdi12-bringup::run_async_recorder_smoke` for a common recorder command
  sequence once a hardware bus exists.
- Use `sdi12-bringup::RecorderSmokeLog` or a custom
  `RecorderSmokeObserver` to capture smoke-step events for serial output and
  scope-capture correlation.
- Use `sdi12-bringup::RECORDER_SMOKE_STEP_ORDER` with
  `RecorderSmokeOptions::step_enabled` when firmware wants to print the exact
  smoke checklist before a run.
- Use `RecorderSmokeOptions::write_command_sequence` or
  `RecorderHilCase::write_command_sequence` for the command-sequence text that
  recorder evidence checks expect.
- Use `sdi12-bringup::evidence::RecorderHilCase` and `SensorHilCase` when a
  board binary wants one reusable HIL wrapper around the smoke sequence or
  responder runtime.
- Use `SensorHilCase::write_demo_command_sequence` and
  `SensorHilCase::check_demo_sensor_evidence` when the board is running
  `BringupDemoSensor`, so sensor evidence records the same full command suite
  the counterpart recorder should send.
- Enable the family adapter crate's `evidence` feature when the board profile
  should populate `sdi12-bringup::evidence::HardwareProfile` directly,
  including exact backend details such as the PIO block, UART, timer, or RMT
  channel selected by the board wrapper.
- Use the family profile's `recorder_hil_case` or `demo_sensor_hil_case` helper
  to bind that profile to the shared recorder smoke workload or demo-sensor
  evidence check. The helpers keep command-sequence generation and missing
  evidence checks consistent across RP, STM32, and ESP board wrappers.
- Use `sdi12-bringup::BringupDemoSensor` as the first responder firmware
  profile unless a board-specific sensor behavior is being tested.
- Prefer an out-of-band Embassy USB CDC supervision channel for Embassy-based
  bench firmware when the target exposes USB cleanly. It should carry logs,
  checklist status, and optional operator control only; SDI-12 traffic still
  belongs on the measured SDI-12 line adapter.
- Select one hardware adapter crate in the board binary.
- Wire the board's GPIO, UART, PIO, RMT, or timer resources into the adapter.
- Validate line timing and electrical behavior before claiming compliance.

Current board guides:

- `pre_hardware_readiness.md`: what is host-verified today, which firmware is
  flashable, and the first bench evidence record to produce.
- `first_bench_runbook.md`: the operator checklist for the first measured RP
  owned-board recorder/sensor exchange and evidence record.
- `rp-pico-family.md`: Raspberry Pi Pico, Pico W, Pico 2, and Pico 2 W.
- `stm32-nucleo-h7s3l8.md`: STM32 NUCLEO-H7S3L8.
- `esp32-s3-wroom-1.md`: ESP32-S3-WROOM-1 boards.
