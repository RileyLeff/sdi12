# Hardware Implementation Plan

## Purpose

This plan describes the forward implementation path for the hardware-facing
SDI-12 protocol adapters. The goal is to build the best long-term architecture,
not to preserve interim APIs from an unreleased greenfield project.

The library implements SDI-12 communication behavior: protocol timing, break and
mark handling, byte framing, line release, retries, recorder/sensor state
machines, and adapter capability boundaries. Voltage levels, power delivery,
protection, and field-interface circuit design are downstream hardware
integration concerns and are outside the Rust protocol library scope.

Do not implement CLI or GUI work as part of this plan.

## Design Principles

- Treat the protocol engines as hardware-agnostic.
- Treat adapters as implementations of precise bus capabilities, not as vague
  "hardware support."
- Prefer shared, host-tested timing, waveform, and edge-decoding logic over
  one-off adapter code.
- Make timing provenance explicit per capability:
  - TX timing.
  - RX byte sampling.
  - break detection.
  - idle/mark detection.
  - echo handling.
  - release behavior.
- Keep normal recorder/sensor APIs easy to use. Do not require compile-time
  proof markers just to talk to a device.
- Gate evidence and validation claims with provenance, so best-effort adapters
  cannot accidentally claim hardware-timed or measured behavior.
- Use incremental bench gates only where the hardware genuinely teaches us
  something we cannot know from host tests.

## Target Architecture

The desired shape is:

```text
sdi12-core
  command and response parsing, encoding, CRC, data models

sdi12-bus
  timing constants, bus traits, timeout contracts, fake-time helpers

sdi12-recorder / sdi12-sensor
  protocol engines over bus capabilities

sdi12-waveform
  shared waveform encoder, timed run model, time-aware edge decoder

adapter crates
  GPIO reference path
  RP PIO path
  ESP GPIO/UART/RMT paths
  STM32 GPIO/USART/timer paths
  host serial and embedded-io bridge paths

evidence/profiles
  per-capability provenance, validation reports, platform status
```

The hardware-facing adapters should converge on a shared set of concepts:

- `SoftwareTimedTx`: bytes or line states are timed by CPU/timer loops.
- `HardwareWaveformTx`: a peripheral emits a precomputed waveform.
- `PeripheralByteRx`: a UART/USART-like peripheral receives complete bytes.
- `SoftwareSampledRx`: GPIO sampling decodes the byte stream in software.
- `HardwareEdgeRx`: hardware records edge/run timing for a decoder.
- `ThresholdDetect`: hardware or software reports that a threshold was reached.
- `MeasuredDetect`: hardware or software reports an actual measured duration.
- `EchoDrained`: local transmit echo is discarded before receive.
- `EchoVerified`: local transmit echo is checked against an expected waveform or
  byte sequence.

These are initially evidence metadata, not generic parameters on every bus.
Marker traits can be added later only for APIs that make strong evidence claims.

## Shared Receive Boundary

Any shared-line adapter that transmits locally and then receives on the same
logical bus needs a single receive-boundary lifecycle:

```text
flush staged TX
apply pending RX mode/config
clear stale peripheral errors
drain or verify local echo
mark RX prepared
enter response window
```

Any later TX invalidates the prepared state.

This pattern is not ESP-specific. It applies to ESP RMT plus UART, STM32
USART-based designs, host serial bridges that expose local echo, and future
single-wire byte-peripheral adapters.

## Shared Waveform And Edge Decoder

Create a shared waveform crate or module with:

- a timed-run data model: line state plus duration;
- a generic waveform encoder for break, mark, ASCII 7E1, binary 8N1, release
  assumptions, and expected echo;
- a time-aware `EdgeDecoder`;
- parity, framing, inter-character, break, and idle detection;
- jitter and glitch tolerance tests;
- encode-to-decode property tests;
- simulator integration for sub-byte faults.

The edge decoder must not be a pure `edges -> events` function. Breaks and idle
marks are detected by absence of edges, so the decoder must accept time
progression. The interface should look more like one of these:

```rust
decoder.feed_run(level, duration);
decoder.poll(now);
```

or:

```rust
decoder.feed_edge(edge_time, new_level);
decoder.poll(current_time);
```

This decoder becomes the shared backend for:

- ESP RMT RX edge captures;
- STM32 timer input-capture edge streams;
- simulator fault injection;
- hardware line probes and evidence tooling;
- possible future measured GPIO/timer adapters.

## Adapter Roles

### GPIO

GPIO remains the universal reference path and the easiest on-ramp.

Claims:

- TX: software timed.
- RX: software sampled.
- break/idle detection: software measured if the timer actually measures the
  run, otherwise threshold-like.

Plain GPIO should remain easy to use, but evidence reports must not call it
hardware-timed unless a hardware timer/capture layer backs that claim.

### RP PIO

RP PIO is the best RP-family precision path.

Claims should distinguish:

- hardware waveform TX;
- PIO byte sampling or edge-derived RX;
- threshold-detected versus measured break/idle durations.

The current RP PIO and GPIO work should be updated to report the same
provenance metadata as the new ESP and STM32 paths. The protocol behavior does
not need a compatibility shim because this project is not released.

### ESP

Target ESP hierarchy:

```text
RMT-TX + UART-RX
  flagship recorder path once the FIFO-deadline and receive-boundary fixes land

RMT-TX + GPIO-RX
  validated fallback, cross-check, and current sensor-capable path

RMT-TX + RMT-RX through EdgeDecoder
  future premium sensor and evidence path

GPIO bitbang
  universal fallback/reference
```

`RMT-TX + UART-RX` is recorder-only because UART RX does not provide break/idle
duration classification required by a sensor/responder. Current ESP sensor
firmware should continue to use GPIO RX until an RMT-RX edge backend is ready.

### STM32

STM32 should not be treated as GPIO-only.

Target STM32 tiers:

```text
GPIO bitbang
  broad fallback/reference

GPIO/timer TX + USART RX tap
  first practical composition path

single-pin USART half-duplex with GPIO/AF handoff
  later premium byte path

timer input capture + EdgeDecoder
  measured break/idle/byte-edge evidence path

timer capture with DMA
  higher-reliability premium RX path where the family supports it well
```

Start with the two-pin composition: one line-control/TX pin and one USART RX tap.
It mirrors the ESP harness, reuses the receive boundary, and avoids the
additional failure modes of per-transaction GPIO-to-alternate-function handoff.

STM32 DMA exists across many families, including low-cost and high-end lines,
but the exact channel, DMAMUX, timer, cache, and memory-domain behavior is
family-specific. Use DMA first where it matters most: timer edge capture feeding
the shared `EdgeDecoder`. UART/USART byte RX is slow enough that IRQ-driven
receive is often sufficient.

Embassy should be a first-class implementation path, but not the only possible
one. Keep protocol and waveform logic HAL-independent.

## Goal 1: ESP UART Contract Fix And Diagnostics

Objective: `recorder-rmt-uart-rx` passes full smoke, and future failures of this
class are diagnosable from logs.

Software scope:

- Fix `EspUartRxBus::{read_byte, read_event}` so internal FIFO deadlines add one
  full SDI-12 frame time. Bus read timeouts are start-bit deadlines; UART FIFO
  availability is a complete-byte event.
- Extract the deadline helper into `sdi12-bus` or another bus-timing utility,
  not into the waveform crate.
- Add host tests mirroring the serialport adapter's byte-time allowance tests.
- Add `recorder-uart-window-probe`, using the real
  `EspRmtTxBus<EspUartRxBus>` stack. It sends `?!`, captures timestamped
  `BusEvent`s silently during the window, and prints afterward.
- Improve recorder retry diagnostics:
  - distinguish response-start timeout from inter-character timeout;
  - preserve the last retry cause;
  - avoid collapsing all exhausted no-response-like cases into plain
    `NoResponse`;
  - make bring-up smoke logs print the meaningful retry cause.
- Add a CI or local guard that checks ESP artifacts are built for the intended
  target architecture.
- Clean up the current dirty ESP fixes and probes into atomic commits.

Software exit criteria:

- Host tests pass.
- Relevant ESP binaries build with the explicit ESP32-S3 target.
- Dirty ESP work is committed in coherent chunks.

ESP Gate A:

- Flash the ESP sensor and recorder boards.
- Run `recorder-uart-window-probe` and capture the timestamped event readout.
- Run `recorder-rmt-uart-rx` against `sensor-rmt-tx`.
- Run `recorder-rmt-uart-rx` against a known-good GPIO sensor path if useful.
- Paste or record logs in the review/evidence artifact.

## Goal 2A: Contracts, Provenance, Diagnostics, CI

Objective: the bus contract and evidence model describe every adapter honestly.

Software scope:

- Add provenance metadata for TX timing, RX timing, break detection, idle
  detection, release behavior, and echo handling.
- Wire metadata into adapter profiles and evidence reports as warnings or
  annotations first.
- Update GPIO, RP PIO, ESP, serialport, embedded-io, and sim profiles to report
  provenance.
- Add host tests for frame-mode propagation through composed buses.
- Add receive-boundary sequence tests, including 7E1 command to 8N1 binary
  response transitions.
- Add target-build matrix coverage for ESP features that the plan claims.
- Keep ordinary recorder/sensor usage ungated by provenance marker traits.

Exit criteria:

- Host tests pass.
- Adapter profile/evidence tests prove that existing paths report their
  capabilities without overclaiming.
- No hardware gate.

## Goal 2B: Shared Waveform And Edge Decoder

Objective: cross-platform waveform and edge-decoding logic exists and is
host-proven.

Software scope:

- Extract the existing RMT-oriented encoder into a hardware-neutral
  `WaveformEncoder` or `TimedRunEncoder`.
- Leave hardware-specific pulse-code shims in adapter crates.
- Implement the time-aware `EdgeDecoder`.
- Cover absence-based break and idle detection.
- Cover open-ended final runs.
- Cover parity, framing, short break, bad mark, inter-character gap, and glitch
  cases.
- Add property tests for encode-to-decode round trips with jitter.
- Integrate the simulator so sub-byte glitches and timing faults exercise the
  same decoder.
- Carry known spec-deviation backlog items into tests where host-testable.

Exit criteria:

- Host tests pass.
- Sim tests consume the shared encoder/decoder for timing and sub-byte faults.
- ESP and RP adapters still build with their existing behavior.
- No hardware gate.

## Goal 3: ESP Receive Boundary And RMT-RX Probe

Objective: ESP uses one correct shared-line RX lifecycle, and RMT-RX has real
capture data for a promotion decision.

Software scope:

- Refactor `EspRmtTxBus` around `prepare_rx_after_local_tx`.
- Remove mode-change TX flushing as a design mechanism. RMT bytes are encoded
  when appended; frame-mode changes affect future encoding and pending RX mode.
- Apply pending inner RX mode at the receive boundary.
- Deduplicate `release_line` and `flush_before_rx` through the shared seam.
- Add an echo-verification hook. The TX half should retain the expected local
  frame or waveform so future `EchoVerified` behavior does not require
  retrofitting data flow.
- Add `rmt-rx-edge-probe` that feeds ESP RMT RX captures into `EdgeDecoder` and
  logs decoded events plus measured durations.
- Document explicitly:
  - `RMT-TX + UART-RX` is a recorder path;
  - current ESP sensor flagship remains `RMT-TX + GPIO-RX`;
  - RMT-RX is the candidate premium sensor/evidence path.

ESP Gate B:

- Re-bench ESP `RMT-TX + UART-RX` recorder smoke.
- Re-bench ESP `RMT-TX + GPIO-RX` recorder/sensor smoke.
- Include long data and binary high-volume rounds where supported.
- Run `rmt-rx-edge-probe` against a transmitting counterpart.
- Decide whether RMT-RX is promoted to a sensor-role adapter now or parked with
  evidence and a clear reason.

## Goal 4: STM32 Design And First Implementation

Objective: STM32 joins the adapter family through the proven composition
pattern.

Software scope:

- Write a short STM32 adapter design document before implementation.
- Choose two-pin composition as v1:
  - GPIO/timer line-control TX for break, mark, bytes, release;
  - USART RX tap for byte receive.
- Document single-pin half-duplex GPIO/AF handoff as a later premium path.
- Document family notes for C, G, U, and H lines, especially DMA, DMAMUX, timer,
  cache, and memory-domain considerations.
- Clean up any advertised STM32 async feature that has no implementation behind
  it.
- Implement the first `embassy-stm32` USART RX bus plus GPIO/timer line-control
  TX half for the NUCLEO-H7S3L8.
- Add recorder and sensor firmware bins or examples.
- Port the UART window probe pattern to STM32.

STM32 Gate A:

- Wire the NUCLEO-H7S3L8 into the owned-board harness with a known-good
  counterpart.
- Flash firmware.
- Run recorder smoke and the STM32 window probe.
- Prefer one cross-vendor check, such as STM32 with Pico or ESP.
- Record logs and observations.

## Goal 5: STM32 Timer-Capture Backend

Objective: STM32 gets a measured-edge RX path through the shared decoder.

Software scope:

- Implement timer input-capture edge streaming into `EdgeDecoder`.
- Start IRQ-driven unless bench results show DMA is necessary immediately.
- Add measured break and idle provenance.
- Add sensor-role firmware using timer capture.
- Decide DMA-vs-IRQ based on real measurements, not assumption.

STM32 Gate B:

- Re-run STM32 recorder/sensor matrix with the capture backend.
- Compare measured break, mark, response, and byte timing against the
  counterpart encoder constants.
- Record captures as evidence artifacts.

## Goal 6: Evidence Hardening And Cross-Family Stamp

Objective: validation claims become difficult to overstate.

Software scope:

- Promote provenance checks from annotations to gates where appropriate.
- Make evidence validation reject spec-timing claims without hardware-timed or
  measured provenance.
- Distinguish platform states:
  - target-built;
  - host-tested;
  - smoke-passed;
  - timing-measured;
  - cross-family passed;
  - field-device tested.
- Update `docs/adapter_capabilities.md`, `docs/platform_validation.md`,
  `SPEC_COMPLIANCE.md`, firmware READMEs, and hardware examples.
- Close remaining host-testable spec-deviation backlog items.
- Keep downstream interface-circuit concerns clearly out of library-level
  protocol claims.

Final optional gate:

- Run one cross-family matrix session: Pico, ESP, and STM32 in recorder/sensor
  pairings.
- Stamp the evidence reports that the docs cite.

## Non-Goals

- No CLI or GUI work.
- No per-capability marker generic explosion unless evidence metadata proves
  insufficient.
- No bus-layer typestate rewrite for protocol phases already enforced by the
  recorder and sensor engines.
- No production RMT-RX adapter before the RMT-RX probe produces useful capture
  data.
- No STM32 DMA waveform TX before timer-capture RX exists and justifies the
  complexity.
- No async expansion as part of this plan unless it is required by a concrete
  adapter implementation.

## Commit And Review Strategy

- Commit atomic chunks:
  - contract fix;
  - probe;
  - diagnostic/error taxonomy;
  - provenance metadata;
  - waveform extraction;
  - adapter refactor;
  - docs/evidence update.
- Run host tests before hardware gates.
- Run target builds before flashing.
- Use review rounds at goal boundaries.
- Include Codex/GPT, Claude, and Gemini in review rounds when available; exclude
  a reviewer only when Riley asks or a service limit/tool outage requires a
  degraded round.

## Hardware Gate Rule

Each goal should run as far as possible in software without waiting for manual
hardware interaction. Stop only at the named gate when physical flashing,
wiring, board swapping, or log capture is required.

At every gate, record:

- exact firmware binaries;
- board roles;
- pins and peripheral choices;
- command sequence;
- pass/fail logs;
- timing observations if available;
- what the result proves;
- what remains unknown.
