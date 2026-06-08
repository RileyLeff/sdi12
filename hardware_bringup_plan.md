# Hardware Bring-Up Plan

## Goal

Move from the current pre-hardware state to measured, real SDI-12 data exchange
on representative hardware:

- Raspberry Pi Pico family as recorder and sensor.
- ESP32-S3-WROOM-1 as recorder and sensor.
- STM32 NUCLEO-H7S3L8 as recorder and sensor.

The goal is not a paper claim of electrical certification. The goal is a
repeatable, documented hardware bring-up path that proves the adapter code can
exchange real SDI-12 traffic over a measured interface circuit, records what was
measured, and leaves each adapter's remaining limitations honest.

Do not implement the CLI or GUI in this pass.

## Starting Point

Already done:

- Core protocol implementation, recorder, sensor/responder, and simulator are
  heavily tested.
- `sdi12-sim` integration tests exercise real recorder and sensor state
  machines.
- `sdi12-bringup` provides reusable blocking and async recorder smoke sequences
  and a demo sensor profile for board firmware.
- Generic semantic GPIO bus exists and is fake-time tested.
- RP, STM32, and ESP adapter crates exist as opt-in bring-up crates.
- Board notes and platform validation docs exist.

Still unproven until hardware is attached:

- Real electrical line release.
- 1200-baud bit timing under the chosen peripheral and runtime.
- Break generation and break/idle detection.
- First-byte response latency for sensor mode.
- Frame-mode switching between 7E1 ASCII and 8N1 binary on real peripherals.
- External interface circuit voltage, resistance, slew-rate, protection, and
  12 V bus-power behavior.

Relevant docs:

- `docs/hardware.md`
- `docs/platform_validation.md`
- `docs/adapter_capabilities.md`
- `examples/hardware/`

## Hardware Needed

Minimum useful bench:

- One Raspberry Pi Pico-family board.
- One ESP32-S3-WROOM-1 development board.
- One STM32 NUCLEO-H7S3L8.
- Known-good SDI-12 sensor.
- Preferably one known-good SDI-12 recorder/logger or USB SDI-12 adapter. This
  avoids proving sensor mode only against our own recorder.
- External SDI-12 interface circuit for each board under test.
- 12 V sensor supply with current limiting.
- Common-ground wiring or isolation design matching the circuit.
- Oscilloscope or logic analyzer capable of resolving 1200-baud timing and
  break/mark intervals.
- DMM for source/release resistance and power checks.
- Debug probes/flashing tools for RP, STM32, and ESP.

Do not connect MCU GPIO directly to a field SDI-12 bus. Validate the interface
circuit first.

## Bring-Up Order

Bring up one golden hardware path end-to-end before trying all boards. The
recommended first target is RP PIO because it is the best fit for strict
bit-level timing.

Order:

1. RP Pico-family recorder against a known-good sensor.
2. RP Pico-family sensor against a known-good recorder or USB SDI-12 adapter.
3. RP recorder against RP sensor on the bench.
4. STM32 recorder, then STM32 sensor.
5. ESP32-S3 recorder, then ESP32-S3 sensor.
6. Cross-board matrix: RP, STM32, and ESP in recorder/sensor combinations.

If the known-good recorder is not available, board-to-board sensor validation is
still useful, but the result should be marked self-interoperability rather than
external interoperability.

## Phase 0: Bench And Firmware Skeleton

Tasks:

- Choose exact data pin, peripheral, and interface circuit for each board.
- Create board-specific firmware binaries or examples, keeping application
  logic separate from board wrappers.
- Add a shared hardware smoke sequence that can run on each recorder target:
  `?!`, `a!`, `aI!`, `aM!`, wait/service request as needed, `aD0!`, CRC
  measurement, continuous read, metadata if supported, high-volume ASCII/binary
  if supported by the sensor. Use `sdi12-bringup::run_recorder_smoke` for
  blocking firmware and `sdi12-bringup::run_async_recorder_smoke` for
  Embassy-style async firmware.
- Add a shared sensor demo profile mirroring a simulator fixture: identify,
  acknowledge, measurement, CRC measurement, continuous read, metadata, and
  high-volume responses where the adapter can support them. Use
  `sdi12-bringup::BringupDemoSensor` as the default demo profile.
- Add `ignored` or feature-gated hardware-in-the-loop test entry points, but do
  not make them part of default CI yet.
- Record each real bench run with `sdi12-bringup::evidence` so the board
  profile, command suite, scope captures, timing measurements, electrical
  measurements, limitations, and next action are checked against one typed
  evidence shape.

Completion check:

- Board firmware builds locally for the selected target.
- Firmware prints enough serial/log output to correlate commands with scope
  captures.
- Exact pinout and circuit revision are recorded before connecting a sensor.
- Ignored HIL templates compile, and any real hardware run can produce a
  `BringupEvidence` record with no missing required fields and no electrical or
  timing limit failures.

## Phase 1: Electrical Interface Safety

Run before any real sensor/logger is connected.

Tasks:

- Power the interface circuit with dummy load or safe test wiring.
- Verify marking and spacing polarity match SDI-12 negative logic.
- Verify transmitter-on source resistance.
- Verify transmitter-off or released resistance.
- Verify data-line slew rate.
- Verify idle voltage and 12 V bus power at the connector.
- Verify release really hands the line back to the bus.

Completion check:

- Measurements satisfy the limits in `docs/hardware.md`, or deviations are
  documented before proceeding.
- Scope capture shows controlled drive and release.
- No direct MCU pin exposure to field bus voltage.

## Phase 2: Waveform-Only Adapter Bring-Up

Purpose: prove the low-level adapter can drive and sample the bus before the
full recorder/sensor stack is involved.

Recorder-side tasks:

- Generate break and mark-after-break.
- Transmit representative 7E1 ASCII bytes, including address, `!`, CR, and LF.
- Switch to 8N1 and transmit representative high-volume binary bytes.
- Release line after transmission and measure turnaround.

Sensor-side tasks:

- Detect break duration.
- Detect required marking idle before command start.
- Sample 7E1 command bytes and report parity/framing errors.
- Release after response.

Completion check:

- Break duration, bit period, stop bit, parity behavior, and release timing are
  captured.
- Any timing tolerance or project margin is tied back to `sdi12-bus` constants
  or the SDI-12 spec.
- Failures produce adapter tests or simulator regressions where possible.

## Phase 3: Recorder Mode Against Known-Good Sensor

Purpose: first real SDI-12 data exchange.

Tasks:

- Run `?!` address query.
- Run `a!` acknowledge active.
- Run `aI!` identification and parse all fields.
- Run immediate and delayed `aM!` measurement flows.
- Run `aD0!` data collection, including no-break `D0` where applicable.
- Run CRC measurement and validate CRC retry behavior if a fault can be safely
  induced.
- Run continuous, metadata, high-volume ASCII, and high-volume binary flows only
  if the known-good sensor supports them.

Completion check:

- Recorder obtains real parsed data from the known-good sensor.
- Captures show compliant break, release, response timing, and no line
  contention.
- Any unsupported sensor feature is recorded as sensor limitation, not adapter
  failure.

## Phase 4: Sensor Mode Against Known-Good Recorder

Purpose: prove responder timing and bus listening behavior.

Tasks:

- Respond to `a!`, `aI!`, and `?!`.
- Start immediate and delayed measurement flows.
- Emit one-shot service request only when required.
- Preserve no-break `D0` behavior after service request or immediate
  measurement.
- Validate concurrent measurement behavior and same-address abort behavior.
- Validate CRC responses.
- Validate metadata and high-volume responses where implemented.

Completion check:

- Known-good recorder accepts the board as a sensor.
- First-byte latency, response mark, inter-character gap, and release are
  measured.
- Break/idle detection remains reliable under representative firmware load.

## Phase 5: Board-To-Board Interoperability

Purpose: prove our recorder and sensor implementations interoperate on real
hardware without hiding behind a commercial device.

Matrix:

- RP recorder to RP sensor.
- RP recorder to STM32 sensor.
- RP recorder to ESP sensor.
- STM32 recorder to RP sensor.
- ESP recorder to RP sensor.
- Add remaining pairs after at least one recorder and one sensor per family are
  stable.

Tasks:

- Run the same command suite as Phase 3 and Phase 4.
- Add a multi-drop test with two sensors at different addresses.
- Add duplicate-address contention test only on a safe bench harness.
- Compare real traces with simulator `TraceProjection` expectations where the
  abstraction lines up.

Completion check:

- At least one cross-family recorder/sensor pair passes the core command suite.
- Any family-specific limitations are recorded in `docs/platform_validation.md`
  and `SPEC_COMPLIANCE.md`.

## Phase 6: Robustness And Edge Cases

Tasks:

- Vary cable length and bus loading within the bench setup.
- Exercise retry paths: no response, CRC corruption if injectible, framing or
  parity error if the adapter can surface it, and bus contention.
- Stress responder mode with background tasks or interrupt load.
- Repeat high-volume binary frame switching.
- Confirm the adapter returns useful errors rather than hangs.

Completion check:

- Hardware failures map to existing error taxonomy or motivate explicit new
  errors.
- Regression tests are added in simulator/fake-time layers for every software
  bug discovered on the bench.

## Board-Specific Implementation Strategy

### RP Pico Family

Primary approach:

- Implement real PIO-backed adapter in `sdi12-adapter-embassy-rp`.
- Use PIO for break generation, 7E1 ASCII timing, 8N1 binary timing, and
  break/idle detection where practical.
- Prefer DMA/FIFO paths only after the simple measured path works.

First milestone:

- Recorder-only PIO TX/RX against known-good sensor.

Second milestone:

- Sensor responder with measured break/idle detection and first-byte latency.

### STM32 NUCLEO-H7S3L8

Primary approach:

- Implement recorder mode first using Embassy STM32 USART plus GPIO/timer line
  control.
- Prefer true USART 7E1/8N1 if the selected USART supports it cleanly.
- Use packed 7E1-over-8N1 only if it is more reliable on the chosen peripheral.
- Use timer/EXTI capture for responder break/idle detection.

First milestone:

- Recorder mode with measured break, release, and frame switching.

Second milestone:

- Sensor mode after EXTI/timer latency is measured.

### ESP32-S3-WROOM-1

Primary approach:

- Evaluate UART for byte transport and RMT/GPIO for break/release timing.
- Use RMT where it gives a more deterministic waveform or edge capture than
  interrupt-driven GPIO.
- Keep recorder mode first; responder mode waits for break/idle and latency
  captures.

First milestone:

- Recorder mode using UART or packed UART plus measured RMT/GPIO break and
  release.

Second milestone:

- Sensor mode under representative interrupt and runtime load.

## Evidence To Record

For each passing milestone, record:

- Git commit under test.
- Board, chip, firmware binary, target triple, HAL/runtime versions.
- Interface circuit schematic or revision.
- Pinout and wiring.
- Sensor/logger make and model.
- Command sequence.
- Parsed application output.
- Scope or logic-analyzer captures for break, mark, byte timing, response
  latency, release, and frame switching.
- Electrical measurements: voltage levels, source resistance, release
  resistance, slew rate, and 12 V supply under load.
- Known limitations and next action.

Recommended location:

- Keep concise summaries in `docs/platform_validation.md`.
- Put larger captures outside the repo or in a clearly named artifact folder
  unless they are small text/CSV fixtures worth versioning.

## Definition Of Done

The hardware bring-up pass is done when:

- At least one board family has validated recorder and sensor mode against an
  external known-good counterpart.
- Each requested board family has at least recorder-mode validation or an
  explicit hardware-blocked note with exact next action.
- Board-to-board interop passes for at least one cross-family pair.
- All implemented hardware adapters have updated capability docs and validation
  evidence.
- Any software bugs found during bring-up have simulator, fake-time, or unit
  regressions.
- `cargo check --workspace --no-default-features`,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, and
  `cargo test --workspace --all-features` pass after the hardware work.

## Stop Conditions

Stop and reassess before connecting more hardware if:

- Data-line voltage or resistance is outside the SDI-12 electrical limits.
- Release does not actually release the bus.
- Scope captures show uncontrolled contention.
- Bit timing cannot be made stable with the selected approach.
- Sensor mode cannot meet first-byte latency under realistic load.

When a stop condition is hardware-specific, document it and continue unrelated
software or other-board work only if it is safe to do so.
