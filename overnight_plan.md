# Overnight Plan

## Goal

Finish the current integration-test implementation goal, then move into the
next hardware-adapter planning and scaffolding pass without losing the generic,
hardware-agnostic design.

Do not implement the CLI or GUI in this pass.

## Step 1: Finish The Integration Test Goal

Source of truth:

- `docs/integration-test-spec.md`

Complete the full integration-style test plan described there. This means:

- Implement the remaining simulator-backed recorder/sensor integration tests.
- Keep the tests grounded in `spec.pdf`, `SPEC_COMPLIANCE.md`, and
  `docs/integration-test-coverage.md`.
- Exercise real recorder and sensor state machines through `sdi12-sim`, not
  scripted response shortcuts.
- Preserve deterministic trace/golden behavior where useful.
- Propagate any fixes discovered by the integration suite into the relevant
  crates.
- Keep `cargo test --workspace --all-features`,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`, and
  relevant no-default-feature checks passing.
- Commit coherent chunks.

Completion check:

- `docs/integration-test-coverage.md` has no remaining unhandled core-logical
  requirements that can reasonably be proven in simulation.
- Any requirement that cannot be proven in simulation is explicitly mapped to a
  hardware/platform validation row.

## Step 2: Tighten The Adapter Capability Model

Make the adapter story impossible to misunderstand:

- Full SDI-12 behavior requires real break generation, break detection, idle
  detection, precise line release, frame-mode handling, and byte I/O.
- Plain serial or byte-stream adapters are partial transports unless paired with
  additional line-control and timing capabilities.
- Generic adapters should satisfy only the traits they can honestly implement.
- Recorder-capable, responder-capable, byte-stream-only, and hardware-validation
  boundaries should be visible in docs, examples, and type bounds.

Likely work:

- Update or add an adapter capability matrix.
- Add compile-fail or compile-pass tests where useful to prove that partial
  transports cannot be used as full buses.
- Rename examples or docs that could imply an ordinary USB UART is sufficient
  for compliant SDI-12 by itself.

## Step 3: Build The Generic-First Bus Adapter Layer

Prefer semantic SDI-12 line traits over pretending that raw `embedded-hal` GPIO
or UART traits describe the whole bus.

Target abstractions:

- A generic semantic line interface for `drive_low`, `release`, and `sample`.
- A generic timing interface for precise delays, timestamps, and timeout windows.
- Optional wrappers from `embedded-hal` digital pins and delay/timer traits
  where the HAL can provide enough behavior.
- A clear split between bit-level GPIO implementations and byte-level UART
  implementations.

Completion check:

- Generic bitbang/line code can be tested with fake time and fake lines.
- The abstraction still exposes real release, break, and idle semantics.
- It does not require chip-specific HAL dependencies.

## Step 4: Polish Existing Generic And Host Adapters

Review and improve the adapters already in the workspace:

- `sdi12-adapter-bitbang`
- `sdi12-adapter-packed-uart`
- `sdi12-adapter-embedded-io`
- `sdi12-adapter-serialport`
- `sdi12-adapter-linux-gpio`
- `sdi12-adapter-rppal`

Focus:

- Accurate capability claims.
- Stronger fake-time tests where possible.
- Clear feature gates.
- Hardware boundary notes for behavior that cannot be proven locally.
- Recorder and responder support only where the adapter can actually satisfy the
  required traits.

## Step 5: Add Family-Level Adapter Crates

Add opt-in, family-level adapters where generic traits stop being enough.

Planned crates:

- `sdi12-adapter-embassy-rp`
- `sdi12-adapter-embassy-stm32`
- `sdi12-adapter-esp`

Design principle:

- These should be family/peripheral adapters, not bespoke board-only adapters.
- Board-specific code belongs in examples.
- Each adapter should expose the most generic API that the relevant HAL and
  peripheral model can honestly support.

Candidate implementations:

- RP2040/RP2350: PIO-based recorder and responder support.
- STM32: Embassy STM32 USART/GPIO/timer/EXTI combinations as available.
- ESP32 family: `esp-hal` UART plus GPIO/timer, and RMT where it gives better
  waveform generation or detection.

Completion check:

- Crates compile behind opt-in features.
- Examples compile for selected reference targets where feasible.
- Any unproven timing/electrical behavior is documented as a hardware validation
  checkpoint, not silently treated as complete.

## Step 6: Add Reference Board Examples

Examples should be thin wrappers around generic or family-level adapters.

Requested targets:

- Raspberry Pi Pico
- Raspberry Pi Pico W
- Raspberry Pi Pico 2
- Raspberry Pi Pico 2 W
- STM32 NUCLEO-H7S3L8
- ESP32-S3-WROOM-1 board

For each target, provide recorder and sensor examples where the adapter supports
both roles.

Each example should document:

- Feature flags.
- Target triple or build command.
- Pinout.
- Expected SDI-12 interface circuit boundary.
- Recorder versus sensor role.
- Hardware validation steps.

## Step 7: Preserve Full Linux And Desktop Support

Keep full-fat Linux, macOS, and Windows development as first-class where the
transport allows it.

Useful roles:

- Local simulation with `sdi12-sim`.
- Host recorder through a validated SDI-12 serial interface.
- Linux GPIO recorder or responder experiments where timing has been measured.
- Firmware development pattern where application logic is tested locally first,
  then compiled behind board-specific binary wrappers.

Completion check:

- The same recorder/sensor application logic can be used in simulator examples
  and embedded board examples with minimal wrapper changes.
- Host adapters do not claim electrical or real-time guarantees they cannot
  provide.

## Step 8: Validate Feature Gates And Workspace Hygiene

Before calling the overnight goal done:

- Check no-default-feature builds for core crates.
- Check all-feature workspace builds.
- Check target-specific crates only build when their features/crates are enabled.
- Keep chip HALs out of default builds.
- Keep docs synchronized with actual adapter capabilities.
- Commit each coherent milestone.

## Step 9: Run Review Gates Before Hardware Spin

Run review rounds where they have the highest leverage:

- After Step 1, review the completed integration suite against
  `docs/integration-test-spec.md`, `SPEC_COMPLIANCE.md`, and the SDI-12 spec.
- After Step 2 and Step 3, review the adapter capability model for honesty:
  byte-stream-only transports must not appear to be complete SDI-12 buses, and
  full recorder/responder APIs must require real break, idle, release, timing,
  and frame-mode capabilities.
- After Step 5 and Step 6, review family-level adapters and board examples for
  idiomatic embedded Rust, feature-gate hygiene, target isolation, and realistic
  hardware validation boundaries.
- Before real hardware bring-up, run at least one fresh multi-reviewer pass over
  the hardware-facing adapter code, examples, docs, and validation checklist.

Each review pass should look for:

- SDI-12 spec compliance gaps.
- Incorrect physical-layer claims.
- Places where regular serial or generic GPIO is being treated as more capable
  than it really is.
- Rust API ergonomics, trait-bound clarity, and ecosystem fit.
- Missing fake-time, compile-fail, simulator, or target-build coverage.

The desired pre-hardware state is not "hardware compliance proven." It is:

- Core protocol and simulator-backed behavior are fully tested and reviewed.
- Hardware-facing crates compile and expose honest capability boundaries.
- Board examples are ready to flash once the physical interface circuit is
  connected.
- The exact oscilloscope, logic-analyzer, wiring, and command-sequence checks
  needed for hardware validation are written down.

## Hardware Stopping Rule

If a hardware-facing subtask genuinely needs real equipment, stop only that
subtask and write down:

- Required board, sensor or recorder, interface circuit, wiring, and toolchain.
- Exact validation command or measurement procedure.
- What has already been proven by compile tests, fake-time tests, simulator
  tests, or reasoning.
- What remains unknown until hardware is measured.
- The smallest next action once hardware is available.

This stopping rule does not apply to core protocol logic, simulator tests,
feature gates, documentation, or fake-time adapter tests. Those should continue
to completion without waiting for hardware.
