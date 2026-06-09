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

- Two Raspberry Pi Pico-family boards for the first owned recorder/sensor pair.
- One ESP32-S3-WROOM-1 development board, with a second ESP32-family board
  useful once ESP-owned board-to-board tests start.
- One STM32 NUCLEO-H7S3L8, with a second STM32-class board useful once
  STM32-owned board-to-board tests start.
- Optional later-stage known-good SDI-12 sensor, recorder/logger, or USB SDI-12
  adapter for external interoperability after owned board-to-board traffic is
  stable.
- External SDI-12 interface circuit for each board under test.
- 12 V sensor supply with current limiting.
- Common-ground wiring or isolation design matching the circuit.
- Oscilloscope or logic analyzer capable of resolving 1200-baud timing and
  break/mark intervals.
- DMM for source/release resistance and power checks.
- Debug probes/flashing tools for RP, STM32, and ESP.
- Optional host-side debug/control link for one side of the pair, such as USB
  CDC, UART, RTT, or ESP Wi-Fi. This is a supervision channel, not the SDI-12
  bus itself.
- Embassy USB CDC is the preferred supervision path for Embassy-based board
  firmware when the board exposes USB cleanly; it should remain out-of-band from
  the measured SDI-12 bus.

Do not connect MCU GPIO directly to a field SDI-12 bus. Validate the interface
circuit first.

## Bring-Up Order

Bring up one golden owned hardware path end-to-end before trying all boards or
commercial devices. The recommended first target is RP PIO because it is the
best fit for strict bit-level timing and the Pico-family boards are cheap enough
to dedicate one board to recorder mode and one to sensor mode.

Order:

1. RP waveform-only validation through the interface circuit.
2. RP Pico-family recorder firmware against RP Pico-family sensor firmware.
3. RP Pico-family variants: Pico, Pico W, Pico 2, and Pico 2 W as recorder and
   as sensor where the adapter supports the chip family.
4. STM32 owned recorder/sensor pair, then ESP32-S3 owned recorder/sensor pair.
5. Cross-board matrix: RP, STM32, and ESP in recorder/sensor combinations.
6. Optional host supervision: recorder-side USB/UART/RTT command log first,
   then ESP Wi-Fi diagnostics once the local serial/log path is boring.
7. External interoperability: Pico-as-sensor against a Campbell Scientific or
   equivalent datalogger, and Pico-as-recorder against a real SDI-12 sensor such
   as a sap-flow sensor.

Owned board-to-board success proves our stack can exchange real SDI-12 traffic
over measured hardware. External interoperability is a separate later gate and
should not be used to debug the first electrical or timing bring-up.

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
- Keep a simple host supervision path for at least one owned-board firmware:
  the Pico-family recorder and sensor can enable `firmware-usb-supervision` to
  expose Embassy USB CDC smoke/serve-event logs to the laptop without changing
  the SDI-12 physical bus. STM32 Embassy board firmware may use the same USB CDC
  supervision pattern once pins/clocks are selected. UART, RTT, or ESP Wi-Fi
  diagnostics can be added later where they make a specific bench setup easier.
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

## Phase 3: Owned RP Recorder/Sensor Pair

Purpose: first real SDI-12 data exchange on hardware we fully control.

Tasks:

- Flash one Pico-family board as the recorder and one as the demo sensor.
- Run `?!` address query.
- Run `a!` acknowledge active.
- Run `aI!` identification and parse all fields.
- Run immediate and delayed `aM!` measurement flows.
- Run `aD0!` data collection, including no-break `D0` where applicable.
- Run CRC measurement, continuous read, metadata, high-volume ASCII, and
  high-volume binary flows supported by `BringupDemoSensor`.
- Use the Pico recorder and/or sensor optional USB CDC supervision when a
  host-visible smoke/serve log is useful. It waits for the laptop to open the
  CDC interface before starting the recorder command suite or sensor loop.

Completion check:

- Recorder obtains real parsed data from our demo sensor over the measured
  SDI-12 interface circuit.
- Captures show compliant break, release, response timing, and no line
  contention.
- The command sequence and observed responses match the simulator-backed
  `BringupDemoSensor` expectations.

## Phase 4: Owned Family Recorder/Sensor Pairs

Purpose: prove responder timing and bus listening behavior on each owned
hardware family before cross-family and commercial tests.

Tasks:

- Repeat the owned board-to-board command suite for RP variants, STM32, and
  ESP32-S3 using the first flashable GPIO/PIO adapters, then iterate from
  measurements.
- Respond to `a!`, `aI!`, and `?!`.
- Start immediate and delayed measurement flows.
- Emit one-shot service request only when required.
- Preserve no-break `D0` behavior after service request or immediate
  measurement.
- Validate concurrent measurement behavior and same-address abort behavior.
- Validate CRC responses.
- Validate metadata and high-volume responses where implemented.

Completion check:

- Each owned family can run as both recorder and sensor where the adapter
  supports it.
- First-byte latency, response mark, inter-character gap, and release are
  measured.
- Break/idle detection remains reliable under representative firmware load.

## Phase 5: Board-To-Board Interoperability

Purpose: prove our recorder and sensor implementations interoperate across
owned hardware families without hiding behind a commercial device.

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

## Phase 6: External Interoperability

Purpose: try commercial/field devices only after the controlled owned hardware
path is stable.

Tasks:

- Run Pico-as-sensor against a Campbell Scientific datalogger or equivalent
  known-good recorder.
- Run Pico-as-recorder against a real SDI-12 sensor such as a sap-flow sensor.
- Preserve the same scope/log/evidence requirements used for owned board tests.
- Treat failures as interop findings only after line safety, timing, and owned
  board-to-board behavior are already proven.

Completion check:

- At least one external recorder accepts our board sensor.
- At least one external sensor returns parsed data to our board recorder.
- Any device-specific limitations are recorded separately from core adapter
  failures.

## Phase 7: Robustness And Edge Cases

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

- RP recorder firmware exchanging the core command suite with RP demo-sensor
  firmware over the measured interface circuit.

Second milestone:

- Sensor responder with measured break/idle detection and first-byte latency.

### STM32 NUCLEO-H7S3L8

Primary approach:

- Start recorder/sensor owned-board bring-up with the target-built Embassy STM32
  GPIO bitbang examples on PA9, then decide from measured jitter whether to keep
  GPIO bitbang or move byte transport to USART plus GPIO/timer line control.
- Prefer true USART 7E1/8N1 if the selected USART supports it cleanly.
- Compile-check the exact NUCLEO-H7S3L8 Embassy STM32 USART frame configuration
  before writing a board binary, but do not treat that as break/release or
  responder validation.
- Use packed 7E1-over-8N1 only if it is more reliable on the chosen peripheral.
- Use timer/EXTI capture for responder break/idle detection.
- Use Embassy USB CDC as the first-choice host supervision link if it does not
  fight the selected board pins, clocks, or debug workflow.

First milestone:

- Recorder mode with measured break, release, and frame switching.

Second milestone:

- Sensor mode after EXTI/timer latency is measured.

### ESP32-S3-WROOM-1

Primary approach:

- Start recorder/sensor owned-board bring-up with the target-built `esp-hal`
  GPIO bitbang examples on GPIO4, then decide from measured jitter whether to
  keep GPIO bitbang or move byte transport and edge timing to UART/RMT.
- Compile-check the exact ESP32-S3 `esp-hal` GPIO, UART frame configuration,
  and RMT pulse/config types, but do not treat that as measured line release,
  polarity, or responder validation.
- Use RMT where it gives a more deterministic waveform or edge capture than
  interrupt-driven GPIO. RMT can own the timed break/mark waveform; the board
  wrapper still has to release the line through GPIO and the interface circuit.
- Use UART or packed UART for byte transport only after the GPIO baseline
  exposes whether software bitbang timing is acceptable on the selected board.
- Keep recorder mode first, then responder mode once break/idle and latency
  captures are available.

First milestone:

- Recorder mode with measured GPIO break, release, and bit timing.

Second milestone:

- Sensor mode with measured GPIO break/idle detection and first-byte latency
  under representative interrupt and runtime load.

## Evidence To Record

For each passing milestone, record:

- Git commit under test.
- Board, chip, firmware binary, target triple, HAL/runtime versions.
- Interface circuit schematic or revision.
- Pinout and wiring.
- Counterpart board, firmware binary, and role; for later external
  interoperability, sensor/logger make and model.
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

- RP Pico-family owned board-to-board recorder/sensor exchange passes the core
  command suite with measured electrical and timing evidence.
- Each requested board family has at least recorder-mode validation or an
  explicit hardware-blocked note with exact next action.
- Board-to-board interop passes for at least one cross-family pair, or the
  missing side is documented with the exact adapter/firmware work remaining.
- External known-good devices are treated as a later interop gate once owned
  hardware behavior is stable; if attempted during this pass, the result is
  recorded separately from owned-board validation.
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
