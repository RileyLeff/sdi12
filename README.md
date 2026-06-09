# SDI-12 Rust Workspace

Hardware-agnostic Rust implementation of SDI-12 protocol building blocks for
both recorders/loggers and sensor/responder devices.

The workspace is `no_std` by default and keeps protocol logic separate from the
physical bus. The downstream CLI and GUI are intentionally out of scope here.

The workspace uses Rust 1.85 as its MSRV and is licensed under either MIT or
Apache-2.0, at your option.

## Crates

- `sdi12-core`: command/response grammar, CRCs, metadata, ASCII values,
  high-volume binary packets, and wire-format limits.
- `sdi12-bus`: bus capability traits, frame modes, timing constants, and fake
  transports for deterministic tests.
- `sdi12-recorder`: recorder/logger workflows over a `sdi12-bus` transport.
- `sdi12-sensor`: responder framework for building SDI-12 sensor devices.
- `sdi12-bringup`: reusable hardware smoke sequence, HIL evidence helpers, and
  demo sensor profile for board bring-up firmware.
- `sdi12-adapter-bitbang`: generic `embedded-hal` GPIO/delay transmit adapter
  for recorder breaks and bit-banged writes, with optional `std` delay support
  for host-side experiments.
- `sdi12-adapter-embedded-io`: byte-stream adapter over `embedded-io` traits
  for transports that do not expose SDI-12 line control.
- `sdi12-adapter-embassy-rp`: RP2040/RP2350 Embassy RP PIO bring-up boundary
  with compile-checked Pico-family profiles, PIO serial and line-control
  building blocks, and validation steps.
- `sdi12-adapter-embassy-stm32`: Embassy STM32 UART/GPIO/timer bring-up
  boundary with an STM32H7 Nucleo profile and validation steps.
- `sdi12-adapter-esp`: ESP32-family GPIO/UART/RMT bring-up boundary with an
  ESP32-S3 profile, target-built GPIO firmware examples, and validation steps.
- `sdi12-adapter-gpio`: generic semantic GPIO bus over line-control and timer
  backends, with fake-time coverage for break, idle, release, 7E1, and 8N1
  behavior.
- `sdi12-adapter-linux-gpio`: best-effort Linux GPIO bit-banged adapter for
  SBC recorder experiments and hardware validation work, built on the generic
  GPIO bus.
- `sdi12-adapter-packed-uart`: adapter wrapper for carrying SDI-12 7E1 ASCII
  over raw 8N1 UART byte transports.
- `sdi12-adapter-rppal`: Raspberry Pi GPIO adapter over `rppal`, reusing the
  shared generic GPIO bus.
- `sdi12-adapter-serialport`: `std` host serial adapter for Linux, desktop, and
  SBC recorder use through serial/USB SDI-12 interfaces.
- `sdi12`: facade crate re-exporting protocol and bus APIs, with recorder and
  sensor APIs behind opt-in features.

## Feature Shape

Defaults are intentionally empty. Common facade features:

- `std`: host conveniences and lower-crate `std` support.
- `recorder`: re-export recorder/logger APIs.
- `sensor`: re-export sensor/responder APIs.
- `bringup`: re-export hardware bring-up smoke flows and demo sensor profile.
- `async`: forward async bus traits, `AsyncRecorder`, and async responder
  runtime methods when combined with `recorder` or `sensor`.
- `serde`, `defmt`: forward optional ecosystem integrations.
- `bitbang`, `embedded-io`, `gpio`, `gpio-embedded-hal`, `linux-gpio`,
  `packed-uart`, `rppal`, `serialport`: opt-in generic, host, and SBC adapter
  re-exports.
- `embassy-rp-pio`, `embassy-stm32-uart`, `embassy-stm32-h7s3l8`, `esp-gpio`,
  `esp-uart`, `esp-rmt`, `esp32s3`: opt-in hardware-family bring-up crates and
  target checks. These do not pull chip HALs into default builds.

Chip-specific HAL dependencies and validated peripheral implementations should
land behind opt-in features rather than default dependencies.

## Recorder Scheduling

`sdi12-recorder` exposes `MeasurementSession` for measurement workflows that
need to reason about SDI-12 lockout and concurrent scheduling. A normal `M`,
`MC`, or `V` session with nonzero `ttt` reports a service-request wait that
requires recorder lockout until either the service request arrives or the full
processing interval elapses. Concurrent and high-volume sessions report a
processing-time wait that allows other-sensor traffic.

The convenience `collect_ascii` path uses the same session state internally.
Applications with their own schedulers can call `start_measurement_session`,
inspect readiness/lockout state, call `wait_for_measurement_ready`, and then
collect ASCII or high-volume binary data from the ready session.
`MeasurementScheduler` provides a small no-std state helper for overlapping
concurrent/high-volume measurements, tracking non-concurrent recorder lockout,
recording service requests, and finding processing-time deadlines without
forcing an application-level scheduling policy.

Recorder transactions use a clock-backed Appendix B retry loop: retries wait at
least the SDI-12 minimum after a command, stay inside the 87 ms no-break retry
window, keep retrying across the sensor wake window, and repeat the outer
sequence with a fresh break when needed.

The opt-in `async` feature provides `AsyncRecorder` with the same recorder
workflow surface over `AsyncBus` and `AsyncMonotonicClock`. The sensor crate
also exposes async bus-driving methods such as `serve_one_async` while keeping
the application `SensorHandler` contract synchronous for now.

## Validation

Current baseline:

```sh
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo check --workspace --no-default-features
```

`sdi12-core` also includes `proptest` integration tests for CRC roundtrips,
7E1 packing, command writer/parser roundtrips, and parser no-panic coverage.
Recorder and sensor crates include `trybuild` tests that prove under-capable
bus types cannot call the high-level recorder/responder APIs.

See `SPEC_COMPLIANCE.md` for the living spec-parity matrix and
`implementation_plan.md` for the remaining implementation plan. See
`docs/adapter_capabilities.md` for byte-stream versus full-bus adapter
boundaries, `docs/hardware.md` for electrical-interface assumptions and hardware
validation checklists, and `docs/sensor_handler_contract.md` for obligations
owned by sensor application code. See `docs/platform_validation.md` for hardware
checkpoints for Linux, Raspberry Pi, Embassy, and ESP adapters.
See `examples/hardware/` for board bring-up notes.

`sdi12-bringup` provides blocking and `async` recorder smoke runners plus typed
`HardwareProfile`, `RecorderHilCase`, `TimingEvidence`, `ElectricalEvidence`,
and `BringupEvidence` records so real bench runs can share one smoke sequence
and one checklist across RP, STM32, ESP, Linux, and host-serial adapters.

## Examples

```sh
cargo run -p sdi12 --example fake_recorder --features std,recorder
cargo run -p sdi12 --example fake_sensor --features std,sensor
cargo run -p sdi12 --example fake_async_recorder --features std,recorder,async
cargo run -p sdi12 --example fake_async_sensor --features std,sensor,async
cargo run -p sdi12-bringup --example fake_smoke --features std
cargo run -p sdi12-adapter-linux-gpio --example gpiocdev_recorder -- /dev/gpiochip0 4 0
cargo run -p sdi12-adapter-rppal --example recorder -- 4 0
```
