# SDI-12 Rust Implementation Plan

## Goal

Build a complete, tested, idiomatic Rust implementation of SDI-12 version 1.4 that supports both sides of the protocol:

- A recorder/logger/controller that talks to SDI-12 sensors.
- A sensor/responder framework for building SDI-12 devices.

The implementation should be hardware agnostic at the core, `no_std` friendly by default, and able to interoperate with modern embedded Rust ecosystems, especially Embassy, without making Embassy mandatory. It should also treat full Linux hosts and SBCs, including Raspberry Pi, as first-class `std` targets for recorder/logger use and as possible sensor/responder targets when adapter and OS timing can be validated.

CLI and GUI products are future downstream applications and are intentionally out of scope for this plan except where they influence crate boundaries.

## Goal Slash Command Language

Suggested goal wording:

```text
Complete implementation_plan.md in this repository. Implement all SDI-12 core protocol logic, bus abstractions, recorder and sensor state machines, tests, documentation, feature gates, and opt-in adapters that can be built or verified without physical hardware. Do not implement the CLI or GUI. If a subtask genuinely requires real hardware validation, treat that as a valid stopping point for that specific adapter or hardware-facing subtask: document the required hardware, exact validation steps, current confidence level, and remaining risk, then continue completing all independent core/library work. Commit work in coherent chunks and keep no-default-feature checks, all-feature tests, and clippy passing.
```

## Design Principles

- Keep protocol logic separate from physical bus implementation.
- Keep `sdi12-core` allocation-free and `no_std` by default.
- Make async support opt-in, not required.
- Support blocking and async high-level protocol workflows today, with polling/nonblocking bus traits as a low-level integration surface until dedicated polling recorder/sensor workflow state machines are implemented.
- Avoid chip-specific dependencies in core crates.
- Treat full Linux hosts and SBCs as first-class `std` platforms through opt-in serial, GPIO, and Raspberry Pi adapters, using the same recorder/sensor abstractions as MCU targets.
- Ship reference adapters so users do not have to reinvent common transports such as RP PIO or packed UART.
- Use the type system to distinguish recorder-capable, responder-capable, break-detecting, frame-switching, and line-release-capable transports.
- Treat the SDI-12 PDF examples as golden protocol vectors.

## Hardware Validation Boundary

Core protocol, parsing, encoding, CRC, recorder scheduling, sensor state machines, feature gating, documentation, fake-time tests, fuzz tests, and generic simulation tests should be completed without waiting for physical hardware.

Hardware-facing adapter work should go as far as implementation, compile checks, fake/simulated tests, and documented examples allow. If real hardware is needed to determine correctness, that is a valid stopping point for that adapter or subtask only. The stopping note must include:

- Required board, sensor, bus adapter, wiring, and toolchain.
- Exact command or procedure needed to validate.
- What has already been verified by compile tests, fake tests, or reasoning.
- Known risks that only hardware can settle.
- A short TODO that can be resumed once hardware is available.

Needing hardware validation should not block unrelated protocol/core work.

## Current State

Implemented crates:

- `sdi12-core`: command/response parsing, CRC, ASCII values, metadata, high-volume binary packet parsing, and parity helpers.
- `sdi12-bus`: hardware-agnostic bus traits, timing constants, fake bus.
- `sdi12-recorder`: recorder workflows, retries, measurement collection, measurement aborts, continuous reads, metadata, high-volume binary reads, and a no-std measurement scheduler helper for lockout/concurrent session state.
- `sdi12-sensor`: responder framework, address handling, optional post-address-change quiet windows, measurement starts, data responses, metadata responses, high-volume binary responses, abort-on-break behavior, and opt-in async handler support through `AsyncSensorHandler`/`AsyncResponder`.
- `sdi12-adapter-bitbang`: opt-in `embedded-hal` GPIO/delay transmit adapter for recorder breaks and bit-banged writes.
- `sdi12-adapter-embedded-io`: opt-in byte-stream adapter over `embedded-io` traits for transports that do not provide SDI-12 line control by themselves.
- `sdi12-adapter-gpio`: opt-in generic semantic GPIO bus over `SemanticLine` and `Timer` backends, with fake-time tests for release, break/idle detection, 7E1/8N1 frame timing, parity, and framing behavior.
- `sdi12-adapter-linux-gpio`: opt-in best-effort Linux GPIO adapter with Linux `gpiocdev` backend over the generic GPIO bus for hardware validation.
- `sdi12-adapter-packed-uart`: opt-in adapter wrapper that packs 7E1 ASCII traffic into raw 8N1 bytes and passes binary traffic through.
- `sdi12-adapter-rppal`: opt-in Raspberry Pi GPIO adapter over `rppal`, reusing the shared generic GPIO bus.
- `sdi12-adapter-serialport`: opt-in `std` host serial adapter for 1200-baud 7E1/8N1 frame switching, byte I/O, and serial break control.
- `sdi12-adapter-embassy-rp`: opt-in RP2040/RP2350 Embassy RP PIO bring-up crate with compile-checked Pico-family profiles and validation steps.
- `sdi12-adapter-embassy-stm32`: opt-in Embassy STM32 UART/GPIO/timer bring-up crate with a NUCLEO-H7S3L8 profile and validation steps.
- `sdi12-adapter-esp`: opt-in ESP32-family UART/RMT bring-up crate with an ESP32-S3-WROOM-1 profile and validation steps.
- `sdi12`: facade crate re-exporting protocol and bus APIs, with recorder and sensor APIs behind opt-in features.

Execution-model status: blocking recorder/sensor workflows and opt-in async
workflow APIs are implemented and tested. Polling/nonblocking bus traits are
present as an adapter-facing capability surface, but high-level polling
recorder/sensor state machines are not yet complete and should not be claimed
as workflow parity until they have their own tests and examples.

Hardware/target-selection stopping points:

- Embassy RP PIO, Embassy STM32, and ESP UART/RMT bring-up crates now exist and
  are recorded in `docs/platform_validation.md` with required hardware,
  validation procedure, current confidence, and resume criteria.
- These crates are compile-checked profile and validation boundaries today. Real
  PIO, USART/GPIO/timer, and RMT implementations should be added after reference
  hardware, HAL versions, probe workflows, and timing-capture procedures are
  selected.

Current validation:

- Unit tests across all crates.
- Dedicated spec-vector integration tests.
- `proptest` property tests for core CRC, parity packing, command roundtrips, and parser no-panic coverage.
- `trybuild` compile-pass/compile-fail tests for recorder and sensor bus capability bounds.
- Hardware validation checkpoints in `docs/platform_validation.md`.
- `cargo test --workspace --all-features`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo check --workspace --no-default-features`

Known limitations:

- Core/library behavior that can be verified without physical hardware is implemented and covered by unit, property, fake-time, compile-fail, and integration-style tests.
- Remaining spec-risk is concentrated in physical bus behavior: electrical limits, exact edge timing on real pins, Linux/OS jitter, line release, bus contention detection, and target-specific adapter validation.
- CLI and GUI products remain downstream applications and are intentionally out of scope for this implementation pass.

## Proposed Workspace Shape

Core crates:

```text
crates/
  sdi12-core/
  sdi12-bus/
  sdi12-recorder/
  sdi12-sensor/
  sdi12/
```

Adapter crates:

```text
crates/
  sdi12-adapter-bitbang/
  sdi12-adapter-packed-uart/
  sdi12-adapter-embedded-io/
  sdi12-adapter-serialport/
  sdi12-adapter-linux-gpio/
  sdi12-adapter-rppal/
  sdi12-adapter-embassy-rp/
  sdi12-adapter-embassy-stm32/
  sdi12-adapter-esp/
```

Examples:

```text
examples/
  linux-serial-recorder/
  linux-gpio-recorder/
  raspberry-pi-recorder/
  raspberry-pi-sensor/
  bitbang-recorder/
  bitbang-sensor/
  embassy-rp-pio-recorder/
  embassy-rp-pio-sensor/
  embassy-stm32-uart-recorder/
  esp-rmt-recorder/
```

Tests:

```text
tests/
  spec-compliance/
  fake-time/
  fuzz/
  hardware-smoke/
```

The `sdi12` facade crate should re-export core crates and opt-in adapters behind features. Users who want smaller dependency surfaces can depend on the lower-level crates directly.

## Feature Strategy

Core feature flags:

- `std`: host-side conveniences and standard error integration.
- `alloc`: owned strings/vectors where useful.
- `serde`: optional serialization for metadata, CLI, GUI, and config.
- `defmt`: embedded logging/format support.
- `async`: async bus traits and recorder/sensor async APIs.

Facade feature flags:

- `recorder`
- `sensor`
- `bitbang`
- `packed-uart`
- `embedded-io`
- `gpio`
- `gpio-embedded-hal`
- `serialport`
- `linux-gpio`
- `rppal`
- `embassy-rp-pio`
- `embassy-stm32-uart`
- `esp-uart`
- `esp-rmt`

Rule of thumb:

- Generic adapters can live near the main workspace.
- Linux host/SBC adapters should be opt-in and must not pull Linux-only dependencies into MCU builds.
- Chip-specific adapters should be opt-in crates and re-exported by the facade crate.
- Avoid enabling chip HALs through default features.

## Phase 1: Spec Compliance Matrix

Create a living compliance matrix, probably `SPEC_COMPLIANCE.md`, with one row per requirement.

Track:

- Section number.
- Requirement summary.
- Applies to recorder, sensor, bus, or adapter.
- Current implementation status.
- Test coverage.
- Notes and edge cases.

Important coverage groups:

- Electrical and line-state requirements.
- Normal command set.
- CRC commands.
- Continuous measurements.
- Concurrent measurements.
- High-volume ASCII.
- High-volume binary.
- Metadata commands.
- Extended commands.
- Multi-line extended text.
- Transparent mode.
- Timing.
- Retries.
- Sensor flow control.
- Recorder flow control.

Acceptance criteria:

- Every normative behavior in the spec appears in the matrix.
- Every implemented row references at least one test or documented hardware limitation.

## Phase 2: Core Protocol Parity

Strengthen `sdi12-core` until it is the exact source of truth for protocol grammar and wire data.

Tasks:

- Split command parsing into strict basic command parsing and explicit extended command parsing.
- Ensure malformed basic commands do not silently become extended commands.
- Add command builders for every basic, high-volume, metadata, and extended command family.
- Enforce all response length limits:
  - 35 characters for ordinary `M` data values.
  - 75 characters for concurrent, continuous, and high-volume ASCII data values.
  - 75 characters for metadata responses through semicolon.
  - 75 characters per extended multi-line text line.
  - 1000 bytes max high-volume binary payload.
- Add fragmentation helpers for `D0..D9` and `D0..D999`.
- Add complete high-volume binary typed encoding and decoding for all data types.
- Add explicit invalid/no-data response helpers.
- Add multi-line extended response types with `STX`, `ETX`, line limits, and CRC exclusion.
- Add metadata polling helpers for continuous measurements.
- Improve error taxonomy:
  - Invalid command.
  - Unsupported command.
  - Invalid address.
  - Invalid CRC.
  - CRC mismatch.
  - Parity error.
  - Framing error.
  - Bus contention.
  - Timeout.
  - Length violation.

Acceptance criteria:

- Every command and response table in the spec has golden tests.
- Core remains `no_std` without default features.
- Core has no dependency on `sdi12-bus`, adapters, Embassy, or `std`.

## Phase 3: Bus Traits And Timing Model

Turn `sdi12-bus` from a useful trait sketch into a precise physical/protocol boundary.

Tasks:

- Introduce transport capability traits:
  - `DriveLine`
  - `ReleaseLine`
  - `SendBreak`
  - `DetectBreak`
  - `DetectIdle`
  - `SetFrameMode`
  - `ReadByte`
  - `WriteByte`
  - `Flush`
  - `Delay`
  - `MonotonicClock`
- Represent events explicitly:
  - Byte received.
  - Break detected with duration.
  - Idle detected with duration.
  - Parity error.
  - Framing error.
  - Bus contention.
  - Timeout.
- Represent frame modes explicitly:
  - `Ascii7E1`
  - `PackedAscii7E1Over8N1`
  - `Binary8N1`
- Provide blocking, polling, and async bus APIs.
- Decide async public trait style:
  - Native `async fn` in trait is fine for static Embassy-style dispatch.
  - If public `Send` bounds matter, use explicit returned futures or a trait-variant pattern.
- Add fake-time bus for deterministic timing tests.
- Add tests for all SDI-12 timing constants and transition rules.

Acceptance criteria:

- Recorder APIs cannot compile against transports missing required recorder capabilities.
- Sensor APIs cannot compile against transports missing break/idle detection.
- Timing-sensitive behavior is testable without real sleeping.

## Phase 4: Recorder State Machine

Implement recorder/logger flow control to spec.

Tasks:

- Implement exact break rules:
  - Break before new sensor address.
  - Break after more than 87 ms marking.
  - No break required for `D0` within 87 ms after service request.
- Implement exact retry flow:
  - Wait at least 16.67 ms after command stop bit before retry.
  - Retry no later than 87 ms after command.
  - At least one retry after the sensor has had the full 100 ms wake window.
  - Outer retry sequence repeats break plus retries.
  - Retry on no response, 8.33 ms marking after response start, invalid response, parity error, framing error, CRC error, bus contention.
- Implement `M`, `MC`, and `V` lockout:
  - Do not communicate with other sensors while waiting.
  - Wait for service request or full `ttt`.
  - Support abort by break.
- Implement concurrent scheduler:
  - Allow `C`, `CC`, `HA`, and `HB` measurements to overlap.
  - Poll ready sensors after `ttt`.
  - Do not expect service request for concurrent/high-volume commands.
- Implement full `D` collection:
  - `D0..D9` for normal/concurrent.
  - `D0..D999` for high-volume ASCII.
  - Stop after expected count.
  - Detect incomplete data.
  - Validate CRC per fragment when expected.
- Implement high-volume binary:
  - `DB0..DB999`.
  - Runtime frame switch to binary mode.
  - Binary CRC validation.
  - Empty packet handling.
- Implement transparent mode:
  - Accept arbitrary command string.
  - Wake sensor.
  - Send command.
  - Return response, including optional multi-line extended responses.

Acceptance criteria:

- Recorder flow-chart tests pass using fake-time.
- Recorder can run a full scripted session against a fake multi-sensor bus.
- Recorder APIs expose enough state for users to build schedulers without forcing one scheduler design.

## Phase 5: Sensor/Responder State Machine

Implement full sensor-side protocol behavior.

Tasks:

- Model low-power standby as a protocol state.
- Wake only after valid break detection.
- Require 8.33 ms marking after break before address recognition.
- Return to standby after invalid address.
- Return to standby after 100 ms marking. Implemented in blocking and async responder runtimes with fake-time coverage; adapter validation still owns real edge/idle measurement.
- Parse commands with inter-character timeout handling.
- Before response, drive marking for 8.33 ms, then transmit response, then release line.
- Implement address query behavior.
- Implement software address change:
  - Return new or original address.
  - Optional one-second non-response window for nonvolatile write. Implemented in runtime serving through `address_change_quiet_period`; hardware write-duration validation remains device-specific.
- Implement measurement buffer semantics:
  - Retain data until new `M`, `C`, `V`, or other data-returning command.
  - Repeated `D` returns same buffered data.
  - Break during `M` or `V` aborts measurement and yields no-data response.
- Implement service requests:
  - Required for `M`, `MC`, or `V` when `ttt >= 1`.
  - Must not be sent when `ttt == 0`.
  - Must complete before `ttt` elapses.
- Implement concurrent abort semantics:
  - Commands to same address while processing concurrent measurement abort unless valid data retrieval after processing is done.
- Implement required unsupported responses:
  - Additional `M1..M9` and `C1..C9` should return zero-count if unsupported.
  - Version 1.4 sensor without high-volume support should return zero-count high-volume responses.
- Implement metadata command behavior for sensors claiming 1.4.
- Implement extended commands and multi-line text responses.

Acceptance criteria:

- Sensor flow-chart tests pass using fake-time.
- Sensor can be exercised through a fake recorder with scripted break, idle, and byte events.
- A minimal mock sensor can claim SDI-12 1.4 and satisfy all mandatory command behavior.

## Phase 6: Adapters

Ship useful adapters as opt-in crates and facade features.

### Generic bitbang adapter

Dependencies:

- `embedded-hal` digital input/output traits.
- A monotonic timer/delay abstraction.

Capabilities:

- Recorder and sensor support if input edge timing is available.
- Direct control over marking, spacing, and release.
- Good reference implementation for correctness.

Risks:

- Interrupt latency and timer precision.
- CPU cost.
- Bidirectional single-pin electrical interface details vary by MCU.

### Packed UART adapter

Use case:

- Hardware UART configured as 8N1, with SDI-12 even parity packed into bit 7 for normal ASCII traffic.

Capabilities:

- Good for recorder workflows on UARTs without ergonomic 7E1 support.
- Can switch to raw 8N1 for high-volume binary.

Risks:

- Break generation and line release often need GPIO help.
- Sensor mode still needs break/idle detection.

### Embedded-io adapter

Use case:

- Byte-stream recorder experiments and desktop-ish transports.

Capabilities:

- Read/write bytes.

Limitations:

- Not sufficient for spec-complete sensor mode unless wrapped with line/break controls.
- May not expose parity, framing, break, or line release.

### Serialport adapter

Use case:

- Desktop/Linux recorder and future CLI.

Capabilities:

- Opt-in `sdi12-adapter-serialport` crate and facade feature.
- 1200-baud 7E1 ASCII and 8N1 binary/packed frame configuration.
- Byte reads with per-read timeout and serial break control for recorder breaks.
- Host-side testing with USB SDI-12 adapters.
- Raspberry Pi or Linux SBC recorder support when SDI-12 is accessed through a USB or UART-attached adapter that handles the electrical layer.

Risks:

- Real adapter behavior varies widely.
- Host serial APIs may not expose all parity, break, idle, line-release, or contention details needed for strict sensor/responder mode.

### Linux GPIO adapter

Use case:

- Full-fat Linux SBCs, including Raspberry Pi-class boards, using Linux GPIO access rather than MCU HALs.

Dependencies:

- `std`.
- `gpiocdev` as the first Linux GPIO character-device backend.
- A monotonic clock/timer suitable for fake-time tests and best-effort real-time delays.

Capabilities:

- Implemented as `sdi12-adapter-linux-gpio` with a semantic line backend, fake-time tests, and a Linux `gpiocdev` backend.
- Recorder support where line drive/release, break generation, and read timing can be implemented reliably enough.
- Potential sensor/responder support when break and idle detection are available and timing can be validated on the target OS/kernel.
- Useful for Raspberry Pi deployments where a full Linux computer is the logger/controller.

Risks:

- Linux userspace scheduling jitter may violate SDI-12 responder timing.
- GPIO edge timestamp quality varies by kernel, library, and board.
- Sensor/responder mode on Linux should be treated as hardware/OS validation dependent.

### Raspberry Pi rppal adapter

Use case:

- Raspberry Pi SBCs using `rppal` GPIO and UART support.

Capabilities:

- Implemented as `sdi12-adapter-rppal`, a thin `rppal::gpio::IoPin` backend over the shared Linux GPIO bus.
- First-class Raspberry Pi recorder support for field loggers, bench tools, and local gateways.
- GPIO-backed break generation and line release where the electrical interface supports it.
- UART-backed recorder support when parity/frame-mode switching is exposed sufficiently.
- Possible sensor/responder mode with documented real-time limitations and hardware validation.

Risks:

- Raspberry Pi Linux is not a real-time environment by default.
- UART, GPIO, and line-inversion behavior differ across Pi models and OS configuration.
- Strict responder timing may require careful configuration, a helper peripheral, a kernel/daemon approach, or an external adapter.

### Embassy RP PIO adapter

Use case:

- Raspberry Pi Pico / RP2040 / RP235x.

Capabilities:

- Precise 1200 baud timing.
- Break generation/detection.
- Half-duplex line control.
- Strong candidate for both recorder and sensor examples.

Risks:

- PIO program design and pin electrical interface need careful review.

### Embassy STM32 adapter

Use case:

- STM32 HAL UART or GPIO/timer implementations.

Capabilities:

- UART-based recorder.
- Possibly sensor with EXTI/timer support.

Risks:

- Half-duplex UART and parity configuration differ by family.

### ESP adapter

Use case:

- ESP32-family devices via `esp-hal`.

Capabilities:

- UART-based recorder.
- RMT or GPIO/timer approach for precise waveform/break handling.

Risks:

- ESP family differences.
- Async/blocking mode differences.

### Linux SBC support policy

Linux SBC support is first-class, not merely a side effect of desktop serial support.

Linux host support should reuse the same bus capability traits as Embassy, HAL, and generic adapters. The protocol stack should not fork into a separate "desktop protocol" implementation; only the physical adapter and timing backend should differ.

Recorder mode should be pursued aggressively for Raspberry Pi and generic Linux boards because the timing requirements are more achievable through UART, USB SDI-12 adapters, GPIO-assisted break generation, or external interface circuits.

Sensor/responder mode should also be designed for, but strict compliance depends on break detection, idle detection, line release, and response timing under a non-real-time OS. If those cannot be proven without hardware, Linux sensor/responder support should stop at the hardware validation boundary for that adapter while core responder logic continues to completion.

Acceptance criteria:

- Each adapter declares capabilities in types.
- Each adapter has at least one example.
- Generic adapters have host/fake tests where possible.
- Chip-specific adapters compile for their target examples in CI or documented local commands.
- Linux SBC adapters document whether they are recorder-only, best-effort responder-capable, or validated responder-capable.
- Linux/Raspberry Pi examples demonstrate the same recorder and responder APIs used by MCU examples, with only the adapter type changing.

## Phase 7: Testing Strategy

Test layers:

- Core golden vectors.
- Parser property tests.
- CRC property tests.
- Fragmentation tests.
- Binary packet encode/decode tests.
- Fake bus recorder flow tests.
- Fake bus sensor flow tests.
- Fake time timing tests.
- Fuzz tests for command and response parsers.
- Compile tests for no-default-feature and all-feature builds.
- Cross-compilation smoke tests for representative embedded targets.
- Hardware-in-loop tests when devices are available.
- Hardware-required subtasks may stop at documented validation boundaries while independent logic continues.

Suggested dev dependencies:

- `proptest` for value/packet properties.
- `arbitrary` or `libfuzzer-sys` for parser fuzzing.
- `trybuild` for feature/capability compile-fail tests.

Acceptance criteria:

- Spec vectors cover every example in the standard.
- Fuzzing finds no panics.
- No-default-feature build remains `no_std`.
- All optional feature combinations that matter are tested or documented.

## Phase 8: Documentation And Examples

Documentation targets:

- Explain SDI-12 physical layer assumptions.
- Explain why SDI-12 is UART-adjacent but not plain serial.
- Explain recorder vs sensor capabilities.
- Explain blocking, polling, and async modes.
- Explain adapter selection.
- Explain feature flags.
- Provide compliance matrix.

Examples:

- Minimal recorder using fake bus.
- Minimal sensor using responder framework.
- Recorder with bitbang adapter.
- Sensor with bitbang adapter.
- Pico PIO recorder.
- Pico PIO sensor.
- Desktop serial recorder.
- Raspberry Pi recorder.
- Raspberry Pi sensor or responder feasibility example, clearly marked as hardware/OS validation dependent if strict timing has not been proven.

Acceptance criteria:

- A new embedded Rust user can pick a crate/feature path without reading implementation internals.
- A downstream product can depend on the facade crate and enable exactly the adapter it needs.

## Phase 9: Release Readiness

Before first public release:

- Complete compliance matrix.
- Audit public API names and docs.
- Decide MSRV and document it.
- Decide facade crate feature names.
- Add crate-level docs for all public crates.
- Add changelog.
- Add licenses.
- Add CI:
  - fmt
  - clippy
  - no-default-feature check
  - all-feature test
  - selected embedded target checks
- Publish in dependency order:
  - `sdi12-core`
  - `sdi12-bus`
  - `sdi12-recorder`
  - `sdi12-sensor`
  - adapters
  - facade crate

## Open Design Questions

- Should the facade crate be named `sdi12`, while the current implementation crates remain `sdi12-*`?
- Should async bus traits use native `async fn`, explicit associated future types, or `trait-variant` style generated traits?
- Should bitbang be one crate with blocking/polling/async modes, or separate crates?
- How much chip-specific adapter code should live in this repository versus separate repositories?
- Should high-volume binary typed payloads expose floats directly, raw bytes only, or both?
- Should responder measurement callbacks be synchronous only at first, with an async responder added later?
- How should we model bus contention in adapters that cannot directly detect it?
- What hardware should be used for the first hardware-in-loop test setup?
- Should Raspberry Pi responder mode use userspace GPIO, UART plus helper GPIO, a small companion MCU/PIO-style peripheral, or a kernel/daemon-assisted approach?
- Should Linux GPIO grow additional backends beyond the first `gpiocdev` implementation, such as direct `libgpiod` bindings or an `rppal`-specific adapter?

## Near-Term Milestones

1. Add `SPEC_COMPLIANCE.md`.
2. Harden strict command parsing and extended command handling.
3. Add fake-time support to `sdi12-bus`.
4. Implement exact recorder retry state machine.
5. Implement exact sensor standby/wake state machine.
6. Add generic bitbang adapter.
7. Add packed UART adapter.
8. Add Linux/Raspberry Pi recorder adapter.
9. Add Embassy RP PIO adapter.
10. Add first hardware smoke example.
